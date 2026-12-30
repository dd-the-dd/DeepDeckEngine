//! The one condition atom reader and the sentence-level conditional
//! instruction `If CONDITION, EFFECTS.` with an optional `Otherwise,
//! EFFECTS.` sentence (CR 608.2c).
//!
//! `recognize_condition_atom` is the only atom grammar of the condition
//! language (`condition.rs`). It reads subject first: a player subject
//! (`you`, `an opponent`, `each player`), an object subject (the source, a
//! referenced object), an object quantity (`a creature`, `no spells`), the
//! current turn (`it's your turn`), or a numeric operand (`X`, `that
//! creature's power`). Every parent supplies a `ConditionContext` whose scope
//! is the allow-list of atom families its evaluation moment can resolve.
//!
//! After a referenced object, one verb phrase grammar reads every predicate
//! of the object: the copula and possession predicates, the relative-clause
//! verb phrases of the shared object query (`shares a color with ...`,
//! `entered this turn`, `is attached to a creature`), a typed zone (`is
//! still on the battlefield`), the source's cast record, and the object's
//! (last known) controller (`you controlled it`). A player copula reads the
//! player designations (`the monarch`, `the starting player`) and poison; an
//! elided `you control` of a coordinated conjunct is restored from the
//! conjunct that states it.
//!
//! The effect-sequence parent owns the introducer position, the sentence
//! boundaries and the branch ranges; this child owns only the Boolean
//! program between `if` and its comma. A referenced object is a symbolic
//! binding resolved from the sequence's proven antecedents; it is never
//! guessed.
use super::super::{MachineResult, OracleTokenCursor, parse_number_word};
use super::*;
use crate::oracle::characteristic_vocabulary::{
    CharacteristicLexeme, lookup_object_selector_lexeme,
};
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

/// The object an object-state condition tests. Bindings stay symbolic until
/// lowering resolves them to the declared target or the bound card result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ConditionObjectReference {
    /// A battlefield permanent: the source, a declared target, or the object
    /// observed by the triggering event.
    Permanent(PermanentEffectReference),
    /// A card declared as the target of an earlier card zone change.
    CardTarget(TargetBinding),
    /// The singular card result of the current card-collection scope (the
    /// looked-at, revealed or chosen card).
    CardFocus,
    /// A declared permanent target that an earlier action of the program
    /// moved off the battlefield, read with its last known information
    /// (CR 608.2h): the numeric properties and the type line its departure
    /// recorded.
    DepartedTarget(TargetBinding),
    /// The spell a cast event's record binds (CR 601.2, 603.2): `it`, `its`
    /// or `that spell` in a cast trigger, read on the stack.
    EventSpell,
    /// The object a cost of this ability (or of the same spell face) paid
    /// with: `the sacrificed creature`, `the discarded card` (CR 601.2h,
    /// 602.2b). Its paying cost records it as last known information when
    /// paid (CR 608.2h); the producing cost is proven after card
    /// composition, a missing or ambiguous producer is a binding failure.
    CostPaid(CostPaidConditionObject),
    /// The member a distributive static subject denotes, one at a time
    /// (`Each land gets +2/+2 as long as it's a creature`, CR 611.3a): `it`
    /// names each affected permanent in turn. Only the static parent that
    /// read such a subject installs it; it composes the predicate with the
    /// affected objects (`fold_distributed_conditions`), and every other
    /// lowering refuses it explicitly.
    DistributedSubject,
}

/// The cost-paid object a condition names by the participle of its cost
/// verb. Each kind is the symbolic binding its unique producing cost
/// records (`contextual_binding.rs`, `bindObjectAs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CostPaidConditionObject {
    /// The permanent a `sacrificePermanent` cost sacrificed, read as it last
    /// existed on the battlefield.
    SacrificedPermanent,
    /// The one card a discard cost (chosen or at random) discarded, read as
    /// the card it is.
    DiscardedCard,
}

impl CostPaidConditionObject {
    /// The stack value the producing cost records.
    pub(in crate::oracle::canonical) const fn decision_id(self) -> &'static str {
        match self {
            Self::SacrificedPermanent => "sacrificedPermanentObject",
            Self::DiscardedCard => "discardedCardObject",
        }
    }

    /// The object domain its recorded object is read in.
    pub(in crate::oracle::canonical) const fn domain(self) -> ObjectKind {
        match self {
            Self::SacrificedPermanent => ObjectKind::Permanent,
            Self::DiscardedCard => ObjectKind::Card,
        }
    }
}

impl ConditionObjectReference {
    /// The ability's own source.
    pub(in crate::oracle::canonical) const SOURCE: Self = Self::Permanent(
        PermanentEffectReference::Source(LocalObjectReference::SourceSelf),
    );

    /// The condition subject an antecedent outside the permanent scope is:
    /// a declared target or an action result keeps its permanent reference
    /// (the lowering reads its binding), the cast record its own subject.
    fn from_antecedent(antecedent: ConditionPronounAntecedent) -> Self {
        match antecedent {
            ConditionPronounAntecedent::Target(binding) => {
                Self::Permanent(PermanentEffectReference::Target(binding))
            }
            ConditionPronounAntecedent::ActionResult(result) => {
                Self::Permanent(PermanentEffectReference::ActionResult(result))
            }
            ConditionPronounAntecedent::EventObject(reference) => Self::Permanent(reference),
            ConditionPronounAntecedent::EventSpell => Self::EventSpell,
        }
    }
}

/// The Boolean program of a sentence conditional, an intervening `if` or a
/// static `as long as`: one program over the one atom grammar.
pub(in crate::oracle::canonical) type SentenceConditionNode = ConditionNode;

/// A conditional instruction over the flat action list of its sequence.
/// `then_first..then_end` are the actions of the `If` sentence. `else_end`
/// bounds the branch taken when the condition is false, on either side of
/// the `If` sentence:
///
/// - after it (`else_end > then_end`): `then_end..else_end` are the actions
///   of its `Otherwise` sentence;
/// - before it (`else_end < then_first`): `else_end..then_first` are the
///   actions of the sentence a replacing `If COND, ... instead` sentence
///   replaces (`replacing_conditional.rs`). The condition is checked where
///   that replaced sentence begins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct SentenceConditionalNode {
    pub condition: SentenceConditionNode,
    pub then_first: usize,
    pub then_end: usize,
    pub else_end: Option<usize>,
}

impl SentenceConditionalNode {
    /// The first action of the replaced sentence of an `instead` form.
    pub(in crate::oracle::canonical) fn replaced_first(&self) -> Option<usize> {
        self.else_end.filter(|end| *end < self.then_first)
    }

    /// The end of the `Otherwise` sentence, when one follows.
    pub(in crate::oracle::canonical) fn otherwise_end(&self) -> Option<usize> {
        self.else_end.filter(|end| *end > self.then_end)
    }

    /// The first action the conditional instruction governs.
    pub(in crate::oracle::canonical) fn start(&self) -> usize {
        self.replaced_first().unwrap_or(self.then_first)
    }

    /// The end (exclusive) of the actions the conditional governs.
    pub(in crate::oracle::canonical) fn end(&self) -> usize {
        self.otherwise_end().unwrap_or(self.then_end)
    }

    pub(in crate::oracle::canonical) fn shifted(&self, offset: usize) -> Self {
        Self {
            condition: self.condition.clone(),
            then_first: self.then_first + offset,
            then_end: self.then_end + offset,
            else_end: self.else_end.map(|end| end + offset),
        }
    }
}

/// Antecedents proven by the enclosing sequence at the condition's position.
pub(in crate::oracle::canonical) struct SentenceConditionContext<'a> {
    pub name_links: &'a [ResolvedNameLink],
    pub name_failure: Option<&'a NameResolutionFailure>,
    pub effects: &'a EffectRecognitionContext,
    /// The singular card declared by the latest card-target zone change.
    pub card_target: Option<TargetBinding>,
    /// Whether the latest object-introducing action is a card-collection
    /// action whose singular result `it` may denote (checked at lowering).
    pub card_focus: bool,
    /// Permanent targets that an earlier action of this sequence moved out of
    /// the battlefield. Testing them needs last-known information.
    pub departed_targets: &'a [TargetBinding],
}

/// What a condition parent supplies to the one atom reader.
#[derive(Clone, Copy)]
pub(in crate::oracle::canonical) struct ConditionContext<'a> {
    /// The allow-list of atom families of the parent's evaluation moment.
    pub scope: ConditionScope,
    pub name_links: &'a [ResolvedNameLink],
    pub name_failure: Option<&'a NameResolutionFailure>,
    /// The antecedents of an effect-program position; absent outside a
    /// program, where `it` can only denote the source (`source_subject`).
    pub program: Option<&'a SentenceConditionContext<'a>>,
    /// True when `it` denotes the ability's own source (the subject of a
    /// static ability is its source).
    pub source_subject: bool,
    /// The optional payment whose omission `you don't` reads.
    pub payment: Option<ChoiceBinding>,
    /// How the ability's source is attached, which `enchanted PERMANENT` /
    /// `equipped creature` names (CR 301.5a, 303.4a).
    pub source_attachment: Option<AttachedObjectRole>,
    /// Outside a program, the object `it` denotes when it is not the source
    /// (the attached permanent a static ability's subject names).
    pub subject_object: Option<ConditionObjectReference>,
}

impl<'a> ConditionContext<'a> {
    pub(in crate::oracle::canonical) fn standalone(
        scope: ConditionScope,
        name_links: &'a [ResolvedNameLink],
        name_failure: Option<&'a NameResolutionFailure>,
        source_subject: bool,
    ) -> Self {
        Self {
            scope,
            name_links,
            name_failure,
            program: None,
            source_subject,
            payment: None,
            source_attachment: None,
            subject_object: None,
        }
    }

    pub(in crate::oracle::canonical) fn program(
        scope: ConditionScope,
        context: &'a SentenceConditionContext<'a>,
    ) -> Self {
        Self {
            scope,
            name_links: context.name_links,
            name_failure: context.name_failure,
            program: Some(context),
            source_subject: false,
            payment: None,
            source_attachment: context.effects.source_attachment,
            subject_object: None,
        }
    }

    fn atom_kind_state(&self) -> &'static str {
        match self.scope {
            ConditionScope::Static => "condition.static.atom-kind",
            ConditionScope::Program | ConditionScope::TriggerGuard => {
                "condition.sentence.atom-kind"
            }
            ConditionScope::Unless => "condition.unless.atom-kind",
            ConditionScope::Only(_) => "condition.envelope.atom-kind",
        }
    }
}

fn word_is(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn consume_current(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a token"))?
        .to_string();
    cursor.consume(&raw)
}

/// `SUBJECT can't|cannot` where SUBJECT restates the performer of the
/// previous instruction: `you`, `they`, `that player`, `the player`. The
/// width of the subject; the program lowering binds that instruction.
fn impossible_outcome_subject_width(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let width = if word_is(cursor, 0, "you") || word_is(cursor, 0, "they") {
        1
    } else if (word_is(cursor, 0, "that") || word_is(cursor, 0, "the"))
        && word_is(cursor, 1, "player")
    {
        2
    } else {
        return None;
    };
    (super::contraction_is(cursor, width, "can", "t") || word_is(cursor, width, "cannot"))
        .then_some(width)
}

/// `you do` / `you don't` closing a condition atom (before its comma or a
/// coordinated atom): whether the outcome is the performed one. Lexical
/// lookahead only; `you don't control ...` and `you do so` are not outcomes.
fn optional_outcome_atom(cursor: &OracleTokenCursor<'_>) -> Option<bool> {
    if !word_is(cursor, 0, "you") {
        return None;
    }
    let performed = if word_is(cursor, 1, "do") {
        true
    } else if super::contraction_is(cursor, 1, "don", "t") {
        false
    } else {
        return None;
    };
    // A bare `If you do,` after an unguarded `you may ...` sentence is the
    // outcome connector the effect-program parent reads with its producer
    // (`binding_environment.rs`); this atom claims only the forms that parent
    // does not: a disjunction (`If you do or if you control ...`) and an
    // outcome of an optional instruction a sentence conditional guards.
    match cursor.peek_ahead(2) {
        Some("or") => performed.then_some(true),
        // A guarded `If you don't` stays with the effect-program parent,
        // whose gated producer runs the declined branch where the guard
        // fails too (CR 608.2c); only `If you do` is claimed here.
        Some(",") => (performed && previous_sentence_guards_an_option(cursor)).then_some(true),
        _ => None,
    }
}

/// Whether the sentence before the current one (the cursor stands after
/// its opening `if`) is a sentence conditional whose branch grants an
/// option: `If it shares a creature type with this creature, you may reveal
/// it.` Lexical lookback only; the program lowering proves the instruction.
fn previous_sentence_guards_an_option(cursor: &OracleTokenCursor<'_>) -> bool {
    previous_guarded_option_clause(cursor).is_some()
}

/// The absolute token range `[start, end)` of the optional clause (`you may
/// put it onto the battlefield tapped`) of the sentence conditional before
/// the current sentence, the cursor standing after its opening `if`.
/// Lexical lookback only.
fn previous_guarded_option_clause(cursor: &OracleTokenCursor<'_>) -> Option<(usize, usize)> {
    let position = cursor.position();
    let period = position.checked_sub(2)?;
    let tokens = cursor.token_slice(0, period + 1);
    if tokens.get(period).is_none_or(|token| token.raw != ".") {
        return None;
    }
    let start = tokens[..period]
        .iter()
        .rposition(|token| token.raw == ".")
        .map_or(0, |index| index + 1);
    let sentence = &tokens[start..period];
    let is = |index: usize, expected: &str| {
        sentence
            .get(index)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case(expected))
    };
    let comma = sentence.iter().position(|token| token.raw == ",")?;
    (is(0, "if") && is(comma + 1, "you") && is(comma + 2, "may"))
        .then_some((start + comma + 1, period))
}

/// `you don't|didn't VERB RESTATEMENT [this way]` closing a condition atom
/// (before its comma) after a sentence conditional whose branch grants an
/// option: the width of a clause that restates that option's instruction
/// (`If it's a land card, you may put it onto the battlefield tapped. If
/// you don't put the card onto the battlefield, ...`, CR 608.2c). A bare
/// `you don't` and an unguarded option stay with their own readers, and so
/// does a restatement closed by `this way` (`If you didn't put a card onto
/// the battlefield this way,`), which counts the instruction's results.
fn guarded_restated_declined_width(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let (start, end) = previous_guarded_option_clause(cursor)?;
    let width = super::restated_declined_clause_width(cursor, 0, start, end)?;
    let counted =
        width >= 2 && word_is(cursor, width - 2, "this") && word_is(cursor, width - 1, "way");
    (!counted).then_some(width)
}

/// `it|that card wasn't cast [this way]` closing a condition (preposed or
/// postposed) after a sentence conditional whose branch offers a cast: the
/// passive restatement of that offered cast, which did not happen, declined
/// or never offered because the guard failed (CR 608.2c). `If this spell
/// was bargained, you may cast the exiled card ... . Put the exiled card
/// into your hand if it wasn't cast this way.` Lexical lookahead and
/// lookback only; the program lowering binds the guarded cast or fails.
fn guarded_uncast_restatement_width(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let subject = if word_is(cursor, 0, "it") {
        1
    } else if word_is(cursor, 0, "that") && word_is(cursor, 1, "card") {
        2
    } else {
        return None;
    };
    if !(super::contraction_is(cursor, subject, "wasn", "t")
        && word_is(cursor, subject + 1, "cast"))
    {
        return None;
    }
    let mut width = subject + 2;
    if word_is(cursor, width, "this") && word_is(cursor, width + 1, "way") {
        width += 2;
    }
    if !cursor
        .peek_ahead(width)
        .is_some_and(|raw| raw == "." || raw == ",")
    {
        return None;
    }
    let (start, _) = guarded_option_before_current_sentence(cursor)?;
    cursor
        .token_slice(start, start + 3)
        .get(2)
        .is_some_and(|token| token.raw.eq_ignore_ascii_case("cast"))
        .then_some(width)
}

/// The absolute token range `[start, end)` of the optional clause of the
/// sentence conditional before the sentence the cursor is in, wherever its
/// `if` stands in that sentence. Lexical lookback only.
fn guarded_option_before_current_sentence(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(usize, usize)> {
    let position = cursor.position();
    let tokens = cursor.token_slice(0, position);
    let period = tokens
        .get(..position.checked_sub(1)?)?
        .iter()
        .rposition(|token| token.raw == ".")?;
    let start = tokens[..period]
        .iter()
        .rposition(|token| token.raw == ".")
        .map_or(0, |index| index + 1);
    let sentence = &tokens[start..period];
    let is = |index: usize, expected: &str| {
        sentence
            .get(index)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case(expected))
    };
    let comma = sentence.iter().position(|token| token.raw == ",")?;
    (is(0, "if") && is(comma + 1, "you") && is(comma + 2, "may"))
        .then_some((start + comma + 1, period))
}

/// True at a sentence-initial `if` whose condition this child may read, or
/// at the head of a die-result row (`1-9 |`, CR 706.3).
pub(in crate::oracle::canonical) fn sentence_condition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_is(cursor, 0, "if") || super::die_result_row_starts(cursor)
}

/// Reads `if CONDITION,`. The comma is consumed here because the sequence
/// parent has already proved that this `if` opens its sentence.
pub(in crate::oracle::canonical) fn recognize_sentence_condition(
    cursor: &mut OracleTokenCursor<'_>,
    context: &SentenceConditionContext<'_>,
) -> MachineResult<SentenceConditionNode> {
    // A die-result row is the conditional instruction of its results.
    if super::die_result_row_starts(cursor) {
        return super::recognize_die_result_row(cursor);
    }
    cursor.enter("condition.sentence.if");
    cursor.consume("if")?;
    cursor.enter("condition.sentence.boolean-program");
    let condition = recognize_boolean_condition_list_before_separator(cursor, |cursor| {
        recognize_sentence_condition_atom(cursor, context)
    })?;
    cursor.enter("condition.sentence.separator");
    cursor.consume(",")?;
    cursor.enter("condition.sentence.instead");
    // `If COND, instead BODY.` (CR 608.2c): only the program parent that
    // gives the conditional its replacement form reads the medial `instead`.
    if context.effects.replacing_conditionals
        && word_is(cursor, 0, "instead")
        && !word_is(cursor, 1, "of")
    {
        cursor.consume("instead")?;
        return Ok(condition);
    }
    cursor.require(
        !word_is(cursor, 0, "instead"),
        "a conditional sentence that does not replace an earlier instruction with `instead`",
    )?;
    Ok(condition)
}

/// Reads a postposed `if CONDITION` (`Draw a card if you control a
/// Wizard.`, #11 Branch): the same condition as the preposed form, without
/// its comma; the sequence parent owns the sentence end and the gated range.
pub(in crate::oracle::canonical) fn recognize_postposed_sentence_condition(
    cursor: &mut OracleTokenCursor<'_>,
    context: &SentenceConditionContext<'_>,
) -> MachineResult<SentenceConditionNode> {
    cursor.enter("condition.sentence.postposed-if");
    cursor.consume("if")?;
    cursor.enter("condition.sentence.boolean-program");
    recognize_boolean_condition_list_before_separator(cursor, |cursor| {
        recognize_sentence_condition_atom(cursor, context)
    })
}

/// One atom at an effect-program position (every family).
pub(in crate::oracle::canonical) fn recognize_sentence_condition_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &SentenceConditionContext<'_>,
) -> MachineResult<ConditionAtom> {
    // A restated introducer of a coordinated atom is read by the shared
    // atom reader (`restated_introducer_follows_connective`).
    recognize_condition_atom(
        cursor,
        &ConditionContext::program(ConditionScope::Program, context),
    )
}

/// The one atom grammar of the condition language. The atom is read subject
/// first; the parent's scope is checked on the typed result.
pub(in crate::oracle::canonical) fn recognize_condition_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionAtom> {
    // A coordinated atom may restate its parent's introducer right after
    // the connective (`If you do or if you control another Dinosaur`,
    // `Activate only if this land entered this turn or if you control a
    // basic land`): the parent read the first `if`; every parent's Boolean
    // list reads the restated one the same way.
    if restated_introducer_follows_connective(cursor) {
        cursor.enter("condition.restated-if");
        cursor.consume("if")?;
    }
    cursor.enter(context.atom_kind_state());
    // The source's name links are those of the ability: a parent that
    // supplied none (an activation restriction, a cost condition) reads the
    // links the ability's parent installed on the cursor, so `Activate only
    // if NAME is attacking` names the source like `this creature` does. A
    // parent's own links always win; nothing is installed for another card.
    let installed_names;
    let mut with_installed_names = *context;
    let context = if context.name_links.is_empty() && !cursor.source_names().is_empty() {
        installed_names = cursor.source_names().to_vec();
        with_installed_names.name_links = &installed_names;
        &with_installed_names
    } else {
        context
    };
    let atom = read_condition_atom(cursor, context)?;
    cursor.enter("condition.allow-list");
    cursor.require(context.scope.allows_atom(&atom), context.scope.refusal())?;
    Ok(atom)
}

/// `if` right after the `and` / `or` connective of a Boolean condition list:
/// the restated introducer of a coordinated atom. An `if` anywhere else is
/// not an atom's word and stays unread. Lexical lookbehind only.
fn restated_introducer_follows_connective(cursor: &OracleTokenCursor<'_>) -> bool {
    let position = cursor.position();
    word_is(cursor, 0, "if")
        && position > 0
        && cursor
            .token_slice(position - 1, position)
            .first()
            .is_some_and(|token| {
                token.raw.eq_ignore_ascii_case("or") || token.raw.eq_ignore_ascii_case("and")
            })
}

