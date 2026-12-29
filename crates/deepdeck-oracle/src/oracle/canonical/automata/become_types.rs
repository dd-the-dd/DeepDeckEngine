//! One characteristic-change frame (CR 205.1a/b, 105.3, 613.1a-f, 613.4b):
//!
//! ```text
//! Change      := Subject Verb Complement (Coordinator Verb Complement)* Duration? StillSentence?
//! Coordinator := "and" | "," | "," "and"      (a comma only before another verb)
//! Verb        := become | lose | have | gain  (agreeing with the subject; `gain`
//!                                             opens the change only before
//!                                             `all creature types`)
//! Complement  := "a" "copy" "of" Object                       (layer 1, CR 707.2)
//!              | Article? Supertypes? PT? Supertypes? Colors? TypeNouns With? Retention
//!                                                               (layers 4, 5, 7b)
//!              | ColorComplement                                (layer 5)
//!              | "the" ("creature" | "basic" "land") "type" "of" "your" "choice"
//!              | "all" "abilities" | KeywordList                (after `lose`, layer 6)
//!              | "all" "creature" "types"                       (after `gain`/`lose`, layer 4)
//!              | BaseStats StatValue                            (after `have`, layer 7b)
//!              | "base" "power" StatComponent                   (after `have`, layer 7b)
//!              | GrantedList                                    (after `gain`, layer 6)
//! Switch      := "switch" (Possessed "power" "and" "toughness"
//!                         | "the" "power" "and" "toughness" "of" Object) Duration?
//!                                                               (layer 7d, CR 613.4d)
//! Copula      := Complement Retention? StillSentence?           (a static `is`/`are`)
//! BaseStats   := "base" "power" "and" "base"? "toughness"
//!              | "power" "and" "toughness"                      (after `with`)
//! StatValue   := PT | "each" "equal" "to" Amount     (`its` names the clause subject)
//! ```
//!
//! The parent owns the subject and tells the frame its grammatical number
//! and the verb agreement it requires (a plural subject, a causative `have`
//! and a modal take the base form). Each characteristic is an independent
//! typed child (shared power/toughness pair, color complement, type nouns,
//! keyword lists, object reference) and lowers to one layer operation; the
//! frame only owns their Oracle order, the coordination of verbs sharing the
//! subject, and the single duration that scopes the whole chain. Retention
//! is carried as data (CR 205.1b), never inferred again by a lowering parent.
//! The final `It's still a TYPE` sentence belongs to this effect; the
//! enclosing sequence keeps its own final terminator.
use crate::oracle::canonical::automata::{VerbAgreement, VerbLemma, is_verb_form};
use crate::oracle::characteristic_vocabulary::{
    AcceptedForms, lookup_permanent_card_type, lookup_supertype,
};

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    BasePowerToughnessNode, CardSupertype, ColorComplementNode, EffectDurationNode, GrantedKeyword,
    NumericExpression, ObjectCardType, QuotedAbilityNode, RecognizedEffectFragment, TargetListNode,
    TokenCopyExceptionsNode, TypeChangeNumber, TypeChangeSubtype, color_complement_starts,
    numeric_power_toughness_starts, recognize_card_color_set,
    recognize_clause_subject_equal_amount, recognize_color_complement, recognize_copy_exceptions,
    recognize_effect_owned_granted_ability_list, recognize_effect_owned_keyword_list,
    recognize_numeric_power_toughness, recognize_single_stat_component,
    recognize_trailing_or_supplied_duration, recognize_type_change_nouns, type_change_noun_at,
};

/// Whether the new types supplement or replace the object's existing ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum TypeChangeRetention {
    /// No retention clause: new card types and subtypes replace those of
    /// their class (CR 205.1a).
    ReplacesSameClass,
    /// `in addition to its other types` (CR 205.1b).
    InAdditionToOtherTypes,
    /// `that's still a TYPE` / `It's still a TYPE` (CR 205.1b): every prior
    /// card type, supertype and subtype is retained.
    StillA(ObjectCardType),
}

impl TypeChangeRetention {
    pub(in crate::oracle::canonical) fn retains_prior_types(self) -> bool {
        !matches!(self, Self::ReplacesSameClass)
    }
}

/// A subtype chosen by the ability's controller as the effect resolves
/// (`becomes the creature type of your choice`, CR 205.3m, 305.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ChosenSubtypeClass {
    CreatureType,
    BasicLandType,
    /// `becomes that type` / `becomes the chosen type`: the type an earlier
    /// `choose` instruction of the same program chose (CR 608.2d). The
    /// producer owns its class; the effect sequence binds the reference.
    /// `the first chosen type` is the same reference.
    ProgramChoice,
    /// `becomes the second chosen type`: the type of that rank among the
    /// coordinated choices of the same program (`choose a land type and a
    /// basic land type`, CR 608.2d). The rank is at least 2.
    ProgramChoiceOrdinal(u8),
}

/// Characteristics stated by `with ...`, or by a coordinated `has`/`loses`/
/// `gains` verb (CR 613.1f, 613.4b). Keywords and quoted abilities reuse the
/// shared granted list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct BecomeCharacteristicsNode {
    pub keywords: Vec<GrantedKeyword>,
    pub abilities: Vec<QuotedAbilityNode>,
    /// `with all creature types` / `gains all creature types` (CR 205.3m)
    /// is a subtype characteristic.
    pub all_creature_types: bool,
    /// `loses all creature types` (CR 205.3m, 613.1d): the object's creature
    /// subtype set becomes empty in layer 4, after its characteristic-defining
    /// abilities (a changeling loses them too).
    pub loses_all_creature_types: bool,
    /// `with base power and toughness N/N` / `has base power and toughness N/N`
    /// / `its base power and toughness become X/X`.
    pub base_power_toughness: Option<BasePowerToughnessNode>,
    /// `loses all abilities` (CR 613.1f).
    pub loses_all_abilities: bool,
    /// `loses flying and trample` (CR 613.1f): the keywords removed.
    pub lost_keywords: Vec<GrantedKeyword>,
    /// `loses "ABILITY"` (CR 613.1f): one stated ability of the object,
    /// compiled in the grantee's face like a granted quote, removed.
    pub lost_abilities: Vec<QuotedAbilityNode>,
    /// `has base power N` (CR 613.4b): the base power alone, set in layer
    /// 7b; the toughness keeps its own value.
    pub base_power: Option<NumericExpression>,
    /// `switch ... power and toughness` (CR 613.4d): the switch applies in
    /// layer 7d, after every other power/toughness effect.
    pub switches_power_toughness: bool,
    /// `in addition to its other colors and types` (CR 105.3, 205.1b): the
    /// stated colors are added to the object's colors instead of replacing
    /// them. Only the effect frames read it; a lowering without an additive
    /// color primitive refuses it instead of setting the colors.
    pub colors_retained: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct BecomeTypesNode<Subject = TargetListNode> {
    pub objects: Subject,
    /// `a N/N ...` / `an X/X ...`: base power and toughness set in layer 7b.
    pub power_toughness: Option<BasePowerToughnessNode>,
    /// `a blue and red ...`, `becomes white`, `becomes the color of your
    /// choice`: the new color set (CR 105.3).
    pub colors: Option<ColorComplementNode>,
    /// `a legendary 4/4 red Dragon creature`: supertypes the object gains
    /// (CR 205.4); no change states a supertype it removes.
    pub supertypes: Vec<CardSupertype>,
    pub subtypes: Vec<TypeChangeSubtype>,
    pub card_types: Vec<ObjectCardType>,
    /// `becomes the creature type of your choice`.
    pub chosen_subtype: Option<ChosenSubtypeClass>,
    /// `becomes a copy of OBJECT` (layer 1, CR 707.2).
    pub copy_of: Option<Subject>,
    /// `, except ...` after the copy (CR 707.9b), read by the shared
    /// copy-exception reader.
    pub copy_exceptions: Option<Box<TokenCopyExceptionsNode>>,
    /// `its name is NAME` (CR 201.2, 707.9b): the linked name the object
    /// has, a copiable-value exception only.
    pub copy_name: Option<String>,
    pub characteristics: BecomeCharacteristicsNode,
    pub retention: TypeChangeRetention,
    /// `None` is a continuous effect without a stated duration (CR 611.2a).
    pub duration: Option<EffectDurationNode>,
}

impl<Subject> BecomeTypesNode<Subject> {
    /// A change of `objects` that states no characteristic yet.
    pub(in crate::oracle::canonical) fn empty(objects: Subject) -> Self {
        Self {
            objects,
            power_toughness: None,
            colors: None,
            supertypes: Vec::new(),
            subtypes: Vec::new(),
            card_types: Vec::new(),
            chosen_subtype: None,
            copy_of: None,
            copy_exceptions: None,
            copy_name: None,
            characteristics: BecomeCharacteristicsNode::default(),
            retention: TypeChangeRetention::ReplacesSameClass,
            duration: None,
        }
    }

    /// Whether the change declares a choice the controller makes as it
    /// resolves (`the color of your choice`, `the creature type of your
    /// choice`, CR 608.2d). An earlier choice of the program (`that type`)
    /// is read, not declared.
    pub(in crate::oracle::canonical) fn declares_resolution_choice(&self) -> bool {
        matches!(self.colors, Some(ColorComplementNode::Chosen(_)))
            || self.chosen_subtype.is_some_and(|chosen| {
                !matches!(
                    chosen,
                    ChosenSubtypeClass::ProgramChoice | ChosenSubtypeClass::ProgramChoiceOrdinal(_)
                )
            })
    }

