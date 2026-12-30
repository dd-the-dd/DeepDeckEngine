//! The `choose DOMAIN` instruction frame. One frame reads every `choose`
//! instruction of an effect program: a chooser, a typed choice domain and the
//! symbolic binding that later references (`it`, `that creature`, `that
//! player`, `those creatures`, `that many`) resolve to through the enclosing
//! sequence's anaphor memory.
//!
//! Two decision moments exist and stay distinct:
//! * `choose target ...` declares targets (CR 115.1, 601.2c / 603.3d): the
//!   instruction is the target declaration itself and adds no resolution step;
//! * every other domain is a decision made while the effect resolves
//!   (CR 608.2d): a color, a creature type, a card type, a card name, a
//!   number, a player, permanents, or `land or nonland`.
//!
//! The chooser is the clause's performer: an imperative `choose` is the
//! ability controller's, and `each player chooses` / `target opponent
//! chooses` is read by the shared performer cell in the performer's person
//! (`they control` is the chooser's `you control`), which puts the performer
//! on every primitive of the instruction.
//!
//! The domain child is classified before any resolution domain is accepted, so
//! an unsupported domain fails at its own automaton state instead of being
//! approximated. Mode choices (`choose one —`) belong to the modal parent.
//!
//! ```text
//! OBJECTS   := COUNT QUERY ["on" "the" "battlefield"] [PARTITION] [REMAINDER]
//!                                               (battlefield permanents)
//! PARTITION := "of" "each" ("basic" "land" | "permanent") "type"
//!                                               (after "a"/"an" only)
//! COUNT     := "a" | "an" | N | "up" "to" N | "any" "number" "of"
//! REMAINDER := [","] ("then" | "and") VERB "the" "rest"
//!            | "." VERB "the" "rest"             (VERB: sacrifice | destroy)
//!            | [","] ("then" | "and") "sacrifice" "all" "other" QUERY
//!            | ["." | [","] ("then" | "and")] "destroy" "all" "other" QUERY
//! TARGETS   := the shared target list; every slot kind it reads (a stack
//!              object, `any target`, players, permanents) is declared
//! NUMBER    := "a" "number" ("between" N "and" M | "from" N "to" M)
//! TYPE      := "a" "creature" "type" "other" "than" SUBTYPE {"or" SUBTYPE}
//!            | "a" ("card" | "permanent") "type"
//!            | "a" ["basic" | "nonbasic"] "land" "type"
//!            | CARDTYPE {"," CARDTYPE} ["," ] "or" CARDTYPE   (no article)
//! ```
//!
//! A type domain is one typed slot of the frame: its class (creature, card
//! or land type) and its admitted values. A later `of the chosen type` /
//! `of that type` / `becomes that type` reads the one type the program
//! chose, whatever its class (`effects::effect_sequence` resolves the
//! anaphor against the producer).
use super::super::{MachineResult, OracleTokenCursor, parse_number_word};
use super::{
    CardSupertype, ExpressedTargetCardinality, GrammaticalNumber, LocalEffectNode, NumericAtom,
    ObjectCardType, ObjectControllerScope, ObjectKind, ObjectPredicate, ObjectQueryNode,
    ObjectSetAntecedent, ObjectSetDenotation, PerformerNode, PermanentEffectReference,
    PlayerPredicate, TargetBinding, TargetCountSupport, TargetListNode, TargetSelector, TargetSlot,
    VerbForm, VerbLemma, lookup_verb, recognize_expressed_target_cardinality,
    recognize_object_collection, recognize_object_predicate_atom, recognize_object_query,
    recognize_target_list_with_player_restrictions, selector_guarantees_permanent,
};
use crate::oracle::characteristic_vocabulary::{
    AcceptedForms, ORACLE_CARD_TYPES, land_subtype_ir_names, lookup_card_type,
    lookup_creature_subtype,
};

/// The chooser of a `choose` instruction. An imperative `choose` is the
/// ability's controller (CR 608.2d); other choosers are not read yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ChooserNode {
    Controller,
}

/// The typed domain of one `choose` instruction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ChoiceDomainNode {
    /// `choose target PERMANENT[S]`: the declared slots are the binding.
    PermanentTargets(TargetListNode),
    /// `choose target player|opponent`: one declared player slot.
    PlayerTarget(TargetListNode),
    /// `choose target spell`, `choose any target`, `choose two target
    /// players`, `choose target spell or ability that ...`: declared slots
    /// that are neither all battlefield permanents nor one player (CR 115.1,
    /// 601.2c). Each slot is declared under the action's own slot key; it is
    /// no permanent or player antecedent of a later anaphor, whose reader
    /// keeps its own diagnostic.
    DeclaredTargets(TargetListNode),
    /// `choose a creature type`: a resolution choice among all creature
    /// types (CR 205.3m), read later as `of the chosen type`.
    CreatureType,
    /// `choose a color`: a resolution choice among the five colors (CR
    /// 105.1), read later as `the chosen color` / `of the chosen color`.
    Color,
    /// `choose an opponent [at random]`, `choose a player`: a player chosen
    /// while the effect resolves (CR 608.2d), not a target. It is the
    /// antecedent of a later `that player`.
    Player(PlayerChoiceNode),
    /// `choose a [nonland] card name`: a name chosen while the effect
    /// resolves (CR 608.2d, 201.3), read later as `with the chosen name` /
    /// `with that name`.
    CardName(CardNameDomainNode),
    /// `choose a creature you control`, `chooses up to two creatures they
    /// control`: permanents chosen while the effect resolves (CR 608.2d),
    /// not targets (CR 115.1). The chosen objects are the antecedent of a
    /// later `it` / `that creature` (one chooser, one object) or `those
    /// creatures` (several objects or several choosers).
    Objects(ObjectChoiceNode),
    /// `choose a number between 0 and 10`: an integer chosen while the
    /// effect resolves (CR 608.2d, 107.1), read later as `that many` /
    /// `that much` through the shared action-result quantity.
    Number(NumberChoiceNode),
    /// `choose a card type`, `choose a basic land type`, `choose artifact,
    /// creature, or land`, `choose a creature type other than Wall`: one
    /// value of a type class chosen while the effect resolves (CR 608.2d,
    /// 205.2a, 205.3i, 205.3m), read later as `of the chosen type`.
    Type(TypeChoiceNode),
    /// `choose a land type and a basic land type`: coordinated card-type or
    /// land-type choices made in order while the effect resolves (CR
    /// 608.2d), read later by ordinal (`the first chosen type`, `the second
    /// chosen type`). Holds at least two choices.
    TypeList(Vec<TypeChoiceNode>),
}

/// The class of the type a type domain chooses (CR 205.2a, 205.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ChosenTypeClass {
    /// A creature type (CR 205.3m).
    Creature,
    /// A card type (CR 205.2a).
    Card,
    /// A land type (CR 205.3i).
    Land,
}

/// The values one type domain admits. `options` lists them in IR spelling;
/// it is empty only for the creature class, whose values are the creature
/// type registry the engine owns. `excluded` removes values from that
/// registry (`other than Wall`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct TypeChoiceNode {
    pub class: ChosenTypeClass,
    pub options: Vec<String>,
    pub excluded: Vec<String>,
}

impl TypeChoiceNode {
    /// Whether the admitted values are exactly the five basic land types.
    pub(in crate::oracle::canonical) fn is_basic_land_type(&self) -> bool {
        self.class == ChosenTypeClass::Land
            && self.options.len() == BASIC_LAND_TYPES.len()
            && self
                .options
                .iter()
                .all(|land_type| BASIC_LAND_TYPES.contains(&land_type.as_str()))
    }
}

/// The basic land types (CR 205.3i), in rules order.
const BASIC_LAND_TYPES: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];

/// What happens to the permanents that were not chosen (`then sacrifices
/// the rest`, `Destroy the rest.`, `Destroy all other permanents.`). `the
/// rest` is the complement of the chosen objects within each chooser's own
/// domain; `all other QUERY` is the complement within a stated query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ChoiceRemainderAction {
    /// CR 701.21a: each unchosen permanent is sacrificed by its controller.
    Sacrifice,
    /// CR 701.8a: each unchosen permanent is destroyed.
    Destroy,
    /// `destroy all other QUERY`: every permanent of QUERY that no chooser
    /// chose is destroyed (CR 701.8a).
    DestroyOthers(ObjectQueryNode),
    /// `then sacrifices all other QUERY` (`all other creatures they
    /// control`): each chooser sacrifices its own permanents of QUERY that
    /// it did not choose (CR 701.21a: only a permanent's controller
    /// sacrifices it). QUERY is the chooser's own permanents.
    SacrificeOthers(ObjectQueryNode),
}