fn read_condition_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionAtom> {
    // Compare: the payment record of the ability's own source (`it was
    // kicked twice`, `it was kicked with its {R} kicker`, `its squad cost
    // was paid`, CR 702.33e-f, 702.157a); a plain `was kicked` stays a cast
    // fact, and `its KEYWORD cost` of an alternative cost a cast choice.
    if super::cast_payment_condition_starts(cursor) {
        return super::recognize_cast_payment_condition(cursor);
    }
    // Compare: the tokens an earlier step's creation created (`If you didn't
    // create a token this way`), which the program inherits as its object
    // set (`inherit_created_tokens`, CR 111.1, 608.2c). Read before the
    // controller's history, whose `you didn't VERB` reads another record.
    if super::created_tokens_condition_starts(cursor) {
        let produced = context
            .program
            .is_some_and(|program| program.effects.frame.inherited_created_tokens.is_some());
        return super::recognize_created_tokens_condition_atom(cursor, produced);
    }
    // Compare: the excess damage an earlier damage action of the program
    // dealt (`If excess damage was dealt this way`, CR 120.4a).
    if super::excess_damage_condition_starts(cursor) {
        return super::recognize_excess_damage_condition_atom(cursor);
    }
    if super::opposing_fighter_excess_condition_starts(cursor) {
        return super::recognize_opposing_fighter_excess_condition_atom(cursor);
    }
    // Compare: the players an earlier damage action of the program dealt
    // damage to (`If a player is dealt damage this way`, CR 120.3).
    if super::damaged_player_condition_starts(cursor) {
        return super::recognize_damaged_player_condition_atom(cursor);
    }
    // Compare: the permanents whose ability an earlier counter action of
    // the program countered (`If a permanent's ability is countered this
    // way`, CR 113.7, 701.6a).
    if super::countered_permanent_ability_condition_starts(cursor) {
        return super::recognize_countered_permanent_ability_condition_atom(cursor);
    }
    // Compare over the cards the source's linked abilities exiled: `a card
    // is exiled with this land`, `three or more cards have been exiled with
    // this artifact` (CR 607.2a).
    if super::linked_exile_presence_starts(cursor) {
        return super::recognize_linked_exile_presence_atom(cursor);
    }
    // EventHistory in the passive voice: `4 or more damage was dealt to it
    // this turn`, `a +1/+1 counter was put on a permanent under your control
    // this turn` (`passive_event_history.rs`).
    if super::passive_event_history_starts(cursor) {
        return super::recognize_passive_event_history_atom(cursor, context);
    }
    // Compare over the resolving ability's own record: `this is the third
    // time this ability has resolved this turn`, `this ability has been
    // activated four or more times this turn` (`ability_history.rs`).
    if super::ability_history_condition_starts(cursor) {
        return super::recognize_ability_history_condition(cursor);
    }
    // Compare over the latest random or contested outcome: `you win the
    // flip`, `it comes up heads`, `you roll a 6`, `you win` (a clash).
    if let Some(atom) = super::try_recognize_random_outcome_condition(cursor, context.scope)? {
        return Ok(atom);
    }
    // Compare over the program's vote tally: `grace gets more votes`, `the
    // vote is tied` (CR 701.38a, `choice_procedure.rs`).
    if let Some(atom) = super::try_recognize_vote_condition(cursor, context.scope)? {
        return Ok(atom);
    }
    // CastFact, negated: `you didn't cast it from your hand` (CR 601.2a).
    // Read before the player's history, whose `you didn't cast a spell`
    // counts spells instead of reading one object's cast record.
    if negated_controller_cast_width(cursor, context).is_some() {
        return recognize_controller_cast_source_atom(cursor, context);
    }
    if let Some(atom) = super::try_recognize_history_static_atom(cursor, context)? {
        return Ok(atom);
    }
    // CastChoice: `you revealed a Dragon card or controlled a Dragon as you
    // cast this spell`, facts fixed as the spell became cast.
    if let Some(atom) = try_recognize_as_cast_atom(cursor)? {
        return Ok(atom);
    }
    // CastChoice: `a Dragon was beheld`, the spell's optional behold cost.
    if let Some(copula) = beheld_copula_offset(cursor) {
        return recognize_beheld_atom(cursor, copula);
    }
    // ObjectControl: `you controlled it`, `you don't control that creature`.
    if let Some((width, negated)) = object_control_verb(cursor) {
        return recognize_object_control_atom(cursor, context, width, negated);
    }
    // ActionOutcome: `you can't`, `you don't`; `the player can't`, `they
    // can't` restate the performer of the previous instruction (CR 609.3).
    if let Some(subject_width) = impossible_outcome_subject_width(cursor) {
        cursor.enter("condition.action-outcome.previous-action");
        for _ in 0..subject_width {
            consume_current(cursor)?;
        }
        consume_current(cursor)?;
        return Ok(ConditionAtom::ActionOutcome(
            ActionOutcomeNode::PreviousActionImpossible,
        ));
    }
    // `you don't control QUERY` is the negated control proposition, the
    // absence count of the shared controlled-permanent query, not a denied
    // payment.
    if word_is(cursor, 0, "you")
        && super::contraction_is(cursor, 1, "don", "t")
        && word_is(cursor, 2, "control")
    {
        return recognize_controlled_quantity_atom(cursor);
    }
    // ActionOutcome of the program's previous optional instruction (`If you
    // do`, `If you don't`, CR 608.2c) when the parent bound no optional
    // payment: the program lowering resolves the instruction, and fails
    // explicitly when the previous instruction is not an optional one.
    if context.payment.is_none()
        && context.program.is_some()
        && let Some(performed) = optional_outcome_atom(cursor)
    {
        cursor.enter("condition.action-outcome.optional-instruction");
        cursor.consume("you")?;
        consume_current(cursor)?;
        return Ok(ConditionAtom::ActionOutcome(
            ActionOutcomeNode::OptionalInstruction { performed },
        ));
    }
    // ActionOutcome restated by its instruction after a guarded option (`If
    // it's a land card, you may put it onto the battlefield tapped. If you
    // don't put the card onto the battlefield, ...`): the instruction did
    // not happen, declined or never offered (CR 608.2c). The program
    // lowering binds the guarded option or fails.
    if context.payment.is_none()
        && context.program.is_some()
        && let Some(width) = guarded_restated_declined_width(cursor)
            .or_else(|| guarded_uncast_restatement_width(cursor))
    {
        cursor.enter("condition.action-outcome.restated-declined");
        for _ in 0..width {
            consume_current(cursor)?;
        }
        return Ok(ConditionAtom::ActionOutcome(
            ActionOutcomeNode::RestatedDeclinedInstruction,
        ));
    }
    if word_is(cursor, 0, "you") && super::contraction_is(cursor, 1, "don", "t") {
        cursor.enter("condition.action-outcome.payment-omitted");
        let payment = cursor.require_value(
            context.payment,
            "an optional payment bound by the parent that `you don't` denies",
        )?;
        cursor.consume("you")?;
        consume_current(cursor)?;
        return Ok(ConditionAtom::ActionOutcome(
            ActionOutcomeNode::CostNotPaid { payment },
        ));
    }
    // A conjunct whose `you control` the preceding conjunct stated (`if you
    // control an artifact and an enchantment`).
    if super::elided_controlled_presence_starts(cursor) {
        return super::recognize_elided_controlled_presence_atom(cursor);
    }
    // Compare / PlayerDesignation: `you're the monarch`, `an opponent is
    // poisoned`, `you weren't the starting player`.
    if let Some(atom) = try_recognize_player_copula_atom(cursor)? {
        return Ok(atom);
    }
    // PlayerDesignation in its verb form: `you didn't go first this game`.
    if let Some(atom) = try_recognize_went_first_atom(cursor)? {
        return Ok(atom);
    }
    // EventHistory read by the shared past life clause.
    if let Some(atom) = super::try_recognize_life_history_atom(cursor)? {
        return Ok(atom);
    }
    // Compare: two controlled-permanent counts of different players.
    if super::opponent_count_comparison_starts(cursor) {
        return super::recognize_opponent_count_comparison_atom(cursor);
    }
    // Compare: the controller's permanents.
    if word_is(cursor, 0, "you") && word_is(cursor, 1, "control") {
        return recognize_controlled_permanents_atom(cursor);
    }
    // Compare: one measure of two players (`an opponent has more cards in
    // hand than you`, `you have more life than each opponent`).
    if super::player_comparative_starts(cursor) {
        return super::recognize_player_comparative_atom(cursor);
    }
    // Compare: the state of the player the binding environment names.
    if super::condition_player_reference_starts(cursor)
        && (word_is(cursor, 2, "controls")
            || word_is(cursor, 2, "has")
            || super::past_cast_verb_at(cursor, 2).is_some())
    {
        return recognize_bound_player_state_atom(cursor);
    }
    // Compare: one player's measure against every other player's (`a
    // player has more life than each other player`).
    if super::extremum_comparative_condition_starts(cursor) {
        return super::recognize_extremum_comparative_condition(cursor);
    }
    // Compare: a player population's state.
    if super::collective_opponents_condition_starts(cursor) {
        return super::recognize_collective_opponents_condition(cursor).map(player_state_atom);
    }
    if super::quantified_player_condition_starts(cursor) {
        return super::recognize_quantified_player_condition(cursor).map(player_state_atom);
    }
    // CastFact: `you cast it`, `you cast this spell from your hand`.
    if word_is(cursor, 0, "you")
        && word_is(cursor, 1, "cast")
        && cast_object_follows(cursor, context)
    {
        return recognize_controller_cast_source_atom(cursor, context);
    }
    // CastFact: `{R} was spent to cast this spell`, `at least three red mana
    // was spent to cast it`, `no mana was spent to cast that spell`.
    if mana_spent_atom_starts(cursor) {
        return recognize_mana_spent_atom(cursor, context);
    }
    // Compare: the objects an earlier action affected, restated in the
    // active voice by its performer (`you discard a creature card this way`).
    if super::active_action_result_condition_starts(cursor) {
        return super::recognize_active_action_result_condition_atom(cursor);
    }
    // ActionOutcome: the performance of an earlier instruction restated by
    // its performer (`you search your library this way`, CR 608.2c).
    if super::performed_action_condition_starts(cursor) {
        return super::recognize_performed_action_condition_atom(cursor);
    }
    // EventHistory with a player actor: `an opponent searched their library
    // this turn`, `a player cast two or more spells last turn`.
    if super::actor_event_history_starts(cursor) {
        return super::recognize_actor_event_history_atom(cursor);
    }
    // Compare / PlayerDesignation with the controller as subject.
    if super::contraction_is(cursor, 0, "you", "ve")
        || (word_is(cursor, 0, "you")
            && (word_is(cursor, 1, "have") || super::contraction_is(cursor, 1, "haven", "t")))
    {
        return super::recognize_controller_history_atom(cursor);
    }
    // Compare: the objects an earlier action affected (`a land card was
    // milled this way`).
    if super::action_result_condition_starts(cursor) {
        return super::recognize_action_result_condition_atom(cursor);
    }
    // EventHistory with an object quantity: `a creature died this turn`, `no
    // spells were cast last turn`.
    if super::object_event_history_starts(cursor) {
        return super::recognize_object_event_history_atom(cursor);
    }
    // Compare: a universal over a battlefield query (`all lands on the
    // battlefield are Islands`, `all nonland permanents you control are
    // white`): no member of the query fails the predicate.
    if let Some(atom) = try_recognize_universal_quantity_atom(cursor)? {
        return Ok(atom);
    }
    // Compare: an object quantity where it is now (`no creatures are on the
    // battlefield`, `a Warrior card is in your graveyard`, `three or more
    // creatures are attacking`).
    if super::located_quantity_atom_starts(cursor) {
        return super::recognize_located_quantity_atom(cursor);
    }
    // Compare: an object quantity in a state of the shared query (`a
    // creature is attacking you`, `two or more creatures are blocking it`,
    // `a creature has a -1/-1 counter on it`).
    if super::quantified_state_atom_starts(cursor) {
        return super::recognize_quantified_state_atom(cursor, context);
    }
    // ObjectSatisfies: `there are no KIND counters on OBJECT` (CR 122.1).
    if existential_counter_follows(cursor) {
        return recognize_existential_counter_atom(cursor, context)
            .map(ConditionAtom::ObjectSatisfies);
    }
    // Compare: `creatures you control have total power N or greater` (sum).
    if super::collection_total_atom_starts(cursor) {
        return super::recognize_collection_total_atom(cursor);
    }
    // Compare: `there are N or more MEASURE among COLLECTION` (distinct values).
    if super::distinct_measure_atom_starts(cursor) {
        return super::recognize_distinct_measure_atom(cursor);
    }
    // Compare: `there are N or more OBJECTS on the battlefield`.
    if super::existential_battlefield_count_starts(cursor) {
        return super::recognize_existential_battlefield_count_atom(cursor);
    }
    // Compare: `there are N or more CARDS in your graveyard`.
    if word_is(cursor, 0, "there") || super::contraction_is(cursor, 0, "there", "s") {
        return super::recognize_graveyard_count_atom(cursor);
    }
    // Compare: `X is N or more`, `that creature's power is greater than ...`.
    if word_is(cursor, 0, "x") && word_is(cursor, 1, "is") {
        return recognize_numeric_comparison_atom(cursor);
    }
    if object_property_operand_starts(cursor) {
        return recognize_numeric_relation_atom(cursor);
    }
    // Compare: `the card's mana value is 1 or less` (a definite genitive).
    if definite_genitive_property_starts(cursor) {
        return recognize_definite_genitive_relation_atom(cursor, context);
    }
    // TurnOwnership of another player: `it's not their turn`.
    if player_turn_parts(cursor).is_some() {
        return recognize_player_turn_atom(cursor, context);
    }
    // TurnOwnership.
    if super::contraction_is(cursor, 0, "it", "s")
        && (word_is(cursor, 1, "your") || (word_is(cursor, 1, "not") && word_is(cursor, 2, "your")))
    {
        return recognize_controller_turn_proposition(cursor).map(ConditionAtom::TurnOwnership);
    }
    // ObjectSatisfies with the attached permanent as subject (`equipped
    // creature is a Human`, `enchanted creature is red`).
    if super::attached_object_reference_starts(cursor) {
        return recognize_attached_object_atom(cursor, context).map(ConditionAtom::ObjectSatisfies);
    }
    // ObjectSatisfies / CastFact with the source as subject. A gendered
    // pronoun (`he's`, `her power`) is a referenced-object subject below,
    // never an unresolved source name.
    if gendered_pronoun_width(cursor).is_none()
        && source_reference_starts_at(
            cursor.position(),
            cursor.peek(),
            context.name_links,
            context.name_failure,
        )
    {
        return recognize_source_condition_atom(cursor, context);
    }
    // ObjectSatisfies with an object an action or a cost VERBed as subject
    // (`the sacrificed creature was legendary`, `the discarded card was
    // multicolored`, `the exiled card is a God card`).
    if participle_subject_starts(cursor) {
        cursor.enter("condition.sentence.object.subject");
        let object = recognize_participle_subject(cursor, context)?;
        let phrase = recognize_object_verb_phrase(cursor, false)?;
        return finish_object_verb_phrase(cursor, context, object, phrase);
    }
    // ObjectSatisfies with a definite description as subject (`the
    // creature you control`, `the chosen creature`, `the creature`): the one
    // declared target or role the shared resolvers name (CR 608.2c).
    if let Some(atom) = try_recognize_definite_subject_atom(cursor, context)? {
        return Ok(atom);
    }
    // An elided predicate (`If it doesn't, scry 1.`): the object predicate
    // of the preceding sentence's condition, restated for the same object.
    if let Some((width, negated)) = elliptical_object_predicate_at(cursor) {
        return recognize_elliptical_object_atom(cursor, context, width, negated);
    }
    // CastFact / CastChoice of the ability's own source named by `it`: `it
    // was kicked`, `it escaped`, `it's bargained`, `it wasn't kicked` (CR
    // 702.33d, 702.138c, 702.166b). Only a spell or the permanent it became
    // has such a record.
    if pronoun_cast_record_starts(cursor) {
        return recognize_pronoun_cast_record(cursor, context);
    }
    // ObjectSatisfies with a referenced object as subject. The
    // demonstrative `that's` restates the same antecedent as `it's` (`If
    // that's another creature`, CR 702.165a).
    if super::contraction_is(cursor, 0, "it", "s")
        || super::contraction_is(cursor, 0, "that", "s")
        || word_is(cursor, 0, "it")
        || word_is(cursor, 0, "its")
        || word_is(cursor, 0, "that")
        || gendered_pronoun_width(cursor).is_some()
    {
        return recognize_referenced_object_atom(cursor, context);
    }
    // Compare: a numeric subject of the shared definition grammar (`your
    // devotion to white is less than five`, `your life total is 5 or less`).
    if let Some(atom) = try_numeric_subject_comparison(cursor)? {
        return Ok(atom);
    }
    Err(cursor.fail(
        "a supported condition: a player's state or history, a count comparison, an object's state, turn ownership, a cast fact of this spell, or the outcome of an earlier action",
    ))
}

/// `EXPRESSION is COMPARISON`, where EXPRESSION is any operand of the
/// shared numeric definition grammar. The subject is read transactionally:
/// only an expression followed by `is|was` commits this reader.
fn try_numeric_subject_comparison(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<ConditionAtom>> {
    let mut trial = cursor.clone();
    let Ok(left) = recognize_variable_definition_expression(&mut trial) else {
        return Ok(None);
    };
    if !(word_is(&trial, 0, "is") || word_is(&trial, 0, "was")) {
        return Ok(None);
    }
    *cursor = trial;
    cursor.enter("condition.numeric-subject.copula");
    consume_current(cursor)?;
    let (operator, right, halved) = recognize_comparison_tail(cursor)?;
    // `L OP half R` is `2 * L OP R`: the comparison needs no rounding.
    let left = if halved {
        NumericExpression::multiply(NumericExpression::from(2), left)
    } else {
        left
    };
    Ok(Some(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Expression(left),
        operator,
        right,
    })))
}

/// After the copula: `less than [or equal to] R`, `greater than [or equal
/// to] R`, `equal to R`, a threshold (`5 or less`, `at least 10`, `exactly
/// 20`) or a bare number. R is a number or an expression of the shared
/// definition grammar, optionally `half R` (returned as `true`).
fn recognize_comparison_tail(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(NumericComparisonOperator, ConditionNumber, bool)> {
    cursor.enter("condition.numeric-subject.operator");
    let relation = if word_is(cursor, 0, "less") && word_is(cursor, 1, "than") {
        Some(if word_is(cursor, 2, "or") {
            NumericComparisonOperator::LessThanOrEqual
        } else {
            NumericComparisonOperator::LessThan
        })
    } else if word_is(cursor, 0, "greater") && word_is(cursor, 1, "than") {
        Some(if word_is(cursor, 2, "or") {
            NumericComparisonOperator::GreaterThanOrEqual
        } else {
            NumericComparisonOperator::GreaterThan
        })
    } else if word_is(cursor, 0, "equal") && word_is(cursor, 1, "to") {
        Some(NumericComparisonOperator::Equal)
    } else {
        None
    };
    if let Some(operator) = relation {
        consume_current(cursor)?;
        consume_current(cursor)?;
        if matches!(
            operator,
            NumericComparisonOperator::LessThanOrEqual
                | NumericComparisonOperator::GreaterThanOrEqual
        ) {
            cursor.consume_phrase(&["or", "equal", "to"])?;
        }
        cursor.enter("condition.numeric-subject.right");
        let halved = word_is(cursor, 0, "half");
        if halved {
            cursor.consume("half")?;
        }
        let number = cursor
            .peek()
            .and_then(|raw| raw.parse::<i64>().ok().or_else(|| parse_number_word(raw)))
            .filter(|_| !word_is(cursor, 0, "a") && !word_is(cursor, 0, "an"));
        let right = match number {
            Some(value) if !halved => {
                consume_current(cursor)?;
                ConditionNumber::Integer(value)
            }
            _ => {
                let right = recognize_variable_definition_expression(cursor)?;
                // `greater than A or B` (CR 702.191a): one coordinated
                // operand, read by the shared comparison tail.
                ConditionNumber::Expression(if halved {
                    right
                } else {
                    super::coordinated_strict_comparison_operand(cursor, operator, right)
                })
            }
        };
        return Ok((operator, right, halved));
    }
    let bare = cursor
        .peek()
        .and_then(|raw| raw.parse::<i64>().ok().or_else(|| parse_number_word(raw)))
        .filter(|_| !word_is(cursor, 1, "or"));
    if let Some(value) = bare {
        consume_current(cursor)?;
        return Ok((
            NumericComparisonOperator::Equal,
            ConditionNumber::Integer(value),
            false,
        ));
    }
    // The quantifier `no` counts objects; a number compared with `0 or
    // less` is an ordinary upper bound (a power can be negative).
    cursor.require(
        !word_is(cursor, 0, "no"),
        "a numeric threshold rather than `no`",
    )?;
    let threshold = recognize_count_threshold(cursor, false)?;
    let (operator, value) = threshold_comparison(threshold);
    Ok((operator, ConditionNumber::Integer(value), false))
}

/// `you control a|an|another PERMANENT` (at least one) or `you control N or
/// more|fewer [other] PERMANENTS`: one comparison over the controller's
/// permanents, shared by every condition parent.
pub(in crate::oracle::canonical) fn recognize_controlled_permanents_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.controlled-permanents.kind");
    // `you control the creature with the greatest power or tied for ...`.
    if super::superlative_holder_starts(cursor) {
        return super::recognize_superlative_holder_atom(cursor);
    }
    // `you control no QUERY` / `you control exactly N QUERY`: the absence or
    // exact count read by the shared threshold (CR 109.4 control).
    if word_is(cursor, 2, "no") || word_is(cursor, 2, "exactly") {
        return recognize_controlled_quantity_atom(cursor);
    }
    let presence = cursor.peek_ahead(2).is_some_and(|word| {
        word.eq_ignore_ascii_case("a")
            || word.eq_ignore_ascii_case("an")
            || word.eq_ignore_ascii_case("another")
    });
    let query = if presence {
        recognize_controlled_permanent_presence_query(cursor)?
    } else {
        recognize_controlled_permanent_count_query(cursor)?
    };
    Ok(query.into_atom())
}

/// `you control THRESHOLD [other] QUERY` with a quantifier the fixed count
/// query does not read (`no`, `exactly N`), or its negation `you don't
/// control a|another QUERY`: the controller's count of the shared permanent
/// query compared with the shared threshold.
fn recognize_controlled_quantity_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.controlled-permanents.quantity.subject");
    cursor.consume("you")?;
    let negated = super::contraction_is(cursor, 0, "don", "t");
    if negated {
        consume_current(cursor)?;
    }
    cursor.consume("control")?;
    cursor.enter("condition.controlled-permanents.quantity.threshold");
    // `you don't control a|an|another QUERY` (CR 109.4): no permanent of the
    // query; `another` is the query's source exclusion.
    let mut another = false;
    let threshold = if negated {
        if word_is(cursor, 0, "a") || word_is(cursor, 0, "an") {
            consume_current(cursor)?;
        } else if word_is(cursor, 0, "another") {
            consume_current(cursor)?;
            another = true;
        } else {
            // `you don't control two or more QUERY` negates a count
            // threshold (fewer than two), not the absence of the query.
            let counted = cursor.peek().is_some_and(|raw| {
                ["exactly", "at", "no"]
                    .iter()
                    .any(|word| raw.eq_ignore_ascii_case(word))
                    || raw.parse::<i64>().is_ok()
                    || parse_number_word(raw).is_some()
            });
            cursor.require(
                !counted,
                "an absence (`a`, `an`, `another`) after `you don't control`, not a negated count",
            )?;
        }
        CountThreshold {
            operator: ThresholdOperator::AtMost,
            value: 0,
        }
    } else {
        recognize_count_threshold(cursor, false)?
    };
    cursor.enter("condition.controlled-permanents.quantity.query");
    let mut query = super::recognize_query_excluding_source(cursor, recognize_object_query)?;
    cursor.require(
        !(another && query.exclude_source),
        "one source exclusion for one object query",
    )?;
    query.exclude_source |= another;
    cursor.require(
        query.controller.is_none(),
        "an unscoped permanent selector after `you control`",
    )?;
    let exclude_source = query.exclude_source;
    let controlled = ObjectQueryNode {
        controller: Some(ObjectControllerScope::AbilityController),
        ..query
    };
    cursor.require(
        controlled.denotes_battlefield_permanents(),
        "a selector that establishes the permanent domain",
    )?;
    Ok(ConditionAtom::Compare(ConditionComparison::measured(
        ConditionPlayerSubject::Controller,
        PlayerStateMeasure::ControlledPermanents {
            predicate: controlled.predicate,
            exclude_source,
        },
        threshold,
    )))
}

/// `that player controls|has ...`: a player-state proposition whose subject
/// is resolved by the one binding-environment resolver (`recognize_that_player`).
/// Only the player the triggering event records has a condition lowering; a
/// player declared by the program is refused instead of being re-read.
fn recognize_bound_player_state_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.bound-player.subject");
    let subject = super::recognize_condition_player_subject(cursor)?;
    cursor.enter("condition.bound-player.verb");
    // `that player didn't cast a spell this turn`: the simple past of the
    // player's cast history (CR 601.2i).
    if super::past_cast_verb_at(cursor, 0).is_some() {
        let proposition = super::recognize_past_cast_proposition(cursor)?;
        return Ok(player_state_atom(PlayerStateConditionNode {
            subject,
            proposition,
        }));
    }
    if word_is(cursor, 0, "has") {
        cursor.consume("has")?;
        let proposition = recognize_player_possession_proposition(cursor, subject)?;
        return Ok(player_state_atom(PlayerStateConditionNode {
            subject,
            proposition,
        }));
    }
    cursor.consume("controls")?;
    if word_is(cursor, 0, "more") || word_is(cursor, 0, "fewer") {
        // `that player controls more QUERY than you`: two counts of one
        // query, the bound player's and the controller's.
        cursor.enter("condition.bound-player.comparative");
        let more = word_is(cursor, 0, "more");
        consume_current(cursor)?;
        let query = recognize_object_query(cursor)?;
        cursor.require(
            query.controller.is_none(),
            "a permanent query without its own controller relation",
        )?;
        cursor.require(
            query.predicate.supports_domain(ObjectKind::Permanent),
            "a predicate valid for a battlefield permanent",
        )?;
        cursor.enter("condition.bound-player.comparative.than");
        cursor.consume("than")?;
        let measure = PlayerStateMeasure::ControlledPermanents {
            predicate: query.predicate,
            exclude_source: false,
        };
        return Ok(ConditionAtom::Compare(super::recognize_comparison_against(
            cursor, subject, more, measure,
        )?));
    }
    let proposition = recognize_controlled_permanents_proposition(cursor)?;
    Ok(player_state_atom(PlayerStateConditionNode {
        subject,
        proposition,
    }))
}