    /// The base power/toughness from either Oracle position.
    pub(in crate::oracle::canonical) fn base_power_toughness(
        &self,
    ) -> Option<&BasePowerToughnessNode> {
        self.power_toughness
            .as_ref()
            .or(self.characteristics.base_power_toughness.as_ref())
    }

    /// Whether the change sets colors (CR 105.3) and states no other
    /// characteristic: the one characteristic change an effect makes to a
    /// spell on the stack here.
    pub(in crate::oracle::canonical) fn states_colors_only(&self) -> bool {
        self.colors.is_some()
            && self.power_toughness.is_none()
            && self.supertypes.is_empty()
            && self.subtypes.is_empty()
            && self.card_types.is_empty()
            && self.chosen_subtype.is_none()
            && self.copy_of.is_none()
            && self.copy_exceptions.is_none()
            && self.copy_name.is_none()
            && self.characteristics == BecomeCharacteristicsNode::default()
    }

    /// Whether the change names at least one type noun.
    fn names_types(&self) -> bool {
        !self.subtypes.is_empty() || !self.card_types.is_empty()
    }
}

/// The three lemmas that open a characteristic change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CharacteristicVerb {
    Become,
    Lose,
    HaveBase,
    Gain,
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn verb_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
    lemma: VerbLemma,
    agreement: VerbAgreement,
) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| is_verb_form(raw, lemma, agreement.form()))
}

/// Whether the complement of `become` at `offset` is a characteristic this
/// frame owns. `becomes the target of`, `becomes tapped` or a designation
/// (`becomes monstrous`) are other frames and are not claimed.
fn become_complement_starts(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
    number: TypeChangeNumber,
) -> bool {
    let mut trial = cursor.clone();
    if trial.advance_to(trial.position() + offset).is_err() {
        return false;
    }
    let article = word_at(&trial, 0, "a") || word_at(&trial, 0, "an");
    if article {
        if number != TypeChangeNumber::Singular {
            return false;
        }
        if word_at(&trial, 1, "copy") && word_at(&trial, 2, "of") {
            return true;
        }
        let _ = trial.advance_to(trial.position() + 1);
        // `a legendary 4/4 red Dragon creature`: prenominal supertypes.
        while trial
            .peek()
            .is_some_and(|raw| lookup_supertype(raw, AcceptedForms::SingularOnly).is_some())
        {
            let _ = trial.advance_to(trial.position() + 1);
        }
    }
    if numeric_power_toughness_starts(&trial) {
        return article || number == TypeChangeNumber::Plural;
    }
    let mut colors = trial.clone();
    if color_complement_starts(&colors) {
        if !article {
            // A bare color complement (`becomes white`) or, for a plural
            // subject, colors before plural type nouns.
            return true;
        }
        if recognize_card_color_set(&mut colors).is_err() && !word_at(&colors, 0, "colorless") {
            return false;
        }
        if word_at(&colors, 0, "colorless") {
            let _ = colors.advance_to(colors.position() + 1);
        }
        return type_change_noun_at(&colors, 0, TypeChangeNumber::Singular);
    }
    if !article
        && word_at(&trial, 0, "the")
        && ((word_at(&trial, 1, "creature") && word_at(&trial, 2, "type"))
            || (word_at(&trial, 1, "basic") && word_at(&trial, 2, "land")))
    {
        return true;
    }
    // `becomes that type` / `becomes the [first|second] chosen type`: the
    // program's earlier type choice, read by the complement state below.
    if !article
        && ((word_at(&trial, 0, "that") && word_at(&trial, 1, "type"))
            || (word_at(&trial, 0, "the")
                && word_at(&trial, 1, "chosen")
                && word_at(&trial, 2, "type"))
            || (word_at(&trial, 0, "the")
                && chosen_type_ordinal(&trial, 1).is_some()
                && word_at(&trial, 2, "chosen")
                && word_at(&trial, 3, "type")))
    {
        return true;
    }
    type_change_noun_at(
        &trial,
        0,
        if article {
            TypeChangeNumber::Singular
        } else {
            number
        },
    ) && (article || number == TypeChangeNumber::Plural)
}

/// Whether the complement of `lose` at `offset` is `all abilities` or a
/// keyword list (`loses flying`). `loses 3 life` stays a player action.
fn loss_complement_starts(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    if word_at(cursor, offset, "all") && word_at(cursor, offset + 1, "abilities") {
        return true;
    }
    if all_creature_types_at(cursor, offset) {
        return true;
    }
    let mut trial = cursor.clone();
    trial.advance_to(trial.position() + offset).is_ok()
        && (super::quoted_ability_starts(&trial)
            || recognize_effect_owned_keyword_list(&mut trial).is_ok())
}

/// `all creature types` at `offset` (CR 205.3m): the whole creature subtype
/// class, gained or lost as one subtype characteristic.
fn all_creature_types_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    word_at(cursor, offset, "all")
        && word_at(cursor, offset + 1, "creature")
        && word_at(cursor, offset + 2, "types")
}

/// `gain(s) all creature types` at `offset`, in either verb number: the
/// subtype characteristic a coordinated `gain` states. A keyword grant
/// reader never reads it; the characteristic-change frame owns it.
pub(in crate::oracle::canonical) fn creature_types_gain_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> bool {
    (verb_at(cursor, offset, VerbLemma::Gain, VerbAgreement::Base)
        || verb_at(
            cursor,
            offset,
            VerbLemma::Gain,
            VerbAgreement::ThirdPersonSingular,
        ))
        && all_creature_types_at(cursor, offset + 1)
}

fn characteristic_verb_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
    agreement: VerbAgreement,
    number: TypeChangeNumber,
) -> Option<CharacteristicVerb> {
    // `gains all creature types` (CR 205.3m) is a subtype change; any other
    // `gain` complement is a keyword grant and opens no change here.
    if verb_at(cursor, offset, VerbLemma::Gain, agreement)
        && all_creature_types_at(cursor, offset + 1)
    {
        return Some(CharacteristicVerb::Gain);
    }
    // `gains flying and loses trample`, `gains defender and becomes an
    // artifact`: the granted list ends before a coordinated `lose`,
    // `become` or `have base` of the same subject, which this frame owns
    // (CR 613.1d-f). A list followed by anything else stays a keyword grant.
    if verb_at(cursor, offset, VerbLemma::Gain, agreement)
        && super::after_effect_owned_granted_list(cursor, offset + 1).is_some_and(|rest| {
            coordination_connector_length(&rest).is_some_and(|length| {
                matches!(
                    characteristic_verb_at(&rest, length, agreement, number),
                    Some(
                        CharacteristicVerb::Become
                            | CharacteristicVerb::Lose
                            | CharacteristicVerb::HaveBase
                    )
                )
            })
        })
    {
        return Some(CharacteristicVerb::Gain);
    }
    if verb_at(cursor, offset, VerbLemma::Become, agreement)
        && become_complement_starts(cursor, offset + 1, number)
    {
        return Some(CharacteristicVerb::Become);
    }
    if verb_at(cursor, offset, VerbLemma::Lose, agreement)
        && loss_complement_starts(cursor, offset + 1)
    {
        return Some(CharacteristicVerb::Lose);
    }
    if verb_at(cursor, offset, VerbLemma::Have, agreement)
        && (base_stats_length(cursor, offset + 1).is_some_and(|(_, base)| base)
            || base_power_alone_at(cursor, offset + 1))
    {
        return Some(CharacteristicVerb::HaveBase);
    }
    None
}

/// `base power N` without `and toughness` (CR 613.4b): layer 7b of the
/// power alone. `base power and toughness` is the pair instead.
fn base_power_alone_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    word_at(cursor, offset, "base")
        && word_at(cursor, offset + 1, "power")
        && !word_at(cursor, offset + 2, "and")
}

/// The token length of the stated pair `[base] power and [base] toughness`
/// at `offset`, and whether it is written with `base`. A single stat (`base
/// power 0`) is no pair: layer 7b of one characteristic is not represented.
fn base_stats_length(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<(usize, bool)> {
    let base = word_at(cursor, offset, "base");
    let mut at = offset + usize::from(base);
    if !(word_at(cursor, at, "power") && word_at(cursor, at + 1, "and")) {
        return None;
    }
    at += 2;
    if base && word_at(cursor, at, "base") {
        at += 1;
    }
    word_at(cursor, at, "toughness").then_some((at + 1 - offset, base))
}

/// `[base] power and [base] toughness` then its value: a numeric pair, or
/// `each equal to AMOUNT` (CR 208.1: one amount for both characteristics),
/// whose possessive `its` names the clause subject the parent installed.
fn recognize_stated_base_stats(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<BasePowerToughnessNode> {
    cursor.enter("effect.become-types.base-stats");
    let (length, _) = base_stats_length(cursor, 0)
        .ok_or_else(|| cursor.fail("`[base] power and [base] toughness`"))?;
    cursor.advance_to(cursor.position() + length)?;
    cursor.enter("effect.become-types.base-stats.value");
    if word_at(cursor, 0, "each") {
        cursor.consume("each")?;
        let amount = recognize_clause_subject_equal_amount(cursor)?;
        return Ok(BasePowerToughnessNode {
            power: amount.clone(),
            toughness: amount,
        });
    }
    recognize_numeric_power_toughness(cursor)
}

/// Whether the cursor is at a verb this frame owns, in the agreement the
/// parent's subject requires. The claim reads the verb lemma and the start
/// of a complement the frame can own, never a fixed word sequence.
pub(in crate::oracle::canonical) fn characteristic_change_verb_starts(
    cursor: &OracleTokenCursor<'_>,
    agreement: VerbAgreement,
    number: TypeChangeNumber,
) -> bool {
    characteristic_verb_at(cursor, 0, agreement, number).is_some()
}

/// `its base power and toughness become|are P/T` after a proven antecedent.
pub(in crate::oracle::canonical) fn possessed_base_power_toughness_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    ["its", "base", "power", "and", "toughness"]
        .iter()
        .enumerate()
        .all(|(offset, word)| word_at(cursor, offset, word))
        && (verb_at(cursor, 5, VerbLemma::Become, VerbAgreement::Base) || word_at(cursor, 5, "are"))
}

/// The base characteristic a possessed subject names (CR 613.4b): the pair
/// `base power and toughness`, or `base power` alone. A base toughness alone
/// has no layer-7b node and is no claim of this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PossessedBaseStats {
    Pair,
    Power,
}