/// A resolution-time choice of battlefield permanents: how many, among
/// which permanents (the shared object query, read in the chooser's
/// person), and the action applied to the unchosen ones, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ObjectChoiceNode {
    pub quantity: ExpressedTargetCardinality,
    pub query: ObjectQueryNode,
    /// The selector a nominal anaphor of the chosen object (`that
    /// creature`) must follow from, built from the same query.
    pub selector: TargetSelector,
    pub remainder: Option<ChoiceRemainderAction>,
    /// `at random`: the game picks the objects among the candidates
    /// instead of the chooser (CR 608.2d); the count and query are the same.
    pub random: bool,
    /// `a land of each basic land type`: one object per value of a
    /// characteristic, each chosen among the query's objects with that value.
    pub partition: Option<ChoicePartition>,
    /// `any number of QUERY`: no upper bound below the candidates (CR
    /// 608.2d); `quantity` is then zero to zero and no reader may treat it
    /// as the bound. Only the permanent-choice lowering, which reads this
    /// flag, admits it.
    pub unbounded: bool,
    /// `from among permanents your opponents control`: the candidates are
    /// one pool named by the ability's controller, whoever chooses (CR
    /// 109.5, 608.2d). Only the permanent-choice lowering admits it.
    pub controllers_pool: bool,
}

impl ObjectChoiceNode {
    /// At most one object: a singular antecedent. A partitioned choice
    /// chooses one object per part, a plural set; `any number of` is plural.
    pub(in crate::oracle::canonical) fn singular(&self) -> bool {
        !self.unbounded
            && self.partition.is_none()
            && self.quantity.maximum == NumericAtom::Integer(1)
    }
}

/// `of each basic land type` (CR 305.6) / `of each permanent type` (CR
/// 110.4): the counted choice is made once per value of the characteristic,
/// among the query's objects that have that value. One object may have
/// several values; it may then be chosen for each of them, and the chosen
/// set holds it once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ChoicePartition {
    EachBasicLandType,
    EachPermanentType,
    /// `an artifact, a creature, and a planeswalker from among QUERY`: one
    /// object per coordinated articled head, each chosen among the query's
    /// objects matching that head (CR 608.2d). An object matching several
    /// heads may be chosen for each of them.
    Heads(Vec<ObjectPredicate>),
}

impl ChoicePartition {
    /// The predicate of each part, in rules order.
    pub(in crate::oracle::canonical) fn parts(&self) -> Vec<ObjectPredicate> {
        match self {
            Self::Heads(heads) => heads.clone(),
            Self::EachBasicLandType => ["Plains", "Island", "Swamp", "Mountain", "Forest"]
                .into_iter()
                .map(|subtype| ObjectPredicate::Subtype(subtype.to_string()))
                .collect(),
            Self::EachPermanentType => [
                ObjectCardType::Artifact,
                ObjectCardType::Battle,
                ObjectCardType::Creature,
                ObjectCardType::Enchantment,
                ObjectCardType::Land,
                ObjectCardType::Planeswalker,
            ]
            .into_iter()
            .map(ObjectPredicate::CardType)
            .collect(),
        }
    }
}

/// `a number between MINIMUM and MAXIMUM [at random]`, `1, 2, or 3 at
/// random` (inclusive bounds, CR 107.1): the chooser picks the number, or
/// the game picks it at random (CR 608.2d).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct NumberChoiceNode {
    pub minimum: i64,
    pub maximum: i64,
    pub random: bool,
}

/// The names a card-name choice admits: the names of cards satisfying the
/// shared card predicate (`nonland`, `nonartifact, nonland`, `creature`,
/// `other than a basic land card name`). `None` admits every card name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CardNameDomainNode {
    pub predicate: Option<ObjectPredicate>,
}

/// The population a resolution-time player choice draws from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerChoicePopulation {
    /// `an opponent`: an opponent of the chooser (CR 102.2).
    Opponent,
    /// `a player`: any player in the game, the chooser included.
    Player,
}

/// `choose an opponent [at random]`: who may be chosen, and whether the
/// chooser picks or the game picks at random.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PlayerChoiceNode {
    pub population: PlayerChoicePopulation,
    pub random: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ChooseInstructionNode {
    pub chooser: ChooserNode,
    pub domain: ChoiceDomainNode,
}

impl ChooseInstructionNode {
    /// The declared target slots of this instruction, if it declares targets.
    pub(in crate::oracle::canonical) fn declared_targets(&self) -> Option<&TargetListNode> {
        match &self.domain {
            ChoiceDomainNode::PermanentTargets(targets)
            | ChoiceDomainNode::PlayerTarget(targets)
            | ChoiceDomainNode::DeclaredTargets(targets) => Some(targets),
            ChoiceDomainNode::CreatureType
            | ChoiceDomainNode::Color
            | ChoiceDomainNode::Player(_)
            | ChoiceDomainNode::CardName(_)
            | ChoiceDomainNode::Objects(_)
            | ChoiceDomainNode::Number(_)
            | ChoiceDomainNode::Type(_)
            | ChoiceDomainNode::TypeList(_) => None,
        }
    }

    pub(in crate::oracle::canonical) fn permanent_targets(&self) -> Option<&TargetListNode> {
        match &self.domain {
            ChoiceDomainNode::PermanentTargets(targets) => Some(targets),
            ChoiceDomainNode::PlayerTarget(_)
            | ChoiceDomainNode::DeclaredTargets(_)
            | ChoiceDomainNode::CreatureType
            | ChoiceDomainNode::Color
            | ChoiceDomainNode::Player(_)
            | ChoiceDomainNode::CardName(_)
            | ChoiceDomainNode::Objects(_)
            | ChoiceDomainNode::Number(_)
            | ChoiceDomainNode::Type(_)
            | ChoiceDomainNode::TypeList(_) => None,
        }
    }
}

/// A slot `choose target ...` may declare as written: a stack object, `any
/// target`, a player, a spell, a battlefield permanent, or a union of those
/// (CR 115.1). A source exclusion (`another target`, `other target`) names
/// an earlier object this frame does not prove, and fails explicitly.
fn declarable_choice_slot(slot: &TargetSlot) -> bool {
    fn declarable(selector: &TargetSelector) -> bool {
        match selector {
            TargetSelector::Any | TargetSelector::Player(_) | TargetSelector::StackItem(_) => true,
            TargetSelector::Object(predicate)
            | TargetSelector::ControlledObject { predicate, .. } => {
                predicate.is_declarable_target_in(ObjectKind::Spell)
                    || selector_guarantees_permanent(selector)
                    || selector_names_spells_and_permanents(selector)
            }
            TargetSelector::Union(branches) => {
                !branches.is_empty() && branches.iter().all(declarable)
            }
        }
    }
    !slot.exclude_source && declarable(&slot.selector)
}

/// The one slot of a `choose target ...` instruction that names an object of
/// the stack, or of the stack or the battlefield (`target creature spell`,
/// `target spell or permanent`): the singular object `its owner` relates to.
/// A player, `any target` or an ability is no such object.
pub(in crate::oracle::canonical) fn declared_object_choice_slot(
    choice: &ChooseInstructionNode,
) -> Option<&TargetSlot> {
    let ChoiceDomainNode::DeclaredTargets(targets) = &choice.domain else {
        return None;
    };
    let [slot] = targets.slots.as_slice() else {
        return None;
    };
    (slot.cardinality.maximum == 1
        && slot.count.is_none()
        && matches!(
            slot.selector,
            TargetSelector::Object(_) | TargetSelector::ControlledObject { .. }
        ))
    .then_some(slot)
}