/// A player-state proposition is a comparison over a measure of its subject.
pub(in crate::oracle::canonical) fn player_state_atom(
    node: PlayerStateConditionNode,
) -> ConditionAtom {
    ConditionAtom::Compare(ConditionComparison::measured(
        node.subject,
        node.proposition.measure,
        node.proposition.threshold,
    ))
}

/// After `you cast`: a pronoun or a reference to the ability's own source
/// (a cast fact), rather than a counted spell query (an event history).
fn cast_object_follows(cursor: &OracleTokenCursor<'_>, context: &ConditionContext<'_>) -> bool {
    cast_object_follows_at(cursor, 2, context)
}

/// The cast object (a pronoun or the source's own reference) `offset`
/// tokens ahead. Lexical lookahead only.
fn cast_object_follows_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
    context: &ConditionContext<'_>,
) -> bool {
    ["it", "him", "her", "them"]
        .iter()
        .any(|pronoun| word_is(cursor, offset, pronoun))
        || source_reference_starts_at(
            cursor.position() + offset,
            cursor.peek_ahead(offset),
            context.name_links,
            context.name_failure,
        )
}

/// The width of the negating auxiliary of `you didn't cast` / `you did not
/// cast` after `you`, when a cast object follows the verb (CR 601.2a): the
/// negated cast record of the ability's own source. Lexical lookahead only.
fn negated_controller_cast_width(
    cursor: &OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> Option<usize> {
    if !word_is(cursor, 0, "you") {
        return None;
    }
    let width = if contraction_is(cursor, 1, "didn", "t") {
        1
    } else if word_is(cursor, 1, "did") && word_is(cursor, 2, "not") {
        2
    } else {
        return None;
    };
    (word_is(cursor, 1 + width, "cast") && cast_object_follows_at(cursor, 2 + width, context))
        .then_some(width)
}

/// A genitive property operand starts here: `that NOUN's power` (the binding
/// environment's object) or `this NOUN's power` (the source).
fn object_property_operand_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    super::bound_object_property_starts(cursor)
        || (word_is(cursor, 0, "this")
            && cursor
                .token_slice(cursor.position() + 1, cursor.position() + 2)
                .first()
                .is_some_and(|token| token.token_type == "possessiveTypeWord")
            && (word_is(cursor, 2, "power") || word_is(cursor, 2, "toughness")))
}

/// `EXPRESSION is|was COMPARISON` with a genitive property subject (`that
/// creature's power is 2 or less`, `that spell's mana value was 3 or less`,
/// `this creature's power is greater than X`): the right side is the shared
/// comparison tail (a relation before an expression, a threshold or a
/// number), the same one every numeric subject reads.
fn recognize_numeric_relation_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.sentence.relation.left");
    let left = recognize_numeric_expression(cursor, None)?;
    recognize_numeric_relation_tail(cursor, left)
}

/// Lexical lookahead for the definite genitive `the NOUN's power|toughness|
/// mana value` (`the card's mana value`, `the creature's power`): a
/// registered nominal in the possessive after `the`. The participle form
/// `the exiled card's ...` is the bound-object property's.
fn definite_genitive_property_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_is(cursor, 0, "the")
        && cursor
            .token_slice(cursor.position() + 1, cursor.position() + 2)
            .first()
            .is_some_and(|token| {
                token.token_type == "possessiveTypeWord"
                    && super::possessive_nominal(&token.raw).is_some()
            })
        && (word_is(cursor, 2, "power")
            || word_is(cursor, 2, "toughness")
            || (word_is(cursor, 2, "mana") && word_is(cursor, 3, "value")))
}

/// `the card's mana value is 1 or less`, `the creature's power is 4 or
/// greater` (CR 608.2c, 608.2h): the definite description names the one
/// antecedent of its nominal in the program's scope, exactly as `that
/// NOUN's` does, through the shared condition-antecedent resolver; its
/// property is the shared bound-object read and the comparison is the
/// shared relation tail. Outside a program, or without an antecedent of
/// that nominal, the description is a committed diagnostic.
fn recognize_definite_genitive_relation_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.sentence.definite-genitive.reference");
    let program = cursor.require_value(
        context.program,
        "an effect program whose proven antecedent the definite description names",
    )?;
    let environment = condition_binding_environment(cursor, program.effects);
    cursor.consume("the")?;
    let possessive = cursor.consume_type("possessiveTypeWord")?;
    let nominal = super::possessive_nominal(&possessive.raw)
        .ok_or_else(|| cursor.fail("a registered card type or object domain nominal"))?;
    cursor.enter("condition.sentence.definite-genitive.property");
    let property = recognize_selector_numeric_property(cursor)?;
    // `the card's mana value` after a card action (`Exile that card. If the
    // card's mana value is 1 or less, ...`): the card the program's card
    // scope names, exactly as `that card` does (CR 400.7, 608.2c).
    if nominal == TargetNominal::Domain(ObjectKind::Card)
        && (program.card_focus || program.card_target.is_some())
    {
        let object = resolve_card_anaphor(cursor, context)?;
        cursor.enter("condition.sentence.object.copula");
        cursor.require(
            word_is(cursor, 0, "is") || word_is(cursor, 0, "was"),
            "`is` or `was` after the possessed property",
        )?;
        consume_current(cursor)?;
        cursor.enter("condition.sentence.object.comparison");
        let predicate = recognize_admitted_property_comparison_tail(
            cursor,
            property,
            object_condition_admission(context),
        )?;
        return finish_referenced_object(cursor, context, object, predicate)
            .map(ConditionAtom::ObjectSatisfies);
    }
    cursor.enter("condition.sentence.definite-genitive.antecedent");
    let reference = resolve_condition_antecedent(&environment, &[nominal])
        .map_err(|expected| cursor.fail(expected))?;
    // An event's observed object is read only where the runtime records it.
    if let PermanentEffectReference::Observed(observed) = reference {
        cursor.require(
            matches!(
                observed,
                TypedObservedEventObject::EventPermanent
                    | TypedObservedEventObject::EnteringPermanent
                    | TypedObservedEventObject::MovedOntoBattlefield
                    | TypedObservedEventObject::CombatCounterpart
            ),
            "a preceding target or an event object with this nominal",
        )?;
    }
    let left = bound_object_numeric_property(reference, property, nominal.as_predicate())
        .map_err(|expected| cursor.fail(expected))?;
    recognize_numeric_relation_tail(cursor, left)
}

/// `is|was COMPARISON` after a numeric left operand of a relation atom.
fn recognize_numeric_relation_tail(
    cursor: &mut OracleTokenCursor<'_>,
    left: NumericExpression,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.sentence.relation.copula");
    cursor.require(
        word_is(cursor, 0, "is") || word_is(cursor, 0, "was"),
        "`is` or `was` after the compared property",
    )?;
    consume_current(cursor)?;
    cursor.enter("condition.sentence.relation.operator");
    // A strict relation or `equal to` before an operand of the shared
    // numeric expression grammar (`greater than each other creature's
    // power`); every other comparison is the shared tail.
    let strict = (if word_is(cursor, 0, "greater") && word_is(cursor, 1, "than") {
        Some(NumericComparisonOperator::GreaterThan)
    } else if word_is(cursor, 0, "less") && word_is(cursor, 1, "than") {
        Some(NumericComparisonOperator::LessThan)
    } else if word_is(cursor, 0, "equal") && word_is(cursor, 1, "to") {
        Some(NumericComparisonOperator::Equal)
    } else {
        None
    })
    .filter(|_| !word_is(cursor, 2, "or") && !word_is(cursor, 2, "half"));
    if let Some(operator) = strict {
        consume_current(cursor)?;
        consume_current(cursor)?;
        cursor.enter("condition.sentence.relation.right");
        let right = recognize_numeric_expression(cursor, None)?;
        // `greater than A or B` (CR 702.191a): one coordinated operand.
        let right = super::coordinated_strict_comparison_operand(cursor, operator, right);
        return Ok(ConditionAtom::Compare(ConditionComparison {
            subject: ConditionPlayerSubject::Controller,
            left: ConditionNumber::Expression(left),
            operator,
            right: ConditionNumber::Expression(right),
        }));
    }
    let (operator, right, halved) = recognize_comparison_tail(cursor)?;
    // `L OP half R` is `2 * L OP R`: the comparison needs no rounding.
    let left = if halved {
        NumericExpression::multiply(NumericExpression::from(2), left)
    } else {
        left
    };
    Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Expression(left),
        operator,
        right,
    }))
}

/// `greater than|less than or equal to N`, or a `greater than|less than|equal
/// to` comparison whose operand is not a literal number. Lexical lookahead.
fn comparison_with_amount_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let relation = (word_is(cursor, 0, "greater") || word_is(cursor, 0, "less"))
        && word_is(cursor, 1, "than")
        || word_is(cursor, 0, "equal") && word_is(cursor, 1, "to");
    if !relation {
        return false;
    }
    // `greater than or equal to N` has no count-threshold reading at all.
    if word_is(cursor, 2, "or") && word_is(cursor, 3, "equal") && word_is(cursor, 4, "to") {
        return true;
    }
    !cursor.peek_ahead(2).is_some_and(|raw| {
        raw.parse::<i64>().is_ok()
            || parse_number_word(raw).is_some()
            || raw.eq_ignore_ascii_case("zero")
    })
}

/// `EXPRESSION is THRESHOLD`: the left operand is read by the shared numeric
/// expression grammar and the right one by the shared count threshold.
fn recognize_numeric_comparison_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.sentence.numeric.left");
    let left = recognize_numeric_expression(cursor, None)?;
    cursor.enter("condition.sentence.numeric.copula");
    cursor.consume("is")?;
    cursor.enter("condition.sentence.numeric.threshold");
    // The quantifier `no` counts objects; a number compared with `0 or
    // less` is an ordinary upper bound (a power can be negative).
    cursor.require(
        !word_is(cursor, 0, "no"),
        "a numeric threshold rather than `no`",
    )?;
    // `X is greater than or equal to the number of cards in your library`:
    // a comparison with another amount, not a fixed threshold, is read by
    // the shared comparison tail (CR 107.1). Literal thresholds keep the
    // count-threshold reading.
    if comparison_with_amount_starts(cursor) {
        let (operator, right, halved) = recognize_comparison_tail(cursor)?;
        let left = if halved {
            NumericExpression::multiply(NumericExpression::from(2), left)
        } else {
            left
        };
        return Ok(ConditionAtom::Compare(ConditionComparison {
            subject: ConditionPlayerSubject::Controller,
            left: ConditionNumber::Expression(left),
            operator,
            right,
        }));
    }
    let threshold = recognize_count_threshold(cursor, false)?;
    let (operator, value) = threshold_comparison(threshold);
    Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Expression(left),
        operator,
        right: ConditionNumber::Integer(value),
    }))
}

/// `this spell was kicked`, `this spell was cast from ZONE`, and
/// `this creature is CHARACTERISTIC` over the ability's own source.
fn recognize_source_condition_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.source.subject");
    let subject = cursor.position();
    let spell = recognize_source_reference(cursor, context.name_links, context.name_failure)?;
    if let Some((width, negated)) = elliptical_auxiliary_at(cursor, 0) {
        return recognize_conjunct_ellipsis_atom(cursor, context, subject, spell, width, negated);
    }
    cursor.enter("condition.source.predicate");
    if word_is(cursor, 0, "was") && word_is(cursor, 1, "kicked") {
        cursor.consume("was")?;
        cursor.consume("kicked")?;
        return Ok(ConditionAtom::CastFact(CastFactNode {
            spell: CastSpellReference::Source(spell),
            fact: CastFact::Kicked,
        }));
    }
    // `this creature escaped`, `NAME didn't escape` (CR 702.138c).
    if let Some((width, negated)) = escape_record_width(cursor, 0) {
        for _ in 0..width {
            consume_current(cursor)?;
        }
        cursor.require(
            spell == LocalObjectReference::SourceSelf,
            "the ability's own source, whose cast record keeps whether it escaped",
        )?;
        return Ok(ConditionAtom::CastChoice(CastChoiceNode {
            choice: CastChoice::Escaped,
            negated,
        }));
    }
    if word_is(cursor, 0, "was") && word_is(cursor, 1, "cast") {
        cursor.consume("was")?;
        cursor.consume("cast")?;
        cursor.enter("condition.source.cast-origin");
        cursor.require(
            word_is(cursor, 0, "from"),
            "`was kicked`, or `was cast from` a zone (an unqualified cast record of a spell is not read)",
        )?;
        cursor.consume("from")?;
        let (zone, negated) = recognize_cast_zone(cursor)?;
        return Ok(ConditionAtom::CastFact(CastFactNode {
            spell: CastSpellReference::Source(spell),
            fact: CastFact::Cast {
                zone: Some(zone),
                negated,
            },
        }));
    }
    // `Jor Kadeen's power is 4 or greater`: the source's name in the
    // genitive before a numeric property, compared like `its power`.
    if previous_token_is_genitive(cursor) && numeric_property_word_follows(cursor) {
        cursor.enter("condition.source.property");
        let property = recognize_selector_numeric_property(cursor)?;
        cursor.enter("condition.source.copula");
        cursor.require(
            word_is(cursor, 0, "is") || word_is(cursor, 0, "was"),
            "`is` or `was` after the possessed property",
        )?;
        consume_current(cursor)?;
        cursor.enter("condition.source.comparison");
        let predicate = recognize_admitted_property_comparison_tail(
            cursor,
            property,
            object_condition_admission(context),
        )?;
        return finish_referenced_object(
            cursor,
            context,
            ConditionObjectReference::SOURCE,
            predicate,
        )
        .map(ConditionAtom::ObjectSatisfies);
    }
    if spell == LocalObjectReference::SourceSelf && counted_attachment_starts(cursor) {
        return recognize_counted_attachment_atom(cursor);
    }
    let phrase = recognize_object_verb_phrase(cursor, false)?;
    finish_object_verb_phrase(cursor, context, ConditionObjectReference::SOURCE, phrase)
}

/// Lexical lookahead: `is|isn't enchanted by QUANTITY`, `is equipped by
/// QUANTITY`.
fn counted_attachment_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_is(cursor, 0, "is")
        && (word_is(cursor, 1, "enchanted") || word_is(cursor, 1, "equipped"))
        && word_is(cursor, 2, "by")
}

/// `is enchanted by exactly one Aura`, `is equipped by two or more
/// Equipment` after the ability's source (CR 301.5, 303.4): the number of
/// battlefield permanents of the query attached to the source, compared with
/// the stated threshold.
fn recognize_counted_attachment_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.source.counted-attachment.verb");
    cursor.consume("is")?;
    let subtype = if word_is(cursor, 0, "enchanted") {
        "Aura"
    } else {
        "Equipment"
    };
    consume_current(cursor)?;
    cursor.consume("by")?;
    cursor.enter("condition.source.counted-attachment.threshold");
    let threshold = super::recognize_count_threshold(cursor, true)?;
    cursor.enter("condition.source.counted-attachment.objects");
    let query = recognize_object_query(cursor)?;
    cursor.require(
        !query.exclude_source
            && crate::oracle::canonical::effects::lower_permanent_object_predicate(
                &query.predicate,
            )["value"]
                == subtype,
        "the attachments the verb names (`enchanted by Auras`, `equipped by Equipment`)",
    )?;
    super::battlefield_permanent_count_atom(
        cursor,
        query,
        Some(ObjectPredicate::Relation(super::ObjectRelation::Related(
            super::RelatedObject {
                kind: super::ObjectRelationKind::AttachedTo,
                anchor: super::RelationAnchor::Object(PermanentEffectReference::Source(
                    LocalObjectReference::SourceSelf,
                )),
            },
        ))),
        threshold,
    )
}

/// `escaped`, `didn't escape`, `did not escape` at `offset`: its width and
/// whether it is negated.
fn escape_record_width(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<(usize, bool)> {
    if word_is(cursor, offset, "escaped") {
        return Some((1, false));
    }
    if super::contraction_is(cursor, offset, "didn", "t") && word_is(cursor, offset + 1, "escape") {
        return Some((2, true));
    }
    (word_is(cursor, offset, "did")
        && word_is(cursor, offset + 1, "not")
        && word_is(cursor, offset + 2, "escape"))
    .then_some((3, true))
}

/// The cast-record predicate of a pronoun at `offset`: `was kicked`,
/// `escaped`, `didn't escape`. Its width only.
fn source_cast_record_width(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    if word_is(cursor, offset, "was") && word_is(cursor, offset + 1, "kicked") {
        return Some(2);
    }
    escape_record_width(cursor, offset).map(|(width, _)| width)
}

/// The width of a cast-record status after a pronoun at `offset`: `[not]
/// RECORD` after a contracted copula (`it's bargained`), else `is|was|
/// isn't|wasn't [not] RECORD` (`it wasn't kicked`), where RECORD is a
/// registered cast-record designation (CR 702.33d kicked, 702.166b
/// bargained, 702.143d foretold) that closes the clause. A record adjective
/// before a noun belongs to the object query. Lexical lookahead only.
fn cast_record_status_width(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
    copula_read: bool,
) -> Option<usize> {
    let mut width = 0;
    if !copula_read {
        let copula = cursor
            .peek_ahead(offset)?
            .replace('\u{2019}', "'")
            .to_ascii_lowercase();
        if !matches!(copula.as_str(), "is" | "was" | "isn't" | "wasn't") {
            return None;
        }
        width = 1;
    }
    if word_is(cursor, offset + width, "not") {
        width += 1;
    }
    let record = cursor
        .peek_ahead(offset + width)
        .and_then(PermanentDesignation::from_adjective)?;
    if !record.is_cast_record() {
        return None;
    }
    width += 1;
    cursor
        .peek_ahead(offset + width)
        .is_none_or(|raw| {
            matches!(
                raw.to_ascii_lowercase().as_str(),
                "," | "." | ";" | "and" | "or"
            )
        })
        .then_some(width)
}

/// Lexical lookahead: a pronoun subject before a cast-record predicate:
/// `it was kicked`, `it escaped`, `it wasn't kicked`, `it's bargained`, `it
/// isn't foretold`.
fn pronoun_cast_record_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    if super::contraction_is(cursor, 0, "it", "s") {
        return cast_record_status_width(cursor, 1, true).is_some();
    }
    word_is(cursor, 0, "it")
        && (source_cast_record_width(cursor, 1).is_some()
            || cast_record_status_width(cursor, 1, false).is_some())
}

/// `it was kicked`, `it escaped`, `it's bargained`: the cast record of the
/// object `it` names. The pronoun's proven antecedent is read as for every
/// object predicate. A record of kicker, bargain, foretell or escape
/// belongs only to a spell or the permanent it became (CR 702.33d,
/// 702.138c, 702.166b, 702.143d), so a pronoun with no proven antecedent at
/// all names the ability's own source (`This spell costs {1} less to cast
/// if it's bargained`); several candidates stay ambiguous and fail.
fn recognize_pronoun_cast_record(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.cast-record.subject");
    let copula_read = super::contraction_is(cursor, 0, "it", "s");
    if copula_read {
        consume_current(cursor)?;
    } else {
        cursor.consume("it")?;
    }
    let object = resolve_cast_record_pronoun(cursor, context)?;
    cursor.enter("condition.cast-record.predicate");
    if copula_read {
        // `it's RECORD`: the shared status predicate after the copula.
        let phrase = recognize_object_verb_phrase(cursor, true)?;
        return finish_object_verb_phrase(cursor, context, object, phrase);
    }
    if let Some((width, negated)) = escape_record_width(cursor, 0) {
        for _ in 0..width {
            consume_current(cursor)?;
        }
        cursor.require(
            object == ConditionObjectReference::SOURCE,
            "the ability's own source, whose cast record keeps whether it escaped",
        )?;
        return Ok(ConditionAtom::CastChoice(CastChoiceNode {
            choice: CastChoice::Escaped,
            negated,
        }));
    }
    // `was kicked`: the kicked status the object keeps (CR 702.33d), read
    // by the shared object verb phrase.
    let phrase = recognize_object_verb_phrase(cursor, false)?;
    finish_object_verb_phrase(cursor, context, object, phrase)
}

/// The object `it` names before a cast-record predicate: the proven
/// antecedent when there is one, else the ability's own source.
fn resolve_cast_record_pronoun(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionObjectReference> {
    let Some(program) = context.program else {
        cursor.enter("condition.cast-record.antecedent");
        return Ok(context
            .subject_object
            .unwrap_or(ConditionObjectReference::SOURCE));
    };
    let mut trial = cursor.clone();
    match resolve_object_anaphor(&mut trial, context) {
        Ok(object) => {
            *cursor = trial;
            Ok(object)
        }
        Err(failure) => {
            let no_candidate = super::permanent_subject::proven_read_antecedent(program.effects)
                .is_none()
                && program.card_target.is_none()
                && !program.card_focus;
            if no_candidate {
                cursor.enter("condition.cast-record.source");
                Ok(ConditionObjectReference::SOURCE)
            } else {
                Err(failure)
            }
        }
    }
}

/// The token before the cursor is a genitive (`NAME's`, `creature's`).
fn previous_token_is_genitive(cursor: &OracleTokenCursor<'_>) -> bool {
    let position = cursor.position();
    position > 0
        && cursor
            .token_slice(position - 1, position)
            .first()
            .is_some_and(|token| {
                let raw = token.raw.replace('\u{2019}', "'").to_ascii_lowercase();
                raw.ends_with("'s") || token.token_type == "possessiveTypeWord"
            })
}

/// A gendered pronoun of an object (a named character, CR 201.5): `Some(true)`
/// for a contracted copula (`he's`, `she's`), `Some(false)` for a
/// possessive before a numeric property (`her power`, `his toughness`),
/// which no player has. Its antecedent is resolved exactly like `it`/`its`;
/// any other gendered form (`her hand`) is not an object subject.
fn gendered_pronoun_width(cursor: &OracleTokenCursor<'_>) -> Option<bool> {
    if super::contraction_is(cursor, 0, "he", "s") || super::contraction_is(cursor, 0, "she", "s") {
        return Some(true);
    }
    let property = word_is(cursor, 1, "power")
        || word_is(cursor, 1, "toughness")
        || (word_is(cursor, 1, "mana") && word_is(cursor, 2, "value"));
    ((word_is(cursor, 0, "his") || word_is(cursor, 0, "her")) && property).then_some(false)
}

/// `power`, `toughness` or `mana value` at the cursor.
fn numeric_property_word_follows(cursor: &OracleTokenCursor<'_>) -> bool {
    word_is(cursor, 0, "power")
        || word_is(cursor, 0, "toughness")
        || (word_is(cursor, 0, "mana") && word_is(cursor, 1, "value"))
}

/// `you cast it`, `you cast this spell from your hand`: the controller cast
/// the ability's own source. A pronoun must denote that source; a permanent
/// remembers only whether it was cast and whether from a hand.
fn recognize_controller_cast_source_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.sentence.cast.subject");
    // `you didn't cast it [from your hand]` (CR 601.2a): the negation of the
    // same cast record, which a permanent keeps for itself.
    let negation = negated_controller_cast_width(cursor, context);
    cursor.consume("you")?;
    for _ in 0..negation.unwrap_or(0) {
        consume_current(cursor)?;
    }
    cursor.consume("cast")?;
    let atom = recognize_controller_cast_source_tail(cursor, context)?;
    if negation.is_none() {
        return Ok(atom);
    }
    cursor.enter("condition.sentence.cast.negation");
    match atom {
        ConditionAtom::CastFact(CastFactNode {
            spell,
            fact: CastFact::Cast { zone, negated },
        }) => {
            cursor.require(
                !negated,
                "one negation of a cast record (`didn't cast it from anywhere other than` is not one)",
            )?;
            // An observed permanent's negated record with a zone would read
            // as the complement origin of `recognize_observed_cast_record_tail`;
            // `you didn't cast it from your hand` is refused instead.
            cursor.require(
                zone.is_none() || !matches!(spell, CastSpellReference::ObservedPermanent { .. }),
                "`you didn't cast it` without an origin for a permanent the event observed",
            )?;
            Ok(ConditionAtom::CastFact(CastFactNode {
                spell,
                fact: CastFact::Cast {
                    zone,
                    negated: true,
                },
            }))
        }
        _ => Err(cursor.fail("a negated cast record, not a negated cast timing")),
    }
}