/// The token length of a genitive possessor at the cursor: `its`, the
/// source's own `NAME's` (CR 201.5), or `this|target|each NOUN's`. Which
/// object the possessor names is the parent's shared possessed-operand
/// reader; this is the lexical claim only.
fn possessor_length(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    if word_at(cursor, 0, "its") {
        return Some(1);
    }
    if let Some(end) = super::numeric_object_property::possessive_source_name_end(cursor) {
        return end.checked_sub(cursor.position());
    }
    let determiner =
        word_at(cursor, 0, "this") || word_at(cursor, 0, "target") || word_at(cursor, 0, "each");
    let genitive = cursor
        .token_slice(cursor.position() + 1, cursor.position() + 2)
        .first()
        .is_some_and(|token| token.token_type == "possessiveTypeWord");
    (determiner && genitive).then_some(2)
}

/// The possessed base characteristic at `offset` and the offset of its verb.
fn possessed_base_stats_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(PossessedBaseStats, usize)> {
    if !(word_at(cursor, offset, "base") && word_at(cursor, offset + 1, "power")) {
        return None;
    }
    if word_at(cursor, offset + 2, "and") {
        return word_at(cursor, offset + 3, "toughness")
            .then_some((PossessedBaseStats::Pair, offset + 4));
    }
    Some((PossessedBaseStats::Power, offset + 2))
}

/// Whether the verb of a possessed base characteristic is written at
/// `offset`: the pair is plural (`become`, `are`); the power alone agrees
/// with `agreement` (`becomes`, or the bare `become` after a causative
/// `have`), and takes the copula `is` only as a finite verb.
fn possessed_base_stats_verb_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
    stats: PossessedBaseStats,
    agreement: VerbAgreement,
) -> bool {
    match stats {
        PossessedBaseStats::Pair => {
            verb_at(cursor, offset, VerbLemma::Become, VerbAgreement::Base)
                || word_at(cursor, offset, "are")
        }
        PossessedBaseStats::Power => {
            verb_at(cursor, offset, VerbLemma::Become, agreement)
                || (agreement == VerbAgreement::ThirdPersonSingular
                    && word_at(cursor, offset, "is"))
        }
    }
}

/// `POSSESSOR base power [and toughness] VERB` at the cursor, for any
/// possessor the shared possessed-operand reader names (`its`, `NAME's`,
/// `this creature's`, `target creature's`, `each creature's`) and the verb
/// agreement the parent's clause requires.
pub(in crate::oracle::canonical) fn possessed_base_stats_starts(
    cursor: &OracleTokenCursor<'_>,
    agreement: VerbAgreement,
) -> bool {
    possessor_length(cursor)
        .and_then(|length| possessed_base_stats_at(cursor, length))
        .is_some_and(|(stats, verb)| possessed_base_stats_verb_at(cursor, verb, stats, agreement))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BecomeTypesState {
    Subject,
    Verb,
    BecomeComplement,
    Article,
    Statistics,
    Colors,
    Types,
    With,
    RelativeRetention,
    Retention,
    Coordination,
    Duration,
    CopyExceptions,
    RetentionSentence,
    Complete,
}

/// Whether the frame reads a change (a verb chain with one duration) or
/// the complement of a static copula (`is`/`are`), which owns neither verbs,
/// durations nor copies: the static parent owns its predicate list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FrameMode {
    Change,
    Copula,
    /// The copula of an effect sentence (`That creature is a black Zombie
    /// ...`, `It's a 2/2 Cyberman artifact creature.`, `They're Zombies in
    /// addition to their other types`): the complement states of a static
    /// copula, plus what the effect owns there: copulas and `has` verbs
    /// coordinated on the same subject (`is black and is a Nightmare`, `and
    /// has no abilities`) and one duration (CR 611.2a).
    EffectCopula,
}

/// The frame after a subject the parent recognized. `copy_object` reads the
/// object of `becomes a copy of`, with the same reference grammar as the
/// subject; it is called only after that complement has been seen.
pub(in crate::oracle::canonical) fn recognize_become_types_subject<'tokens, Subject: Clone>(
    cursor: &mut OracleTokenCursor<'tokens>,
    subject: impl FnMut(&mut OracleTokenCursor<'tokens>) -> MachineResult<Subject>,
    copy_object: impl FnMut(&mut OracleTokenCursor<'tokens>) -> MachineResult<Subject>,
    preposed_duration: Option<&EffectDurationNode>,
    agreement: VerbAgreement,
    number: TypeChangeNumber,
) -> MachineResult<RecognizedEffectFragment<BecomeTypesNode<Subject>>> {
    run_become_frame(
        cursor,
        BecomeTypesState::Subject,
        None,
        subject,
        copy_object,
        preposed_duration,
        agreement,
        number,
        FrameMode::Change,
    )
}

/// The complement of a static copula (`Enchanted land is a 3/3 black Ooze
/// creature. It's still a land.`, `All lands are 1/1 creatures that are
/// still lands.`): the same complement states as `becomes`, without a verb
/// chain, a duration or a copy (CR 205.1b, 613.1). The parent has consumed
/// the copula and owns the subject and the lowering.
pub(in crate::oracle::canonical) fn recognize_characteristic_copula_complement(
    cursor: &mut OracleTokenCursor<'_>,
    number: TypeChangeNumber,
) -> MachineResult<BecomeTypesNode<()>> {
    cursor.enter("static.characteristic-copula");
    run_become_frame(
        cursor,
        BecomeTypesState::BecomeComplement,
        Some(BecomeTypesNode::empty(())),
        |cursor| Err(cursor.fail("a copula subject supplied by the static parent")),
        |cursor| Err(cursor.fail("a copy effect, which a static copula does not state")),
        None,
        match number {
            TypeChangeNumber::Singular => VerbAgreement::ThirdPersonSingular,
            TypeChangeNumber::Plural => VerbAgreement::Base,
        },
        number,
        FrameMode::Copula,
    )
    .map(|fragment| fragment.node)
}

/// Whether the complement of an effect copula starts at the cursor (after
/// `is`, `are`, `it's` or `they're`): a color, a power/toughness and type
/// list, or type nouns, as the `becomes` complement reads them. A copy (`is
/// a copy of`) is no copula complement; a state (`is tapped`), a designation
/// or `still` is another frame's.
pub(in crate::oracle::canonical) fn effect_copula_complement_starts(
    cursor: &OracleTokenCursor<'_>,
    number: TypeChangeNumber,
) -> bool {
    let copy = (word_at(cursor, 0, "a") || word_at(cursor, 0, "an"))
        && word_at(cursor, 1, "copy")
        && word_at(cursor, 2, "of");
    !copy && become_complement_starts(cursor, 0, number)
}

/// The complement of a copula in effect position, after a subject and a
/// copula the parent read (`That creature is a black Zombie in addition to
/// its other colors and types.`, `It's a 2/2 Cyberman artifact creature.`,
/// `They're Zombies in addition to their other types.`, CR 205.1, 613.1):
/// the same complement states as `becomes`, read as one characteristic
/// change of `objects`. The copula coordinates further copulas and `has`
/// verbs of the same subject (`is black and is a Nightmare ...`, `... and
/// has no abilities`) and takes one duration; without a duration the change
/// lasts indefinitely (CR 611.2a). The parent owns the subject, its number
/// and the lowering.
pub(in crate::oracle::canonical) fn recognize_effect_copula_complement<Subject: Clone>(
    cursor: &mut OracleTokenCursor<'_>,
    objects: Subject,
    number: TypeChangeNumber,
    preposed_duration: Option<&EffectDurationNode>,
) -> MachineResult<BecomeTypesNode<Subject>> {
    cursor.enter("effect.characteristic-copula");
    cursor.require(
        effect_copula_complement_starts(cursor, number),
        "a color, a power/toughness or type nouns after the copula",
    )?;
    run_become_frame(
        cursor,
        BecomeTypesState::BecomeComplement,
        Some(BecomeTypesNode::empty(objects)),
        |cursor| Err(cursor.fail("a copula subject supplied by the effect parent")),
        |cursor| Err(cursor.fail("a copy effect, which a copula does not state")),
        preposed_duration,
        copula_agreement(number),
        number,
        FrameMode::EffectCopula,
    )
    .map(|fragment| fragment.node)
}

/// The verb agreement of a copula subject: `is`/`has` after a singular
/// subject, `are`/`have` after a plural one.
fn copula_agreement(number: TypeChangeNumber) -> VerbAgreement {
    match number {
        TypeChangeNumber::Singular => VerbAgreement::ThirdPersonSingular,
        TypeChangeNumber::Plural => VerbAgreement::Base,
    }
}

/// The copula word a subject of this number takes.
fn copula_word(number: TypeChangeNumber) -> &'static str {
    match number {
        TypeChangeNumber::Singular => "is",
        TypeChangeNumber::Plural => "are",
    }
}