/// Whether the object noun of a declared slot names spells and permanents
/// (`target spell or permanent that's red or green`, CR 115.1): two
/// candidate domains of one target.
pub(in crate::oracle::canonical) fn selector_names_spells_and_permanents(
    selector: &TargetSelector,
) -> bool {
    let (TargetSelector::Object(predicate) | TargetSelector::ControlledObject { predicate, .. }) =
        selector
    else {
        return false;
    };
    super::project_object_query_domains(predicate, &[ObjectKind::Spell, ObjectKind::Permanent])
        .is_ok_and(|domains| domains.len() > 1)
}

/// The chosen-object binding of a program action is published under the
/// same symbolic key a declared slot of that action would use: the action's
/// index and slot zero. Its value is no declared target: the program
/// lowering binds it to the resolution result
/// (`effects::resolution_object_choice`), never to a target designation.
pub(in crate::oracle::canonical) fn resolution_choice_binding(
    effect_index: usize,
) -> TargetBinding {
    TargetBinding {
        effect_index,
        slot_index: 0,
    }
}

/// The resolution-time permanent choice an action makes, looking through a
/// performer (`each player chooses ...`), and whether one player chooses.
pub(in crate::oracle::canonical) fn resolution_object_choice(
    effect: &LocalEffectNode,
) -> Option<(&ObjectChoiceNode, bool)> {
    match effect {
        LocalEffectNode::Choose(ChooseInstructionNode {
            domain: ChoiceDomainNode::Objects(choice),
            ..
        }) => Some((choice, true)),
        LocalEffectNode::Performed(node) => match node.effect.as_ref() {
            LocalEffectNode::Choose(ChooseInstructionNode {
                domain: ChoiceDomainNode::Objects(choice),
                ..
            }) => Some((
                choice,
                matches!(
                    node.performer,
                    PerformerNode::Player(_) | PerformerNode::Chosen { .. }
                ),
            )),
            _ => None,
        },
        _ => None,
    }
}

/// The singular permanent antecedent an object choice leaves for a later
/// `it` / `that creature`: one chooser choosing at most one object, whose
/// chosen object stays bound (no `the rest` action consumes the choice).
pub(in crate::oracle::canonical) fn resolution_choice_subject(
    effect: &LocalEffectNode,
    effect_index: usize,
) -> Option<PermanentEffectReference> {
    let (choice, one_chooser) = resolution_object_choice(effect)?;
    (one_chooser && choice.singular() && choice.remainder.is_none())
        .then(|| PermanentEffectReference::Target(resolution_choice_binding(effect_index)))
}

/// The selector of the chosen object at `slot_index`, for a nominal
/// anaphor (`that creature`) of the choice.
pub(in crate::oracle::canonical) fn resolution_choice_selector(
    effect: &LocalEffectNode,
    slot_index: usize,
) -> Option<&TargetSelector> {
    let (choice, _) = resolution_object_choice(effect)?;
    (slot_index == 0).then_some(&choice.selector)
}

/// The plural set a choice of several objects (or by several choosers)
/// leaves for `those creatures` / `them`: every object chosen.
pub(in crate::oracle::canonical) fn resolution_choice_object_set(
    effect: &LocalEffectNode,
    effect_index: usize,
) -> Option<ObjectSetAntecedent> {
    let (choice, one_chooser) = resolution_object_choice(effect)?;
    if choice.remainder.is_some() || (one_chooser && choice.singular()) {
        return None;
    }
    Some(ObjectSetAntecedent {
        denotes: ObjectSetDenotation::Bound(PermanentEffectReference::TargetSet(
            resolution_choice_binding(effect_index),
        )),
        selector: Some(choice.selector.clone()),
        number: GrammaticalNumber::Plural,
        tokens: false,
    })
}

/// Resolution domains recognized by their head words. Each is a CR 608.2d
/// decision. A domain whose binding has an executable consumer returns a
/// typed node; every other domain fails at its own state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResolutionDomain {
    Color,
    CreatureType,
    CardType,
    CardName,
    LandType,
    Number,
    Player,
    LandOrNonland,
    Object,
}

impl ResolutionDomain {
    fn state(self) -> &'static str {
        match self {
            Self::Color => "choose.domain.color",
            Self::CreatureType => "choose.domain.creature-type",
            Self::CardType => "choose.domain.card-type",
            Self::CardName => "choose.domain.card-name",
            Self::LandType => "choose.domain.land-type",
            Self::Number => "choose.domain.number",
            Self::Player => "choose.domain.player",
            Self::LandOrNonland => "choose.domain.land-or-nonland",
            Self::Object => "choose.domain.object",
        }
    }

    fn expectation(self) -> &'static str {
        match self {
            Self::Color => "an unrestricted color choice",
            Self::CreatureType => "an unrestricted creature-type choice",
            Self::CardType => {
                "`a card type`, `a permanent type` or a list of card types (`artifact, creature, or land`)"
            }
            Self::CardName => "`a [CHARACTERISTICS] card name [other than a basic land card name]`",
            Self::LandType => "`a land type`, `a basic land type` or `a nonbasic land type`",
            Self::Number => "`a number between N and M` or `a number from N to M`",
            Self::Player => "`an opponent` or `a player`, optionally `at random`",
            Self::LandOrNonland => "an executable binding consumer for a chosen land/nonland kind",
            Self::Object => {
                "a counted permanent query (`a creature you control`, `up to two lands they control`)"
            }
        }
    }
}

/// `of the chosen color` / `of that color`: the postnominal qualifier that
/// reads the color an earlier `choose a color` of the same effect program
/// bound. Lexical lookahead only; the program lowering proves the producer.
/// Outside an effect program only `of the chosen color` is claimed: its
/// producer is the `As ... enters` choice the card-level binding proves
/// (`entry_choice_binding.rs`); the anaphoric `of that color` is not.
pub(in crate::oracle::canonical) fn chosen_color_qualifier_length(
    cursor: &OracleTokenCursor<'_>,
) -> Option<usize> {
    if !word_at(cursor, 0, "of") {
        return None;
    }
    let in_program = super::resolution_choice_in_scope(cursor);
    let determiner = if word_at(cursor, 1, "the") && word_at(cursor, 2, "chosen") {
        3
    } else if in_program && word_at(cursor, 1, "that") {
        2
    } else {
        return None;
    };
    word_at(cursor, determiner, "color").then_some(determiner + 1)
}

/// `chooses one.` / `choose two.`: a bare positive count right after the
/// verb that closes its sentence, followed by a further instruction of the
/// same program (not a bulleted mode list). Such a count chooses members of
/// the collection the program observed (CR 608.2d), never modes: a mode
/// choice is written with its dash (`choose one —`) and stays with the modal
/// parent. Lexical lookahead only; the card-action lowering proves the
/// observed collection.
pub(in crate::oracle::canonical) fn elided_collection_choice_count(
    cursor: &OracleTokenCursor<'_>,
) -> Option<i64> {
    let count = cursor
        .peek_token()
        .filter(|token| token.token_type == "quantity")
        .and_then(|token| parse_number_word(&token.raw))
        .filter(|count| *count >= 1)?;
    (cursor.peek_ahead(1) == Some(".")
        && cursor
            .peek_ahead(2)
            .is_some_and(|next| next.chars().next().is_some_and(char::is_alphabetic)))
    .then_some(count)
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, word: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
}