/// After `you cast`: the cast object and its optional origin or timing.
fn recognize_controller_cast_source_tail(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.sentence.cast.object");
    let pronoun = ["it", "him", "her", "them"]
        .iter()
        .any(|pronoun| word_is(cursor, 0, pronoun));
    let spell = if pronoun {
        consume_current(cursor)?;
        let reference = resolve_object_anaphor(cursor, context)?;
        cursor.enter("condition.sentence.cast.source-pronoun");
        // `Whenever a creature enters, if you cast it from your hand`: the
        // pronoun names the permanent the event observed, whose own cast
        // record the condition reads (CR 601.2a, 603.4).
        if let Some(object) = observed_cast_record_object(reference) {
            return recognize_observed_cast_record_tail(cursor, object, true);
        }
        cursor.require(
            reference == ConditionObjectReference::SOURCE,
            "a pronoun that denotes the ability's own source or the permanent the triggering event observed",
        )?;
        LocalObjectReference::SourceSelf
    } else {
        recognize_source_reference(cursor, context.name_links, context.name_failure)?
    };
    if word_is(cursor, 0, "during") {
        // `If you cast this spell during your main phase` (Addendum): a
        // timing the spell keeps from its cast. A permanent's pronoun is
        // not read here; only the spell resolving with the record does.
        cursor.enter("condition.sentence.cast.timing");
        cursor.require(!pronoun, "`this spell` for a cast timing")?;
        cursor.consume_phrase(&["during", "your", "main", "phase"])?;
        return Ok(ConditionAtom::CastFact(CastFactNode {
            spell: CastSpellReference::Source(spell),
            fact: CastFact::CastDuringMainPhase,
        }));
    }
    if !word_is(cursor, 0, "from") {
        return Ok(ConditionAtom::CastFact(CastFactNode {
            spell: CastSpellReference::Source(spell),
            fact: CastFact::Cast {
                zone: None,
                negated: false,
            },
        }));
    }
    cursor.consume("from")?;
    let (zone, negated) = recognize_cast_zone(cursor)?;
    cursor.enter("condition.sentence.cast.permanent-zone");
    cursor.require(
        !pronoun || zone == SourceCastZone::Hand,
        "`from your hand`; a permanent does not remember another cast zone",
    )?;
    Ok(ConditionAtom::CastFact(CastFactNode {
        spell: CastSpellReference::Source(spell),
        fact: CastFact::Cast {
            zone: Some(zone),
            negated,
        },
    }))
}

/// The permanent a triggering event observed, whose cast record a condition
/// may read (`it` after `Whenever a creature enters` or `Whenever a creature
/// you control attacks`). Any other object (a target, an action result, a
/// card) keeps no record the condition can read: `None`.
fn observed_cast_record_object(
    object: ConditionObjectReference,
) -> Option<PermanentEffectReference> {
    match object {
        ConditionObjectReference::Permanent(
            reference @ PermanentEffectReference::Observed(
                TypedObservedEventObject::EnteringPermanent
                | TypedObservedEventObject::EventPermanent,
            ),
        ) => Some(reference),
        _ => None,
    }
}

/// After `you cast it` (`by_controller`) when `it` names an observed
/// permanent: an optional origin. The permanent remembers whether it was
/// cast and whether from a hand (CR 601.2a), so `from your hand` and its
/// complement `from anywhere other than your hand` are read; any other zone
/// and a cast timing are not recorded for it and fail explicitly.
fn recognize_observed_cast_record_tail(
    cursor: &mut OracleTokenCursor<'_>,
    object: PermanentEffectReference,
    by_controller: bool,
) -> MachineResult<ConditionAtom> {
    let spell = CastSpellReference::ObservedPermanent {
        object,
        by_controller,
    };
    cursor.enter("condition.sentence.cast.observed-permanent");
    cursor.require(
        !word_is(cursor, 0, "during"),
        "no cast timing for a permanent the event observed (only its own spell keeps one)",
    )?;
    if !word_is(cursor, 0, "from") {
        return Ok(ConditionAtom::CastFact(CastFactNode {
            spell,
            fact: CastFact::Cast {
                zone: None,
                negated: false,
            },
        }));
    }
    cursor.consume("from")?;
    let (zone, complement) = recognize_cast_zone(cursor)?;
    cursor.enter("condition.sentence.cast.observed-permanent-zone");
    cursor.require(
        zone == SourceCastZone::Hand,
        "`from your hand`; a permanent does not remember another cast zone",
    )?;
    // `negated` with a zone is the complement origin here: the permanent was
    // cast, from anywhere other than a hand.
    Ok(ConditionAtom::CastFact(CastFactNode {
        spell,
        fact: CastFact::Cast {
            zone: Some(zone),
            negated: complement,
        },
    }))
}

/// Lexical lookahead: `AMOUNT was|were|wasn't spent to cast` before the end
/// of the clause, where AMOUNT is the subject of the cast fact.
fn mana_spent_atom_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    (1..10)
        .take_while(|offset| {
            cursor
                .peek_ahead(offset - 1)
                .is_some_and(|raw| !matches!(raw, "," | "." | ";" | ":"))
        })
        .any(|offset| {
            word_is(cursor, offset, "spent")
                && (word_is(cursor, offset - 1, "was")
                    || word_is(cursor, offset - 1, "were")
                    || super::contraction_is(cursor, offset - 1, "wasn", "t"))
                && word_is(cursor, offset + 1, "to")
                && word_is(cursor, offset + 2, "cast")
        })
}

/// The color words of mana amounts, in `ManaSpentAmount::SYMBOLS` order.
const MANA_AMOUNT_COLORS: [&str; 6] = ["white", "blue", "black", "red", "green", "colorless"];

/// The mana symbol at the cursor without its braces (`{R}` is `R`).
fn mana_symbol_at(cursor: &OracleTokenCursor<'_>) -> Option<String> {
    cursor
        .peek()
        .filter(|raw| raw.starts_with('{') && raw.ends_with('}') && raw.len() > 2)
        .map(|raw| raw[1..raw.len() - 1].to_ascii_uppercase())
}

/// `{R}`, `{U}{U}`, `{R}{G}` (each symbol at least its count), `at least
/// three red mana`, `five or more mana`, `no mana`: the amount subject of a
/// mana-spent fact. `mana from a Treasure|Cave` is recorded; another source
/// of spent mana and snow or hybrid symbols are not, and fail here.
fn recognize_mana_spent_amount(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ManaSpentAmount> {
    cursor.enter("condition.cast.mana-spent.amount");
    if mana_symbol_at(cursor).is_some() {
        let mut counts = [0_u8; 6];
        while let Some(symbol) = mana_symbol_at(cursor) {
            cursor.enter("condition.cast.mana-spent.symbol");
            let index = ManaSpentAmount::SYMBOLS
                .iter()
                .position(|known| *known == symbol)
                .ok_or_else(|| {
                    cursor.fail(
                        "a colored or colorless mana symbol (snow, hybrid and generic mana are not recorded by symbol)",
                    )
                })?;
            counts[index] = counts[index].saturating_add(1);
            consume_current(cursor)?;
        }
        return Ok(ManaSpentAmount::Symbols(counts));
    }
    if let Some((subtype, width)) = super::numeric::produced_by_unit(cursor) {
        cursor.enter("condition.cast.mana-spent.produced-by");
        cursor.advance_to(cursor.position() + width)?;
        return Ok(ManaSpentAmount::ProducedBy(subtype));
    }
    cursor.require(
        !(word_is(cursor, 0, "mana") && word_is(cursor, 1, "from")),
        "an amount of spent mana (this source of spent mana is not recorded)",
    )?;
    if word_is(cursor, 0, "no") && word_is(cursor, 1, "mana") {
        cursor.consume_phrase(&["no", "mana"])?;
        return Ok(ManaSpentAmount::Total {
            operator: NumericComparisonOperator::Equal,
            value: 0,
        });
    }
    let threshold = recognize_count_threshold(cursor, false)?;
    cursor.enter("condition.cast.mana-spent.color");
    let color = cursor.peek().and_then(|raw| {
        MANA_AMOUNT_COLORS
            .iter()
            .position(|color| raw.eq_ignore_ascii_case(color))
    });
    if color.is_some() {
        consume_current(cursor)?;
    }
    // `colored mana` totals the five colors (CR 105.1).
    let colored = color.is_none() && word_is(cursor, 0, "colored");
    if colored {
        cursor.consume("colored")?;
    }
    cursor.enter("condition.cast.mana-spent.noun");
    cursor.consume("mana")?;
    if colored {
        cursor.enter("condition.cast.mana-spent.colored");
        cursor.require(
            !word_is(cursor, 0, "of"),
            "colored mana without a same-color restriction",
        )?;
        let (operator, value) = threshold_comparison(threshold);
        return Ok(ManaSpentAmount::Colored { operator, value });
    }
    if color.is_none() && word_is(cursor, 0, "of") {
        // `at least three mana of the same color`: some one color reaches
        // the bound; the color itself is not named.
        cursor.enter("condition.cast.mana-spent.same-color");
        cursor.consume_phrase(&["of", "the", "same", "color"])?;
        cursor.require(
            threshold.operator == ThresholdOperator::AtLeast,
            "a lower bound on the mana of one color",
        )?;
        let value = u8::try_from(threshold.value)
            .map_err(|_| cursor.fail("a bounded amount of mana of one color"))?;
        cursor.require(value > 0, "a positive amount of mana of one color")?;
        return Ok(ManaSpentAmount::SameColor(value));
    }
    match color {
        Some(index) => {
            cursor.require(
                threshold.operator == ThresholdOperator::AtLeast,
                "a lower bound on the mana of one color",
            )?;
            let mut counts = [0_u8; 6];
            counts[index] = u8::try_from(threshold.value)
                .map_err(|_| cursor.fail("a bounded amount of mana of one color"))?;
            Ok(ManaSpentAmount::Symbols(counts))
        }
        None => {
            let (operator, value) = threshold_comparison(threshold);
            Ok(ManaSpentAmount::Total { operator, value })
        }
    }
}

/// `this spell` (or the source's name), `that spell` (the spell a cast event
/// observed) or `it`, which names the observed spell after a cast event and
/// otherwise must denote the ability's own source.
fn recognize_cast_spell_reference(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<CastSpellReference> {
    cursor.enter("condition.cast.mana-spent.spell");
    let event_spell = context
        .program
        .is_some_and(|program| program.effects.frame.event_spell)
        || cursor
            .binding_environment()
            .is_some_and(|environment| environment.frame.event_spell);
    if word_is(cursor, 0, "that") && word_is(cursor, 1, "spell") {
        cursor.require(
            event_spell,
            "a cast event that records the spell `that spell` names",
        )?;
        cursor.consume_phrase(&["that", "spell"])?;
        return Ok(CastSpellReference::EventSpell);
    }
    if word_is(cursor, 0, "it") {
        cursor.consume("it")?;
        if event_spell {
            return Ok(CastSpellReference::EventSpell);
        }
        // Outside a program (`sacrifice it unless {W} was spent to cast
        // it`), the guarded action's own antecedent names the object.
        let environment_object = cursor
            .binding_environment()
            .and_then(|environment| environment.object.as_ref())
            .map(|antecedent| ConditionObjectReference::Permanent(antecedent.reference));
        let reference = match environment_object {
            Some(reference)
                if context.program.is_none()
                    && !context.source_subject
                    && context.subject_object.is_none() =>
            {
                reference
            }
            // The mana spent to cast an object is a cast record (CR
            // 601.2h): with no proven antecedent, `it` names the source,
            // as for every cast-record pronoun (`When you cast this spell,
            // if {C} was spent to cast it`).
            _ => resolve_cast_record_pronoun(cursor, context)?,
        };
        // A singular target the program declared keeps its own cast record
        // (`Counter target spell if no mana was spent to cast it`, CR
        // 601.2h), read while the program resolves.
        if context.program.is_some()
            && context.scope == ConditionScope::Program
            && let ConditionObjectReference::Permanent(PermanentEffectReference::Target(binding)) =
                reference
        {
            return Ok(CastSpellReference::DeclaredTarget(binding));
        }
        cursor.enter("condition.cast.mana-spent.source-pronoun");
        cursor.require(
            reference == ConditionObjectReference::SOURCE,
            "a pronoun that denotes the ability's own source or the spell a cast event observed",
        )?;
        return Ok(CastSpellReference::Source(LocalObjectReference::SourceSelf));
    }
    recognize_source_reference(cursor, context.name_links, context.name_failure)
        .map(CastSpellReference::Source)
}

/// `AMOUNT was|wasn't spent to cast SPELL` (CR 601.2h): the cast record of
/// the ability's source or of the spell a cast event observed.
fn recognize_mana_spent_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionAtom> {
    let amount = recognize_mana_spent_amount(cursor)?;
    cursor.enter("condition.cast.mana-spent.verb");
    let negated = super::contraction_is(cursor, 0, "wasn", "t");
    cursor.require(
        negated || word_is(cursor, 0, "was") || word_is(cursor, 0, "were"),
        "`was`, `were` or `wasn't` before `spent`",
    )?;
    consume_current(cursor)?;
    cursor.consume_phrase(&["spent", "to", "cast"])?;
    let spell = recognize_cast_spell_reference(cursor, context)?;
    Ok(ConditionAtom::CastFact(CastFactNode {
        spell,
        fact: CastFact::ManaSpent { amount, negated },
    }))
}

/// The origin of a cast: a zone noun phrase, or `anywhere other than` one.
pub(in crate::oracle::canonical) fn recognize_cast_zone(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(SourceCastZone, bool)> {
    cursor.enter("condition.source.cast-zone");
    let negated = word_is(cursor, 0, "anywhere");
    if negated {
        cursor.consume("anywhere")?;
        cursor.enter("condition.source.cast-zone.complement");
        cursor.consume("other")?;
        cursor.consume("than")?;
    }
    let zone = if word_is(cursor, 0, "your") && word_is(cursor, 1, "hand") {
        cursor.consume("your")?;
        cursor.consume("hand")?;
        SourceCastZone::Hand
    } else if word_is(cursor, 0, "a") && word_is(cursor, 1, "graveyard") {
        cursor.consume("a")?;
        cursor.consume("graveyard")?;
        SourceCastZone::Graveyard
    } else if word_is(cursor, 0, "exile") {
        crate::oracle::canonical::automata::consume_lemma(
            cursor,
            crate::oracle::canonical::automata::VerbLemma::Exile,
            crate::oracle::canonical::automata::VerbAgreement::Base,
        )?;
        SourceCastZone::Exile
    } else {
        return Err(cursor.fail("`your hand`, `a graveyard` or `exile`"));
    };
    cursor.enter("condition.source.cast-zone.complement-zone");
    cursor.require(
        !negated || zone == SourceCastZone::Hand,
        "`anywhere other than your hand`; another complement has no cast record",
    )?;
    Ok((zone, negated))
}

/// `enchanted PERMANENT` / `equipped creature` followed by the shared object
/// state predicate: the permanent the source is attached to, which the
/// runtime binds (CR 301.5a, 303.4a). The role must match the source face.
fn recognize_attached_object_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ReferencedObjectConditionNode> {
    cursor.enter("condition.attached-object.subject");
    if super::contraction_is(cursor, 1, "creature", "s") {
        // `equipped creature's power is greater than EXPR`: a property of the
        // attached permanent compared with the shared numeric grammar.
        cursor.enter("condition.attached-object.possessive");
        let role = if word_is(cursor, 0, "equipped") {
            AttachedObjectRole::Equipped
        } else {
            AttachedObjectRole::Enchanted
        };
        cursor.require(
            context.source_attachment == Some(role),
            "the attachment relation of the source face",
        )?;
        consume_current(cursor)?;
        consume_current(cursor)?;
        let object = ConditionObjectReference::Permanent(PermanentEffectReference::Attached(role));
        cursor.enter("condition.attached-object.property");
        let property = recognize_selector_numeric_property(cursor)?;
        cursor.enter("condition.attached-object.copula");
        cursor.require(
            word_is(cursor, 0, "is") || word_is(cursor, 0, "was"),
            "`is` or `was` after the possessed property",
        )?;
        consume_current(cursor)?;
        let (operator, right, halved) = recognize_comparison_tail(cursor)?;
        cursor.require(!halved, "a whole operand of the property comparison")?;
        let right = match right {
            ConditionNumber::Integer(value) => NumericExpression::from(value),
            ConditionNumber::Expression(expression) => expression,
            _ => return Err(cursor.fail("a numeric operand of the property comparison")),
        };
        let predicate = ObjectPredicate::NumericComparison {
            left: property,
            operator,
            right: Box::new(right),
        };
        return finish_referenced_object(cursor, context, object, predicate);
    }
    let role = recognize_attached_object_reference(cursor, context.source_attachment)?;
    let object = ConditionObjectReference::Permanent(PermanentEffectReference::Attached(role));
    let predicate = recognize_object_state_predicate(cursor, false)?;
    finish_referenced_object(cursor, context, object, predicate)
}

/// `it's a CHARACTERISTIC`, `it isn't …`, `that NOUN is …`, `it has mana
/// value N or less`, `its PROPERTY is N or greater`, `it's tapped`.
fn recognize_referenced_object_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.sentence.object.subject");
    let gendered = gendered_pronoun_width(cursor);
    if word_is(cursor, 0, "its") || gendered == Some(false) {
        consume_current(cursor)?;
        let anaphor = resolve_typed_object_anaphor(cursor, context)?;
        if word_is(cursor, 0, "controller") {
            return recognize_object_controller_state_atom(cursor, context, anaphor.object);
        }
        cursor.enter("condition.sentence.object.property");
        let property = recognize_selector_numeric_property(cursor)?;
        cursor.enter("condition.sentence.object.copula");
        cursor.require(
            word_is(cursor, 0, "is") || word_is(cursor, 0, "was"),
            "`is` or `was` after the possessed property",
        )?;
        consume_current(cursor)?;
        cursor.enter("condition.sentence.object.comparison");
        let predicate = recognize_admitted_property_comparison_tail(
            cursor,
            property,
            object_condition_admission(context),
        )?;
        let object = anaphor.typed_by(&predicate);
        return finish_referenced_object(cursor, context, object, predicate)
            .map(ConditionAtom::ObjectSatisfies);
    }
    if super::contraction_is(cursor, 0, "it", "s")
        || super::contraction_is(cursor, 0, "that", "s")
        || gendered == Some(true)
    {
        consume_current(cursor)?;
        let anaphor = resolve_typed_object_anaphor(cursor, context)?;
        let phrase = recognize_object_verb_phrase(cursor, true)?;
        let object = phrase.typed_subject(anaphor);
        return finish_object_verb_phrase(cursor, context, object, phrase);
    }
    if word_is(cursor, 0, "it") {
        cursor.consume("it")?;
        let anaphor = resolve_typed_object_anaphor(cursor, context)?;
        if word_is(cursor, 0, "has") && word_is(cursor, 1, "dealt") {
            return recognize_source_damage_history(cursor, anaphor.object);
        }
        if let Some(death) = recognize_referenced_death(cursor, context, anaphor.object)? {
            return Ok(death);
        }
        refuse_untracked_object_history(cursor)?;
        let past_possession = past_possession_at(cursor);
        let phrase = recognize_object_verb_phrase(cursor, false)?;
        let object = phrase.typed_subject(anaphor);
        refuse_live_past_possession(cursor, context, object, past_possession)?;
        return finish_object_verb_phrase(cursor, context, object, phrase);
    }
    let object = if word_is(cursor, 0, "that") && word_is(cursor, 1, "card") {
        cursor.consume("that")?;
        cursor.consume("card")?;
        resolve_card_anaphor(cursor, context)?
    } else {
        // `that NOUN`: the one nominal-anaphor resolver of the binding
        // environment. A condition reads the object's last known
        // information, so the nominal may name a departed event object (`If
        // that creature was a Villain` after `another creature dies`); a
        // nominal without an antecedent in scope fails there, never guessed.
        cursor.enter("condition.sentence.object.nominal-anaphor");
        let program = cursor.require_value(
            context.program,
            "a nominal anaphor of an effect program's proven antecedent",
        )?;
        let environment = condition_binding_environment(cursor, program.effects);
        match recognize_condition_nominal_object(cursor, &environment)? {
            ConditionPronounAntecedentOrObject::Object(reference) => {
                ConditionObjectReference::Permanent(reference)
            }
            ConditionPronounAntecedentOrObject::Antecedent(antecedent) => {
                ConditionObjectReference::from_antecedent(antecedent)
            }
        }
    };
    if let Some(death) = recognize_referenced_death(cursor, context, object)? {
        return Ok(death);
    }
    refuse_untracked_object_history(cursor)?;
    let past_possession = past_possession_at(cursor);
    let phrase = recognize_object_verb_phrase(cursor, false)?;
    refuse_live_past_possession(cursor, context, object, past_possession)?;
    finish_object_verb_phrase(cursor, context, object, phrase)
}

/// `it has dealt N or more damage to PLAYER this turn` (CR 120.1, 603.4):
/// the damage the ability's source dealt to one player this turn, a measure
/// of that player compared with the shared count threshold. Only the
/// source's own history is recorded by the damage events it dealt; another
/// object's history fails explicitly.
fn recognize_source_damage_history(
    cursor: &mut OracleTokenCursor<'_>,
    object: ConditionObjectReference,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.sentence.source-damage-history");
    cursor.require(
        object == ConditionObjectReference::SOURCE,
        "the ability's source as the object that dealt the damage",
    )?;
    cursor.consume_phrase(&["has", "dealt"])?;
    let threshold = recognize_count_threshold(cursor, false)?;
    cursor.enter("condition.sentence.source-damage-history.recipient");
    cursor.consume_phrase(&["damage", "to"])?;
    let subject = recognize_condition_player_subject(cursor)?;
    cursor.enter("condition.sentence.source-damage-history.period");
    cursor.consume_phrase(&["this", "turn"])?;
    Ok(ConditionAtom::Compare(ConditionComparison::measured(
        subject,
        PlayerStateMeasure::DamageDealtBySourceThisTurn,
        threshold,
    )))
}

/// `it` and an auxiliary that closes the condition (`it doesn't`, `it
/// does`, `it isn't`, `it didn't`, `it does not`): the width of the
/// auxiliary and whether it negates. The elided predicate (VP ellipsis) is
/// the preceding sentence's. Lexical lookahead only.
fn elliptical_object_predicate_at(cursor: &OracleTokenCursor<'_>) -> Option<(usize, bool)> {
    if !word_is(cursor, 0, "it") {
        return None;
    }
    elliptical_auxiliary_at(cursor, 1)
}

/// The auxiliary at `offset` that closes the condition with an elided
/// predicate: its width and whether it negates.
fn elliptical_auxiliary_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<(usize, bool)> {
    let auxiliary = cursor
        .peek_ahead(offset)?
        .replace('\u{2019}', "'")
        .to_ascii_lowercase();
    let (width, negated) = match auxiliary.as_str() {
        "does" | "did" | "is" | "was" if word_is(cursor, offset + 1, "not") => (2, true),
        "does" | "did" | "is" | "was" => (1, false),
        "doesn't" | "didn't" | "isn't" | "wasn't" => (1, true),
        _ => return None,
    };
    (cursor.peek_ahead(offset + width) == Some(",")).then_some((width, negated))
}

/// `that creature has haste and SOURCE doesn't` (VP ellipsis inside one
/// condition): the auxiliary restates, for the ability's own source, the
/// object predicate of the conjunct before `and|or`. That conjunct is the
/// whole condition so far, read again from its own tokens with the one atom
/// grammar; it must be one predicate of another object. Anything else leaves
/// the ellipsis without a proven antecedent, a committed diagnostic.
fn recognize_conjunct_ellipsis_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
    subject: usize,
    source: LocalObjectReference,
    width: usize,
    negated: bool,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.source.ellipsis");
    cursor.require(
        source == LocalObjectReference::SourceSelf,
        "the ability's own source as the subject of the elided predicate",
    )?;
    for _ in 0..width {
        consume_current(cursor)?;
    }
    cursor.enter("condition.source.ellipsis-antecedent");
    match preceding_conjunct_atom(cursor, subject, context) {
        Some(ConditionAtom::ObjectSatisfies(node))
            if node.object != ConditionObjectReference::SOURCE =>
        {
            Ok(ConditionAtom::ObjectSatisfies(ReferencedObjectConditionNode {
                object: ConditionObjectReference::SOURCE,
                predicate: if negated {
                    ObjectPredicate::Not(Box::new(node.predicate))
                } else {
                    node.predicate
                },
            }))
        }
        _ => Err(cursor.fail(
            "a preceding conjunct that is one predicate of another object, which the elided predicate restates",
        )),
    }
}

/// The atom between the `if` of this condition and the `and|or` before
/// `subject`, when it is exactly one atom.
fn preceding_conjunct_atom(
    cursor: &OracleTokenCursor<'_>,
    subject: usize,
    context: &ConditionContext<'_>,
) -> Option<ConditionAtom> {
    let tokens = cursor.token_slice(0, usize::MAX);
    let connective = subject.checked_sub(1)?;
    if !["and", "or"]
        .iter()
        .any(|word| tokens[connective].raw.eq_ignore_ascii_case(word))
    {
        return None;
    }
    let start = tokens[..connective]
        .iter()
        .rposition(|token| token.raw == ".")
        .map_or(0, |index| index + 1);
    let introducer = start
        + tokens[start..connective]
            .iter()
            .rposition(|token| token.raw.eq_ignore_ascii_case("if"))?;
    reread_condition_atom(cursor, introducer + 1, connective, context)
}

/// `If it doesn't, ...`, `If it does, ...` (VP ellipsis): the auxiliary
/// restates the object predicate of the preceding sentence's condition
/// (`Then draw a card if it has seven or more phyresis counters on it. If it
/// doesn't, scry 1.`), negated by a negative auxiliary (CR 608.2c). The
/// elided predicate is read again from that condition's own tokens with the
/// one atom grammar; it must be a single object atom about the very object
/// the pronoun names here. Anything else leaves the ellipsis without a
/// proven antecedent, a committed diagnostic.
fn recognize_elliptical_object_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
    width: usize,
    negated: bool,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.sentence.object.ellipsis");
    let subject = cursor.position();
    cursor.consume("it")?;
    let anaphor = resolve_typed_object_anaphor(cursor, context)?;
    // The card and the permanent it became are one antecedent typed by the
    // restated predicate (`ObjectAnaphor::typed_by`).
    let names =
        |object: ConditionObjectReference| object == anaphor.object || anaphor.card == Some(object);
    for _ in 0..width {
        consume_current(cursor)?;
    }
    cursor.enter("condition.sentence.object.ellipsis-antecedent");
    match previous_sentence_condition_atom(cursor, subject, context) {
        Some(ConditionAtom::ObjectSatisfies(node)) if names(node.object) => {
            Ok(ConditionAtom::ObjectSatisfies(ReferencedObjectConditionNode {
                object: node.object,
                predicate: if negated {
                    ObjectPredicate::Not(Box::new(node.predicate))
                } else {
                    node.predicate
                },
            }))
        }
        Some(ConditionAtom::ObjectZone(node)) if names(node.object) => {
            Ok(ConditionAtom::ObjectZone(ObjectZoneConditionNode {
                object: node.object,
                zones: node.zones,
                negated: node.negated != negated,
            }))
        }
        _ => Err(cursor.fail(
            "a preceding sentence whose condition is one predicate of the object the pronoun names, which the elided predicate restates",
        )),
    }
}