/// `and is|are COMPLEMENT` after an effect copula: one more complement of
/// the same subject (`That creature is black and is a Nightmare ...`).
fn coordinated_copula_at(cursor: &OracleTokenCursor<'_>, number: TypeChangeNumber) -> bool {
    word_at(cursor, 0, "and") && word_at(cursor, 1, copula_word(number)) && {
        let mut complement = cursor.clone();
        complement.advance_to(complement.position() + 2).is_ok()
            && effect_copula_complement_starts(&complement, number)
    }
}

/// `and has|have no abilities` after an effect copula (CR 613.1f): the
/// subject loses every ability, written as a possession of none.
fn coordinated_no_abilities_at(cursor: &OracleTokenCursor<'_>, agreement: VerbAgreement) -> bool {
    word_at(cursor, 0, "and")
        && verb_at(cursor, 1, VerbLemma::Have, agreement)
        && word_at(cursor, 2, "no")
        && word_at(cursor, 3, "abilities")
}

/// `in addition to its|their other [creature|land] types` or `in addition
/// to its|their other colors and types` (CR 105.3, 205.1b), at the cursor
/// after the type nouns. A subtype class restricts the retained types to
/// that class, so every stated type must be a subtype of it. Retained
/// colors are read only where `colors_admitted`: a frame whose lowering
/// cannot add colors keeps refusing them at `colors`.
fn recognize_type_retention_clause<Subject>(
    cursor: &mut OracleTokenCursor<'_>,
    change: &mut BecomeTypesNode<Subject>,
    number: TypeChangeNumber,
    colors_admitted: bool,
) -> MachineResult<()> {
    cursor.require(
        !change.retention.retains_prior_types(),
        "one type-retention clause",
    )?;
    cursor.consume_phrase(&["in", "addition", "to"])?;
    cursor.consume(match number {
        TypeChangeNumber::Singular => "its",
        TypeChangeNumber::Plural => "their",
    })?;
    cursor.consume("other")?;
    cursor.enter("effect.become-types.retention.class");
    if colors_admitted && word_at(cursor, 0, "colors") && !word_at(cursor, 1, "and") {
        // `becomes blue in addition to its other colors` (CR 105.3): the
        // stated colors are added; the types are not restated.
        cursor.consume("colors")?;
        cursor.require(
            change.colors.is_some() && !change.names_types() && change.chosen_subtype.is_none(),
            "stated colors alone, which `its other colors` retains",
        )?;
        change.characteristics.colors_retained = true;
        return Ok(());
    }
    if colors_admitted && word_at(cursor, 0, "colors") {
        cursor.consume_phrase(&["colors", "and"])?;
        cursor.require(change.colors.is_some(), "stated colors the retention adds")?;
        change.characteristics.colors_retained = true;
    } else if word_at(cursor, 0, "creature") {
        cursor.consume("creature")?;
        cursor.require(
            change.card_types.is_empty()
                && !change.subtypes.is_empty()
                && change
                    .subtypes
                    .iter()
                    .all(|subtype| matches!(subtype, TypeChangeSubtype::Creature(_))),
            "creature subtypes only, which `its other creature types` retains",
        )?;
    } else if word_at(cursor, 0, "land") {
        cursor.consume("land")?;
        cursor.require(
            change.card_types.is_empty()
                && !change.subtypes.is_empty()
                && change
                    .subtypes
                    .iter()
                    .all(|subtype| matches!(subtype, TypeChangeSubtype::BasicLand(_))),
            "land subtypes only, which `its other land types` retains",
        )?;
    }
    cursor.consume("types")?;
    change.retention = TypeChangeRetention::InAdditionToOtherTypes;
    Ok(())
}