/// Classifies `a|an|any NOUN ...` resolution domains by their typed head.
fn classify_resolution_domain(cursor: &OracleTokenCursor<'_>) -> Option<ResolutionDomain> {
    if word_at(cursor, 0, "land") && word_at(cursor, 1, "or") && word_at(cursor, 2, "nonland") {
        return Some(ResolutionDomain::LandOrNonland);
    }
    // `choose artifact, creature, or land`: a bare list of card types names
    // the card-type domain itself (no article, no noun after the list).
    if bare_card_type(cursor, 0).is_some()
        && (word_at(cursor, 1, "or") || cursor.peek_ahead(1) == Some(","))
    {
        return Some(ResolutionDomain::CardType);
    }
    if !(word_at(cursor, 0, "a") || word_at(cursor, 0, "an")) {
        return None;
    }
    // The noun phrase after the determiner names the domain; a qualified card
    // name (`a nonland card name`, `a nonartifact, nonland card name`) keeps
    // its trailing `name` head. A comma joins characteristics of the phrase,
    // never a following `, then` instruction.
    let phrase_end = (1..10)
        .take_while(|offset| {
            cursor.peek_ahead(*offset).is_some_and(|raw| {
                raw.chars().all(|c| c.is_alphanumeric() || c == '-')
                    || (raw == ","
                        && !word_at(cursor, offset + 1, "then")
                        && cursor.peek_ahead(offset + 1).is_some_and(|next| {
                            next.chars().all(|c| c.is_alphanumeric() || c == '-')
                        }))
            })
        })
        .last()
        .unwrap_or(0);
    let has = |word: &str| (1..=phrase_end).any(|offset| word_at(cursor, offset, word));
    Some(if word_at(cursor, 1, "color") {
        ResolutionDomain::Color
    } else if word_at(cursor, 1, "number") {
        ResolutionDomain::Number
    } else if word_at(cursor, 1, "creature") && word_at(cursor, 2, "type") {
        ResolutionDomain::CreatureType
    } else if has("name") {
        ResolutionDomain::CardName
    } else if (word_at(cursor, 1, "card") || word_at(cursor, 1, "permanent"))
        && word_at(cursor, 2, "type")
    {
        ResolutionDomain::CardType
    } else if (word_at(cursor, 1, "land") && word_at(cursor, 2, "type"))
        || ((word_at(cursor, 1, "basic") || word_at(cursor, 1, "nonbasic"))
            && word_at(cursor, 2, "land")
            && word_at(cursor, 3, "type"))
    {
        // `a land of each basic land type` chooses lands, not a type.
        ResolutionDomain::LandType
    } else if word_at(cursor, 1, "opponent") || word_at(cursor, 1, "player") {
        ResolutionDomain::Player
    } else {
        ResolutionDomain::Object
    })
}

/// `a creature type` / `a color`: an unrestricted characteristic domain.
/// A creature-type exclusion (`other than Wall`) is its own type domain
/// (`recognize_creature_type_exclusion`); a color exclusion has no
/// executable producer yet, so it fails at the domain's own state.
fn recognize_characteristic_domain(
    cursor: &mut OracleTokenCursor<'_>,
    phrase: &[&str],
    domain: ResolutionDomain,
) -> MachineResult<()> {
    cursor.enter(domain.state());
    cursor.consume_phrase(phrase)?;
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("other"))
    {
        cursor.enter(match domain {
            ResolutionDomain::CreatureType => "choose.domain.creature-type.exclusion",
            _ => "choose.domain.color.exclusion",
        });
        return Err(cursor.fail(domain.expectation()));
    }
    Ok(())
}