/// The one atom of the condition of the sentence before the `if` that
/// precedes `subject` (from that sentence's last `if` to its comma or its
/// end), read again with the same atom grammar, binding environment and
/// name links. `None` when that sentence states no condition or its
/// condition is not exactly one atom.
fn previous_sentence_condition_atom(
    cursor: &OracleTokenCursor<'_>,
    subject: usize,
    context: &ConditionContext<'_>,
) -> Option<ConditionAtom> {
    let tokens = cursor.token_slice(0, usize::MAX);
    let period = subject.checked_sub(2)?;
    if !tokens.get(subject - 1)?.raw.eq_ignore_ascii_case("if") || tokens.get(period)?.raw != "." {
        return None;
    }
    let start = tokens[..period]
        .iter()
        .rposition(|token| token.raw == ".")
        .map_or(0, |index| index + 1);
    let introducer = start
        + tokens[start..period]
            .iter()
            .rposition(|token| token.raw.eq_ignore_ascii_case("if"))?;
    let end = tokens[introducer + 1..period]
        .iter()
        .position(|token| token.raw == ",")
        .map_or(period, |offset| introducer + 1 + offset);
    reread_condition_atom(cursor, introducer + 1, end, context)
}

/// The tokens `first..end` read again as exactly one condition atom, with
/// the binding environment and name links of `cursor`.
fn reread_condition_atom(
    cursor: &OracleTokenCursor<'_>,
    first: usize,
    end: usize,
    context: &ConditionContext<'_>,
) -> Option<ConditionAtom> {
    let mut trial = OracleTokenCursor::new("condition-ellipsis", cursor.token_slice(0, usize::MAX));
    trial.advance_to(first).ok()?;
    trial.replace_binding_environment(
        cursor
            .binding_environment()
            .map(|environment| std::sync::Arc::new(environment.clone())),
    );
    trial.replace_source_names(Some(cursor.source_names().to_vec().into()));
    trial
        .bounded(end, |trial| recognize_condition_atom(trial, context))
        .ok()
}

/// Lexical lookahead: a past possession verb (`had`, `didn't have`, `did
/// not have`) after a referenced object.
fn past_possession_at(cursor: &OracleTokenCursor<'_>) -> bool {
    word_is(cursor, 0, "had")
        || super::contraction_is(cursor, 0, "didn", "t") && word_is(cursor, 1, "have")
        || word_is(cursor, 0, "did") && word_is(cursor, 1, "not") && word_is(cursor, 2, "have")
}

/// `if it had counters on it` reads what the object had as it last existed
/// on the battlefield (CR 603.10a, 608.2h): its antecedent must be an
/// object some record captured that way (a moved target, a departed event
/// object, the paid cost's object, the departed source). A live target or a
/// card still in its zone has no last-known state to read the past
/// possession from, so the past tense is refused instead of being read as a
/// present characteristic.
fn refuse_live_past_possession(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
    object: ConditionObjectReference,
    past_possession: bool,
) -> MachineResult<()> {
    if !past_possession {
        return Ok(());
    }
    let recorded = match object {
        ConditionObjectReference::DepartedTarget(_)
        | ConditionObjectReference::CostPaid(_)
        | ConditionObjectReference::Permanent(
            PermanentEffectReference::Source(_) | PermanentEffectReference::ActionResult(_),
        ) => true,
        ConditionObjectReference::Permanent(PermanentEffectReference::Target(binding)) => context
            .program
            .is_some_and(|program| program.departed_targets.contains(&binding)),
        ConditionObjectReference::Permanent(PermanentEffectReference::Observed(
            TypedObservedEventObject::EventPermanent,
        )) => match context.program {
            Some(program) => condition_binding_environment(cursor, program.effects)
                .frame
                .event_object
                .is_some_and(|slot| slot.departed),
            None => false,
        },
        _ => false,
    };
    cursor.enter("condition.sentence.object.last-known-information");
    cursor.require(
        recorded,
        "a past possession (`had`) of an object with last-known information (a departed or moved object), not of a live object",
    )
}

/// A past fact of a referenced object that no runtime record keeps, at the
/// cursor after the object: its failure state (named by the untracked fact)
/// and diagnostic. The grammar recognizes the verb; the refusal is the
/// engine's missing record, never a fallback to a tracked fact.
fn untracked_object_history_at(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(&'static str, &'static str)> {
    // `if it exploited that creature` (CR 702.110b), `if it devoured a
    // creature` (CR 702.82b), `if it enlisted a creature` (CR 702.154a):
    // the keyword action's record links the creature it acted on; none is
    // kept for a condition.
    for (word, state) in [
        ("exploited", "condition.object-history.untracked.exploited"),
        ("devoured", "condition.object-history.untracked.devoured"),
        ("enlisted", "condition.object-history.untracked.enlisted"),
        (
            "regenerated",
            "condition.object-history.untracked.regenerated",
        ),
        (
            "regenerates",
            "condition.object-history.untracked.regenerated",
        ),
    ] {
        if word_is(cursor, 0, word) {
            return Some((
                state,
                "a recorded history of the object; the runtime keeps no record of the keyword action or regeneration it performed",
            ));
        }
    }
    // `If it entered from your library` (CR 603.6a): the origin zone of the
    // object's entry; `entered this turn` is the tracked relative fact.
    if (word_is(cursor, 0, "entered") || word_is(cursor, 0, "enters")) && word_is(cursor, 1, "from")
    {
        return Some((
            "condition.object-history.untracked.entry-origin",
            "a recorded history of the object; the zone it entered the battlefield from is not recorded",
        ));
    }
    // `unless it came under your control this turn` (CR 108.4).
    if word_is(cursor, 0, "came") && word_is(cursor, 1, "under") {
        return Some((
            "condition.object-history.untracked.control-change",
            "a recorded history of the object; the turn its controller gained control of it is not recorded",
        ));
    }
    // `as long as it hasn't dealt damage yet` (CR 120.1): every damage the
    // object ever dealt, beyond this turn's damage records.
    let negated_perfect = super::contraction_is(cursor, 0, "hasn", "t")
        || (word_is(cursor, 0, "has") && word_is(cursor, 1, "not"));
    let verb = if word_is(cursor, 0, "has") && word_is(cursor, 1, "not") {
        2
    } else {
        1
    };
    if negated_perfect
        && word_is(cursor, verb, "dealt")
        && (1..6).any(|offset| word_is(cursor, verb + offset, "yet"))
    {
        return Some((
            "condition.object-history.untracked.damage-ever",
            "a recorded history of the object; only this turn's damage records are kept, not every damage it ever dealt",
        ));
    }
    None
}

/// `If that creature dies this way` (CR 700.4, 608.2c): the restated death
/// of one referenced permanent, which an earlier instruction of the program
/// moved off the battlefield. It reads that target's departure record (CR
/// 608.2h): it died when that departure put it into a graveyard, so an
/// exile replacement, regeneration or indestructibility leaves it false.
/// `None` when no restated death follows the object; a referenced object no
/// earlier instruction of the program removed has no death this way and
/// fails explicitly.
fn recognize_referenced_death(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
    object: ConditionObjectReference,
) -> MachineResult<Option<ConditionAtom>> {
    let Some((super::RestatedResult::Death, width)) = super::restated_result_at(cursor, 0) else {
        return Ok(None);
    };
    cursor.enter("condition.object-history.death");
    let departed = match (object, context.program) {
        (
            ConditionObjectReference::Permanent(PermanentEffectReference::Target(binding)),
            Some(program),
        ) => program.departed_targets.contains(&binding),
        _ => false,
    };
    cursor.require(
        departed,
        "a declared permanent target an earlier instruction of the program moved off the battlefield (`Destroy target creature. If that creature dies this way`)",
    )?;
    for _ in 0..width {
        consume_current(cursor)?;
    }
    finish_referenced_object(
        cursor,
        context,
        object,
        ObjectPredicate::Status(ObjectStatus::DepartedToGraveyard),
    )
    .map(|node| Some(ConditionAtom::ObjectSatisfies(node)))
}

/// Refuses a past fact of a referenced object the runtime does not record
/// (`untracked_object_history_at`) with its named state.
fn refuse_untracked_object_history(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    if let Some((state, expected)) = untracked_object_history_at(cursor) {
        cursor.enter(state);
        return Err(cursor.fail(expected));
    }
    Ok(())
}

impl ObjectVerbPhrase {
    /// The subject a pronoun's verb phrase types (`ObjectAnaphor::typed_by`).
    fn typed_subject(&self, anaphor: ObjectAnaphor) -> ConditionObjectReference {
        match self {
            Self::Satisfies(predicate) => anaphor.typed_by(predicate),
            Self::Zone { .. } | Self::Cast { .. } => anaphor.object,
        }
    }
}

/// `its controller has|controls ...` (CR 108.4): a player-state proposition
/// of the shared player grammar whose subject is the controller of the one
/// object the shared resolver named (`Destroy target creature. If its
/// controller has more than four cards in hand`, `as long as its controller
/// has seven or more cards in their graveyard`). An `other` exclusion in
/// the proposition is relative to that object, which no controlled count
/// represents: it is refused instead of excluding the source.
fn recognize_object_controller_state_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
    object: ConditionObjectReference,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.object-controller.object");
    // An Aura's or Equipment's static ability whose subject the parent did
    // not prove to be the attached permanent: `its` could name the source
    // or that permanent, whose controllers differ (CR 301.5, 303.4).
    cursor.require(
        context.program.is_some()
            || context.subject_object.is_some()
            || context.source_attachment.is_none(),
        "the object whose controller `its controller` names: the source or the permanent it is attached to, as the ability's subject proves",
    )?;
    let ConditionObjectReference::Permanent(reference) = object else {
        return Err(cursor.fail("a permanent or bound object whose controller the condition reads"));
    };
    cursor.require(
        !matches!(reference, PermanentEffectReference::TargetSet(_)),
        "one object whose controller the condition reads",
    )?;
    cursor.consume("controller")?;
    let subject = ConditionPlayerSubject::ObjectController(reference);
    cursor.enter("condition.object-controller.other");
    let other = (0..12)
        .take_while(|offset| {
            cursor
                .peek_ahead(*offset)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";" | ":"))
        })
        .any(|offset| word_is(cursor, offset, "other") || word_is(cursor, offset, "another"));
    cursor.require(
        !other,
        "a controlled count without an `other` exclusion relative to the named object",
    )?;
    cursor.enter("condition.object-controller.verb");
    let proposition = if word_is(cursor, 0, "has") {
        cursor.consume("has")?;
        recognize_player_possession_proposition(cursor, subject)?
    } else {
        cursor.consume("controls")?;
        recognize_controlled_permanents_proposition(cursor)?
    };
    Ok(player_state_atom(PlayerStateConditionNode {
        subject,
        proposition,
    }))
}

/// What the verb phrase after a referenced object states.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ObjectVerbPhrase {
    /// The shared object predicate (`is red`, `has flying`, `shares a
    /// creature type with this creature`, `entered this turn`).
    Satisfies(ObjectPredicate),
    /// `is [not] [still] on the battlefield`, `is in your graveyard`.
    Zone {
        zones: Vec<ConditionZone>,
        negated: bool,
    },
    /// `was cast`, `wasn't cast`, `was cast from your hand`: the cast record
    /// the ability's own source keeps.
    Cast {
        zone: Option<SourceCastZone>,
        negated: bool,
        /// `from anywhere other than ZONE`: the object was cast, from
        /// another zone. `negated` already includes it for the source.
        complement: bool,
    },
}

/// The width of a copula (`is`, `was`, `isn't`, `wasn't`, `is not`) at the
/// cursor and whether it negates; `copula_read` after `it's` (an optional
/// `not` only).
fn object_copula_width(cursor: &OracleTokenCursor<'_>, copula_read: bool) -> Option<(usize, bool)> {
    let (width, negated) = if copula_read {
        (0, false)
    } else if word_is(cursor, 0, "is") || word_is(cursor, 0, "was") {
        (1, false)
    } else if super::contraction_is(cursor, 0, "isn", "t")
        || super::contraction_is(cursor, 0, "wasn", "t")
    {
        (1, true)
    } else {
        return None;
    };
    if !negated && word_is(cursor, width, "not") {
        return Some((width + 1, true));
    }
    Some((width, negated))
}

/// The zones of `[still] ZONE [or ZONE]...` at `offset`, with the phrase
/// width. `still` restates that the object has not left the zone; it adds no
/// condition (CR 400.7: a new object would not be this one).
pub(in crate::oracle::canonical) fn object_zones_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(Vec<ConditionZone>, usize)> {
    let mut width = usize::from(word_is(cursor, offset, "still"));
    let (first, first_width) = ConditionZone::at(cursor, offset + width)?;
    width += first_width;
    let mut zones = vec![first];
    while word_is(cursor, offset + width, "or")
        && let Some((zone, zone_width)) = ConditionZone::at(cursor, offset + width + 1)
    {
        zones.push(zone);
        width += 1 + zone_width;
    }
    Some((zones, width))
}

/// The verb phrase after a referenced object. In order: a relative-clause
/// verb phrase of the shared object query (`shares a color with ...`,
/// `entered this turn`, `is attached to a creature`), the cast record of the
/// source (`was cast`), a zone (`is still on the battlefield`), and the
/// copula or possession predicates of `recognize_object_state_predicate`.
fn recognize_object_verb_phrase(
    cursor: &mut OracleTokenCursor<'_>,
    copula_read: bool,
) -> MachineResult<ObjectVerbPhrase> {
    cursor.enter("condition.sentence.object.verb");
    if !copula_read && super::relative_predicate_starts(cursor) {
        cursor.enter("condition.sentence.object.relative-predicate");
        return super::recognize_relative_predicate(cursor).map(ObjectVerbPhrase::Satisfies);
    }
    if !copula_read
        && (word_is(cursor, 0, "was") || super::contraction_is(cursor, 0, "wasn", "t"))
        && word_is(cursor, 1, "cast")
    {
        cursor.enter("condition.sentence.object.cast");
        let negated = !word_is(cursor, 0, "was");
        consume_current(cursor)?;
        cursor.consume("cast")?;
        if !word_is(cursor, 0, "from") {
            return Ok(ObjectVerbPhrase::Cast {
                zone: None,
                negated,
                complement: false,
            });
        }
        cursor.consume("from")?;
        let (zone, complement) = recognize_cast_zone(cursor)?;
        cursor.require(!(negated && complement), "one negation of a cast origin")?;
        return Ok(ObjectVerbPhrase::Cast {
            zone: Some(zone),
            negated: negated || complement,
            complement,
        });
    }
    if let Some((copula_width, negated)) = object_copula_width(cursor, copula_read)
        && let Some((zones, zones_width)) = object_zones_at(cursor, copula_width)
    {
        cursor.enter("condition.sentence.object.zone");
        for _ in 0..copula_width + zones_width {
            consume_current(cursor)?;
        }
        return Ok(ObjectVerbPhrase::Zone { zones, negated });
    }
    recognize_object_state_predicate(cursor, copula_read).map(ObjectVerbPhrase::Satisfies)
}

/// Lexical lookahead: a pronoun subject (`its`, `it's`, `it`) of a condition
/// over an object its parent bound itself.
pub(in crate::oracle::canonical) fn bound_pronoun_predicate_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_is(cursor, 0, "its")
        || word_is(cursor, 0, "it")
        || super::contraction_is(cursor, 0, "it", "s")
}

/// The predicate a pronoun's verb phrase states over an object the parent
/// bound itself (the target of the instruction the condition guards, read
/// when that instruction resolves): `its power is less than or equal to
/// EXPR`, `it's white`, `it has flying`, `it shares a color with ...`. The
/// verb phrase is the one of every referenced object; a zone or a cast
/// record is no characteristic of the target and fails, and so does a
/// predicate without a battlefield filter (it would match every object).
pub(in crate::oracle::canonical) fn recognize_bound_pronoun_predicate(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ObjectPredicate> {
    cursor.enter("condition.bound-object.subject");
    let predicate = if word_is(cursor, 0, "its") {
        cursor.consume("its")?;
        cursor.enter("condition.bound-object.property");
        let property = recognize_selector_numeric_property(cursor)?;
        cursor.enter("condition.bound-object.copula");
        cursor.require(
            word_is(cursor, 0, "is") || word_is(cursor, 0, "was"),
            "`is` or `was` after the possessed property",
        )?;
        consume_current(cursor)?;
        cursor.enter("condition.bound-object.comparison");
        let (operator, right, halved) = recognize_comparison_tail(cursor)?;
        cursor.require(!halved, "a whole operand of the property comparison")?;
        let right = match right {
            ConditionNumber::Integer(value) => NumericExpression::from(value),
            ConditionNumber::Expression(expression) => expression,
            _ => return Err(cursor.fail("a numeric operand of the property comparison")),
        };
        ObjectPredicate::NumericComparison {
            left: property,
            operator,
            right: Box::new(right),
        }
    } else {
        let copula_read = super::contraction_is(cursor, 0, "it", "s");
        cursor.require(
            copula_read || word_is(cursor, 0, "it"),
            "the bound-object anaphor `it`, `it's` or `its`",
        )?;
        consume_current(cursor)?;
        match recognize_object_verb_phrase(cursor, copula_read)? {
            ObjectVerbPhrase::Satisfies(predicate) => predicate,
            ObjectVerbPhrase::Zone { .. } | ObjectVerbPhrase::Cast { .. } => {
                cursor.enter("condition.bound-object.characteristic");
                return Err(cursor.fail(
                    "a characteristic of the bound target (its zone or cast record is not one)",
                ));
            }
        }
    };
    cursor.enter("condition.bound-object.filter");
    cursor.require(
        predicate.supports_domain(ObjectKind::Permanent)
            && !crate::oracle::canonical::effects::lower_permanent_object_predicate(&predicate)
                .is_null(),
        "a characteristic of the bound permanent that lowers to a nonempty filter",
    )?;
    Ok(predicate)
}

/// The atom a referenced object and its verb phrase state.
fn finish_object_verb_phrase(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
    object: ConditionObjectReference,
    phrase: ObjectVerbPhrase,
) -> MachineResult<ConditionAtom> {
    match phrase {
        ObjectVerbPhrase::Satisfies(predicate) => {
            finish_referenced_object(cursor, context, object, predicate)
                .map(ConditionAtom::ObjectSatisfies)
        }
        ObjectVerbPhrase::Zone { zones, negated } => {
            cursor.enter("condition.sentence.object.zone-of-function");
            // A static or triggered ability of a card functions from its
            // zone of function (CR 113.6): only its parent can declare one
            // outside the battlefield, which this condition does not.
            let continuous = matches!(
                context.scope,
                ConditionScope::Static | ConditionScope::TriggerGuard | ConditionScope::Unless
            );
            // The intervening `if` of a triggered ability states the zone
            // it functions from (`if this card is in your graveyard`, `if
            // NAME is in the command zone [or on the battlefield]`): the
            // triggered parent lifts it into the ability's zone of function
            // (`SourceZoneOfFunction`) and keeps it as the condition
            // rechecked on resolution.
            let declared_by_trigger = context.scope == ConditionScope::TriggerGuard
                && !negated
                && super::SourceZoneOfFunction::from_zones(&zones).is_some();
            cursor.require(
                !(continuous
                    && object == ConditionObjectReference::SOURCE
                    && zones != [ConditionZone::Battlefield]
                    && !declared_by_trigger),
                "a zone of function the ability's parent declares for its source outside the battlefield (CR 113.6)",
            )?;
            cursor.enter("condition.sentence.object.zone-object");
            cursor.require(
                !matches!(
                    object,
                    ConditionObjectReference::DepartedTarget(_)
                        | ConditionObjectReference::CostPaid(_)
                ),
                "an object whose current zone the condition can read",
            )?;
            Ok(ConditionAtom::ObjectZone(ObjectZoneConditionNode {
                object,
                zones,
                negated,
            }))
        }
        ObjectVerbPhrase::Cast {
            zone,
            negated,
            complement,
        } => {
            cursor.enter("condition.sentence.object.cast-record");
            // `Whenever a creature enters, if it was cast` / `if it wasn't
            // cast`: the record the observed permanent keeps (CR 601.2a).
            if let Some(observed) = observed_cast_record_object(object) {
                cursor.require(
                    zone.is_none() || !negated || complement,
                    "`wasn't cast` without an origin for a permanent the event observed",
                )?;
                cursor.require(
                    zone.is_none_or(|zone| zone == SourceCastZone::Hand),
                    "`from your hand`; a permanent does not remember another cast zone",
                )?;
                return Ok(ConditionAtom::CastFact(CastFactNode {
                    spell: CastSpellReference::ObservedPermanent {
                        object: observed,
                        by_controller: false,
                    },
                    fact: CastFact::Cast { zone, negated },
                }));
            }
            cursor.require(
                object == ConditionObjectReference::SOURCE,
                "the cast record of the ability's own source or of the permanent the triggering event observed (another object's cast is not recorded)",
            )?;
            // A permanent remembers whether it was cast and whether from a
            // hand (CR 601.2a); any other origin is not kept for it.
            cursor.require(
                zone.is_none_or(|zone| zone == SourceCastZone::Hand),
                "`from your hand`; a permanent does not remember another cast zone",
            )?;
            Ok(ConditionAtom::CastFact(CastFactNode {
                spell: CastSpellReference::Source(LocalObjectReference::SourceSelf),
                fact: CastFact::Cast { zone, negated },
            }))
        }
    }
}

/// `you control|controlled|don't control|didn't control|did not control`
/// before a bound object reference (`it`, `that NOUN`): the verb's width
/// after `you` and whether it is negated. A counted query (`you control a
/// Forest`) is the controlled-permanent comparison's, not this atom's.
fn object_control_verb(cursor: &OracleTokenCursor<'_>) -> Option<(usize, bool)> {
    if !word_is(cursor, 0, "you") {
        return None;
    }
    let (width, negated) = if word_is(cursor, 1, "control") || word_is(cursor, 1, "controlled") {
        (1, false)
    } else if (super::contraction_is(cursor, 1, "don", "t")
        || super::contraction_is(cursor, 1, "didn", "t"))
        && word_is(cursor, 2, "control")
    {
        (2, true)
    } else if (word_is(cursor, 1, "do") || word_is(cursor, 1, "did"))
        && word_is(cursor, 2, "not")
        && word_is(cursor, 3, "control")
    {
        (3, true)
    } else {
        return None;
    };
    let mut object = cursor.clone();
    object.advance_to(cursor.position() + 1 + width).ok()?;
    super::bound_object_reference_starts(&object).then_some((width, negated))
}

/// `you controlled it`, `you didn't control that permanent` (CR 108.4): the
/// controller relation of one bound permanent, which the runtime reads as
/// last known information once the permanent left (CR 608.2h). The object
/// is resolved like every object condition subject; nothing is guessed.
fn recognize_object_control_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
    width: usize,
    negated: bool,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.object-control.subject");
    cursor.consume("you")?;
    for _ in 0..width {
        consume_current(cursor)?;
    }
    cursor.enter("condition.object-control.object");
    let object = if cursor.peek().is_some_and(super::is_source_anaphor) {
        consume_current(cursor)?;
        resolve_object_anaphor(cursor, context)?
    } else {
        let program = cursor.require_value(
            context.program,
            "a nominal anaphor of an effect program's proven antecedent",
        )?;
        let environment = condition_binding_environment(cursor, program.effects);
        ConditionObjectReference::Permanent(recognize_nominal_object_read(cursor, &environment)?)
    };
    cursor.enter("condition.object-control.permanent");
    cursor.require(
        matches!(object, ConditionObjectReference::Permanent(_)),
        "a permanent whose controller (or last known controller) the condition reads",
    )?;
    Ok(ConditionAtom::ObjectControl(ObjectControlConditionNode {
        object,
        negated,
    }))
}