/// After a complement without type nouns (a color set, a chosen subtype):
/// the retention clause `in addition to its other colors|types` when it
/// follows, else the coordination of further verbs.
/// The rank an ordinal word at `offset` gives a chosen type (`first`,
/// `second`), as in `the second chosen type`.
pub(in crate::oracle::canonical) fn chosen_type_ordinal(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<u8> {
    if word_at(cursor, offset, "first") {
        Some(1)
    } else if word_at(cursor, offset, "second") {
        Some(2)
    } else {
        None
    }
}

fn retention_or_coordination(cursor: &OracleTokenCursor<'_>) -> BecomeTypesState {
    if word_at(cursor, 0, "in") && word_at(cursor, 1, "addition") {
        BecomeTypesState::Retention
    } else {
        BecomeTypesState::Coordination
    }
}

/// Prenominal supertypes after the article (`a legendary 4/4 red Dragon`,
/// `a 6/6 legendary Horror`), each one added (CR 205.4).
fn read_prenominal_supertypes<Subject>(
    cursor: &mut OracleTokenCursor<'_>,
    change: &mut BecomeTypesNode<Subject>,
) -> MachineResult<()> {
    while let Some(supertype) = cursor
        .peek()
        .and_then(|raw| lookup_supertype(raw, AcceptedForms::SingularOnly))
    {
        cursor.enter("effect.become-types.supertype");
        cursor.require(
            !change.supertypes.contains(&supertype),
            "distinct supertypes",
        )?;
        change.supertypes.push(supertype);
        cursor.advance_to(cursor.position() + 1)?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_become_frame<'tokens, Subject: Clone>(
    cursor: &mut OracleTokenCursor<'tokens>,
    start: BecomeTypesState,
    initial: Option<BecomeTypesNode<Subject>>,
    mut subject: impl FnMut(&mut OracleTokenCursor<'tokens>) -> MachineResult<Subject>,
    mut copy_object: impl FnMut(&mut OracleTokenCursor<'tokens>) -> MachineResult<Subject>,
    preposed_duration: Option<&EffectDurationNode>,
    agreement: VerbAgreement,
    number: TypeChangeNumber,
    mode: FrameMode,
) -> MachineResult<RecognizedEffectFragment<BecomeTypesNode<Subject>>> {
    let mut state = start;
    let mut node: Option<BecomeTypesNode<Subject>> = initial;
    let mut article = false;
    loop {
        state = match state {
            BecomeTypesState::Subject => {
                cursor.enter("effect.become-types.subject");
                node = Some(BecomeTypesNode::empty(subject(cursor)?));
                BecomeTypesState::Verb
            }
            BecomeTypesState::Verb => {
                cursor.enter("effect.become-types.verb");
                let change = cursor.require_value(node.as_mut(), "a type-change subject")?;
                let verb =
                    characteristic_verb_at(cursor, 0, agreement, number).ok_or_else(|| {
                        cursor.fail("`become`, `lose` or `have base` agreeing with the subject")
                    })?;
                let raw = cursor.peek().expect("a recognized verb").to_string();
                cursor.consume(&raw)?;
                article = false;
                match verb {
                    CharacteristicVerb::Become => BecomeTypesState::BecomeComplement,
                    CharacteristicVerb::Lose => {
                        recognize_loss_into(cursor, &mut change.characteristics)?;
                        BecomeTypesState::Coordination
                    }
                    CharacteristicVerb::HaveBase => {
                        recognize_have_base_into(cursor, change)?;
                        BecomeTypesState::Coordination
                    }
                    CharacteristicVerb::Gain => {
                        recognize_granted_into(cursor, &mut change.characteristics)?;
                        BecomeTypesState::Coordination
                    }
                }
            }
            BecomeTypesState::BecomeComplement => {
                cursor.enter("effect.become-types.complement");
                let change = cursor.require_value(node.as_mut(), "a type-change subject")?;
                let article_here = word_at(cursor, 0, "a") || word_at(cursor, 0, "an");
                if article_here && word_at(cursor, 1, "copy") && word_at(cursor, 2, "of") {
                    cursor.enter("effect.become-types.copy");
                    cursor.require(
                        change.copy_of.is_none() && !change.names_types(),
                        "one copy effect, without other stated types",
                    )?;
                    let raw = cursor.peek().expect("an article").to_string();
                    cursor.consume(&raw)?;
                    cursor.consume_phrase(&["copy", "of"])?;
                    change.copy_of = Some(copy_object(cursor)?);
                    BecomeTypesState::Coordination
                } else if article_here {
                    BecomeTypesState::Article
                } else if (word_at(cursor, 0, "that") && word_at(cursor, 1, "type"))
                    || (word_at(cursor, 0, "the")
                        && word_at(cursor, 1, "chosen")
                        && word_at(cursor, 2, "type"))
                    || (word_at(cursor, 0, "the")
                        && chosen_type_ordinal(cursor, 1).is_some()
                        && word_at(cursor, 2, "chosen")
                        && word_at(cursor, 3, "type"))
                {
                    cursor.enter("effect.become-types.chosen-type-anaphor");
                    cursor.require(
                        change.chosen_subtype.is_none() && !change.names_types(),
                        "one chosen type, without other stated types",
                    )?;
                    let ordinal = if word_at(cursor, 0, "that") {
                        cursor.consume_phrase(&["that", "type"])?;
                        1
                    } else if let Some(ordinal) = chosen_type_ordinal(cursor, 1) {
                        // `the first chosen type`, `the second chosen type`:
                        // one of the program's coordinated type choices.
                        let raw = cursor.peek_ahead(1).unwrap_or_default().to_string();
                        cursor.consume_phrase(&["the", raw.as_str(), "chosen", "type"])?;
                        ordinal
                    } else {
                        cursor.consume_phrase(&["the", "chosen", "type"])?;
                        1
                    };
                    change.chosen_subtype = Some(if ordinal == 1 {
                        ChosenSubtypeClass::ProgramChoice
                    } else {
                        ChosenSubtypeClass::ProgramChoiceOrdinal(ordinal)
                    });
                    retention_or_coordination(cursor)
                } else if word_at(cursor, 0, "the")
                    && (word_at(cursor, 1, "creature") || word_at(cursor, 1, "basic"))
                {
                    cursor.enter("effect.become-types.chosen-subtype");
                    cursor.require(
                        change.chosen_subtype.is_none() && !change.names_types(),
                        "one subtype choice, without other stated types",
                    )?;
                    cursor.consume("the")?;
                    change.chosen_subtype = Some(if word_at(cursor, 0, "creature") {
                        cursor.consume_phrase(&["creature", "type"])?;
                        ChosenSubtypeClass::CreatureType
                    } else {
                        cursor.consume_phrase(&["basic", "land", "type"])?;
                        ChosenSubtypeClass::BasicLandType
                    });
                    cursor.consume_phrase(&["of", "your", "choice"])?;
                    retention_or_coordination(cursor)
                } else if numeric_power_toughness_starts(cursor) {
                    // A plural subject: `become 0/1 Plant creatures`.
                    cursor.require(
                        number == TypeChangeNumber::Plural,
                        "`a` or `an` before the new types of a singular subject",
                    )?;
                    BecomeTypesState::Statistics
                } else {
                    cursor.require(color_complement_starts(cursor) || number == TypeChangeNumber::Plural,
                        "a color complement, a copy, a chosen type or `a`/`an` before the new types",
                    )?;
                    if color_complement_starts(cursor) {
                        cursor.require(change.colors.is_none(), "one stated color set")?;
                        change.colors = Some(recognize_color_complement(cursor)?);
                        if number == TypeChangeNumber::Plural
                            && type_change_noun_at(cursor, 0, TypeChangeNumber::Plural)
                        {
                            BecomeTypesState::Types
                        } else {
                            retention_or_coordination(cursor)
                        }
                    } else {
                        BecomeTypesState::Types
                    }
                }
            }
            BecomeTypesState::Article => {
                cursor.enter("effect.become-types.article");
                let raw = cursor
                    .peek()
                    .map(str::to_ascii_lowercase)
                    .ok_or_else(|| cursor.fail("`a` or `an` before the new types"))?;
                cursor.require(matches!(raw.as_str(), "a" | "an"), "`a` or `an`")?;
                cursor.require(
                    number == TypeChangeNumber::Singular,
                    "an article only after a singular subject",
                )?;
                cursor.consume(&raw)?;
                article = true;
                BecomeTypesState::Statistics
            }
            BecomeTypesState::Statistics => {
                cursor.enter("effect.become-types.power-toughness");
                if article {
                    let change = cursor.require_value(node.as_mut(), "a type-change subject")?;
                    read_prenominal_supertypes(cursor, change)?;
                }
                if numeric_power_toughness_starts(cursor) {
                    let change = cursor.require_value(node.as_mut(), "a type-change subject")?;
                    cursor.require(
                        change.base_power_toughness().is_none(),
                        "one stated base power/toughness",
                    )?;
                    change.power_toughness = Some(recognize_numeric_power_toughness(cursor)?);
                }
                BecomeTypesState::Colors
            }
            BecomeTypesState::Colors => {
                cursor.enter("effect.become-types.colors");
                let change = cursor.require_value(node.as_mut(), "a type-change subject")?;
                if article {
                    read_prenominal_supertypes(cursor, change)?;
                }
                if word_at(cursor, 0, "colorless")
                    || cursor
                        .peek()
                        .and_then(crate::oracle::characteristic_vocabulary::lookup_card_color)
                        .is_some()
                {
                    cursor.require(change.colors.is_none(), "one stated color set")?;
                    change.colors = Some(if word_at(cursor, 0, "colorless") {
                        cursor.consume("colorless")?;
                        ColorComplementNode::Colors(super::CardColorSetNode { colors: Vec::new() })
                    } else {
                        ColorComplementNode::Colors(recognize_card_color_set(cursor)?)
                    });
                }
                BecomeTypesState::Types
            }
            BecomeTypesState::Types => {
                cursor.enter("effect.become-types.types");
                let change = cursor.require_value(node.as_mut(), "a type-change subject")?;
                cursor.require(!change.names_types(), "one stated type list")?;
                let nouns = recognize_type_change_nouns(
                    cursor,
                    if article {
                        TypeChangeNumber::Singular
                    } else {
                        number
                    },
                )?;
                change.subtypes = nouns.subtypes;
                change.card_types = nouns.card_types;
                // CR 208.1: only a creature has power and toughness.
                cursor.require(
                    change.power_toughness.is_none()
                        || change.card_types.contains(&ObjectCardType::Creature),
                    "the creature card type with a stated power/toughness",
                )?;
                BecomeTypesState::With
            }
            BecomeTypesState::With => {
                cursor.enter("effect.become-types.with");
                if word_at(cursor, 0, "with") {
                    let change = cursor.require_value(node.as_mut(), "a type-change subject")?;
                    cursor.consume("with")?;
                    let had_statistics = change.power_toughness.is_some();
                    recognize_become_characteristics(cursor, &mut change.characteristics)?;
                    cursor.require(
                        !had_statistics || change.characteristics.base_power_toughness.is_none(),
                        "one stated base power/toughness",
                    )?;
                }
                BecomeTypesState::RelativeRetention
            }
            BecomeTypesState::RelativeRetention => {
                cursor.enter("effect.become-types.relative-retention");
                if word_at(cursor, 0, "that's") && word_at(cursor, 1, "still") {
                    let change = cursor.require_value(node.as_mut(), "a type-change subject")?;
                    cursor.consume("that's")?;
                    change.retention = recognize_still_type(cursor, &change.card_types)?;
                } else if number == TypeChangeNumber::Plural
                    && word_at(cursor, 0, "that")
                    && word_at(cursor, 1, "are")
                    && word_at(cursor, 2, "still")
                {
                    // `1/1 creatures that are still lands` (CR 205.1b).
                    let change = cursor.require_value(node.as_mut(), "a type-change subject")?;
                    cursor.consume_phrase(&["that", "are"])?;
                    change.retention = recognize_plural_still_type(cursor, &change.card_types)?;
                }
                BecomeTypesState::Retention
            }
            BecomeTypesState::Retention => {
                cursor.enter("effect.become-types.retention");
                if word_at(cursor, 0, "in") {
                    let change = cursor.require_value(node.as_mut(), "a type-change subject")?;
                    // A static copula's lowering sets colors only; only the
                    // effect frames read retained colors (and refuse them
                    // in their lowering until colors can be added).
                    recognize_type_retention_clause(
                        cursor,
                        change,
                        number,
                        mode != FrameMode::Copula,
                    )?;
                }
                match mode {
                    FrameMode::Change | FrameMode::EffectCopula => BecomeTypesState::Coordination,
                    FrameMode::Copula => BecomeTypesState::RetentionSentence,
                }
            }
            BecomeTypesState::Coordination => {
                cursor.enter("effect.become-types.coordination");
                // `That creature is black and is a Nightmare ...`: another
                // complement of the same copula subject.
                if mode == FrameMode::EffectCopula && coordinated_copula_at(cursor, number) {
                    cursor.consume("and")?;
                    cursor.consume(copula_word(number))?;
                    article = false;
                    BecomeTypesState::BecomeComplement
                } else if mode == FrameMode::EffectCopula
                    && coordinated_no_abilities_at(cursor, agreement)
                {
                    // `It's a Skeleton ... and has no abilities` (CR 613.1f).
                    let change = cursor.require_value(node.as_mut(), "a type-change subject")?;
                    cursor.enter("effect.become-types.no-abilities");
                    cursor.require(
                        !change.characteristics.loses_all_abilities,
                        "one loss of all abilities",
                    )?;
                    cursor.consume("and")?;
                    let raw = cursor.peek().expect("a recognized verb").to_string();
                    cursor.consume(&raw)?;
                    cursor.consume_phrase(&["no", "abilities"])?;
                    change.characteristics.loses_all_abilities = true;
                    BecomeTypesState::Coordination
                } else {
                    // `becomes blue and loses flying until end of turn`: verbs
                    // sharing the subject before one trailing duration belong
                    // to this change. A coordinated `lose`/`have`/`gain` this
                    // frame cannot read completely is left to the enclosing
                    // sequence; a claimed coordinated `become` commits.
                    // `has base power and toughness 4/4, gains all creature
                    // types, and gains flying`: a comma coordinates the
                    // verbs of a list of three or more.
                    match coordination_connector_length(cursor).and_then(|length| {
                        coordinated_verb_at(cursor, length, agreement, number)
                            .map(|verb| (length, verb))
                    }) {
                        Some((length, CharacteristicVerb::Become)) => {
                            consume_coordination_connector(cursor, length)?;
                            let raw = cursor.peek().expect("a recognized verb").to_string();
                            cursor.consume(&raw)?;
                            article = false;
                            BecomeTypesState::BecomeComplement
                        }
                        Some((length, verb)) => {
                            let mut extended = cursor
                                .require_value(node.as_ref(), "a type-change subject")?
                                .clone();
                            let mut trial = cursor.clone();
                            consume_coordination_connector(&mut trial, length)?;
                            if recognize_coordinated_verb(&mut trial, &mut extended, verb).is_ok() {
                                *cursor = trial;
                                node = Some(extended);
                                BecomeTypesState::Coordination
                            } else {
                                BecomeTypesState::Duration
                            }
                        }
                        None => BecomeTypesState::Duration,
                    }
                }
            }
            BecomeTypesState::Duration => {
                cursor.enter("effect.become-types.duration");
                let change = cursor.require_value(node.as_mut(), "a type-change subject")?;
                // `until ...` or `for as long as STATE` (CR 611.2b): the
                // shared duration reader owns every written window.
                change.duration = if preposed_duration.is_some()
                    || word_at(cursor, 0, "until")
                    || super::source_control_duration_starts(cursor)
                {
                    Some(recognize_trailing_or_supplied_duration(
                        cursor,
                        preposed_duration,
                    )?)
                } else {
                    // A trailing duration after a coordinated verb this frame
                    // does not own would scope the whole chain; it is not
                    // propagated backwards, so an open-ended change followed
                    // by one is refused.
                    // A coordinated `get(s) +N/+N` is the enclosing verb
                    // chain's next action: its trailing duration scopes this
                    // change too, and the sequence gives it to this node.
                    cursor.require(
                        !(word_at(cursor, 0, "and")
                            && cursor.peek_ahead(1).is_some_and(|raw| {
                                [
                                    "gain", "gains", "become", "becomes", "lose", "loses", "has",
                                    "have",
                                ]
                                .iter()
                                .any(|verb| raw.eq_ignore_ascii_case(verb))
                            })),
                        "a duration for the type change before a coordinated verb",
                    )?;
                    None
                };
                BecomeTypesState::CopyExceptions
            }
            BecomeTypesState::CopyExceptions => {
                cursor.enter("effect.become-types.copy-exceptions");
                let change = cursor.require_value(node.as_mut(), "a type-change subject")?;
                if change.copy_of.is_some()
                    && cursor.peek() == Some(",")
                    && word_at(cursor, 1, "except")
                {
                    change.copy_exceptions = Some(Box::new(recognize_copy_exceptions(
                        cursor,
                        number == TypeChangeNumber::Plural,
                    )?));
                }
                BecomeTypesState::RetentionSentence
            }
            BecomeTypesState::RetentionSentence => {
                cursor.enter("effect.become-types.retention-sentence");
                let change = cursor.require_value(node.as_mut(), "a type-change subject")?;
                let singular = word_at(cursor, 1, "it's") || word_at(cursor, 1, "it’s");
                let plural = word_at(cursor, 1, "they're") || word_at(cursor, 1, "they’re");
                if change.names_types()
                    && cursor.peek() == Some(".")
                    && (singular || plural)
                    && word_at(cursor, 2, "still")
                {
                    cursor.require(
                        !change.retention.retains_prior_types(),
                        "one type-retention clause",
                    )?;
                    cursor.require(
                        plural == (number == TypeChangeNumber::Plural),
                        "a retention pronoun agreeing in number with the changed objects",
                    )?;
                    cursor.consume(".")?;
                    let pronoun = cursor.peek().expect("a contracted pronoun").to_string();
                    cursor.consume(&pronoun)?;
                    change.retention = if plural {
                        recognize_plural_still_type(cursor, &change.card_types)?
                    } else {
                        recognize_still_type(cursor, &change.card_types)?
                    };
                }
                BecomeTypesState::Complete
            }
            BecomeTypesState::Complete => {
                cursor.enter("effect.become-types.complete");
                return Ok(RecognizedEffectFragment {
                    node: cursor.require_value(node, "a type-change subject")?,
                    end_position: cursor.position(),
                });
            }
        };
    }
}

/// The token length of a verb coordinator at the cursor: `and`, `, and`,
/// or a bare `,` (the earlier items of a list of three or more verbs). The
/// verb after it decides whether the frame owns the coordination.
fn coordination_connector_length(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    if word_at(cursor, 0, "and") {
        return Some(1);
    }
    if cursor.peek() != Some(",") {
        return None;
    }
    Some(if word_at(cursor, 1, "and") { 2 } else { 1 })
}

fn consume_coordination_connector(
    cursor: &mut OracleTokenCursor<'_>,
    length: usize,
) -> MachineResult<()> {
    cursor.enter("effect.become-types.coordinator");
    if cursor.peek() == Some(",") {
        cursor.consume(",")?;
    }
    if length == 2 || word_at(cursor, 0, "and") {
        cursor.consume("and")?;
    }
    Ok(())
}

/// A coordinated verb this frame owns after a coordinator of `offset`
/// tokens, or `gain(s)` followed by a granted list.
fn coordinated_verb_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
    agreement: VerbAgreement,
    number: TypeChangeNumber,
) -> Option<CharacteristicVerb> {
    characteristic_verb_at(cursor, offset, agreement, number).or_else(|| {
        verb_at(cursor, offset, VerbLemma::Gain, agreement).then_some(CharacteristicVerb::Gain)
    })
}

/// One coordinated `lose`, `have base` or `gain` verb and its complete
/// complement, on a trial copy of the node. A coordinated `become` is not
/// read here: it re-enters the complement states of the same frame.
fn recognize_coordinated_verb<Subject>(
    cursor: &mut OracleTokenCursor<'_>,
    change: &mut BecomeTypesNode<Subject>,
    verb: CharacteristicVerb,
) -> MachineResult<()> {
    cursor.enter("effect.become-types.coordinated-verb");
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a coordinated characteristic verb"))?
        .to_string();
    cursor.consume(&raw)?;
    match verb {
        CharacteristicVerb::Lose => recognize_loss_into(cursor, &mut change.characteristics),
        CharacteristicVerb::HaveBase => recognize_have_base_into(cursor, change),
        CharacteristicVerb::Gain => recognize_granted_into(cursor, &mut change.characteristics),
        CharacteristicVerb::Become => {
            Err(cursor.fail("a coordinated `become` read by the complement states"))
        }
    }
}

/// `all abilities` or a keyword list after `lose`.
fn recognize_loss_into(
    cursor: &mut OracleTokenCursor<'_>,
    characteristics: &mut BecomeCharacteristicsNode,
) -> MachineResult<()> {
    cursor.enter("effect.become-types.loss");
    if all_creature_types_at(cursor, 0) {
        // CR 205.3m: the whole creature subtype class; a change cannot both
        // grant and remove it.
        cursor.enter("effect.become-types.loss.creature-types");
        cursor.require(
            !characteristics.loses_all_creature_types && !characteristics.all_creature_types,
            "one change of all creature types",
        )?;
        cursor.consume_phrase(&["all", "creature", "types"])?;
        characteristics.loses_all_creature_types = true;
        return Ok(());
    }
    if word_at(cursor, 0, "all") {
        cursor.require(
            !characteristics.loses_all_abilities,
            "one `loses all abilities`",
        )?;
        cursor.consume_phrase(&["all", "abilities"])?;
        characteristics.loses_all_abilities = true;
        return Ok(());
    }
    if super::quoted_ability_starts(cursor) {
        // CR 613.1f: the quote names one ability the object has; it is read
        // in the grantee's face so it denotes the same rule as printed.
        cursor.enter("effect.become-types.loss.quoted-ability");
        let lost =
            super::recognize_quoted_ability(cursor, &super::quoted_ability_grantee_type_line())?;
        cursor.require(
            !characteristics.lost_abilities.contains(&lost),
            "distinct lost abilities",
        )?;
        characteristics.lost_abilities.push(lost);
        return Ok(());
    }
    for keyword in recognize_effect_owned_keyword_list(cursor)? {
        cursor.require(
            !characteristics.lost_keywords.contains(&keyword),
            "distinct lost keywords",
        )?;
        characteristics.lost_keywords.push(keyword);
    }
    Ok(())
}

/// `base power and toughness P/T` after `have`.
fn recognize_have_base_into<Subject>(
    cursor: &mut OracleTokenCursor<'_>,
    change: &mut BecomeTypesNode<Subject>,
) -> MachineResult<()> {
    cursor.enter("effect.become-types.base-power-toughness");
    cursor.require(
        change.base_power_toughness().is_none() && change.characteristics.base_power.is_none(),
        "one stated base power/toughness",
    )?;
    if base_power_alone_at(cursor, 0) {
        cursor.enter("effect.become-types.base-power");
        cursor.consume_phrase(&["base", "power"])?;
        change.characteristics.base_power = Some(recognize_single_stat_component(cursor)?);
        return Ok(());
    }
    change.characteristics.base_power_toughness = Some(recognize_stated_base_stats(cursor)?);
    Ok(())
}

/// `gain(s) KEYWORDS and "ABILITY"`: the shared granted list, or `gain(s)
/// all creature types` (CR 205.3m), the subtype characteristic `with all
/// creature types` states.
fn recognize_granted_into(
    cursor: &mut OracleTokenCursor<'_>,
    characteristics: &mut BecomeCharacteristicsNode,
) -> MachineResult<()> {
    if all_creature_types_at(cursor, 0) {
        cursor.enter("effect.become-types.gained-creature-types");
        cursor.require(
            !characteristics.all_creature_types && !characteristics.loses_all_creature_types,
            "one change of all creature types",
        )?;
        cursor.consume_phrase(&["all", "creature", "types"])?;
        characteristics.all_creature_types = true;
        return Ok(());
    }
    let list = recognize_effect_owned_granted_ability_list(
        cursor,
        &super::quoted_ability_grantee_type_line(),
    )?;
    for keyword in list.keywords {
        cursor.require(
            !characteristics.keywords.contains(&keyword),
            "distinct granted keywords",
        )?;
        characteristics.keywords.push(keyword);
    }
    characteristics.abilities.extend(list.abilities);
    Ok(())
}

/// `its base power and toughness become|are P/T [DURATION]`: the possessive
/// names the characteristic of a proven antecedent the parent supplies. The
/// same possessed frame as every other possessor
/// (`recognize_possessed_base_stats`).
pub(in crate::oracle::canonical) fn recognize_possessed_base_power_toughness<'tokens, Subject>(
    cursor: &mut OracleTokenCursor<'tokens>,
    objects: Subject,
    preposed_duration: Option<&EffectDurationNode>,
) -> MachineResult<RecognizedEffectFragment<BecomeTypesNode<Subject>>> {
    cursor.enter("effect.base-power-toughness.subject");
    cursor.require(
        possessed_base_power_toughness_starts(cursor),
        "`its base power and toughness` and its plural verb",
    )?;
    recognize_possessed_base_stats(
        cursor,
        |cursor| {
            cursor.consume("its")?;
            Ok(objects)
        },
        VerbAgreement::Base,
        preposed_duration,
    )
}

/// `POSSESSOR base power and toughness become|are P/T | equal to AMOUNT
/// [DURATION]` / `POSSESSOR base power becomes N | equal to AMOUNT
/// [DURATION]` (CR 613.4b): one layer-7b change of the object the possessor
/// names. `possessed` is the parent's shared genitive operand reader (`its`,
/// `NAME's`, `this creature's`, ...), so the possessor is never a second
/// reference grammar here; `agreement` is the agreement of the singular
/// verb in the parent's clause (the bare infinitive after a causative
/// `have`). The amount is the shared arithmetic expression; the pair reads
/// one amount for both characteristics or an object's `power and
/// toughness` (`recognize_equal_base_stats`).
pub(in crate::oracle::canonical) fn recognize_possessed_base_stats<'tokens, Subject>(
    cursor: &mut OracleTokenCursor<'tokens>,
    possessed: impl FnOnce(&mut OracleTokenCursor<'tokens>) -> MachineResult<Subject>,
    agreement: VerbAgreement,
    preposed_duration: Option<&EffectDurationNode>,
) -> MachineResult<RecognizedEffectFragment<BecomeTypesNode<Subject>>> {
    cursor.enter("effect.possessed-base-stats.possessor");
    let subject = possessed(cursor)?;
    cursor.enter("effect.possessed-base-stats.characteristic");
    let (stats, verb) = possessed_base_stats_at(cursor, 0)
        .ok_or_else(|| cursor.fail("`base power [and toughness]` after the possessor"))?;
    cursor.advance_to(cursor.position() + verb)?;
    cursor.enter("effect.possessed-base-stats.verb");
    cursor.require(
        possessed_base_stats_verb_at(cursor, 0, stats, agreement),
        match stats {
            PossessedBaseStats::Pair => "`become` or `are` after a plural characteristic",
            PossessedBaseStats::Power => "the agreeing `become` or `is` after the base power",
        },
    )?;
    let raw = cursor.peek().unwrap_or_default().to_string();
    cursor.consume(&raw)?;
    let mut node = BecomeTypesNode::empty(subject);
    cursor.enter("effect.possessed-base-stats.value");
    match stats {
        PossessedBaseStats::Pair => {
            node.characteristics.base_power_toughness = Some(if word_at(cursor, 0, "equal") {
                recognize_equal_base_stats(cursor)?
            } else {
                recognize_numeric_power_toughness(cursor)?
            });
        }
        PossessedBaseStats::Power => {
            node.characteristics.base_power = Some(if word_at(cursor, 0, "equal") {
                cursor.consume_phrase(&["equal", "to"])?;
                super::recognize_equal_to_amount_expression(cursor, None)?
            } else {
                recognize_single_stat_component(cursor)?
            });
        }
    }
    cursor.enter("effect.possessed-base-stats.duration");
    node.duration = if preposed_duration.is_some() || word_at(cursor, 0, "until") {
        Some(recognize_trailing_or_supplied_duration(
            cursor,
            preposed_duration,
        )?)
    } else {
        None
    };
    Ok(RecognizedEffectFragment {
        node,
        end_position: cursor.position(),
    })
}

/// `the base power and toughness of OBJECTS become ...` at the cursor: the
/// characteristic pair is the grammatical subject; its possessor is any
/// permanent operand (CR 613.4b).
pub(in crate::oracle::canonical) fn base_stats_of_operand_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_at(cursor, 0, "the")
        && base_stats_length(cursor, 1)
            .is_some_and(|(length, base)| base && word_at(cursor, 1 + length, "of"))
}

/// `equal to AMOUNT` after a base-stats subject: one shared amount sets both
/// characteristics (`equal to Sita Varma's power`), and `OBJECT's power and
/// toughness` sets each one from the same characteristic of that object
/// (`equal to this creature's power and toughness`). The amount is the
/// shared arithmetic expression.
fn recognize_equal_base_stats(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<BasePowerToughnessNode> {
    cursor.enter("effect.base-stats-of.equal-to");
    cursor.consume_phrase(&["equal", "to"])?;
    let amount = super::recognize_equal_to_amount_expression(cursor, None)?;
    if word_at(cursor, 0, "and") && word_at(cursor, 1, "toughness") {
        cursor.enter("effect.base-stats-of.paired-toughness");
        // The object's own toughness: a source or a bound object (`that
        // creature's power and toughness`, CR 608.2h), each read the way
        // its power was.
        let toughness = match &amount {
            NumericExpression::ObjectProperty {
                object,
                property: super::NumericObjectProperty::Power,
            } => NumericExpression::ObjectProperty {
                object: object.clone(),
                property: super::NumericObjectProperty::Toughness,
            },
            NumericExpression::BoundObjectProperty {
                object,
                property: super::SelectorNumericProperty::Power,
            } => NumericExpression::BoundObjectProperty {
                object: *object,
                property: super::SelectorNumericProperty::Toughness,
            },
            _ => return Err(cursor.fail("an object's power before `and toughness`")),
        };
        cursor.consume_phrase(&["and", "toughness"])?;
        return Ok(BasePowerToughnessNode {
            power: amount,
            toughness,
        });
    }
    Ok(BasePowerToughnessNode {
        power: amount.clone(),
        toughness: amount,
    })
}

/// `the base power and toughness of OBJECTS become P/T | equal to SOURCE's
/// power and toughness [DURATION]` (CR 613.4b): the shared layer-7b change
/// of the objects the shared permanent operand names. The characteristic
/// pair is plural, so the verb is always `become`, after a causative `have`
/// too.
pub(in crate::oracle::canonical) fn recognize_base_stats_of_operand<'tokens, Subject>(
    cursor: &mut OracleTokenCursor<'tokens>,
    objects: impl FnOnce(&mut OracleTokenCursor<'tokens>) -> MachineResult<Subject>,
    preposed_duration: Option<&EffectDurationNode>,
) -> MachineResult<BecomeTypesNode<Subject>> {
    cursor.enter("effect.base-stats-of.subject");
    cursor.consume("the")?;
    let (length, _) =
        base_stats_length(cursor, 0).ok_or_else(|| cursor.fail("`base power and toughness`"))?;
    cursor.advance_to(cursor.position() + length)?;
    cursor.consume("of")?;
    cursor.enter("effect.base-stats-of.objects");
    let subject = objects(cursor)?;
    cursor.enter("effect.base-stats-of.verb");
    cursor.require(
        verb_at(cursor, 0, VerbLemma::Become, VerbAgreement::Base),
        "`become` after the plural characteristic pair",
    )?;
    let raw = cursor.peek().unwrap_or_default().to_string();
    cursor.consume(&raw)?;
    let mut node = BecomeTypesNode::empty(subject);
    node.characteristics.base_power_toughness = Some(if word_at(cursor, 0, "equal") {
        recognize_equal_base_stats(cursor)?
    } else {
        recognize_numeric_power_toughness(cursor)?
    });
    cursor.enter("effect.base-stats-of.duration");
    node.duration = if preposed_duration.is_some() || word_at(cursor, 0, "until") {
        Some(recognize_trailing_or_supplied_duration(
            cursor,
            preposed_duration,
        )?)
    } else {
        None
    };
    Ok(node)
}

/// Whether `switch` (CR 613.4d) opens an imperative instruction here.
pub(in crate::oracle::canonical) fn switch_power_toughness_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    verb_at(cursor, 0, VerbLemma::Switch, VerbAgreement::Base)
}

/// The stated pair `power and toughness` whose values are switched.
fn consume_switched_pair(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("effect.switch-power-toughness.pair");
    cursor.consume_phrase(&["power", "and", "toughness"])
}

/// `switch POSSESSED power and toughness [DURATION]` / `switch the power and
/// toughness of OBJECTS [DURATION]` (CR 613.4d): one characteristic change
/// whose complement is the layer-7d switch. `possessed` reads the genitive
/// object (`this creature's`, `target creature's`, `its`) and `objects` the
/// object after `of`; both are the parent's shared operand grammar.
pub(in crate::oracle::canonical) fn recognize_switch_power_toughness<'tokens, Subject>(
    cursor: &mut OracleTokenCursor<'tokens>,
    possessed: impl FnOnce(&mut OracleTokenCursor<'tokens>) -> MachineResult<Subject>,
    objects: impl FnOnce(&mut OracleTokenCursor<'tokens>) -> MachineResult<Subject>,
    preposed_duration: Option<&EffectDurationNode>,
) -> MachineResult<RecognizedEffectFragment<BecomeTypesNode<Subject>>> {
    cursor.enter("effect.switch-power-toughness.verb");
    cursor.require(
        switch_power_toughness_starts(cursor),
        "the imperative `switch`",
    )?;
    let raw = cursor.peek().expect("a recognized verb").to_string();
    cursor.consume(&raw)?;
    cursor.enter("effect.switch-power-toughness.object");
    let subject =
        if word_at(cursor, 0, "the") && word_at(cursor, 1, "power") && word_at(cursor, 2, "and") {
            cursor.consume("the")?;
            consume_switched_pair(cursor)?;
            cursor.enter("effect.switch-power-toughness.of");
            cursor.consume("of")?;
            objects(cursor)?
        } else {
            let subject = possessed(cursor)?;
            consume_switched_pair(cursor)?;
            subject
        };
    let mut node = BecomeTypesNode::empty(subject);
    node.characteristics.switches_power_toughness = true;
    cursor.enter("effect.switch-power-toughness.duration");
    node.duration = if preposed_duration.is_some() || word_at(cursor, 0, "until") {
        Some(recognize_trailing_or_supplied_duration(
            cursor,
            preposed_duration,
        )?)
    } else {
        None
    };
    Ok(RecognizedEffectFragment {
        node,
        end_position: cursor.position(),
    })
}

/// True at `It's still a TYPE` / `They're still TYPEs` opening a sentence.
pub(in crate::oracle::canonical) fn type_retention_amendment_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    (word_at(cursor, 0, "it's")
        || word_at(cursor, 0, "it’s")
        || word_at(cursor, 0, "they're")
        || word_at(cursor, 0, "they’re"))
        && word_at(cursor, 1, "still")
}

/// The type change a retention sentence amends: the last action of the
/// sentence just closed, inside an optional wrapper when the change was
/// optional (`you may have it become ...`).
fn last_type_change(
    effect: Option<&mut super::LocalEffectNode>,
) -> Option<&mut BecomeTypesNode<super::PermanentOperandNode>> {
    match effect? {
        super::LocalEffectNode::BecomeTypes(node) => Some(node),
        super::LocalEffectNode::OptionalSequence(sequence) => {
            last_type_change(sequence.effects.last_mut())
        }
        _ => None,
    }
}

/// The last action of a program's last written sentence, through the
/// wrappers that only gate it (`Then you may have it become ...`).
pub(in crate::oracle::canonical) fn last_program_action_mut(
    program: &mut super::EffectProgramNode,
) -> Option<&mut super::LocalEffectNode> {
    match program {
        super::EffectProgramNode::Sequence(sequence) => sequence.effects.last_mut(),
        super::EffectProgramNode::Optional { body, .. } => last_program_action_mut(body),
        super::EffectProgramNode::Outcome {
            body,
            otherwise: None,
            ..
        } => last_program_action_mut(body),
        super::EffectProgramNode::Steps(steps) => last_program_action_mut(steps.last_mut()?),
        super::EffectProgramNode::Outcome { .. }
        | super::EffectProgramNode::Alternatives { .. }
        | super::EffectProgramNode::Offer { .. }
        | super::EffectProgramNode::CreatedReplacement { .. }
        | super::EffectProgramNode::OncePerTurn { .. }
        | super::EffectProgramNode::Modal { .. }
        | super::EffectProgramNode::TurnOrder { .. }
        | super::EffectProgramNode::ChosenRepetition { .. }
        | super::EffectProgramNode::ChoiceProcedure(_) => None,
    }
}

/// `It's still a TYPE.` / `They're still TYPEs.` as its own sentence after
/// a type change whose sentence another tail closed first (a postposed
/// `where X is ...`, the period of a quoted granted ability, CR 205.1b).
/// The pronoun agrees with the changed objects; the retained type must be a
/// prior card type distinct from the new ones. The sentence terminator stays
/// with the enclosing sequence.
pub(in crate::oracle::canonical) fn recognize_type_retention_amendment(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<&mut super::LocalEffectNode>,
) -> MachineResult<()> {
    cursor.enter("effect.become-types.retention-amendment");
    let change = last_type_change(antecedent).ok_or_else(|| {
        cursor.fail("a type change in the preceding sentence to retain types for")
    })?;
    cursor.require(
        change.names_types() && !change.retention.retains_prior_types(),
        "a type change that names new types and no other retention clause",
    )?;
    let plural = word_at(cursor, 0, "they're") || word_at(cursor, 0, "they’re");
    cursor.enter("effect.become-types.retention-amendment.agreement");
    cursor.require(
        plural == super::permanent_operand_is_plural(&change.objects),
        "a pronoun agreeing in number with the changed objects",
    )?;
    let pronoun = cursor.peek().expect("a contracted pronoun").to_string();
    cursor.consume(&pronoun)?;
    change.retention = if plural {
        recognize_plural_still_type(cursor, &change.card_types)?
    } else {
        recognize_still_type(cursor, &change.card_types)?
    };
    Ok(())
}

/// `still TYPEs` after a plural subject: the plural retained card type.
fn recognize_plural_still_type(
    cursor: &mut OracleTokenCursor<'_>,
    card_types: &[ObjectCardType],
) -> MachineResult<TypeChangeRetention> {
    cursor.enter("effect.become-types.still");
    cursor.consume("still")?;
    cursor.enter("effect.become-types.still.plural-type");
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a retained plural permanent card type"))?;
    let retained = lookup_permanent_card_type(raw, AcceptedForms::SingularOrPlural)
        .filter(|_| lookup_permanent_card_type(raw, AcceptedForms::SingularOnly).is_none())
        .ok_or_else(|| cursor.fail("a retained plural permanent card type"))?;
    cursor.require(
        !card_types.contains(&retained),
        "a retained type distinct from the newly assigned card types",
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    Ok(TypeChangeRetention::StillA(retained))
}

/// `still a TYPE`: the retained type is a prior card type, so it must differ
/// from the newly assigned ones (otherwise the clause carries no meaning).
fn recognize_still_type(
    cursor: &mut OracleTokenCursor<'_>,
    card_types: &[ObjectCardType],
) -> MachineResult<TypeChangeRetention> {
    cursor.enter("effect.become-types.still");
    cursor.consume("still")?;
    cursor.enter("effect.become-types.still.article");
    let article = cursor
        .peek()
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| cursor.fail("`a` or `an` before the retained type"))?;
    cursor.require(matches!(article.as_str(), "a" | "an"), "`a` or `an`")?;
    cursor.consume(&article)?;
    cursor.enter("effect.become-types.still.type");
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a retained permanent card type"))?;
    let retained = lookup_permanent_card_type(raw, AcceptedForms::SingularOnly)
        .ok_or_else(|| cursor.fail("a retained permanent card type"))?;
    cursor.require(
        !card_types.contains(&retained),
        "a retained type distinct from the newly assigned card types",
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    Ok(TypeChangeRetention::StillA(retained))
}

/// One `with` item: `all creature types`, `base power and toughness N/N`,
/// or a maximal list of keywords and quoted abilities.
fn recognize_become_characteristic_item(
    cursor: &mut OracleTokenCursor<'_>,
    characteristics: &mut BecomeCharacteristicsNode,
) -> MachineResult<()> {
    cursor.enter("effect.become-types.characteristic");
    if word_at(cursor, 0, "all") {
        cursor.require(
            !characteristics.all_creature_types,
            "one `all creature types` characteristic",
        )?;
        cursor.consume_phrase(&["all", "creature", "types"])?;
        characteristics.all_creature_types = true;
    } else if base_stats_length(cursor, 0).is_some() {
        cursor.require(
            characteristics.base_power_toughness.is_none(),
            "one base power/toughness characteristic",
        )?;
        characteristics.base_power_toughness = Some(recognize_stated_base_stats(cursor)?);
    } else {
        recognize_granted_into(cursor, characteristics)?;
    }
    Ok(())
}

/// Items are coordinated by `,`, `and` or `, and`. A connector that does not
/// introduce another item belongs to the enclosing effect sequence.
fn recognize_become_characteristics(
    cursor: &mut OracleTokenCursor<'_>,
    characteristics: &mut BecomeCharacteristicsNode,
) -> MachineResult<()> {
    recognize_become_characteristic_item(cursor, characteristics)?;
    loop {
        cursor.enter("effect.become-types.characteristic-separator");
        let mut trial = cursor.clone();
        let mut separated = false;
        if trial.peek() == Some(",") {
            trial.consume(",")?;
            separated = true;
        }
        if word_at(&trial, 0, "and") {
            trial.consume("and")?;
            separated = true;
        }
        if !separated {
            return Ok(());
        }
        let mut extended = characteristics.clone();
        if recognize_become_characteristic_item(&mut trial, &mut extended).is_err() {
            return Ok(());
        }
        *cursor = trial;
        *characteristics = extended;
    }
}

#[cfg(test)]
#[path = "become_types_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "base_stats_of_tests.rs"]
mod base_stats_of_tests;

#[cfg(test)]
#[path = "effect_copula_tests.rs"]
mod effect_copula_tests;