/// `an opponent` / `a player`, optionally `at random` (CR 608.2d). Any
/// other player phrase (`another player`, `an opponent who ...`) fails at
/// this state instead of being widened.
fn recognize_player_choice(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<PlayerChoiceNode> {
    cursor.enter("choose.domain.player");
    let population = if word_at(cursor, 0, "an") && word_at(cursor, 1, "opponent") {
        PlayerChoicePopulation::Opponent
    } else if word_at(cursor, 0, "a") && word_at(cursor, 1, "player") {
        PlayerChoicePopulation::Player
    } else {
        return Err(cursor.fail(ResolutionDomain::Player.expectation()));
    };
    cursor.advance_to(cursor.position() + 2)?;
    cursor.enter("choose.domain.player.selection");
    let random = word_at(cursor, 0, "at") && word_at(cursor, 1, "random");
    if random {
        cursor.consume_phrase(&["at", "random"])?;
    }
    cursor.enter("choose.domain.player.boundary");
    cursor.require(
        cursor
            .peek()
            .is_none_or(|raw| matches!(raw, "." | "," | ";")),
        "the end of the player choice; a qualified player choice is not read",
    )?;
    Ok(PlayerChoiceNode { population, random })
}

/// `COUNT QUERY`: a resolution choice of battlefield permanents (CR
/// 608.2d). The count is `a`/`an`, a literal or `up to N`; the query is the
/// shared object query, already read in the chooser's person by a performer
/// clause. A coordinated list of articled heads (`an artifact, a creature,
/// and a land`) is one choice per head, not one choice among their union,
/// and fails at its own state; so do cards in another zone, a random
/// selection and a qualifier this frame does not read.
fn recognize_object_domain(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<ObjectChoiceNode> {
    cursor.enter(ResolutionDomain::Object.state());
    let mut unbounded = false;
    let quantity = if word_at(cursor, 0, "a") || word_at(cursor, 0, "an") {
        let article = cursor.peek().unwrap_or("a").to_string();
        cursor.consume(&article)?;
        ExpressedTargetCardinality::EXACTLY_ONE
    } else if word_at(cursor, 0, "any") && word_at(cursor, 1, "number") && word_at(cursor, 2, "of")
    {
        // `any number of QUERY` (CR 608.2d): from none to every candidate.
        // A set constraint of the query (`with total power 4 or less`, `with
        // different powers`) limits the chosen set as a whole.
        cursor.enter("choose.domain.object.any-number");
        cursor.consume_phrase(&["any", "number", "of"])?;
        unbounded = true;
        ExpressedTargetCardinality {
            minimum: NumericAtom::Integer(0),
            maximum: NumericAtom::Integer(0),
        }
    } else {
        cursor.enter("choose.domain.object.count");
        recognize_expressed_target_cardinality(cursor)?
    };
    let heads = if quantity == ExpressedTargetCardinality::EXACTLY_ONE && !unbounded {
        recognize_choice_heads(cursor)?
    } else {
        None
    };
    let (query, head_partition) = match heads {
        Some((heads, query)) => (query, Some(ChoicePartition::Heads(heads))),
        None => (recognize_single_choice_query(cursor)?, None),
    };
    let (query, controllers_pool) = if head_partition.is_none() {
        recognize_choice_pool(cursor, query)?
    } else {
        (query, false)
    };
    cursor.enter("choose.domain.object.zone");
    if !query.denotes_battlefield_permanents()
        && query.predicate.is_in_domain(ObjectKind::Card)
        && (word_at(cursor, 0, "in")
            || word_at(cursor, 0, "from")
            || super::card_location_starts(cursor))
    {
        // The controller's own choice of located cards (`choose a card in
        // your graveyard`, `choose a card exiled with this artifact`) is the
        // card action's chosen-card binding; this frame is reached for a
        // performer's choice or a location the card action does not read.
        cursor.enter("choose.domain.object.zone.card-location");
        return Err(cursor.fail(
            "a card choice the card-action frame binds: the controller choosing cards in a named zone or a linked exile",
        ));
    }
    cursor.require(
        query.denotes_battlefield_permanents(),
        "permanents on the battlefield; a card choice names its zone (`in your graveyard`, `exiled with this artifact`)",
    )?;
    // `a creature on the battlefield`: the zone the query already denotes
    // (CR 110.1), restated.
    if word_at(cursor, 0, "on") && word_at(cursor, 1, "the") && word_at(cursor, 2, "battlefield") {
        cursor.enter("choose.domain.object.battlefield");
        cursor.consume_phrase(&["on", "the", "battlefield"])?;
    }
    let partition = if head_partition.is_some() {
        head_partition
    } else if unbounded {
        None
    } else {
        recognize_choice_partition(cursor, quantity)?
    };
    // `at random` (CR 608.2d): the game picks among the same candidates.
    // Only an exact count is picked at random; a range has no random size.
    cursor.enter("choose.domain.object.selection");
    let random = word_at(cursor, 0, "at") && word_at(cursor, 1, "random");
    if random {
        cursor.require(
            !unbounded && quantity.minimum == quantity.maximum && partition.is_none(),
            "an exact number of permanents picked at random",
        )?;
        cursor.consume_phrase(&["at", "random"])?;
    }
    let selector = match query.controller {
        Some(controller) => TargetSelector::ControlledObject {
            predicate: query.predicate.clone(),
            controller,
        },
        None => TargetSelector::Object(query.predicate.clone()),
    };
    let remainder = recognize_choice_remainder(cursor)?;
    cursor.enter("choose.domain.object.boundary");
    // A comma closes the choice only before a coordinated instruction
    // (`, then ...`); a comma before another noun continues a list of heads.
    let view: &OracleTokenCursor<'_> = cursor;
    let connector_at =
        |offset: usize| word_at(view, offset, "and") || word_at(view, offset, "then");
    view.require(
        view.peek().is_none_or(|raw| {
            matches!(raw, "." | ";")
                || (remainder.is_none() && ((raw == "," && connector_at(1)) || connector_at(0)))
        }),
        "the end of the permanent choice; a further qualifier of the chosen permanents is not read",
    )?;
    Ok(ObjectChoiceNode {
        quantity,
        query,
        selector,
        remainder,
        random,
        partition,
        unbounded,
        controllers_pool,
    })
}

/// `of each basic land type` / `of each permanent type` after a choice of
/// one object (`a land of each basic land type`). Any other `of each ...`
/// fails at this state; nothing is consumed without `of each`.
fn recognize_choice_partition(
    cursor: &mut OracleTokenCursor<'_>,
    quantity: ExpressedTargetCardinality,
) -> MachineResult<Option<ChoicePartition>> {
    if !(word_at(cursor, 0, "of") && word_at(cursor, 1, "each")) {
        return Ok(None);
    }
    cursor.enter("choose.domain.object.partition");
    cursor.require(
        quantity == ExpressedTargetCardinality::EXACTLY_ONE,
        "one object of each value (`a land of each basic land type`)",
    )?;
    let partition = if word_at(cursor, 2, "basic")
        && word_at(cursor, 3, "land")
        && word_at(cursor, 4, "type")
    {
        cursor.consume_phrase(&["of", "each", "basic", "land", "type"])?;
        ChoicePartition::EachBasicLandType
    } else if word_at(cursor, 2, "permanent") && word_at(cursor, 3, "type") {
        cursor.consume_phrase(&["of", "each", "permanent", "type"])?;
        ChoicePartition::EachPermanentType
    } else {
        return Err(cursor.fail("`of each basic land type` or `of each permanent type`"));
    };
    Ok(Some(partition))
}

/// `[,] then|and VERB the rest` in the same clause, or `. Destroy the
/// rest.` as the next sentence, or `destroy all other QUERY` in either
/// position: the action applied to the permanents that were not chosen (CR
/// 608.2c). Right after a choice, `other` names the unchosen objects, not
/// objects other than the ability's source: any other clause opening with
/// `other` fails here instead of being read with a source exclusion. Nothing
/// is consumed unless the whole remainder clause is read.
fn recognize_choice_remainder(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<ChoiceRemainderAction>> {
    let mut probe = cursor.clone();
    let next_sentence = probe.peek() == Some(".");
    if next_sentence {
        probe.consume(".")?;
    } else {
        if probe.peek() == Some(",") {
            probe.consume(",")?;
        }
        if word_at(&probe, 0, "then") || word_at(&probe, 0, "and") {
            let connector = probe.peek().unwrap_or("then").to_string();
            probe.consume(&connector)?;
        } else {
            return Ok(None);
        }
    }
    // `other` in the opening words of the following clause (`Other
    // creatures they control can't block`, `each other creature you
    // control becomes ...`, `destroy all other permanents`).
    let names_other = (0..3).any(|offset| {
        word_at(&probe, offset, "other")
            && !["player", "players", "opponent", "opponents"]
                .iter()
                .any(|player| word_at(&probe, offset + 1, player))
    });
    let lemmas = if next_sentence {
        // The next sentence is the controller's own instruction: only a
        // destruction is independent of who controls the unchosen permanents.
        &[VerbLemma::Destroy][..]
    } else {
        &[VerbLemma::Sacrifice, VerbLemma::Destroy][..]
    };
    let verb = probe
        .peek()
        .and_then(|raw| lookup_verb(raw, lemmas))
        .filter(|(_, forms)| forms.contains(&VerbForm::Base))
        .map(|(entry, _)| entry.lemma);
    let action = match verb {
        Some(lemma) if word_at(&probe, 1, "the") && word_at(&probe, 2, "rest") => {
            probe.advance_to(probe.position() + 3)?;
            cursor.enter("choose.domain.object.remainder");
            if lemma == VerbLemma::Sacrifice {
                ChoiceRemainderAction::Sacrifice
            } else {
                ChoiceRemainderAction::Destroy
            }
        }
        Some(VerbLemma::Destroy) if word_at(&probe, 1, "all") && word_at(&probe, 2, "other") => {
            probe.advance_to(probe.position() + 3)?;
            cursor.enter("choose.domain.object.remainder.others");
            // `all other creatures and planeswalkers`: the shared coordinated
            // set reader, as for any universal collection.
            let query = recognize_object_collection(&mut probe)?;
            probe.require(
                query.controller.is_none() && !query.exclude_source,
                "an unrestricted query of the permanents no chooser chose",
            )?;
            ChoiceRemainderAction::DestroyOthers(query)
        }
        // `then sacrifices all other creatures they control` (Slaughter the
        // Strong): the chooser's own unchosen permanents of the stated
        // query; only their controller sacrifices them (CR 701.21a).
        Some(VerbLemma::Sacrifice)
            if !next_sentence && word_at(&probe, 1, "all") && word_at(&probe, 2, "other") =>
        {
            probe.advance_to(probe.position() + 3)?;
            cursor.enter("choose.domain.object.remainder.sacrifice-others");
            let query = recognize_object_collection(&mut probe)?;
            probe.enter("choose.domain.object.remainder.sacrifice-others");
            probe.require(
                query.controller == Some(ObjectControllerScope::AbilityController)
                    && !query.exclude_source,
                "the chooser's own permanents (`they control`) as the unchosen ones it sacrifices",
            )?;
            ChoiceRemainderAction::SacrificeOthers(query)
        }
        _ if names_other => {
            *cursor = probe;
            cursor.enter("choose.domain.object.other");
            return Err(cursor.fail(
                "`the rest` or `destroy all other QUERY`; after a choice, `other` names the unchosen permanents",
            ));
        }
        _ => return Ok(None),
    };
    *cursor = probe;
    cursor.require(
        cursor.peek().is_none_or(|raw| matches!(raw, "." | ";")),
        "the end of the sentence after the unchosen permanents",
    )?;
    Ok(Some(action))
}

/// The width of `N, N+1, or N+2 at random` at the cursor: a closed `or`
/// series of consecutive integers and the random selection that makes it a
/// choice of one of those numbers, never of modes. Lexical lookahead only.
fn random_number_series(cursor: &OracleTokenCursor<'_>) -> Option<(NumberChoiceNode, usize)> {
    let number = |offset: usize| {
        cursor
            .peek_ahead(offset)
            .filter(|raw| raw.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|raw| raw.parse::<i64>().ok())
    };
    let minimum = number(0)?;
    let mut maximum = minimum;
    let mut width = 1;
    loop {
        let comma = usize::from(cursor.peek_ahead(width) == Some(","));
        let closing = usize::from(word_at(cursor, width + comma, "or"));
        if comma + closing == 0 {
            return None;
        }
        let next = number(width + comma + closing)?;
        if next != maximum.checked_add(1)? {
            return None;
        }
        maximum = next;
        width += comma + closing + 1;
        if closing == 1 {
            break;
        }
    }
    (word_at(cursor, width, "at") && word_at(cursor, width + 1, "random")).then_some((
        NumberChoiceNode {
            minimum,
            maximum,
            random: true,
        },
        width + 2,
    ))
}

/// `a number between N and M` / `a number from N to M` (CR 107.1, inclusive
/// bounds), optionally `at random`. `a number of OBJECTS` is a counted object
/// choice, and an unbounded number has no decision protocol here: each fails
/// at its own state.
fn recognize_number_domain(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<NumberChoiceNode> {
    cursor.enter(ResolutionDomain::Number.state());
    let article = cursor.peek().unwrap_or("a").to_string();
    cursor.consume(&article)?;
    cursor.consume("number")?;
    cursor.enter("choose.domain.number.range");
    let (open, close) = if word_at(cursor, 0, "between") {
        ("between", "and")
    } else if word_at(cursor, 0, "from") {
        ("from", "to")
    } else if word_at(cursor, 0, "of") {
        cursor.enter("choose.domain.number.objects");
        return Err(cursor
            .fail("a bounded number; `a number of OBJECTS` counted by an expression is not read"));
    } else {
        return Err(cursor.fail(ResolutionDomain::Number.expectation()));
    };
    cursor.consume(open)?;
    let minimum = recognize_number_bound(cursor)?;
    cursor.consume(close)?;
    let maximum = recognize_number_bound(cursor)?;
    cursor.require(
        maximum >= minimum,
        "an upper bound not below the lower bound",
    )?;
    cursor.enter("choose.domain.number.boundary");
    let random = word_at(cursor, 0, "at") && word_at(cursor, 1, "random");
    if random {
        cursor.consume_phrase(&["at", "random"])?;
    }
    cursor.require(
        cursor
            .peek()
            .is_none_or(|raw| matches!(raw, "." | "," | ";")),
        "the end of the number choice",
    )?;
    Ok(NumberChoiceNode {
        minimum,
        maximum,
        random,
    })
}

/// One literal bound of a number choice; an article is not a bound.
fn recognize_number_bound(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<i64> {
    cursor.enter("choose.domain.number.bound");
    let value = cursor
        .peek()
        .filter(|raw| !raw.eq_ignore_ascii_case("a") && !raw.eq_ignore_ascii_case("an"))
        .and_then(parse_number_word)
        .filter(|value| *value >= 0);
    let value = cursor.require_value(value, "a nonnegative literal number")?;
    cursor.advance_to(cursor.position() + 1)?;
    Ok(value)
}

/// A singular card-type word at `offset` (`artifact`, `creature`), not a
/// noun phrase head: the word after it is no further noun of the phrase.
fn bare_card_type(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<ObjectCardType> {
    cursor
        .peek_ahead(offset)
        .and_then(|raw| lookup_card_type(raw, AcceptedForms::SingularOnly))
}

/// The end of a type domain: the sentence or clause boundary, or `and`
/// before a coordinated card-type or land-type domain. A further qualifier
/// or another coordinated domain fails here.
fn require_type_domain_end(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("choose.domain.type.boundary");
    cursor.require(
        cursor
            .peek()
            .is_none_or(|raw| matches!(raw, "." | "," | ";"))
            || coordinated_type_domain(cursor).is_some(),
        "the end of the type choice",
    )
}

/// The card-type or land-type domain coordinated by `and` at the cursor
/// (`a land type and a basic land type`). Lexical lookahead only.
fn coordinated_type_domain(cursor: &OracleTokenCursor<'_>) -> Option<ResolutionDomain> {
    if !word_at(cursor, 0, "and") {
        return None;
    }
    let mut next = cursor.clone();
    next.advance_to(next.position() + 1).ok()?;
    classify_resolution_domain(&next).filter(|domain| {
        matches!(
            domain,
            ResolutionDomain::CardType | ResolutionDomain::LandType
        )
    })
}

/// One card-type or land-type domain.
fn recognize_type_domain(
    cursor: &mut OracleTokenCursor<'_>,
    domain: ResolutionDomain,
) -> MachineResult<TypeChoiceNode> {
    if domain == ResolutionDomain::CardType {
        recognize_card_type_domain(cursor)
    } else {
        recognize_land_type_domain(cursor)
    }
}

/// A card-type or land-type domain, then every domain coordinated with it
/// by `and` (CR 608.2d): the choices are made in Oracle order, and a later
/// ordinal (`the second chosen type`) names one of them.
fn recognize_type_domain_list(
    cursor: &mut OracleTokenCursor<'_>,
    domain: ResolutionDomain,
) -> MachineResult<ChoiceDomainNode> {
    let mut choices = vec![recognize_type_domain(cursor, domain)?];
    while let Some(next) = coordinated_type_domain(cursor) {
        cursor.enter("choose.domain.type.coordinated");
        cursor.consume("and")?;
        choices.push(recognize_type_domain(cursor, next)?);
    }
    Ok(match choices.len() {
        1 => ChoiceDomainNode::Type(choices.remove(0)),
        _ => ChoiceDomainNode::TypeList(choices),
    })
}

/// `a card type` (CR 205.2a: every card type), `a permanent type` (CR
/// 110.4: the permanent card types), or a bare list of card types
/// (`artifact, creature, or land`, `artifact or enchantment`): the values
/// of one card-type choice.
fn recognize_card_type_domain(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<TypeChoiceNode> {
    cursor.enter(ResolutionDomain::CardType.state());
    let options: Vec<ObjectCardType> = if word_at(cursor, 0, "a") {
        cursor.consume("a")?;
        let permanent = word_at(cursor, 0, "permanent");
        cursor.consume(if permanent { "permanent" } else { "card" })?;
        cursor.consume("type")?;
        ORACLE_CARD_TYPES
            .iter()
            .copied()
            .filter(|card_type| !permanent || card_type.is_permanent_type())
            .collect()
    } else {
        // `A, B, or C` / `A or B`: each item is one card-type word; the list
        // closes on its last `or` item.
        cursor.enter("choose.domain.card-type.list");
        let mut listed = Vec::new();
        loop {
            let card_type = cursor.require_value(bare_card_type(cursor, 0), "a card type")?;
            cursor.require(!listed.contains(&card_type), "distinct card types")?;
            let raw = cursor.peek().unwrap_or_default().to_string();
            cursor.consume(&raw)?;
            listed.push(card_type);
            if cursor.peek() == Some(",") && bare_card_type(cursor, 1).is_some() {
                cursor.consume(",")?;
                continue;
            }
            if cursor.peek() == Some(",") && word_at(cursor, 1, "or") {
                cursor.consume(",")?;
            }
            if word_at(cursor, 0, "or") {
                cursor.consume("or")?;
                let last = cursor.require_value(bare_card_type(cursor, 0), "a card type")?;
                cursor.require(!listed.contains(&last), "distinct card types")?;
                let raw = cursor.peek().unwrap_or_default().to_string();
                cursor.consume(&raw)?;
                listed.push(last);
                break;
            }
            return Err(cursor.fail("`or` before the last card type of the list"));
        }
        listed
    };
    require_type_domain_end(cursor)?;
    Ok(TypeChoiceNode {
        class: ChosenTypeClass::Card,
        options: options
            .into_iter()
            .map(|card_type| card_type.ir_name().to_string())
            .collect(),
        excluded: Vec::new(),
    })
}

/// `a land type` (every land type, CR 205.3i), `a basic land type` (the
/// five basic land types) or `a nonbasic land type` (the others).
fn recognize_land_type_domain(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<TypeChoiceNode> {
    cursor.enter(ResolutionDomain::LandType.state());
    cursor.consume("a")?;
    let basic = if word_at(cursor, 0, "basic") {
        cursor.consume("basic")?;
        Some(true)
    } else if word_at(cursor, 0, "nonbasic") {
        cursor.consume("nonbasic")?;
        Some(false)
    } else {
        None
    };
    cursor.consume_phrase(&["land", "type"])?;
    let options = land_subtype_ir_names()
        .iter()
        .copied()
        .filter(|land_type| basic.is_none_or(|basic| BASIC_LAND_TYPES.contains(land_type) == basic))
        .map(str::to_string)
        .collect::<Vec<_>>();
    cursor.require(
        options.len() >= 2,
        "at least two land types the choice admits",
    )?;
    require_type_domain_end(cursor)?;
    Ok(TypeChoiceNode {
        class: ChosenTypeClass::Land,
        options,
        excluded: Vec::new(),
    })
}

/// `a creature type other than SUBTYPE [or SUBTYPE]`: every creature type
/// but the named ones (CR 205.3m).
fn recognize_creature_type_exclusion(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<TypeChoiceNode> {
    cursor.enter(ResolutionDomain::CreatureType.state());
    cursor.consume_phrase(&["a", "creature", "type", "other", "than"])?;
    cursor.enter("choose.domain.creature-type.exclusion");
    let mut excluded = Vec::new();
    loop {
        let subtype = cursor.require_value(
            cursor
                .peek()
                .and_then(|raw| lookup_creature_subtype(raw, AcceptedForms::SingularOnly)),
            "a creature type the choice excludes",
        )?;
        let raw = cursor.peek().unwrap_or_default().to_string();
        cursor.consume(&raw)?;
        excluded.push(subtype.ir_name().to_string());
        if word_at(cursor, 0, "or")
            && cursor.peek_ahead(1).is_some_and(|raw| {
                lookup_creature_subtype(raw, AcceptedForms::SingularOnly).is_some()
            })
        {
            cursor.consume("or")?;
            continue;
        }
        break;
    }
    require_type_domain_end(cursor)?;
    Ok(TypeChoiceNode {
        class: ChosenTypeClass::Creature,
        options: Vec::new(),
        excluded,
    })
}

/// `a [CHARACTERISTIC[,] ...] card name [other than a basic land card name]`
/// (CR 201.3): the admitted names are those of cards with the shared card
/// characteristics. Each characteristic is the shared predicate atom; the
/// list is their intersection. Anything else fails at this state. The same
/// domain serves a resolution choice and a choice stored as a permanent
/// enters (`As this creature enters, choose a nonland card name`).
pub(in crate::oracle::canonical) fn recognize_card_name_domain(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CardNameDomainNode> {
    cursor.enter(ResolutionDomain::CardName.state());
    cursor.require(
        word_at(cursor, 0, "a") || word_at(cursor, 0, "an") || word_at(cursor, 0, "any"),
        ResolutionDomain::CardName.expectation(),
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    let mut atoms = Vec::new();
    while !word_at(cursor, 0, "card") {
        cursor.enter("choose.domain.card-name.characteristic");
        atoms.push(recognize_object_predicate_atom(
            cursor,
            AcceptedForms::SingularOnly,
        )?);
        if cursor.peek() == Some(",") {
            cursor.consume(",")?;
        }
    }
    cursor.enter("choose.domain.card-name.noun");
    cursor.consume_phrase(&["card", "name"])?;
    if word_at(cursor, 0, "other") {
        // `other than a basic land card name`: the basic land names are
        // excluded from the admitted names.
        cursor.enter("choose.domain.card-name.exclusion");
        cursor.consume_phrase(&["other", "than", "a", "basic", "land", "card", "name"])?;
        atoms.push(ObjectPredicate::Not(Box::new(
            ObjectPredicate::Intersection(vec![
                ObjectPredicate::Supertype(CardSupertype::Basic),
                ObjectPredicate::CardType(ObjectCardType::Land),
            ]),
        )));
    }
    cursor.enter("choose.domain.card-name.boundary");
    cursor.require(
        cursor
            .peek()
            .is_none_or(|raw| matches!(raw, "." | "," | ";")),
        "the end of the card-name choice",
    )?;
    Ok(CardNameDomainNode {
        predicate: match atoms.len() {
            0 => None,
            1 => atoms.pop(),
            _ => Some(ObjectPredicate::Intersection(atoms)),
        },
    })
}

/// Recognizes `choose DOMAIN`. Sentence punctuation stays with the sequence.
pub(in crate::oracle::canonical) fn recognize_choose_instruction(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ChooseInstructionNode> {
    cursor.enter("choose.verb");
    let mut trial = cursor.clone();
    trial.consume("choose")?;
    cursor.enter("choose.domain");
    let quantity_head = trial
        .peek_token()
        .is_some_and(|token| token.token_type == "quantity");
    // A cardinality (`two`, `up to one`) heads a target list only when the
    // `target` head follows it; otherwise it counts modes.
    let target_after = |offset: usize| {
        word_at(&trial, offset, "target")
            || (word_at(&trial, offset, "other") && word_at(&trial, offset + 1, "target"))
    };
    // A typed count (`any number of`, `X`, `that many`, `up to X`) heads a
    // target list only when the `target` head follows it.
    let expressed_count_width = {
        let mut probe = trial.clone();
        (super::expressed_target_count_starts(&probe)
            && super::recognize_target_count(&mut probe).is_ok())
        .then(|| probe.position() - trial.position())
    };
    let explicit_target = trial.peek().is_some_and(|raw| {
        raw.eq_ignore_ascii_case("target")
            || raw.eq_ignore_ascii_case("another")
            || (raw.eq_ignore_ascii_case("any") && word_at(&trial, 1, "target"))
    }) || (quantity_head && target_after(1))
        || (word_at(&trial, 0, "up") && word_at(&trial, 1, "to") && target_after(3))
        || expressed_count_width.is_some_and(target_after);
    if !explicit_target {
        // `any number of QUERY` without a `target` head: permanents chosen
        // on resolution, with no upper bound below the candidates.
        if word_at(&trial, 0, "any") && word_at(&trial, 1, "number") && word_at(&trial, 2, "of") {
            let bound = recognize_object_domain(&mut trial);
            *cursor = trial;
            let choice = bound?;
            cursor.enter("choose.complete");
            return Ok(ChooseInstructionNode {
                chooser: ChooserNode::Controller,
                domain: ChoiceDomainNode::Objects(choice),
            });
        }
        // `1, 2, or 3 at random`: the game picks one of these numbers.
        if let Some((number, width)) = random_number_series(&trial) {
            trial.enter("choose.domain.number.random-series");
            trial.advance_to(trial.position() + width)?;
            trial.require(
                trial
                    .peek()
                    .is_none_or(|raw| matches!(raw, "." | "," | ";")),
                "the end of the number choice",
            )?;
            *cursor = trial;
            cursor.enter("choose.complete");
            return Ok(ChooseInstructionNode {
                chooser: ChooserNode::Controller,
                domain: ChoiceDomainNode::Number(number),
            });
        }
        // A count followed by a noun counts permanents (`chooses six lands
        // they control`); a count closing the clause (`choose one —`, `choose
        // two.`, `choose one or both`, `choose one of ...`) counts modes or
        // members of another collection.
        let count_width = if quantity_head {
            Some(1)
        } else if word_at(&trial, 0, "up") && word_at(&trial, 1, "to") {
            Some(3)
        } else {
            None
        };
        let counts_objects = count_width.is_some_and(|width| {
            trial.peek_ahead(width).is_some_and(|raw| {
                raw.chars().all(char::is_alphabetic)
                    && !["or", "of", "at", "more", "and", "that", "each"]
                        .iter()
                        .any(|word| raw.eq_ignore_ascii_case(word))
            })
        });
        if counts_objects {
            let bound = recognize_object_domain(&mut trial);
            *cursor = trial;
            let choice = bound?;
            cursor.enter("choose.complete");
            return Ok(ChooseInstructionNode {
                chooser: ChooserNode::Controller,
                domain: ChoiceDomainNode::Objects(choice),
            });
        }
        if quantity_head
            || (word_at(&trial, 0, "any") && word_at(&trial, 1, "number"))
            || word_at(&trial, 0, "up")
        {
            *cursor = trial;
            cursor.enter("choose.domain.mode");
            return Err(cursor.fail("a mode choice owned by the modal ability parent"));
        }
        if let Some(domain) = classify_resolution_domain(&trial) {
            let bound = match domain {
                ResolutionDomain::CreatureType
                    if word_at(&trial, 3, "other") && word_at(&trial, 4, "than") =>
                {
                    recognize_creature_type_exclusion(&mut trial).map(ChoiceDomainNode::Type)
                }
                ResolutionDomain::CreatureType => {
                    recognize_characteristic_domain(&mut trial, &["a", "creature", "type"], domain)
                        .map(|()| ChoiceDomainNode::CreatureType)
                }
                ResolutionDomain::CardType | ResolutionDomain::LandType => {
                    recognize_type_domain_list(&mut trial, domain)
                }
                ResolutionDomain::Color => {
                    recognize_characteristic_domain(&mut trial, &["a", "color"], domain)
                        .map(|()| ChoiceDomainNode::Color)
                }
                ResolutionDomain::Player => {
                    recognize_player_choice(&mut trial).map(ChoiceDomainNode::Player)
                }
                ResolutionDomain::CardName => {
                    recognize_card_name_domain(&mut trial).map(ChoiceDomainNode::CardName)
                }
                ResolutionDomain::Object => {
                    recognize_object_domain(&mut trial).map(ChoiceDomainNode::Objects)
                }
                ResolutionDomain::Number => {
                    recognize_number_domain(&mut trial).map(ChoiceDomainNode::Number)
                }
                ResolutionDomain::LandOrNonland => {
                    *cursor = trial;
                    cursor.enter(domain.state());
                    return Err(cursor.fail(domain.expectation()));
                }
            };
            *cursor = trial;
            let domain = bound?;
            cursor.enter("choose.complete");
            return Ok(ChooseInstructionNode {
                chooser: ChooserNode::Controller,
                domain,
            });
        }
        *cursor = trial;
        return Err(cursor.fail("a typed choice domain"));
    }
    cursor.enter("choose.domain.target");
    // The declared permanent slots are lowered by the shared permanent
    // subject lowering, which reads a typed target count.
    // A player slot's relative restriction (`target opponent who has more
    // life than you`) is lowered onto its candidates.
    let targets =
        recognize_target_list_with_player_restrictions(&mut trial, TargetCountSupport::Expressed)?;
    let domain = if targets
        .slots
        .iter()
        .all(|slot| selector_guarantees_permanent(&slot.selector))
    {
        ChoiceDomainNode::PermanentTargets(targets)
    } else if let [slot] = targets.slots.as_slice()
        && matches!(
            slot.selector,
            TargetSelector::Player(PlayerPredicate::Any | PlayerPredicate::Opponent)
        )
        && slot.cardinality.minimum == 1
        && slot.cardinality.maximum == 1
        && !slot.exclude_source
    {
        ChoiceDomainNode::PlayerTarget(targets)
    } else if targets.slots.iter().all(declarable_choice_slot) {
        // `choose target spell`, `choose any target`, `choose two target
        // players`, `choose target spell or ability that ...`: every slot the
        // shared target grammar reads is declared as written (CR 115.1,
        // 601.2c); the slot kinds are the target list's own selectors.
        ChoiceDomainNode::DeclaredTargets(targets)
    } else {
        *cursor = trial;
        cursor.enter("choose.domain.target.kind");
        return Err(cursor
            .fail("target slots whose objects the declaration names without a source exclusion"));
    };
    *cursor = trial;
    cursor.enter("choose.complete");
    Ok(ChooseInstructionNode {
        chooser: ChooserNode::Controller,
        domain,
    })
}

#[cfg(test)]
#[path = "choose_card_name_tests.rs"]
mod card_name_tests;

#[cfg(test)]
#[path = "choose_object_domain_tests.rs"]
mod object_domain_tests;

/// `QUERY` of one counted choice: the shared object query. A coordinated
/// list of articled heads without `from among` fails at its own state.
fn recognize_single_choice_query(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ObjectQueryNode> {
    cursor.enter("choose.domain.object.query");
    let query_start = cursor.position();
    let query = recognize_object_query(cursor)?;
    cursor.enter("choose.domain.object.each-head");
    // An article inside the query heads another object noun; an article of a
    // player phrase (`a creature an opponent controls`) does not.
    let query_tokens = cursor.token_slice(query_start, cursor.position());
    let repeated_head = query_tokens.iter().enumerate().any(|(index, token)| {
        (token.raw.eq_ignore_ascii_case("a") || token.raw.eq_ignore_ascii_case("an"))
            && !query_tokens.get(index + 1).is_some_and(|next| {
                ["opponent", "player", "single"]
                    .iter()
                    .any(|word| next.raw.eq_ignore_ascii_case(word))
            })
    });
    cursor.require(
        !repeated_head,
        "one counted query; one object of each coordinated head is a choice per head",
    )?;
    Ok(query)
}

/// `QUERY from among [the] POOL` (CR 608.2d): the chosen objects match the
/// counted query and belong to the pool, whose noun phrase owns the
/// controller (`permanents your opponents control`). A bound collection
/// (`from among them`) is no pool query and keeps the boundary's failure.
/// The flag marks a pool of `your opponents`: the ability's controller names
/// it, also when another player chooses.
fn recognize_choice_pool(
    cursor: &mut OracleTokenCursor<'_>,
    query: ObjectQueryNode,
) -> MachineResult<(ObjectQueryNode, bool)> {
    if !(word_at(cursor, 0, "from") && word_at(cursor, 1, "among"))
        || word_at(cursor, 2, "them")
        || word_at(cursor, 2, "those")
    {
        return Ok((query, false));
    }
    cursor.enter("choose.domain.object.pool");
    cursor.require(
        query.controller.is_none() && !query.exclude_source,
        "a counted query without a controller; the pool after `from among` names it",
    )?;
    cursor.consume_phrase(&["from", "among"])?;
    if word_at(cursor, 0, "the") {
        cursor.consume("the")?;
    }
    let pool_start = cursor.position();
    let pool = recognize_object_query(cursor)?;
    let controllers_pool = cursor
        .token_slice(pool_start, cursor.position())
        .windows(2)
        .any(|words| {
            words[0].raw.eq_ignore_ascii_case("your")
                && words[1].raw.eq_ignore_ascii_case("opponents")
        });
    cursor.require(
        pool.denotes_battlefield_permanents(),
        "a pool of permanents on the battlefield",
    )?;
    let predicate = if pool.predicate == query.predicate
        || pool.predicate == ObjectPredicate::ObjectKind(ObjectKind::Permanent)
    {
        query.predicate
    } else {
        ObjectPredicate::Intersection(vec![query.predicate, pool.predicate])
    };
    Ok((
        ObjectQueryNode {
            predicate,
            controller: pool.controller,
            exclude_source: pool.exclude_source,
        },
        controllers_pool,
    ))
}

/// Whether the clause from the cursor lists articled heads (`, a|an HEAD`
/// or `and a|an HEAD`) before `from among`. Pure lookahead.
fn choice_heads_start(cursor: &OracleTokenCursor<'_>) -> bool {
    let mut listed = false;
    for offset in 0..32 {
        let Some(raw) = cursor.peek_ahead(offset) else {
            return false;
        };
        if matches!(raw, "." | ";") {
            return false;
        }
        if word_at(cursor, offset, "from") && word_at(cursor, offset + 1, "among") {
            return listed;
        }
        if (raw == "," || raw.eq_ignore_ascii_case("and"))
            && (word_at(cursor, offset + 1, "a") || word_at(cursor, offset + 1, "an"))
        {
            listed = true;
        }
    }
    false
}

/// `HEAD, a|an HEAD, [...,] and a|an HEAD from among [the] QUERY` after the
/// first article (CR 608.2d): one choice per coordinated head among the
/// shared query's objects. Each head is the shared object query read over
/// its own bounded view, without a controller or a source exclusion: the
/// domain after `from among` owns those. Nothing is claimed without both a
/// coordinated articled head and `from among`.
fn recognize_choice_heads(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<(Vec<ObjectPredicate>, ObjectQueryNode)>> {
    if !choice_heads_start(cursor) {
        return Ok(None);
    }
    cursor.enter("choose.domain.object.heads");
    let mut heads = Vec::new();
    loop {
        let end = (cursor.position()..)
            .find(|index| {
                let offset = index - cursor.position();
                matches!(cursor.peek_ahead(offset), Some(",") | None)
                    || word_at(cursor, offset, "and")
                    || (word_at(cursor, offset, "from") && word_at(cursor, offset + 1, "among"))
            })
            .unwrap_or(cursor.position());
        let head = cursor.bounded(end, recognize_object_query)?;
        cursor.require(
            head.controller.is_none() && !head.exclude_source,
            "a bare head; the domain after `from among` names the controller",
        )?;
        heads.push(head.predicate);
        if word_at(cursor, 0, "from") && word_at(cursor, 1, "among") {
            break;
        }
        if cursor.peek() == Some(",") {
            cursor.consume(",")?;
        }
        if word_at(cursor, 0, "and") {
            cursor.consume("and")?;
        }
        cursor.enter("choose.domain.object.heads.article");
        let article = cursor
            .peek()
            .filter(|raw| raw.eq_ignore_ascii_case("a") || raw.eq_ignore_ascii_case("an"))
            .map(str::to_owned)
            .ok_or_else(|| cursor.fail("`a|an HEAD` in the coordinated list of heads"))?;
        cursor.consume(&article)?;
    }
    cursor.enter("choose.domain.object.heads.domain");
    cursor.consume_phrase(&["from", "among"])?;
    if word_at(cursor, 0, "the") {
        cursor.consume("the")?;
    }
    let query = recognize_object_query(cursor)?;
    cursor.require(
        heads.len() >= 2,
        "two or more coordinated heads; one head is an ordinary choice",
    )?;
    Ok(Some((heads, query)))
}