/// A player predicate after a copula.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlayerCopulaPredicate {
    /// `the monarch` (CR 724.1).
    Monarch,
    /// `the starting player` (CR 103.1).
    StartingPlayer,
    /// `poisoned`: one or more poison counters (CR 122.1f, glossary).
    Poisoned,
}

fn player_copula_predicate_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(PlayerCopulaPredicate, usize)> {
    if word_is(cursor, offset, "the") && word_is(cursor, offset + 1, "monarch") {
        Some((PlayerCopulaPredicate::Monarch, 2))
    } else if word_is(cursor, offset, "the")
        && word_is(cursor, offset + 1, "starting")
        && word_is(cursor, offset + 2, "player")
    {
        Some((PlayerCopulaPredicate::StartingPlayer, 3))
    } else if word_is(cursor, offset, "poisoned") {
        Some((PlayerCopulaPredicate::Poisoned, 1))
    } else {
        None
    }
}

/// A player copula at `offset`: its width, whether it negates and whether
/// it is past (`is`, `are`, `was`, `were`, their contracted negations, and
/// a following `not`).
fn player_copula_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<(usize, bool, bool)> {
    let raw = cursor
        .peek_ahead(offset)?
        .replace('\u{2019}', "'")
        .to_ascii_lowercase();
    let (negated, past) = match raw.as_str() {
        "is" | "are" => (false, false),
        "was" | "were" => (false, true),
        "isn't" | "aren't" => (true, false),
        "wasn't" | "weren't" => (true, true),
        _ => return None,
    };
    if !negated && word_is(cursor, offset + 1, "not") {
        return Some((2, true, past));
    }
    Some((1, negated, past))
}

/// The subject and copula of a player predicate at the cursor.
struct PlayerCopulaParts {
    /// `None` for a bound player (`that player`, `defending player`), which
    /// the binding environment resolves.
    subject: Option<ConditionPlayerSubject>,
    subject_width: usize,
    copula_width: usize,
    negated: bool,
    past: bool,
}

impl PlayerCopulaParts {
    fn width(&self) -> usize {
        self.subject_width + self.copula_width
    }
}

fn player_copula_parts(cursor: &OracleTokenCursor<'_>) -> Option<PlayerCopulaParts> {
    // `you're [not]`: the subject and the copula in one token.
    if super::contraction_is(cursor, 0, "you", "re") {
        let negated = word_is(cursor, 1, "not");
        return Some(PlayerCopulaParts {
            subject: Some(ConditionPlayerSubject::Controller),
            subject_width: 1,
            copula_width: usize::from(negated),
            negated,
            past: false,
        });
    }
    let (subject, subject_width) = player_predicate_subject_at(cursor)?;
    let (copula_width, negated, past) = player_copula_at(cursor, subject_width)?;
    Some(PlayerCopulaParts {
        subject,
        subject_width,
        copula_width,
        negated,
        past,
    })
}

/// The player subject of a player predicate at the cursor and its width:
/// `you`, a quantified player (`an opponent`), or a bound player (`that
/// player`, `defending player`, `None`) the binding environment resolves.
fn player_predicate_subject_at(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(Option<ConditionPlayerSubject>, usize)> {
    if word_is(cursor, 0, "you") {
        Some((Some(ConditionPlayerSubject::Controller), 1))
    } else if let Some((quantifier, population)) = super::quantified_player_head(cursor) {
        Some((
            Some(ConditionPlayerSubject::Quantified {
                quantifier,
                population,
            }),
            2,
        ))
    } else if (word_is(cursor, 0, "that") || word_is(cursor, 0, "defending"))
        && word_is(cursor, 1, "player")
    {
        Some((None, 2))
    } else {
        None
    }
}

/// `went first`, `didn't go first`, `did not go first` at `offset`, with an
/// optional `this game`: the verb form of the starting player (CR 103.1,
/// 103.8). Its width and whether it is negated.
fn went_first_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<(usize, bool)> {
    let (verb, negated) = if word_is(cursor, offset, "went") && word_is(cursor, offset + 1, "first")
    {
        (2, false)
    } else if super::contraction_is(cursor, offset, "didn", "t")
        && word_is(cursor, offset + 1, "go")
        && word_is(cursor, offset + 2, "first")
    {
        (3, true)
    } else if word_is(cursor, offset, "did")
        && word_is(cursor, offset + 1, "not")
        && word_is(cursor, offset + 2, "go")
        && word_is(cursor, offset + 3, "first")
    {
        (4, true)
    } else {
        return None;
    };
    let game =
        if word_is(cursor, offset + verb, "this") && word_is(cursor, offset + verb + 1, "game") {
            2
        } else {
            0
        };
    Some((verb + game, negated))
}

/// The offset of `was beheld` after `a|an QUALITY` within the
/// current clause (before `,`, `.` or `;`).
fn beheld_copula_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    if !word_is(cursor, 0, "a") && !word_is(cursor, 0, "an") {
        return None;
    }
    let mut offset = 1;
    loop {
        let raw = cursor.peek_ahead(offset)?;
        if matches!(raw, "," | "." | ";") {
            return None;
        }
        if word_is(cursor, offset, "was") && word_is(cursor, offset + 1, "beheld") {
            return Some(offset);
        }
        offset += 1;
    }
}

/// ```text
/// Beheld := ("a" | "an") QUALITY "was" "beheld"
/// ```
///
/// The spell's optional behold additional cost was paid (CR 701.4a,
/// 601.2b). The quality is the shared object query without a controller,
/// as the behold action reads it; card composition binds the atom to the
/// face's behold cost of the same quality and rejects any other producer.
fn recognize_beheld_atom(
    cursor: &mut OracleTokenCursor<'_>,
    copula: usize,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.cast-choice.beheld.quality");
    let copula = cursor.position() + copula;
    consume_current(cursor)?;
    let query = cursor.bounded(copula, |cursor| recognize_object_query(cursor))?;
    cursor.require(
        query.controller.is_none() && !query.exclude_source,
        "a beheld quality without a controller or `other`",
    )?;
    cursor.enter("condition.cast-choice.beheld.verb");
    cursor.consume_phrase(&["was", "beheld"])?;
    Ok(ConditionAtom::CastChoice(CastChoiceNode {
        choice: CastChoice::AdditionalCostPaid {
            beheld: Some(query.predicate),
        },
        negated: false,
    }))
}

/// The clause tail that fixes a fact at the time its spell became cast.
const AS_CAST_TAIL: [&str; 5] = ["as", "you", "cast", "this", "spell"];

/// The offset of `as you cast this spell` after the cursor within the
/// current clause (before `,`, `.` or `;`).
fn as_cast_tail_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let mut offset = 0;
    loop {
        let raw = cursor.peek_ahead(offset)?;
        if matches!(raw, "," | "." | ";") {
            return None;
        }
        if AS_CAST_TAIL
            .iter()
            .enumerate()
            .all(|(index, word)| word_is(cursor, offset + index, word))
        {
            return Some(offset);
        }
        offset += 1;
    }
}

/// The past-tense verb of one cast-time fact at `offset`.
fn as_cast_fact_verb_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    word_is(cursor, offset, "revealed") || word_is(cursor, offset, "controlled")
}

/// ```text
/// AsCast := "you" Fact ("or" Fact)* "as" "you" "cast" "this" "spell"
/// Fact   := "revealed" ("a" | "an") CARD-QUERY
///         | "controlled" ("a" | "an" | "another") PERMANENT-QUERY
/// ```
///
/// Facts of the caster fixed as the source spell became cast (CR 601.2):
/// the shared subject and the `as you cast this spell` tail scope every
/// coordinated fact, so the disjunction is one cast-record atom. A revealed
/// card is the payment of the spell's optional reveal additional cost; the
/// controlled permanent is the shared presence query, evaluated at cast
/// time instead of at resolution. `None` (nothing consumed) when the clause
/// has no such tail.
fn try_recognize_as_cast_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<ConditionAtom>> {
    if !word_is(cursor, 0, "you") || !as_cast_fact_verb_at(cursor, 1) {
        return Ok(None);
    }
    let Some(tail_offset) = as_cast_tail_offset(cursor) else {
        return Ok(None);
    };
    let tail = cursor.position() + tail_offset;
    cursor.enter("condition.as-cast.subject");
    cursor.consume("you")?;
    let mut facts = Vec::new();
    loop {
        cursor.enter("condition.as-cast.fact");
        // A fact ends at the next `or VERB` or at the shared tail.
        let start = cursor.position();
        let end = (1..tail - start)
            .find(|&offset| {
                word_is(cursor, offset, "or") && as_cast_fact_verb_at(cursor, offset + 1)
            })
            .map_or(tail, |offset| start + offset);
        let revealed = word_is(cursor, 0, "revealed");
        cursor.require(
            revealed || word_is(cursor, 0, "controlled"),
            "`revealed` or `controlled` after the shared subject",
        )?;
        consume_current(cursor)?;
        let fact = if revealed {
            cursor.bounded(end, |cursor| {
                cursor.enter("condition.as-cast.revealed-card");
                cursor.require(
                    word_is(cursor, 0, "a") || word_is(cursor, 0, "an"),
                    "`a`/`an` before the revealed card query",
                )?;
                consume_current(cursor)?;
                let predicate = recognize_search_card_selector(cursor, false)?;
                cursor.require(
                    predicate.supports_domain(ObjectKind::Card),
                    "a card-domain query for the revealed card",
                )?;
                Ok(CastTimeFact::Revealed(predicate))
            })?
        } else {
            cursor.bounded(end, |cursor| {
                cursor.enter("condition.as-cast.controlled-permanent");
                match recognize_controlled_permanent_presence_after_verb(cursor)?.into_atom() {
                    ConditionAtom::Compare(comparison) => Ok(CastTimeFact::State(comparison)),
                    _ => Err(cursor.fail("the controller's permanent presence comparison")),
                }
            })?
        };
        facts.push(fact);
        if cursor.position() == tail {
            break;
        }
        cursor.consume("or")?;
    }
    cursor.enter("condition.as-cast.tail");
    cursor.consume_phrase(&AS_CAST_TAIL)?;
    Ok(Some(ConditionAtom::CastChoice(CastChoiceNode {
        choice: CastChoice::AsCast(facts),
        negated: false,
    })))
}

/// `you went first`, `you didn't go first this game`, `an opponent went
/// first`: whether the player took the game's first turn (CR 103.1), the
/// starting-player designation of the player copula in its verb form.
/// `None` (nothing consumed) when no such verb follows a player subject.
fn try_recognize_went_first_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<ConditionAtom>> {
    let Some((Some(subject), subject_width)) = player_predicate_subject_at(cursor) else {
        return Ok(None);
    };
    let Some((verb_width, negated)) = went_first_at(cursor, subject_width) else {
        return Ok(None);
    };
    cursor.enter("condition.player-went-first");
    for _ in 0..subject_width + verb_width {
        consume_current(cursor)?;
    }
    Ok(Some(ConditionAtom::PlayerDesignation(
        PlayerDesignationNode {
            designation: PlayerDesignation::StartingPlayer,
            held: !negated,
            subject,
        },
    )))
}

/// `you're the monarch`, `an opponent is the monarch`, `defending player is
/// poisoned`, `you weren't the starting player`: a player subject, a copula
/// and a player predicate. `None` (nothing consumed) when no player
/// predicate follows a player copula, so the other readers keep the clause.
fn try_recognize_player_copula_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<ConditionAtom>> {
    let Some(parts) = player_copula_parts(cursor) else {
        return Ok(None);
    };
    let Some((predicate, predicate_width)) = player_copula_predicate_at(cursor, parts.width())
    else {
        return Ok(None);
    };
    cursor.enter("condition.player-copula.subject");
    let subject = match parts.subject {
        Some(subject) => {
            for _ in 0..parts.subject_width {
                consume_current(cursor)?;
            }
            subject
        }
        None => super::recognize_condition_player_subject(cursor)?,
    };
    cursor.enter("condition.player-copula.copula");
    for _ in 0..parts.copula_width {
        consume_current(cursor)?;
    }
    cursor.enter("condition.player-copula.tense");
    // A designation held now is not a record of a past one; the starting
    // player is a fact of the game in either tense.
    cursor.require(
        !parts.past || predicate == PlayerCopulaPredicate::StartingPlayer,
        "the present tense of a player's current state (a past state is not recorded)",
    )?;
    cursor.enter("condition.player-copula.predicate");
    for _ in 0..predicate_width {
        consume_current(cursor)?;
    }
    let designation = match predicate {
        PlayerCopulaPredicate::Poisoned => {
            let counter = crate::oracle::counter_name::CounterName::from_parts(["poison"])
                .ok_or_else(|| cursor.fail("the poison counter name"))?;
            let threshold = if parts.negated {
                CountThreshold {
                    operator: ThresholdOperator::AtMost,
                    value: 0,
                }
            } else {
                CountThreshold::at_least(1)
            };
            return Ok(Some(ConditionAtom::Compare(ConditionComparison::measured(
                subject,
                PlayerStateMeasure::PlayerCounters(counter),
                threshold,
            ))));
        }
        PlayerCopulaPredicate::Monarch => PlayerDesignation::Monarch,
        PlayerCopulaPredicate::StartingPlayer => PlayerDesignation::StartingPlayer,
    };
    cursor.enter("condition.player-copula.designation-subject");
    // The defending player of a static combat check is bound by its
    // measures only (`condition_reads_defending_player`); a designation of
    // that player has no such binding and is refused, never guessed.
    cursor.require(
        !matches!(
            subject,
            ConditionPlayerSubject::DefendingPlayer | ConditionPlayerSubject::OpponentsTogether
        ),
        "the controller, a quantified player or the triggering event's player as the designation holder",
    )?;
    Ok(Some(ConditionAtom::PlayerDesignation(
        PlayerDesignationNode {
            designation,
            held: !parts.negated,
            subject,
        },
    )))
}

/// `it's [not] POSSESSOR turn`, `it is [not] ...`, `it isn't ...` where
/// POSSESSOR is `their`, `that player's` or `an opponent's`: the width of
/// the subject and copula, whether it negates, and the possessor's width.
fn player_turn_parts(cursor: &OracleTokenCursor<'_>) -> Option<(usize, bool, usize)> {
    let (mut width, mut negated) = if super::contraction_is(cursor, 0, "it", "s") {
        (1, false)
    } else if word_is(cursor, 0, "it") && word_is(cursor, 1, "is") {
        (2, false)
    } else if word_is(cursor, 0, "it") && super::contraction_is(cursor, 1, "isn", "t") {
        (2, true)
    } else {
        return None;
    };
    if !negated && word_is(cursor, width, "not") {
        width += 1;
        negated = true;
    }
    let possessor = if word_is(cursor, width, "their") {
        1
    } else if (word_is(cursor, width, "that")
        && super::contraction_is(cursor, width + 1, "player", "s"))
        || (word_is(cursor, width, "an")
            && super::contraction_is(cursor, width + 1, "opponent", "s"))
    {
        2
    } else {
        return None;
    };
    word_is(cursor, width + possessor, "turn").then_some((width, negated, possessor))
}

/// `it's not their turn` (the player the triggering event records),
/// `it's an opponent's turn` (CR 102.1, 500.1): whose turn it is, for a
/// player other than the controller. `their` without a recorded event
/// player is a committed diagnostic.
fn recognize_player_turn_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.player-turn.subject");
    let (width, negated, possessor) = player_turn_parts(cursor)
        .ok_or_else(|| cursor.fail("`it's [not] their|that player's|an opponent's turn`"))?;
    for _ in 0..width {
        consume_current(cursor)?;
    }
    cursor.enter("condition.player-turn.possessor");
    let player = if word_is(cursor, 0, "an") {
        ConditionPlayerSubject::Quantified {
            quantifier: PlayerQuantifier::Some,
            population: PlayerPopulation::Opponents,
        }
    } else {
        let environment = installed_binding_environment(cursor);
        let event_player = context
            .program
            .is_some_and(|program| program.effects.frame.event_player)
            || environment.frame.event_player;
        cursor.require(
            event_player && environment.player.is_none() && environment.player_target.is_none(),
            "the one player the triggering event records for `their turn`",
        )?;
        ConditionPlayerSubject::EventPlayer
    };
    for _ in 0..possessor {
        consume_current(cursor)?;
    }
    cursor.enter("condition.player-turn.turn");
    cursor.consume("turn")?;
    Ok(ConditionAtom::PlayerTurn(PlayerTurnNode {
        player,
        is_turn: !negated,
    }))
}

/// The environment a condition's nominal anaphor reads: the condition
/// position's proven antecedent (its scope may be the one after the gated
/// action of a postposed condition), with the declared selector the
/// enclosing program published for that same antecedent when the condition
/// context does not carry it (`Target creature you control gains
/// indestructible until end of turn. Draw a card if that creature has a
/// +1/+1 counter on it.`). The selector belongs to the one declaration both
/// name; a different antecedent is never borrowed.
fn condition_binding_environment(
    cursor: &OracleTokenCursor<'_>,
    effects: &EffectRecognitionContext,
) -> BindingEnvironment {
    let mut environment = BindingEnvironment::for_permanent_context(effects);
    let installed = installed_binding_environment(cursor);
    // The program's published antecedents outside the permanent scope: the
    // one object an earlier action selected or moved, and the latest
    // declared target that need not be a permanent (a countered spell).
    inherit_installed_action_result(&mut environment, cursor);
    environment.declared_target = installed.declared_target.clone();
    if environment.object.is_none() {
        // The singular object the program parent installed for this action
        // (`Counter target spell. If that spell ...`) when the context
        // proves none of its own.
        environment.object = installed.object;
    } else if let (Some(object), Some(published)) = (environment.object.as_mut(), installed.object)
        && object.selector.is_none()
        && object.reference == published.reference
    {
        object.selector = published.selector;
    }
    environment
}

/// Reads `read` with the binding environment a condition's bound-object
/// references resolve in, the scope of the one shared resolver: at an
/// effect-program position, the program's proven antecedents
/// (`condition_binding_environment`); elsewhere, the installed environment
/// whose clause subject is the object the parent's subject names (the
/// source of a static ability, or the permanent it is attached to). A
/// parent whose subject names no object leaves `it` without an antecedent,
/// which its reader refuses with a committed diagnostic.
pub(in crate::oracle::canonical) fn with_condition_reference_scope<T>(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> T,
) -> T {
    let environment = match context.program {
        Some(program) => condition_binding_environment(cursor, program.effects),
        None => {
            let mut environment = installed_binding_environment(cursor);
            if environment.subject.is_none() {
                environment.subject = condition_subject_object(context);
            }
            environment
        }
    };
    let enclosing = cursor.replace_binding_environment(Some(std::sync::Arc::new(environment)));
    let result = read(cursor);
    cursor.replace_binding_environment(enclosing);
    result
}

/// Outside a program, the permanent the parent's subject names: the
/// attached permanent a static ability's subject is, else its source.
fn condition_subject_object(context: &ConditionContext<'_>) -> Option<PermanentEffectReference> {
    match context.subject_object {
        Some(ConditionObjectReference::Permanent(reference)) => Some(reference),
        Some(_) => None,
        None => context
            .source_subject
            .then_some(PermanentEffectReference::Source(
                LocalObjectReference::SourceSelf,
            )),
    }
}

/// The width of a possession verb at the cursor (`has`, `had`, `have`,
/// `doesn't have`, `didn't have`, `does not have`, `did not have`) and
/// whether its auxiliary negates it.
fn possession_verb_width(cursor: &OracleTokenCursor<'_>) -> Option<(usize, bool)> {
    if word_is(cursor, 0, "has") || word_is(cursor, 0, "had") || word_is(cursor, 0, "have") {
        return Some((1, false));
    }
    let auxiliary = super::contraction_is(cursor, 0, "doesn", "t")
        || super::contraction_is(cursor, 0, "didn", "t")
        || super::contraction_is(cursor, 0, "don", "t");
    if auxiliary && word_is(cursor, 1, "have") {
        return Some((2, true));
    }
    let full = word_is(cursor, 0, "does") || word_is(cursor, 0, "did") || word_is(cursor, 0, "do");
    (full && word_is(cursor, 1, "not") && word_is(cursor, 2, "have")).then_some((3, true))
}

/// The verb phrase after a referenced object: a copula with a registered
/// status list or a shared object query, or a possession verb (negated by
/// its auxiliary) with what the object has. `copula_read` is true after
/// `it's`.
fn recognize_object_state_predicate(
    cursor: &mut OracleTokenCursor<'_>,
    copula_read: bool,
) -> MachineResult<ObjectPredicate> {
    cursor.enter("condition.sentence.object.verb");
    let mut negated = false;
    if !copula_read {
        if let Some((width, possession_negated)) = possession_verb_width(cursor) {
            // `has` / `doesn't have`: the singular verb of one object, whose
            // counters are `on it|him|her`, never `on them`.
            let singular_verb = word_is(cursor, 0, "has")
                || super::contraction_is(cursor, 0, "doesn", "t")
                || word_is(cursor, 0, "does");
            for _ in 0..width {
                consume_current(cursor)?;
            }
            cursor.enter("condition.sentence.object.possession");
            cursor.require(
                !(singular_verb && super::counter_qualifier_plural_location(cursor, 0)),
                "a singular counter location (`on it`) agreeing with the singular possession verb",
            )?;
            let predicate = recognize_possessed_characteristic_list(cursor)?;
            return Ok(if possession_negated {
                ObjectPredicate::Not(Box::new(predicate))
            } else {
                predicate
            });
        }
        let verb = cursor
            .peek()
            .map(|raw| raw.replace('\u{2019}', "'").to_ascii_lowercase())
            .ok_or_else(|| cursor.fail("`is`, `was`, `isn't`, `wasn't`, `has` or `had`"))?;
        match verb.as_str() {
            "is" | "was" => consume_current(cursor)?,
            "isn't" | "wasn't" => {
                consume_current(cursor)?;
                negated = true;
            }
            _ => {
                return Err(cursor.fail(
                    "`is`, `was`, `isn't`, `wasn't`, `has`, `had`, `doesn't have` or `didn't have`",
                ));
            }
        }
    }
    if word_is(cursor, 0, "not") {
        cursor.consume("not")?;
        negated = !negated;
    }
    cursor.enter("condition.sentence.object.characteristic");
    let predicate = if let Some(history) = recognize_passive_history_status(cursor)? {
        history
    } else if let Some(statuses) = recognize_status_list(cursor)? {
        statuses
    } else {
        // `another QUERY` (`If that's another creature`): an object other
        // than the ability's source, the shared identity relation negated
        // and anchored on the source, composed with the query's predicate.
        let another = word_is(cursor, 0, "another");
        if word_is(cursor, 0, "a") || word_is(cursor, 0, "an") || another {
            consume_current(cursor)?;
        }
        let query = recognize_object_query(cursor)?;
        cursor.enter("condition.sentence.object.relation");
        cursor.require(
            query.controller.is_none(),
            "an object characteristic without a controller relation",
        )?;
        if another {
            ObjectPredicate::Intersection(vec![
                ObjectPredicate::Not(Box::new(ObjectPredicate::Relation(
                    ObjectRelation::Related(super::RelatedObject {
                        kind: super::ObjectRelationKind::IsAnchor,
                        anchor: super::RelationAnchor::Object(PermanentEffectReference::Source(
                            LocalObjectReference::SourceSelf,
                        )),
                    }),
                ))),
                query.predicate,
            ])
        } else {
            query.predicate
        }
    };
    Ok(if negated {
        ObjectPredicate::Not(Box::new(predicate))
    } else {
        predicate
    })
}

/// A passive history participle after the object's copula (`was dealt
/// damage this turn`, `wasn't dealt damage this turn`, CR 120.1): the same
/// `WasDealtDamageThisTurn` status the relative clause `that was dealt
/// damage this turn` states, read after the copula (and its negation) the
/// caller already consumed. `None` when the participle is not there; a
/// participle with another scope (`dealt damage this way`) is left to the
/// restated-result grammar.
fn recognize_passive_history_status(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<ObjectPredicate>> {
    if !(word_is(cursor, 0, "dealt")
        && word_is(cursor, 1, "damage")
        && word_is(cursor, 2, "this")
        && word_is(cursor, 3, "turn"))
    {
        return Ok(None);
    }
    cursor.enter("condition.sentence.object.history-participle");
    for _ in 0..4 {
        consume_current(cursor)?;
    }
    Ok(Some(ObjectPredicate::Status(
        ObjectStatus::WasDealtDamageThisTurn,
    )))
}

/// A coordinated list of what one object has (`has flying and a +1/+1
/// counter on it`, `has first strike or double strike`): each item is a
/// possessed characteristic of the same object, composed by the
/// coordinator. A coordinator not followed by a possessed characteristic is
/// left to the enclosing condition list (`it has flying and you control
/// ...`); mixing `and` with `or` is refused instead of guessing a grouping.
fn recognize_possessed_characteristic_list(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ObjectPredicate> {
    let mut items = vec![recognize_possessed_characteristic(cursor)?];
    let mut coordinator: Option<bool> = None;
    loop {
        let conjunction = if word_is(cursor, 0, "and") {
            true
        } else if word_is(cursor, 0, "or") {
            false
        } else {
            break;
        };
        let mut next = cursor.clone();
        consume_current(&mut next)?;
        if !possessed_characteristic_starts(&next) {
            break;
        }
        cursor.enter("condition.sentence.object.possession-list");
        cursor.require(
            coordinator.is_none_or(|previous| previous == conjunction),
            "one coordinator in a list of possessed characteristics",
        )?;
        coordinator = Some(conjunction);
        consume_current(cursor)?;
        items.push(recognize_possessed_characteristic(cursor)?);
    }
    Ok(match (items.len(), coordinator) {
        (1, _) => items.pop().expect("one possessed characteristic"),
        (_, Some(false)) => ObjectPredicate::Union(items),
        _ => ObjectPredicate::Intersection(items),
    })
}

/// What an object has after a possession verb: the predicate a `with`
/// qualifier of the shared object query states for the same object (`has a
/// +1/+1 counter on it` is `with a +1/+1 counter on it`). In order:
/// counters (CR 122.1), the chosen name (CR 201.2), a comparative property
/// (`greater power than this creature`), a keyword ability without or with
/// parameters (`flying`, `first strike`, `toxic`, `a cycling ability`), and
/// a numeric property comparison (`mana value 2 or less`).
pub(in crate::oracle::canonical) fn recognize_possessed_characteristic(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ObjectPredicate> {
    // `has a +1/+1 counter on it`, `had no counters on it`, `has three or
    // more quest counters on it`: the shared counter qualifier.
    if super::counter_qualifier_starts(cursor, 0) {
        return super::recognize_counter_qualifier(cursor);
    }
    // `has the chosen name`, `has that name` (CR 201.2, 608.2d): the shared
    // chosen-name relation `with the chosen name` reads, with the same proof
    // of an earlier `choose` of the program; outside a program it has no
    // producer.
    if word_is(cursor, 0, "the") && word_is(cursor, 1, "chosen") && word_is(cursor, 2, "name")
        || word_is(cursor, 0, "that") && word_is(cursor, 1, "name")
    {
        cursor.enter("condition.sentence.object.chosen-name");
        cursor.require(
            super::resolution_choice_in_scope(cursor),
            "a card name an earlier `choose` instruction of this program records",
        )?;
        let width = if word_is(cursor, 0, "the") { 3 } else { 2 };
        for _ in 0..width {
            consume_current(cursor)?;
        }
        return Ok(ObjectPredicate::Relation(ObjectRelation::ChosenName));
    }
    if comparative_operator_at(cursor, 0).is_some() {
        return recognize_possessed_comparative(cursor);
    }
    // `has flying`, `has first strike`: the shared parameterless keyword.
    if cursor.peek().is_some_and(keyword_possession_word) {
        cursor.enter("condition.sentence.object.keyword");
        return recognize_parameterless_keyword(cursor).map(ObjectPredicate::HasKeyword);
    }
    // `has toxic`, `has a kicker ability` (CR 702): a keyword ability with
    // parameters, the qualifier atom of `with toxic`.
    let article = usize::from(word_is(cursor, 0, "a") || word_is(cursor, 0, "an"));
    if let Some(keyword) = cursor
        .peek_ahead(article)
        .and_then(KeywordAbilityName::from_oracle_word)
    {
        cursor.enter("condition.sentence.object.keyword-ability");
        for _ in 0..=article {
            consume_current(cursor)?;
        }
        if article == 1 {
            cursor.consume("ability")?;
        }
        return Ok(ObjectPredicate::Qualifier(ObjectQualifier::KeywordAbility(
            keyword,
        )));
    }
    // `has the greatest power or is tied for greatest power among creatures
    // on the battlefield` (CR 107.1): the object's property reaches the
    // extremum of a battlefield population.
    if word_is(cursor, 0, "the")
        && cursor
            .peek_ahead(1)
            .and_then(super::extremum_function)
            .is_some()
    {
        return recognize_possessed_superlative(cursor);
    }
    cursor.enter("condition.sentence.object.property");
    let property = recognize_selector_numeric_property(cursor)?;
    cursor.enter("condition.sentence.object.comparison");
    recognize_numeric_property_comparison_tail(cursor, property)
}

/// `the EXTREMUM PROPERTY [among POPULATION] or is tied for [the] EXTREMUM
/// PROPERTY [among POPULATION]`, after a possession verb (CR 107.1): the
/// object's property compared with the shared aggregate of one battlefield
/// population, which the object belongs to. The tie makes the comparison
/// inclusive (`>=` the greatest, `<=` the least), evaluated when the
/// condition is checked. The population is stated once, before or after
/// the tie; the strict form (no tie) and a restated different extremum,
/// property or population are refused instead of approximated.
fn recognize_possessed_superlative(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ObjectPredicate> {
    cursor.enter("condition.sentence.object.superlative");
    cursor.consume("the")?;
    let raw = cursor.peek().unwrap_or_default().to_owned();
    let function = cursor.require_value(
        super::extremum_function(&raw),
        "`greatest`, `highest`, `least` or `lowest`",
    )?;
    cursor.consume(&raw)?;
    let property = recognize_selector_numeric_property(cursor)?;
    let stated = recognize_superlative_population(cursor)?;
    cursor.enter("condition.sentence.object.superlative.tie");
    let copula = word_is(cursor, 1, "is") || word_is(cursor, 1, "was");
    cursor.require(
        word_is(cursor, 0, "or") && copula && word_is(cursor, 2, "tied"),
        "`or is tied for ...`: an object that may share the extremum (the strict superlative is not read)",
    )?;
    for _ in 0..3 {
        consume_current(cursor)?;
    }
    let restated = if word_is(cursor, 0, "for") {
        cursor.consume("for")?;
        if word_is(cursor, 0, "the") {
            cursor.consume("the")?;
        }
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.require(
            super::extremum_function(&raw) == Some(function),
            "the same extremum restated after `tied for`",
        )?;
        cursor.consume(&raw)?;
        let restated_property = recognize_selector_numeric_property(cursor)?;
        cursor.require(
            restated_property == property,
            "the same property restated after `tied for`",
        )?;
        recognize_superlative_population(cursor)?
    } else {
        None
    };
    cursor.enter("condition.sentence.object.superlative.population");
    let population = match (stated, restated) {
        (Some(population), None) | (None, Some(population)) => population,
        (Some(first), Some(second)) if first == second => first,
        (Some(_), Some(_)) => {
            return Err(cursor.fail("one population restated by the tie"));
        }
        (None, None) => {
            return Err(cursor.fail(
                "the population the superlative ranks (`among creatures on the battlefield`)",
            ));
        }
    };
    let extremum = ObjectAggregateNode {
        function,
        property: AggregateProperty::from_selector(property),
        objects: AggregateObjects::Permanents(population),
        require_members: true,
    }
    .into_expression()
    .ok_or_else(|| cursor.fail("a numeric property ranked by the superlative"))?;
    Ok(ObjectPredicate::NumericComparison {
        left: property,
        operator: match function {
            AggregateFunction::Least => NumericComparisonOperator::LessThanOrEqual,
            _ => NumericComparisonOperator::GreaterThanOrEqual,
        },
        right: Box::new(extremum),
    })
}

/// `among POPULATION` after a superlative: the battlefield collection of the
/// shared aggregate reader, or `None` when no population is stated here.
fn recognize_superlative_population(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<ObjectQueryNode>> {
    if !word_is(cursor, 0, "among") {
        return Ok(None);
    }
    cursor.consume("among")?;
    match super::recognize_aggregate_operand(cursor)? {
        AggregateObjects::Permanents(query) => Ok(Some(query)),
        _ => Err(cursor.fail("a population of battlefield permanents")),
    }
}

/// Lexical lookahead after a possession verb: a characteristic
/// `recognize_possessed_characteristic` reads that is no player measure
/// (counters, the chosen name, a comparative property, a keyword ability).
/// A bare numeric property (`has 10 or less life`) is left to its reader.
pub(in crate::oracle::canonical) fn possessed_characteristic_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let article = usize::from(word_is(cursor, 0, "a") || word_is(cursor, 0, "an"));
    super::counter_qualifier_starts(cursor, 0)
        || (word_is(cursor, 0, "the") && word_is(cursor, 1, "chosen") && word_is(cursor, 2, "name"))
        || comparative_operator_at(cursor, 0).is_some()
        || cursor.peek().is_some_and(keyword_possession_word)
        || cursor
            .peek_ahead(article)
            .and_then(KeywordAbilityName::from_oracle_word)
            .is_some()
}

/// A word that begins a parameterless keyword (`flying`, `first strike`,
/// `double strike`); a numeric property (`mana value`, `power`,
/// `toughness`) never does.
fn keyword_possession_word(raw: &str) -> bool {
    let property = ["mana", "power", "toughness"]
        .iter()
        .any(|word| raw.eq_ignore_ascii_case(word));
    !property
        && (parameterless_keyword_from_oracle_word(raw).is_some()
            || raw.eq_ignore_ascii_case("first")
            || raw.eq_ignore_ascii_case("double"))
}

/// Width of `[equal or] greater|lesser` at `offset` and the operator it
/// states for the object against its anchor (CR 107.1).
fn comparative_operator_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(usize, NumericComparisonOperator)> {
    let inclusive = word_is(cursor, offset, "equal") && word_is(cursor, offset + 1, "or");
    let at = if inclusive { offset + 2 } else { offset };
    let raw = cursor.peek_ahead(at)?.to_ascii_lowercase();
    let operator = match (raw.as_str(), inclusive) {
        ("greater", false) => NumericComparisonOperator::GreaterThan,
        ("lesser", false) => NumericComparisonOperator::LessThan,
        ("greater", true) => NumericComparisonOperator::GreaterThanOrEqual,
        ("lesser", true) => NumericComparisonOperator::LessThanOrEqual,
        _ => return None,
    };
    Some((at + 1 - offset, operator))
}

/// `greater power than this creature`, `greater power or toughness than
/// Hulkling`, `lesser mana value than that creature` (CR 107.1): each
/// property of the object compared with the same property of the anchor,
/// a disjunction over `or`. The anchor is the ability's source or a bound
/// object the shared binding environment resolves; its property is the
/// shared bound-object read (live, else last known information).
fn recognize_possessed_comparative(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ObjectPredicate> {
    cursor.enter("condition.sentence.object.comparative");
    let (width, operator) = cursor.require_value(
        comparative_operator_at(cursor, 0),
        "`greater`, `lesser`, `equal or greater` or `equal or lesser`",
    )?;
    for _ in 0..width {
        consume_current(cursor)?;
    }
    cursor.enter("condition.sentence.object.comparative-property");
    let mut properties = vec![recognize_selector_numeric_property(cursor)?];
    while word_is(cursor, 0, "or") && !word_is(cursor, 1, "than") {
        cursor.consume("or")?;
        properties.push(recognize_selector_numeric_property(cursor)?);
    }
    cursor.enter("condition.sentence.object.comparative-anchor");
    cursor.consume("than")?;
    let anchor = if super::bound_object_reference_starts(cursor) {
        let environment = installed_binding_environment(cursor);
        super::recognize_bound_object_reference(cursor, &environment)?
    } else {
        let names = cursor.source_names().to_vec();
        PermanentEffectReference::Source(recognize_source_reference(cursor, &names, None)?)
    };
    let mut comparisons = Vec::with_capacity(properties.len());
    for property in properties {
        let right = super::bound_object_numeric_property(
            anchor,
            property,
            ObjectPredicate::ObjectKind(ObjectKind::Permanent),
        )
        .map_err(|expected| cursor.fail(expected))?;
        comparisons.push(ObjectPredicate::NumericComparison {
            left: property,
            operator,
            right: Box::new(right),
        });
    }
    Ok(if comparisons.len() == 1 {
        comparisons.remove(0)
    } else {
        ObjectPredicate::Union(comparisons)
    })
}

/// `tapped`, `attacking`, `monstrous`, `enchanted or equipped`: registered
/// statuses and designations of the object, one or a coordinated list with
/// one connector (their union or intersection). `None` when no registered
/// status starts here, so that the shared object query reads the phrase.
fn recognize_status_list(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<ObjectPredicate>> {
    let status_at = |cursor: &OracleTokenCursor<'_>, offset: usize| {
        cursor
            .peek_ahead(offset)
            .and_then(super::lookup_status_predicate)
    };
    // `attacking alone` (CR 506.5) is one status of two words.
    if word_is(cursor, 0, "attacking") && word_is(cursor, 1, "alone") {
        cursor.enter("condition.sentence.object.attacking-alone");
        cursor.consume_phrase(&["attacking", "alone"])?;
        return Ok(Some(ObjectPredicate::Status(ObjectStatus::AttackingAlone)));
    }
    let Some(first) = status_at(cursor, 0) else {
        return Ok(None);
    };
    // A status adjective that modifies a following noun (`a tapped
    // creature`) belongs to the object query.
    let ends_here = |cursor: &OracleTokenCursor<'_>, offset: usize| {
        cursor.peek_ahead(offset).is_none_or(|raw| {
            matches!(
                raw.to_ascii_lowercase().as_str(),
                "," | "." | "and" | "or" | ";" | ":"
            )
        })
    };
    if !ends_here(cursor, 1) {
        return Ok(None);
    }
    cursor.enter("condition.sentence.object.status");
    consume_current(cursor)?;
    let mut members = vec![first];
    let mut connector: Option<String> = None;
    while (word_is(cursor, 0, "or") || word_is(cursor, 0, "and"))
        && status_at(cursor, 1).is_some()
        && ends_here(cursor, 2)
    {
        let word = cursor
            .peek()
            .expect("the connector was checked")
            .to_ascii_lowercase();
        cursor.require(
            connector.as_deref().is_none_or(|previous| previous == word),
            "one connector in a status list",
        )?;
        consume_current(cursor)?;
        let member = status_at(cursor, 0).expect("the status was checked");
        consume_current(cursor)?;
        members.push(member);
        connector = Some(word);
    }
    Ok(Some(match (members.len(), connector.as_deref()) {
        (1, _) => members.pop().expect("one status was read"),
        (_, Some("and")) => ObjectPredicate::Intersection(members),
        _ => ObjectPredicate::Union(members),
    }))
}

/// The width of `there is|are` / `there's` at the cursor, if present.
fn existential_width(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    if super::contraction_is(cursor, 0, "there", "s") {
        Some(1)
    } else if word_is(cursor, 0, "there") && (word_is(cursor, 1, "is") || word_is(cursor, 1, "are"))
    {
        Some(2)
    } else {
        None
    }
}

/// Lexical lookahead: `there is|are QUANTITY [KIND] counter(s) on ...`, the
/// existential form of a counter count on one object. A zone count (`there
/// are N cards in your graveyard`) is not this form.
fn existential_counter_follows(cursor: &OracleTokenCursor<'_>) -> bool {
    let Some(start) = existential_width(cursor) else {
        return false;
    };
    for offset in start..start + 7 {
        let Some(raw) = cursor.peek_ahead(offset) else {
            return false;
        };
        if raw.eq_ignore_ascii_case("counter") || raw.eq_ignore_ascii_case("counters") {
            return word_is(cursor, offset + 1, "on");
        }
        if matches!(raw, "," | "." | ";") || raw.eq_ignore_ascii_case("in") {
            return false;
        }
    }
    false
}

/// `there are no KIND counters on OBJECT`, `there is a KIND counter on it`,
/// `there are N or more counters on this permanent`: the number of counters
/// on one referenced object (CR 122.1), read with the shared threshold and
/// counter name, and tested with the shared object predicate. The object is
/// resolved like the subject of any object condition; it is never guessed.
fn recognize_existential_counter_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ReferencedObjectConditionNode> {
    cursor.enter("condition.existential-counter.existential");
    let width = existential_width(cursor).ok_or_else(|| cursor.fail("`there is|are`"))?;
    for _ in 0..width {
        consume_current(cursor)?;
    }
    cursor.enter("condition.existential-counter.quantity");
    let threshold = recognize_count_threshold(cursor, true)?;
    let (minimum, maximum) = match threshold.operator {
        ThresholdOperator::AtLeast => (threshold.value, None),
        ThresholdOperator::AtMost => (0, Some(threshold.value)),
        ThresholdOperator::Exactly => (threshold.value, Some(threshold.value)),
    };
    cursor.enter("condition.existential-counter.kind");
    let counter = if word_is(cursor, 0, "counter") || word_is(cursor, 0, "counters") {
        None
    } else {
        Some(recognize_counter_name(cursor)?)
    };
    cursor.enter("condition.existential-counter.noun");
    cursor.require(
        word_is(cursor, 0, "counter") || word_is(cursor, 0, "counters"),
        "`counter` or `counters`",
    )?;
    consume_current(cursor)?;
    cursor.enter("condition.existential-counter.location");
    cursor.consume("on")?;
    cursor.enter("condition.existential-counter.object");
    let object = if word_is(cursor, 0, "it") {
        cursor.consume("it")?;
        resolve_object_anaphor(cursor, context)?
    } else {
        recognize_source_reference(cursor, context.name_links, context.name_failure)?;
        ConditionObjectReference::SOURCE
    };
    finish_referenced_object(
        cursor,
        context,
        object,
        ObjectPredicate::HasCounter(CounterPresence {
            counter,
            minimum,
            maximum,
        }),
    )
}

/// `it` denotes exactly one proven singular antecedent: a permanent subject,
/// the latest declared card target, or the current card-collection result.
/// Outside an effect program, `it` denotes the source when the parent's
/// subject is its source.
pub(in crate::oracle::canonical) fn resolve_object_anaphor(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionObjectReference> {
    resolve_typed_object_anaphor(cursor, context).map(|anaphor| anaphor.object)
}

/// A pronoun's antecedent, with the card the same position also proves when
/// the permanent a card action put onto the battlefield is the default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ObjectAnaphor {
    object: ConditionObjectReference,
    /// The card antecedent (the card result or the declared card) of the
    /// card action that put `object` onto the battlefield. The card and the
    /// permanent it became are one antecedent typed by noun kind (CR 400.7):
    /// a predicate only a card has (`it's a land card`) names the card.
    card: Option<ConditionObjectReference>,
}

impl ObjectAnaphor {
    const fn one(object: ConditionObjectReference) -> Self {
        Self { object, card: None }
    }

    /// The reading the predicate types: the default antecedent when the
    /// predicate is evaluable in its domain, else the card when only a card
    /// answers it. Nothing else is guessed; a predicate neither answers
    /// keeps the domain diagnostic of `finish_referenced_object`.
    fn typed_by(self, predicate: &ObjectPredicate) -> ConditionObjectReference {
        match self.card {
            Some(card)
                if !predicate.supports_domain(condition_object_domain(self.object))
                    && predicate.supports_domain(condition_object_domain(card)) =>
            {
                card
            }
            _ => self.object,
        }
    }
}

fn resolve_typed_object_anaphor(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ObjectAnaphor> {
    cursor.enter("condition.sentence.object.antecedent");
    let Some(program) = context.program else {
        if let Some(subject) = context.subject_object {
            return Ok(ObjectAnaphor::one(subject));
        }
        cursor.require(
            context.source_subject,
            "`it` that denotes the ability's own source",
        )?;
        return Ok(ObjectAnaphor::one(ConditionObjectReference::SOURCE));
    };
    let mut candidates = Vec::new();
    if let Some(reference) = super::permanent_subject::proven_read_antecedent(program.effects) {
        candidates.push(ConditionObjectReference::Permanent(reference));
    }
    if let Some(binding) = program.card_target {
        candidates.push(ConditionObjectReference::CardTarget(binding));
    }
    if program.card_focus {
        candidates.push(ConditionObjectReference::CardFocus);
    }
    // Precedence typed by noun kind (CR 400.7): the card the latest card
    // action put onto the battlefield became the permanent that action
    // moved, so the singular card result and that permanent are one
    // antecedent, read as the permanent (`Return target creature card from
    // your graveyard to the battlefield. If it's an Angel, ...`) unless the
    // predicate is one only the card has (`if it's a land card`). The scope
    // is the moved permanent only right after the move, whose card action
    // is then the latest one the card focus reads.
    let mut card = None;
    if candidates.contains(&ConditionObjectReference::Permanent(
        PermanentEffectReference::Observed(TypedObservedEventObject::MovedOntoBattlefield),
    )) {
        let cards = candidates
            .iter()
            .copied()
            .filter(|candidate| {
                matches!(
                    candidate,
                    ConditionObjectReference::CardFocus | ConditionObjectReference::CardTarget(_)
                )
            })
            .collect::<Vec<_>>();
        if let [one] = cards.as_slice() {
            let one = *one;
            card = Some(one);
            candidates.retain(|candidate| *candidate != one);
        } else if cards.is_empty() {
            // The card an earlier action selected (`reveal the top card of
            // your library. You may put that card onto the battlefield if
            // it's a permanent card`) is the card the move puts there.
            card = lexical_result_card(cursor, program);
        }
    }
    match candidates.as_slice() {
        [reference] => {
            let card = match card {
                Some(card) => Some(card),
                None => lexical_card_alternative(cursor, program, *reference),
            };
            Ok(ObjectAnaphor {
                object: *reference,
                card: card.filter(|card| card != reference),
            })
        }
        // No permanent subject and no card result: the program's other
        // published antecedents, in the one binding environment (a declared
        // spell or `any target`, an action result, the cast record).
        [] => {
            let environment = condition_binding_environment(cursor, program.effects);
            match resolve_condition_pronoun(&environment) {
                Ok(antecedent) => Ok(ObjectAnaphor::one(
                    ConditionObjectReference::from_antecedent(antecedent),
                )),
                // The object the parent's frame names as the subject `it`
                // restates (an event condition's occurrence subject) when
                // the program proves no antecedent of its own.
                Err(_) if context.subject_object.is_some() => Ok(ObjectAnaphor::one(
                    context
                        .subject_object
                        .expect("the parent's subject object is present"),
                )),
                Err(expected) => event_subject_source(
                    &environment,
                    &installed_binding_environment(cursor),
                    program.effects,
                )
                .map(ObjectAnaphor::one)
                .ok_or_else(|| cursor.fail(expected)),
            }
        }
        _ => Err(cursor.fail("exactly one proven antecedent for the pronoun, not several")),
    }
}

/// The source a trigger's event names as its subject (`Whenever this
/// creature attacks`, `When you cycle this card`) is the frame antecedent of
/// a condition pronoun once an earlier action closed the program's lexical
/// object scope without publishing an object of its own (`Whenever Viv
/// attacks, draw a card if her power is 4 or greater`, CR 603.2, 608.2c).
/// Any declared or chosen object of the program (`tap target creature and
/// target artifact` leaves two candidates), an object set, a card target,
/// an action result, another event subject or a cast record keeps its own
/// reading: `None`, and the caller's diagnostic stands.
fn event_subject_source(
    environment: &BindingEnvironment,
    installed: &BindingEnvironment,
    effects: &EffectRecognitionContext,
) -> Option<ConditionObjectReference> {
    let SourceAnaphorBinding::EventSubject(source) = effects.source_anaphor_binding else {
        return None;
    };
    (installed.declared_objects.is_empty()
        && installed.chosen_objects.is_empty()
        && installed.objects.is_none()
        && installed.card_target.is_none()
        && installed.result_object.is_none()
        && environment.declared_target.is_none()
        && environment.result_object.is_none()
        && environment.object.is_none()
        && !environment.frame.event_spell
        && environment
            .frame
            .event_object
            .as_ref()
            .is_none_or(|slot| !slot.subject))
    .then_some(ConditionObjectReference::Permanent(
        PermanentEffectReference::Source(source),
    ))
}

/// The card a pronoun may name instead of its default antecedent when that
/// default is only the ability's frame object (the source or the event's
/// object, no lexical scope of the program): the one card an earlier action
/// of the program selected or moved (`When this creature dies, reveal the
/// top card of your library. If it's a land card, ...`, CR 608.2c). It is
/// the typed alternative of `ObjectAnaphor::typed_by`, taken only by a
/// predicate that the default antecedent cannot answer and the card can (CR
/// 400.7); a lexical permanent scope keeps its own antecedent.
fn lexical_card_alternative(
    cursor: &OracleTokenCursor<'_>,
    program: &SentenceConditionContext<'_>,
    default: ConditionObjectReference,
) -> Option<ConditionObjectReference> {
    let frame_default = matches!(default, ConditionObjectReference::Permanent(_))
        && matches!(
            program.effects.permanent_subject_scope,
            super::permanent_subject::PermanentSubjectScope::AbilityContext
        );
    frame_default
        .then(|| lexical_result_card(cursor, program))
        .flatten()
}

/// The one card (not a permanent) an earlier action of the program selected
/// or moved, as a condition subject. A sacrificed permanent is not the card
/// it became (CR 400.7), so its result is none.
fn lexical_result_card(
    cursor: &OracleTokenCursor<'_>,
    program: &SentenceConditionContext<'_>,
) -> Option<ConditionObjectReference> {
    let environment = condition_binding_environment(cursor, program.effects);
    environment
        .result_object
        .as_ref()
        .filter(|result| {
            result.number == GrammaticalNumber::Singular
                && !result.reference.permanent
                && result.verb != Some(ActionResultVerb::Sacrificed)
        })
        .map(|result| ConditionObjectReference::Permanent(result.permanent_reference()))
}

fn resolve_card_anaphor(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionObjectReference> {
    cursor.enter("condition.sentence.object.card-antecedent");
    let program = cursor.require_value(
        context.program,
        "an effect program whose card antecedent `that card` names",
    )?;
    match (program.card_target, program.card_focus) {
        (Some(binding), false) => Ok(ConditionObjectReference::CardTarget(binding)),
        (None, true) => Ok(ConditionObjectReference::CardFocus),
        (None, false) => {
            let environment = condition_binding_environment(cursor, program.effects);
            resolve_condition_card(&environment)
                .map(ConditionObjectReference::from_antecedent)
                .map_err(|expected| cursor.fail(expected))
        }
        (Some(_), true) => {
            Err(cursor.fail("exactly one proven card antecedent for `that card`, not several"))
        }
    }
}

/// The registered nominal of one non-possessive token `offset` tokens
/// ahead (`creature`, `permanent`, `artifact`, `card`).
fn plain_nominal_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<TargetNominal> {
    let token = cursor
        .token_slice(cursor.position() + offset, cursor.position() + offset + 1)
        .first()
        .filter(|token| token.token_type != "possessiveTypeWord")?;
    match lookup_object_selector_lexeme(&token.raw) {
        Some(CharacteristicLexeme::CardType(value)) => Some(TargetNominal::CardType(value)),
        Some(CharacteristicLexeme::ObjectDomain(value)) => Some(TargetNominal::Domain(value)),
        _ => None,
    }
}

/// Lexical lookahead for `the VERBed NOUN` as a condition subject: a
/// definite description of an object an action or a cost VERBed (`the
/// sacrificed creature`, `the discarded card`). Its genitive (`the
/// sacrificed creature's power`) is a numeric operand, not this subject.
fn participle_subject_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_is(cursor, 0, "the")
        && cursor
            .peek_ahead(1)
            .and_then(ActionResultVerb::from_word)
            .is_some()
        && plain_nominal_at(cursor, 2).is_some()
}

/// `the VERBed NOUN` (CR 608.2c, 608.2h): the one object an earlier action
/// of this program VERBed when its selection guarantees the nominal (`Exile
/// target enchantment. If the exiled card is a God card`), else the object
/// a cost of this ability VERBed (`Sacrifice another creature: ... If the
/// sacrificed creature was legendary`), whose producing cost the card
/// composition proves (`contextual_binding.rs`). A participle without a
/// producer of either kind is a committed diagnostic.
fn recognize_participle_subject(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionObjectReference> {
    cursor.enter("condition.sentence.object.participle");
    cursor.consume("the")?;
    let verb = cursor
        .peek()
        .and_then(ActionResultVerb::from_word)
        .ok_or_else(|| cursor.fail("the past participle of an object-producing verb"))?;
    consume_current(cursor)?;
    cursor.enter("condition.sentence.object.participle-nominal");
    let nominal = plain_nominal_at(cursor, 0)
        .ok_or_else(|| cursor.fail("a registered card type or object domain nominal"))?;
    consume_current(cursor)?;
    // `the revealed land card`: a card type restated with the card domain
    // noun names the same nominal (CR 205.2a); the card domain adds nothing
    // the card type does not already state for a card result.
    if matches!(nominal, TargetNominal::CardType(_))
        && word_is(cursor, 0, "card")
        && plain_nominal_at(cursor, 0).is_some()
    {
        cursor.enter("condition.sentence.object.participle-card-noun");
        cursor.consume("card")?;
    }
    cursor.enter("condition.sentence.object.participle-antecedent");
    if let Some(program) = context.program {
        let environment = condition_binding_environment(cursor, program.effects);
        if let Some(result) = environment.result_object.as_ref().filter(|result| {
            result.verb == Some(verb)
                && result.number == GrammaticalNumber::Singular
                && selector_names_nominals(&result.selector, &[nominal])
        }) {
            // The card a sacrifice made is another object (CR 400.7); the
            // permanent's last known information is not recorded for it.
            cursor.require(
                result.reference.permanent || verb != ActionResultVerb::Sacrificed,
                SACRIFICED_RESULT_CONDITION,
            )?;
            return Ok(ConditionObjectReference::Permanent(
                PermanentEffectReference::ActionResult(result.reference),
            ));
        }
    }
    let object = match verb {
        ActionResultVerb::Sacrificed => CostPaidConditionObject::SacrificedPermanent,
        ActionResultVerb::Discarded => CostPaidConditionObject::DiscardedCard,
        _ => {
            return Err(cursor.fail(
                "an earlier action of this program that VERBed exactly one object of this nominal, or a sacrifice or discard cost",
            ));
        }
    };
    // The nominal restates the cost's object: a sacrifice pays with a
    // permanent of the named kind, a discard with a card.
    cursor.require(
        match (object, nominal) {
            (CostPaidConditionObject::SacrificedPermanent, TargetNominal::CardType(card_type)) => {
                card_type.is_permanent_type()
            }
            (CostPaidConditionObject::SacrificedPermanent, TargetNominal::Domain(kind)) => {
                kind == ObjectKind::Permanent
            }
            (CostPaidConditionObject::DiscardedCard, TargetNominal::Domain(kind)) => {
                kind == ObjectKind::Card
            }
            (CostPaidConditionObject::DiscardedCard, TargetNominal::CardType(_)) => false,
        },
        "a nominal the paying cost's object has (a permanent kind for a sacrifice, `card` for a discard)",
    )?;
    Ok(ConditionObjectReference::CostPaid(object))
}

/// The binding environment a definite description subject resolves in: the
/// program's condition environment plus the singular targets and chosen
/// objects the program parent published (`declared_objects`,
/// `chosen_objects`), the rows a description restates (CR 608.2c).
fn condition_description_environment(
    cursor: &OracleTokenCursor<'_>,
    effects: &EffectRecognitionContext,
) -> BindingEnvironment {
    let mut environment = condition_binding_environment(cursor, effects);
    let installed = installed_binding_environment(cursor);
    environment.declared_objects = installed.declared_objects;
    environment.chosen_objects = installed.chosen_objects;
    environment
}

/// `the NOUN CONTROLLER VERB-PHRASE` (`If the creature you control entered
/// this turn`), `the ROLE NOUN VERB-PHRASE` (`if the chosen creature has
/// flying`) or `the NOUN VERB-PHRASE` (`if the creature has trample`): a
/// definite description of one object the program declared, chose or
/// recorded, resolved by the shared description resolvers, then the one
/// verb phrase of every referenced object. `the NOUN CONTROLLER` restates a
/// declared target and nothing else reads it, so its missing or ambiguous
/// antecedent is committed; a role or plain description without an
/// antecedent, or without a verb phrase after it, leaves the cursor for the
/// other atom families. Only an effect program publishes these
/// antecedents.
fn try_recognize_definite_subject_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<Option<ConditionAtom>> {
    let Some(program) = context.program else {
        return Ok(None);
    };
    let described = super::definite_description_starts(cursor);
    if !(described
        || super::definite_role_reference_starts(cursor)
        || super::plain_definite_object_anaphor_starts(cursor))
    {
        return Ok(None);
    }
    let environment = condition_description_environment(cursor, program.effects);
    let mut trial = cursor.clone();
    trial.enter("condition.sentence.object.definite-subject");
    let resolved = if described {
        super::recognize_definite_description(&mut trial, &environment)
    } else {
        super::recognize_definite_object_reference(&mut trial, &environment)
    };
    let reference = match resolved {
        Ok(reference) => reference,
        Err(failure) if described => return Err(failure),
        Err(_) => return Ok(None),
    };
    let verb_follows = object_copula_width(&trial, false).is_some()
        || possession_verb_width(&trial).is_some()
        || super::relative_predicate_starts(&trial);
    if !verb_follows {
        return Ok(None);
    }
    *cursor = trial;
    let object = ConditionObjectReference::Permanent(reference);
    refuse_untracked_object_history(cursor)?;
    let past_possession = past_possession_at(cursor);
    let phrase = recognize_object_verb_phrase(cursor, false)?;
    refuse_live_past_possession(cursor, context, object, past_possession)?;
    finish_object_verb_phrase(cursor, context, object, phrase).map(Some)
}

/// The offset of the copula of `all|each OBJECTS [on the battlefield]
/// are|is [not] PREDICATE` before the end of the clause. Lexical lookahead
/// only; `all of ...` and `each of ...` are partitive sets, not this atom.
fn universal_quantity_copula_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    if !(word_is(cursor, 0, "all") || word_is(cursor, 0, "each")) || word_is(cursor, 1, "of") {
        return None;
    }
    (2..14)
        .take_while(|offset| {
            cursor
                .peek_ahead(offset - 1)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";" | ":"))
        })
        .find(|offset| {
            word_is(cursor, *offset, "are")
                || word_is(cursor, *offset, "is")
                || contraction_is(cursor, *offset, "aren", "t")
                || contraction_is(cursor, *offset, "isn", "t")
        })
}

/// `all lands on the battlefield are Islands`, `all nonland permanents you
/// control are white`, `each creature you control is a Wizard`: the
/// universal over a battlefield query of the shared object query, with the
/// predicate of the shared copula reader (CR 109.2). It holds when no member
/// of the query fails the predicate, `Compare(count(QUERY and not
/// PREDICATE), <=, 0)`, so an empty query holds vacuously; the count is the
/// one battlefield permanent count of the located quantities. A subject the
/// query does not read as battlefield permanents leaves the cursor for the
/// other atom families; once it is read, the predicate is committed.
fn try_recognize_universal_quantity_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<ConditionAtom>> {
    let Some(copula) = universal_quantity_copula_offset(cursor) else {
        return Ok(None);
    };
    // CR 110.1: `on the battlefield` restates the permanent domain.
    let located = copula >= 4
        && word_is(cursor, copula - 3, "on")
        && word_is(cursor, copula - 2, "the")
        && word_is(cursor, copula - 1, "battlefield");
    let query_end = cursor.position() + if located { copula - 3 } else { copula };
    let mut trial = cursor.clone();
    trial.enter("condition.universal-quantity.objects");
    consume_current(&mut trial)?;
    let Ok(query) = trial.bounded(query_end, |trial| {
        super::recognize_query_excluding_source(trial, recognize_object_query)
    }) else {
        return Ok(None);
    };
    if !query.denotes_battlefield_permanents() {
        return Ok(None);
    }
    *cursor = trial;
    if located {
        cursor.consume_phrase(&["on", "the", "battlefield"])?;
    }
    cursor.enter("condition.universal-quantity.copula");
    let negated = contraction_is(cursor, 0, "aren", "t") || contraction_is(cursor, 0, "isn", "t");
    consume_current(cursor)?;
    cursor.enter("condition.universal-quantity.predicate");
    let predicate = recognize_object_state_predicate(cursor, true)?;
    let predicate = if negated {
        ObjectPredicate::Not(Box::new(predicate))
    } else {
        predicate
    };
    cursor.enter("condition.universal-quantity.domain");
    cursor.require(
        predicate.supports_domain(ObjectKind::Permanent),
        "a characteristic a battlefield permanent can have",
    )?;
    super::battlefield_permanent_count_atom(
        cursor,
        query,
        Some(ObjectPredicate::Not(Box::new(predicate))),
        CountThreshold {
            operator: ThresholdOperator::AtMost,
            value: 0,
        },
    )
    .map(Some)
}

/// When a referenced object's property is compared (`if its mana value is
/// less than or equal to the number of lands you control`): a condition of
/// an effect program is checked while the program resolves (CR 608.2c), when
/// the runtime object condition evaluates any operand with a value by then
/// (`ComparisonRhsAdmission::ResolvingObjectCondition`). An intervening `if`
/// (CR 603.4) or a static condition has no such evaluator and keeps the
/// literal operands.
fn object_condition_admission(context: &ConditionContext<'_>) -> ComparisonRhsAdmission {
    if context.program.is_some()
        && !matches!(
            context.scope,
            ConditionScope::Static | ConditionScope::TriggerGuard
        )
    {
        ComparisonRhsAdmission::ResolvingObjectCondition
    } else {
        ComparisonRhsAdmission::Literal
    }
}

fn finish_referenced_object(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
    object: ConditionObjectReference,
    predicate: ObjectPredicate,
) -> MachineResult<ReferencedObjectConditionNode> {
    cursor.enter("condition.sentence.object.last-known-information");
    let object = match (object, context.program) {
        (
            ConditionObjectReference::Permanent(PermanentEffectReference::Target(binding)),
            Some(program),
        ) if program.departed_targets.contains(&binding) => {
            // CR 608.2h: an object moved out of the battlefield by an earlier
            // instruction is tested with its last known information: the
            // numeric properties and the type line its departure recorded.
            // Any other characteristic is not captured and is refused
            // instead of being read on the new object.
            cursor.require(
                last_known_information_answers(&predicate),
                "a mana value, power, toughness, type-line, counter, tapped, combat, token, color or this-turn damage characteristic of a moved permanent (its other last-known information is not captured)",
            )?;
            ConditionObjectReference::DepartedTarget(binding)
        }
        _ => object,
    };
    cursor.enter("condition.sentence.object.domain");
    // `if this card is suspended` in the intervening `if` of a triggered
    // ability (CR 702.62b, 113.6): the ability functions from exile, where
    // its source is a card; the guard declares that zone of function
    // (`SourceZoneOfFunction::of_atom`) and stays the rechecked condition.
    // Any other parent reads its source on the battlefield.
    let domain = if object == ConditionObjectReference::SOURCE
        && context.scope == ConditionScope::TriggerGuard
        && super::SourceZoneOfFunction::of_source_predicate(&predicate).is_some()
    {
        ObjectKind::Card
    } else {
        condition_object_domain(object)
    };
    let predicate = if domain == ObjectKind::Card && !predicate.supports_domain(domain) {
        card_reading_of_spell_noun(predicate)
    } else {
        predicate
    };
    cursor.require(
        predicate.supports_domain(domain),
        "a characteristic evaluable in the referenced object's domain",
    )?;
    Ok(ReferencedObjectConditionNode { object, predicate })
}

/// `if it's an instant spell with mana value 2 or less` of a card (CR
/// 601.2a, 109.2): a card is described by the spell it would become, whose
/// characteristics are the card's own, so the explicit `spell` noun is read
/// as `card` and every other characteristic is kept. A predicate without
/// that noun is returned unchanged for the domain check to refuse; a
/// negated `spell` noun is never rewritten.
fn card_reading_of_spell_noun(predicate: ObjectPredicate) -> ObjectPredicate {
    fn rewrite(predicate: ObjectPredicate) -> ObjectPredicate {
        match predicate {
            ObjectPredicate::ObjectKind(ObjectKind::Spell) => {
                ObjectPredicate::ObjectKind(ObjectKind::Card)
            }
            ObjectPredicate::Intersection(operands) => {
                ObjectPredicate::Intersection(operands.into_iter().map(rewrite).collect())
            }
            ObjectPredicate::Union(operands) => {
                ObjectPredicate::Union(operands.into_iter().map(rewrite).collect())
            }
            other => other,
        }
    }
    if !predicate.has_explicit_domain(ObjectKind::Spell) {
        return predicate;
    }
    rewrite(predicate)
}

/// The object domain a condition reads its object in.
fn condition_object_domain(object: ConditionObjectReference) -> ObjectKind {
    match object {
        // The card an earlier action moved off the battlefield or out of a
        // hidden zone is read as that card (CR 400.7).
        ConditionObjectReference::Permanent(PermanentEffectReference::ActionResult(result))
            if !result.permanent =>
        {
            ObjectKind::Card
        }
        ConditionObjectReference::Permanent(_)
        | ConditionObjectReference::DepartedTarget(_)
        | ConditionObjectReference::DistributedSubject => ObjectKind::Permanent,
        ConditionObjectReference::CardTarget(_) | ConditionObjectReference::CardFocus => {
            ObjectKind::Card
        }
        ConditionObjectReference::EventSpell => ObjectKind::Spell,
        ConditionObjectReference::CostPaid(object) => object.domain(),
    }
}

/// Whether a departed permanent's recorded last known information answers
/// the predicate: one numeric property comparison (the captured mana value,
/// power or toughness), or a predicate over what its departure record keeps:
/// the type line, the counters, the tapped and combat status, the token
/// status, its effective colors and the damage it was dealt or dealt this
/// turn (CR 608.2h). Other characteristics are not recorded.
fn last_known_information_answers(predicate: &ObjectPredicate) -> bool {
    fn recorded(predicate: &ObjectPredicate) -> bool {
        match predicate {
            ObjectPredicate::CardType(_)
            | ObjectPredicate::Subtype(_)
            | ObjectPredicate::Supertype(_)
            | ObjectPredicate::HasCounter(_)
            | ObjectPredicate::IsToken
            | ObjectPredicate::Color(_)
            // A batch word is a union of type-line members (CR 207.2c).
            | ObjectPredicate::CharacteristicBatch(_)
            | ObjectPredicate::ObjectKind(ObjectKind::Permanent)
            | ObjectPredicate::Status(
                ObjectStatus::Tapped
                | ObjectStatus::Untapped
                | ObjectStatus::Attacking
                | ObjectStatus::Blocking
                | ObjectStatus::WasDealtDamageThisTurn
                | ObjectStatus::DealtDamageThisTurn
                | ObjectStatus::DepartedToGraveyard,
            ) => true,
            ObjectPredicate::Not(operand) => recorded(operand),
            ObjectPredicate::Intersection(operands) | ObjectPredicate::Union(operands) => {
                !operands.is_empty() && operands.iter().all(recorded)
            }
            _ => false,
        }
    }
    matches!(predicate, ObjectPredicate::NumericComparison { .. }) || recorded(predicate)
}

pub(in crate::oracle::canonical) fn sentence_condition_depends_on_cast_choice(
    condition: &SentenceConditionNode,
) -> bool {
    condition_any(condition, &ConditionAtom::depends_on_cast_choice)
}

#[cfg(test)]
#[path = "sentence_condition_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "sentence_condition_object_atoms_tests.rs"]
mod object_atoms_tests;

#[cfg(test)]
#[path = "sentence_condition_possession_tests.rs"]
mod possession_tests;
