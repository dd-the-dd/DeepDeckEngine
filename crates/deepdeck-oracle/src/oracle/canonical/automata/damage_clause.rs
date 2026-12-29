//! The `DamageDealt` argument frame of the shared clause (`clause.rs`) for
//! the lemma `deal`, active and passive. Each policy names what the parent
//! expects in the slots after the verb; the readers are the existing shared
//! children (effect amounts and recipient groups, the event complement, the
//! replacement threshold and recipients, the event quantity).
//!
//! ```text
//! Active  := deal(s) Arguments
//! Passive := (is|are|be) dealt Arguments          -- recipient as subject
//!          | [Kind] damage would be dealt to R    -- damage as subject
//! ```
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    ClauseAction, ClauseArguments, ClauseFrame, ClauseModality, ClauseSubjectPolicy, ClauseTense,
    DamageDealtComplement, DamageEffectArguments, DamageEventRecipient, DamageKind,
    DamageReplacementContext, NumericExpression, SubjectVerbAgreement, VerbAgreement, VerbLemma,
    Voice, recognize_clause, recognize_damage_dealt_complement, recognize_damage_effect_arguments,
    recognize_damage_kind, recognize_damage_replacement_recipients, recognize_damage_threshold,
    recognize_event_quantity_expression, recognize_numeric_atom,
};

/// The only lemma of this frame.
pub(in crate::oracle::canonical) const DEAL: &[VerbLemma] = &[VerbLemma::Deal];

/// What the parent expects after the damage verb.
#[derive(Clone, Copy)]
pub(in crate::oracle::canonical) enum DamageArguments<'a> {
    /// One-shot effect: `AMOUNT damage to RECIPIENTS` / `damage equal to E`.
    /// The clause subject of the binding environment is the damage source
    /// a possessive amount names.
    Effect,
    /// Event pattern: `[Kind] damage [to RECIPIENT]`.
    EventComplement,
    /// Passive event (the subject is the recipient): `[Kind] damage`.
    PassiveKind,
    /// Replacement event: `[N or more|less] [Kind] damage [to RECIPIENTS]`.
    ReplacementEvent(&'a DamageReplacementContext<'a>),
    /// Passive replacement with the damage as subject: `to RECIPIENTS`.
    ReplacementRecipients(&'a DamageReplacementContext<'a>),
    /// A replacement's modified quantity: `twice that much damage`.
    EventQuantity,
    /// A literal or variable amount: `N damage`.
    AtomAmount,
    /// A relative clause whose head noun is the damage (`damage SOURCE would
    /// deal`, `damage that would be dealt`): the slot was extracted.
    Gapped,
}

impl std::fmt::Debug for DamageArguments<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Effect => "Effect",
            Self::EventComplement => "EventComplement",
            Self::PassiveKind => "PassiveKind",
            Self::ReplacementEvent(_) => "ReplacementEvent",
            Self::ReplacementRecipients(_) => "ReplacementRecipients",
            Self::EventQuantity => "EventQuantity",
            Self::AtomAmount => "AtomAmount",
            Self::Gapped => "Gapped",
        })
    }
}

/// The damage frame as read, one variant per policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum DamageClauseArguments {
    Effect(DamageEffectArguments),
    Complement(DamageDealtComplement),
    Kind(DamageKind),
    /// A passive frame with a bound on the recipient's total.
    BoundedKind(DamageKind, super::DamageAmountBound),
    ReplacementEvent {
        kind: DamageKind,
        minimum: Option<i64>,
        maximum: Option<i64>,
        recipients: Vec<DamageEventRecipient>,
    },
    Recipients(Vec<DamageEventRecipient>),
    Amount(NumericExpression),
    Gapped,
}

fn peek_is(cursor: &OracleTokenCursor<'_>, word: &str) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
}

/// True when the frame starts after the verb: the noun `damage` before the
/// sentence punctuation, or `to` for a passive whose subject was the damage.
pub(in crate::oracle::canonical) fn damage_arguments_claim(
    cursor: &OracleTokenCursor<'_>,
    policy: DamageArguments<'_>,
) -> bool {
    match policy {
        DamageArguments::ReplacementRecipients(_) => return peek_is(cursor, "to"),
        // `is dealt` has no other sense: the passive verb claims its frame,
        // and a missing damage noun is this frame's failure.
        DamageArguments::PassiveKind | DamageArguments::Gapped => return true,
        _ => {}
    }
    (0..)
        .map_while(|offset| cursor.peek_ahead(offset))
        .take_while(|raw| !matches!(*raw, "." | "," | ";" | ":"))
        .any(|raw| raw.eq_ignore_ascii_case("damage"))
}

/// The `subject` of the damage-as-subject passive: `[Kind] damage`.
pub(in crate::oracle::canonical) fn recognize_damage_theme(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<DamageKind> {
    let kind = recognize_damage_kind(cursor)?;
    cursor.enter("clause.damage.theme");
    cursor.consume("damage")?;
    Ok(kind)
}

pub(in crate::oracle::canonical) fn read_damage_arguments(
    cursor: &mut OracleTokenCursor<'_>,
    policy: DamageArguments<'_>,
) -> MachineResult<DamageClauseArguments> {
    Ok(match policy {
        // `AMOUNT damage divided ... among TARGETS` (CR 601.2d): the same
        // amount with a division tail in place of `to RECIPIENTS`.
        DamageArguments::Effect if divided_damage_starts(cursor) => {
            DamageClauseArguments::Effect(recognize_divided_damage_arguments(cursor)?)
        }
        DamageArguments::Effect => {
            DamageClauseArguments::Effect(recognize_damage_effect_arguments(cursor)?)
        }
        DamageArguments::EventComplement => {
            DamageClauseArguments::Complement(recognize_damage_dealt_complement(cursor)?)
        }
        // `is dealt [N or more] [KIND] damage`: a written bound is its own
        // argument shape, so a parent that reads only the kind refuses it.
        DamageArguments::PassiveKind => {
            match super::recognize_bounded_dealt_damage_complement(cursor)? {
                (None, kind) => DamageClauseArguments::Kind(kind),
                (Some(bound), kind) => DamageClauseArguments::BoundedKind(kind, bound),
            }
        }
        DamageArguments::ReplacementEvent(context) => {
            let (minimum, maximum) = recognize_damage_threshold(cursor)?;
            let kind = recognize_damage_kind(cursor)?;
            cursor.enter("replacement.damage-event.noun");
            cursor.consume("damage")?;
            let recipients = if peek_is(cursor, "to") {
                cursor.consume("to")?;
                recognize_damage_replacement_recipients(cursor, context)?
            } else {
                Vec::new()
            };
            DamageClauseArguments::ReplacementEvent {
                kind,
                minimum,
                maximum,
                recipients,
            }
        }
        DamageArguments::ReplacementRecipients(context) => {
            cursor.enter("replacement.damage-event.passive");
            cursor.consume("to")?;
            DamageClauseArguments::Recipients(recognize_damage_replacement_recipients(
                cursor, context,
            )?)
        }
        DamageArguments::EventQuantity => {
            DamageClauseArguments::Amount(recognize_event_quantity_expression(cursor, "damage")?)
        }
        DamageArguments::Gapped => DamageClauseArguments::Gapped,
        DamageArguments::AtomAmount => {
            cursor.enter("replacement.damage.amount");
            let amount = NumericExpression::Atom(recognize_numeric_atom(cursor)?);
            cursor.enter("replacement.damage.resource");
            cursor.consume("damage")?;
            DamageClauseArguments::Amount(amount)
        }
    })
}

/// How damage dealt among a declared target slot is apportioned (CR
/// 601.2d): the division is fixed when the targets are declared and is not
/// changed when a target becomes illegal (CR 608.2b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum DamageDivision {
    /// `divided as you choose`: the controller announces each target's
    /// share with the targets, at least 1 damage each.
    Chosen,
    /// `divided evenly, rounded down`: each declared target is dealt the
    /// amount divided by the number of declared targets, rounded down.
    EvenlyRoundedDown,
}

/// `divided POLICY among TARGETS`: one declared target slot sharing the
/// damage amount of its frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct DividedDamageNode {
    pub targets: super::TargetListNode,
    pub division: DamageDivision,
    /// `If X is N or more, ... divided ... among them instead`
    /// (`divided_amount_rider.rs`).
    pub replacement: Option<super::DividedAmountReplacement>,
}

/// True when the amount of the effect frame is followed by `damage
/// divided`: a lexical probe that stops at the clause punctuation.
fn divided_damage_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let mut offset = 0;
    while let Some(raw) = cursor.peek_ahead(offset) {
        if matches!(raw, "." | "," | ";" | ":") {
            return false;
        }
        if raw.eq_ignore_ascii_case("damage") {
            return cursor
                .peek_ahead(offset + 1)
                .is_some_and(|next| next.eq_ignore_ascii_case("divided"));
        }
        offset += 1;
    }
    false
}

/// The one reader of a division policy (CR 601.2d), shared by the damage
/// frame and the next-N prevention shield:
///
/// ```text
/// Division := "divided" ("as" "you" "choose" | "evenly" "," "rounded" "down" ",")
/// ```
///
/// The caller decides which policies its frame can represent.
pub(in crate::oracle::canonical) fn recognize_damage_division(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<DamageDivision> {
    cursor.enter("effect.damage.divided.policy");
    cursor.consume("divided")?;
    if peek_is(cursor, "as") {
        cursor.consume_phrase(&["as", "you", "choose"])?;
        Ok(DamageDivision::Chosen)
    } else if peek_is(cursor, "evenly") {
        cursor.consume_phrase(&["evenly", ",", "rounded", "down", ","])?;
        Ok(DamageDivision::EvenlyRoundedDown)
    } else {
        Err(cursor.fail("`as you choose` or `evenly, rounded down,`"))
    }
}

/// The division tail of the effect frame (CR 601.2d):
///
/// ```text
/// Divided  := AMOUNT "damage" "divided" Policy "among" Cardinals? TargetList
/// Policy   := "as" "you" "choose"
///           | "evenly" "," "rounded" "down" ","
/// Cardinals := N ("," N)* "," "or"        -- `one, two, or three targets`
/// ```
///
/// The amount is the shared numeric expression and the slot the shared
/// target list with its declared count (`any number of`, `up to N`, `X`).
/// Exactly one damageable slot receives the shares; with a chosen division
/// each declared target is dealt at least 1, so a literal amount bounds the
/// required number of targets.
pub(in crate::oracle::canonical) fn recognize_divided_damage_arguments(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<DamageEffectArguments> {
    cursor.enter("effect.damage.divided.amount");
    let amount = super::recognize_numeric_expression(cursor, None)?;
    cursor.enter("effect.damage.divided.resource");
    cursor.consume("damage")?;
    let division = recognize_damage_division(cursor)?;
    cursor.enter("effect.damage.divided.among");
    cursor.consume("among")?;
    cursor.enter("effect.damage.divided.cardinals");
    let enumerated_minimum = super::recognize_cardinal_enumeration(cursor)?;
    cursor.enter("effect.damage.divided.targets");
    let mut targets =
        super::recognize_target_list_with_counts(cursor, super::TargetCountSupport::Expressed)?;
    cursor.enter("effect.damage.divided.target-slot");
    let [slot] = targets.slots.as_mut_slice() else {
        return Err(cursor.fail("one target declaration that receives the divided damage"));
    };
    cursor.require(
        super::damage_target_supported(&slot.selector),
        "a player, any target, or a damageable permanent selector",
    )?;
    // A literal count is the slot's historical literal cardinality; `X`,
    // `up to X` and `any number of` stay typed for the lowering.
    if let Some(literal) = slot.count.as_ref().and_then(super::TargetCount::literal) {
        slot.cardinality = literal;
        slot.count = None;
    }
    if let Some(minimum) = enumerated_minimum {
        cursor.require(
            slot.count.is_none()
                && minimum < slot.cardinality.minimum
                && slot.cardinality.minimum == slot.cardinality.maximum,
            "an increasing enumeration of target counts (`one, two, or three`)",
        )?;
        slot.cardinality.minimum = minimum;
    }
    if division == DamageDivision::Chosen
        && slot.count.is_none()
        && let NumericExpression::Atom(super::NumericAtom::Integer(value)) = &amount
    {
        cursor.require(
            i64::from(slot.cardinality.minimum) <= *value,
            "no more required targets than damage to divide",
        )?;
    }
    Ok(DamageEffectArguments {
        amount,
        recipient: super::DamageRecipientNode::Divided(DividedDamageNode {
            targets,
            division,
            replacement: None,
        }),
    })
}

/// A damage clause whose subject the parent already read: the verb in the
/// subject's agreement, voice and modality, then the policy's arguments.
pub(in crate::oracle::canonical) fn supplied_damage_frame<'a>(
    agreement: VerbAgreement,
    voice: Voice,
    modality: ClauseModality,
    arguments: DamageArguments<'a>,
) -> ClauseFrame<'a> {
    ClauseFrame {
        subject: ClauseSubjectPolicy::Supplied(agreement),
        modality,
        tense: ClauseTense::Present,
        voice,
        arguments: vec![ClauseArguments::Damage(arguments)],
        lemmas: DEAL,
    }
}

/// The effect frame after a source subject: `deals`, or the bare `deal`
/// after a causative `have`.
pub(in crate::oracle::canonical) fn damage_effect_clause_frame(
    agreement: SubjectVerbAgreement,
) -> ClauseFrame<'static> {
    supplied_damage_frame(
        match agreement {
            SubjectVerbAgreement::Finite => VerbAgreement::ThirdPersonSingular,
            SubjectVerbAgreement::BareInfinitive => VerbAgreement::Base,
        },
        Voice::Active,
        ClauseModality::Indicative,
        DamageArguments::Effect,
    )
}

/// Reads a supplied-subject damage clause; `Ok(None)` makes no claim.
pub(in crate::oracle::canonical) fn recognize_supplied_damage_clause(
    cursor: &mut OracleTokenCursor<'_>,
    frame: &ClauseFrame<'_>,
) -> MachineResult<Option<DamageClauseArguments>> {
    let Some(clause) = recognize_clause(cursor, frame).into_result()? else {
        return Ok(None);
    };
    match clause.action {
        ClauseAction::DealDamage(arguments) => Ok(Some(arguments)),
        _ => Err(cursor.fail("a damage frame")),
    }
}

/// `would deal` (active, the source read by the parent) or `that would be
/// dealt` (passive, after the relative pronoun) with the damage extracted.
pub(in crate::oracle::canonical) fn recognize_relative_damage_clause(
    cursor: &mut OracleTokenCursor<'_>,
    voice: Voice,
) -> MachineResult<()> {
    let frame = supplied_damage_frame(
        VerbAgreement::Base,
        voice,
        ClauseModality::Would,
        DamageArguments::Gapped,
    );
    match recognize_supplied_damage_clause(cursor, &frame)? {
        Some(DamageClauseArguments::Gapped) => Ok(()),
        _ => Err(cursor.fail(match voice {
            Voice::Active => "`would deal`",
            Voice::Passive => "`would be dealt`",
        })),
    }
}

/// The written subject a following `and deals ...` predicate shares: the
/// source of a stat change on the ability's own object (`This creature gets
/// +1/+1 until end of turn and deals 1 damage to each opponent`). Only a
/// fixed or bound singular reference is shared; a declared target keeps its
/// own slots.
pub(in crate::oracle::canonical) fn shared_damage_subject(
    previous: Option<&super::LocalEffectNode>,
) -> Option<super::PermanentOperandNode> {
    // The written subject of the previous predicate, whichever verb read it
    // (`gets +1/+0`, `gains forestwalk`): the coordinated `deals` shares it.
    let subject = match previous? {
        super::LocalEffectNode::ModifyStats(change) => &change.targets,
        super::LocalEffectNode::TemporaryKeywordGrant(grant) => &grant.objects,
        _ => return None,
    };
    match subject {
        source @ super::PermanentOperandNode::Reference(_) => Some(source.clone()),
        // `it gets +2/+2 until end of turn and deals 2 damage to ...`:
        // one bound object, never a declared set.
        source @ super::PermanentOperandNode::BoundReference(reference)
            if !matches!(reference, super::PermanentEffectReference::TargetSet(_)) =>
        {
            Some(source.clone())
        }
        _ => None,
    }
}

/// True at the finite damage verb with its subject elided (`deals N damage`).
pub(in crate::oracle::canonical) fn shared_subject_damage_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    peek_is(cursor, "deals")
        && damage_arguments_claim(
            &{
                let mut after = cursor.clone();
                let _ = after.advance_to(after.position() + 1);
                after
            },
            DamageArguments::Effect,
        )
}

/// True at a recipient reference this reader owns: the reflexive `itself`,
/// the source's `this NOUN`, the attacked `the player or planeswalker ...
/// attacking`, or the singular `them` of an event player.
fn damage_recipient_reference_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    peek_is(cursor, "itself")
        || peek_is(cursor, "them")
        || super::chosen_player_starts(cursor, false)
        || super::damage_source_controller_at(cursor)
        || super::this_object_nominal_at(cursor).is_some()
        || super::current_source_name_at(cursor)
        || (peek_is(cursor, "the")
            && cursor
                .peek_ahead(1)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("player"))
            && cursor
                .peek_ahead(2)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("or"))
            && cursor
                .peek_ahead(3)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("planeswalker")))
}

/// A damage recipient named by a reference before any target (CR 120.1,
/// 608.2c), resolved against the binding environment of the damage clause:
///
/// ```text
/// Reference := "itself"                                  -- the clause subject
///            | "this" NOUN | SOURCE-NAME                 -- the ability source
///            | "the" "player" "or" "planeswalker" ATTACKER "attacking"
///            | "them"                                    -- the event's player
///            | "the" "chosen" "player"                   -- chosen, or stored on entry
/// ATTACKER  := "it's" | "it" "is" | "that" NOUN "is"
/// ```
///
/// `None` makes no claim; a claimed reference without its antecedent is a
/// committed diagnostic, never a new target.
pub(in crate::oracle::canonical) fn recognize_damage_recipient_reference(
    cursor: &mut OracleTokenCursor<'_>,
) -> Option<MachineResult<super::DamageRecipientNode>> {
    if !damage_recipient_reference_starts(cursor) {
        return None;
    }
    Some(read_damage_recipient_reference(cursor))
}

fn read_damage_recipient_reference(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<super::DamageRecipientNode> {
    let environment = super::installed_binding_environment(cursor);
    if peek_is(cursor, "itself") {
        // CR 120.1: the object dealing the damage is dealt it.
        cursor.enter("effect.damage.recipient.reflexive");
        let subject = environment
            .subject
            .ok_or_else(|| cursor.fail("a singular damage source `itself` names"))?;
        cursor.consume("itself")?;
        return Ok(super::DamageRecipientNode::BoundObject(subject));
    }
    if peek_is(cursor, "them") {
        // The singular `they` of a player the event records (`At the
        // beginning of each player's upkeep, ... deals 1 damage to them`).
        cursor.enter("effect.damage.recipient.event-player");
        cursor.require(
            environment.frame.event_player
                && environment.player.is_none()
                && environment.player_target.is_none()
                && environment.objects.is_none(),
            "an event player as the only antecedent of `them`",
        )?;
        cursor.consume("them")?;
        return Ok(super::DamageRecipientNode::BoundPlayer(
            super::BoundPlayerReference::EventPlayer,
        ));
    }
    // `... deals that much damage to that source's controller` (CR 120.1).
    if super::damage_source_controller_at(cursor) {
        super::recognize_damage_source_controller(cursor)?;
        return Ok(super::DamageRecipientNode::BoundPlayer(
            super::BoundPlayerReference::DamageSourceController,
        ));
    }
    if super::chosen_player_starts(cursor, false) {
        cursor.enter("effect.damage.recipient.chosen-player");
        return super::recognize_chosen_player(cursor, &environment)
            .map(super::DamageRecipientNode::BoundPlayer);
    }
    // `... deals damage equal to its power to Polukranos`: the card's own
    // name names the source object (CR 201.5), the same recipient as
    // `this creature`.
    if super::current_source_name_at(cursor) {
        cursor.enter("effect.damage.recipient.source-name");
        let names = cursor.source_names().to_vec();
        let source = super::recognize_source_reference(cursor, &names, None)?;
        return Ok(super::DamageRecipientNode::BoundObject(
            super::PermanentEffectReference::Source(source),
        ));
    }
    if super::this_object_nominal_at(cursor).is_some() {
        cursor.enter("effect.damage.recipient.source");
        cursor.advance_to(cursor.position() + 2)?;
        return Ok(super::DamageRecipientNode::BoundObject(
            super::PermanentEffectReference::Source(super::LocalObjectReference::SourceSelf),
        ));
    }
    cursor.enter("effect.damage.recipient.attacked");
    cursor.consume_phrase(&["the", "player", "or", "planeswalker"])?;
    cursor.require(
        environment.frame.defending_player,
        "an attack event that records what the creature is attacking (CR 506.3)",
    )?;
    let attacker = if peek_is(cursor, "it's") || peek_is(cursor, "it’s") {
        let raw = cursor.peek().expect("a contracted pronoun").to_string();
        cursor.consume(&raw)?;
        attacking_pronoun_antecedent(cursor, &environment)?
    } else if peek_is(cursor, "it") {
        cursor.consume_phrase(&["it", "is"])?;
        attacking_pronoun_antecedent(cursor, &environment)?
    } else {
        let attacker = super::recognize_nominal_object_reference(cursor, &environment)?;
        cursor.consume("is")?;
        attacker
    };
    cursor.enter("effect.damage.recipient.attacked.participle");
    cursor.consume("attacking")?;
    Ok(super::DamageRecipientNode::AttackedRecipient(attacker))
}

/// `it` in `the player or planeswalker it's attacking`: the attacking object
/// of the attack event, else the clause's own subject (`Whenever this
/// creature attacks, it deals ...`).
fn attacking_pronoun_antecedent(
    cursor: &OracleTokenCursor<'_>,
    environment: &super::BindingEnvironment,
) -> MachineResult<super::PermanentEffectReference> {
    environment
        .frame
        .event_object
        .as_ref()
        .filter(|slot| slot.subject && !slot.departed)
        .map(|slot| slot.reference)
        .or(environment.subject)
        .ok_or_else(|| cursor.fail("an attacking creature `it` names"))
}

/// `each other player`, `each player|opponent RELATIVE` at the cursor: a
/// restricted player population as a damage recipient (CR 102.1-102.3,
/// 120.2). Lexical lookahead; an unrestricted `each player|opponent` is the
/// plain player-set recipient.
pub(in crate::oracle::canonical) fn damage_player_population_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    if !word(0, "each") {
        return false;
    }
    if word(1, "other") && word(2, "player") {
        return true;
    }
    if !(word(1, "player") || word(1, "opponent")) {
        return false;
    }
    let mut after_noun = cursor.clone();
    after_noun.advance_to(cursor.position() + 2).is_ok()
        && super::player_relative_clause_starts(&after_noun)
}

/// Reads the restricted population [`damage_player_population_starts`]
/// admits through the shared player-population restriction grammar
/// (`player_set.rs`): `each other player` is every player but the ability
/// controller, and a relative predicate (`who attacked this turn`, `who
/// controls an Elf`) restricts the members. Every member is dealt the full
/// amount (CR 120.2). A second exclusion (`other than PLAYER`) names a
/// player this recipient does not lower and fails at its own state.
pub(in crate::oracle::canonical) fn recognize_damage_player_population(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<super::PlayerPopulationQueryNode> {
    cursor.enter("effect.damage.population");
    let other = cursor
        .peek_ahead(1)
        .is_some_and(|raw| raw.eq_ignore_ascii_case("other"));
    let mut excluding_controller = false;
    let players = if other {
        let (players, excluding) = super::each_other_player_population(cursor);
        excluding_controller = excluding;
        cursor.consume_phrase(&["each", "other", "player"])?;
        players
    } else if cursor
        .peek_ahead(1)
        .is_some_and(|raw| raw.eq_ignore_ascii_case("opponent"))
    {
        cursor.consume_phrase(&["each", "opponent"])?;
        super::PlayerSetReferenceNode::OpponentsOfAbilityController
    } else {
        cursor.consume_phrase(&["each", "player"])?;
        super::PlayerSetReferenceNode::EachPlayer
    };
    if other && !super::player_relative_clause_starts(cursor) {
        return Ok(super::PlayerPopulationQueryNode {
            players,
            excluding_controller,
            except: None,
            predicate: None,
            unique: false,
        });
    }
    let context = super::PlayerRelativeContext {
        event_player: super::installed_binding_environment(cursor)
            .frame
            .event_player,
        ..super::PlayerRelativeContext::default()
    };
    let query = super::recognize_player_population_restriction(
        cursor,
        players,
        excluding_controller,
        &context,
    )?;
    cursor.enter("effect.damage.population.exclusion");
    cursor.require(
        query.except.is_none(),
        "a damaged population without a named excluded player",
    )?;
    Ok(query)
}

/// True when a damage recipient group names players only (`each player`,
/// `target opponent`, `that player`), so the player dealt the damage is the
/// acting player a distributive `they` / `that player` in the amount names
/// (`deals damage to each player equal to the number of lands they
/// control`, CR 608.2c). The controller (`you`) and permanents are not.
pub(in crate::oracle::canonical) fn damage_recipient_names_player(
    recipient: &super::DamageRecipientNode,
) -> bool {
    match recipient {
        super::DamageRecipientNode::PlayerSet(_) | super::DamageRecipientNode::BoundPlayer(_) => {
            true
        }
        super::DamageRecipientNode::Player(player) => {
            *player != super::LocalPlayerReference::Controller
        }
        super::DamageRecipientNode::Targets(targets) => {
            !targets.slots.is_empty()
                && targets
                    .slots
                    .iter()
                    .all(|slot| matches!(slot.selector, super::TargetSelector::Player(_)))
        }
        _ => false,
    }
}

/// `each deal DAMAGE-ARGUMENTS` after a plural subject the parent iterates
/// member by member (CR 608.2c): each member deals the damage the ordinary
/// damage arguments describe, once per member. The parent opens the
/// iteration over `member`, the declared slot whose singular binding names
/// the member being iterated; this child reads the bare verb and hands the
/// arguments to the shared damage frame with that member as the clause
/// subject, so `their power`, `their toughness` or a literal amount are
/// the ordinary numeric grammar's.
pub(in crate::oracle::canonical) fn distributive_member_damage_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    peek_is(cursor, "each")
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| super::is_verb_form(raw, VerbLemma::Deal, super::VerbForm::Base))
        && damage_arguments_claim(
            &{
                let mut after = cursor.clone();
                let _ = after.advance_to(after.position() + 2);
                after
            },
            DamageArguments::Effect,
        )
}

pub(in crate::oracle::canonical) fn recognize_distributive_member_damage(
    cursor: &mut OracleTokenCursor<'_>,
    member: super::TargetBinding,
) -> MachineResult<super::DamageEffectNode> {
    cursor.enter("effect.distributive-damage.each");
    cursor.consume("each")?;
    cursor.enter("effect.distributive-damage.verb");
    super::consume_lemma(cursor, VerbLemma::Deal, VerbAgreement::Base)?;
    cursor.enter("effect.distributive-damage.arguments");
    let reference = super::PermanentEffectReference::Target(member);
    let arguments = super::with_distributive_member_subject(cursor, reference, |cursor| {
        super::recognize_damage_effect_arguments(cursor)
    })?;
    Ok(super::DamageEffectNode {
        source: super::PermanentOperandNode::BoundReference(reference),
        amount: arguments.amount,
        recipient: arguments.recipient,
        unpreventable: false,
        excess_to_recipient_controller: false,
    })
}

/// `each QUERY deals DAMAGE-ARGUMENTS` (CR 608.2c): a universal permanent
/// collection is a distributive, grammatically singular damage source;
/// every member deals the damage the ordinary arguments describe, once per
/// member, as the source of its own damage (CR 120.3). Lexical claim only:
/// the shared contextual permanent operand reads the collection, and the
/// shared damage clause must start right after it. Returns the iteration
/// domain over that collection (its loop variable is `member`) and the
/// cursor after the subject; the parent opens the frame and reads the
/// predicate with [`recognize_collection_member_damage`].
pub(in crate::oracle::canonical) fn distributive_collection_damage_subject<'tokens>(
    cursor: &OracleTokenCursor<'tokens>,
    member: usize,
    name_links: &[crate::oracle::syntax::ResolvedNameLink],
    name_failure: Option<&crate::oracle::syntax::NameResolutionFailure>,
    context: &super::EffectRecognitionContext,
) -> Option<(super::IterationDomain, OracleTokenCursor<'tokens>)> {
    // `each of ...` distributes over declared targets (permanent_subject.rs).
    if !peek_is(cursor, "each")
        || cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("of"))
    {
        return None;
    }
    let mut subject_end = cursor.clone();
    let super::PermanentOperandNode::Collection {
        objects,
        exclude_source,
    } = super::recognize_contextual_permanent_operand(
        &mut subject_end,
        name_links,
        name_failure,
        context,
    )
    .ok()?
    else {
        return None;
    };
    if !objects.denotes_battlefield_permanents()
        || !super::clause_starts(
            &subject_end,
            &damage_effect_clause_frame(SubjectVerbAgreement::Finite),
        )
    {
        return None;
    }
    Some((
        super::IterationDomain::Collection {
            member,
            objects,
            exclude_source,
        },
        subject_end,
    ))
}

/// The predicate of one member of `each QUERY deals ...`: the loop variable
/// `member` is the damage source and the clause subject, so `itself`, `its
/// power` and `its controller` name the member being iterated (CR 608.2c).
/// The predicate ends its sentence: the parent's frame closes there, so no
/// later action of the sentence is silently performed once per member.
pub(in crate::oracle::canonical) fn recognize_collection_member_damage(
    cursor: &mut OracleTokenCursor<'_>,
    member: usize,
) -> MachineResult<super::DamageEffectNode> {
    cursor.enter("effect.distributive-damage.collection");
    let reference = super::collection_member_reference(member);
    let damage = super::with_distributive_member_subject(cursor, reference, |cursor| {
        super::recognize_damage_predicate(
            cursor,
            super::PermanentOperandNode::BoundReference(reference),
            SubjectVerbAgreement::Finite,
        )
    })?;
    cursor.enter("effect.distributive-damage.collection.sentence-end");
    cursor.require(
        cursor.peek().is_none_or(|raw| raw == "."),
        "the end of the distributive damage sentence (its frame closes there)",
    )?;
    Ok(damage)
}

#[cfg(test)]
#[path = "damage_clause_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "distributive_damage_tests.rs"]
mod distributive_damage_tests;

/// `the damage can't be prevented` (CR 615.12): a rider of the damage the
/// preceding instruction deals, written as its own sentence (`CARDNAME
/// deals 5 damage to target creature. The damage can't be prevented.`) or
/// coordinated with it (`... deals 6 damage to that permanent or player and
/// the damage can't be prevented.`). Lexical claim only: the definite
/// subject `the damage`, the negated modal, `be prevented`, and the end of
/// the clause. A duration or another complement is not this rider.
pub(in crate::oracle::canonical) fn damage_prevention_rider_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    word(0, "the")
        && word(1, "damage")
        && (word(2, "can't") || word(2, "can’t") || word(2, "cannot"))
        && word(3, "be")
        && word(4, "prevented")
        && cursor.peek_ahead(5).is_none_or(|raw| raw == ".")
}

/// Reads the rider and marks the damage it amends as unpreventable. The
/// antecedent must be one damage instruction whose damage is not already
/// unpreventable; any other antecedent fails here. The enclosing sequence
/// consumes the final period.
pub(in crate::oracle::canonical) fn recognize_damage_prevention_rider(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<&mut super::LocalEffectNode>,
) -> MachineResult<()> {
    cursor.enter("sequence.damage-prevention-rider.antecedent");
    let Some(super::LocalEffectNode::DealDamage(damage)) = antecedent else {
        return Err(cursor.fail("a damage instruction directly before `the damage`"));
    };
    cursor.require(
        !damage.unpreventable,
        "damage that is not already unpreventable",
    )?;
    cursor.consume_phrase(&["the", "damage"])?;
    cursor.enter("sequence.damage-prevention-rider.modal");
    let modal = cursor
        .peek()
        .filter(|raw| {
            raw.eq_ignore_ascii_case("can't")
                || raw.eq_ignore_ascii_case("can’t")
                || raw.eq_ignore_ascii_case("cannot")
        })
        .ok_or_else(|| cursor.fail("`can't` or `cannot`"))?
        .to_string();
    cursor.consume(&modal)?;
    cursor.consume_phrase(&["be", "prevented"])?;
    cursor.enter("sequence.damage-prevention-rider.end");
    cursor.require(
        matches!(cursor.peek(), None | Some(".")),
        "the end of the damage prevention rider",
    )?;
    damage.unpreventable = true;
    Ok(())
}

/// True at `Excess damage is dealt to ...`: the sentence that redirects the
/// damage beyond lethal of the damage instruction before it (CR 120.4a).
/// Lexical claim only; the reader validates the recipient and its antecedent.
pub(in crate::oracle::canonical) fn excess_damage_redirect_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    ["excess", "damage", "is", "dealt", "to"]
        .iter()
        .enumerate()
        .all(|(offset, expected)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
        })
}

/// `Excess damage is dealt to that NOUN's controller instead.` (CR 120.4a):
/// the rider of the directly preceding damage instruction, whose one
/// declared permanent recipient is dealt only lethal damage while its
/// controller is dealt the rest. The enclosing sequence consumes the final
/// period. Any other antecedent, recipient or possessor fails here.
///
/// ```text
/// Rider := "excess" "damage" "is" "dealt" "to" "that" NOUN "'s" "controller" "instead"
/// ```
pub(in crate::oracle::canonical) fn recognize_excess_damage_redirect(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<&mut super::LocalEffectNode>,
) -> MachineResult<()> {
    cursor.enter("sequence.excess-damage-redirect.antecedent");
    let Some(super::LocalEffectNode::DealDamage(damage)) = antecedent else {
        return Err(cursor.fail("a damage instruction directly before `excess damage`"));
    };
    cursor.require(
        !damage.excess_to_recipient_controller,
        "damage whose excess is not already redirected",
    )?;
    cursor.enter("sequence.excess-damage-redirect.recipient");
    cursor.require(
        match &damage.recipient {
            super::DamageRecipientNode::Targets(targets) => matches!(
                targets.slots.as_slice(),
                [slot] if slot.cardinality.maximum == 1
                    && slot.count.is_none()
                    && matches!(
                        slot.selector,
                        super::TargetSelector::Object(_)
                            | super::TargetSelector::ControlledObject { .. }
                    )
            ),
            _ => false,
        },
        "a damage instruction with one declared permanent recipient",
    )?;
    cursor.consume_phrase(&["excess", "damage", "is", "dealt", "to", "that"])?;
    cursor.enter("sequence.excess-damage-redirect.possessor");
    let possessive = cursor.consume_type("possessiveTypeWord")?;
    let nominal = super::possessive_nominal(&possessive.raw).filter(|nominal| {
        matches!(
            nominal,
            super::TargetNominal::CardType(_)
                | super::TargetNominal::Domain(super::ObjectKind::Permanent)
        )
    });
    cursor.require(
        nominal.is_some(),
        "a card type or `permanent` naming the damaged permanent (`that creature's`)",
    )?;
    // `that NOUN's` is an anaphor of the declared recipient: `permanent`
    // names any damaged permanent, a card type only a recipient slot every
    // branch of whose selector it names (`target creature or planeswalker`
    // is not `that creature`).
    let names_recipient = match (&damage.recipient, nominal) {
        (_, Some(super::TargetNominal::Domain(super::ObjectKind::Permanent))) => true,
        (super::DamageRecipientNode::Targets(targets), Some(nominal)) => targets
            .slots
            .first()
            .is_some_and(|slot| super::selector_names_nominals(&slot.selector, &[nominal])),
        _ => false,
    };
    cursor.require(
        names_recipient,
        "a possessive noun that names the declared damage recipient's selector",
    )?;
    // CR 120.4a measures excess against lethal damage for a creature, but
    // against loyalty or defense for a planeswalker or battle; the split
    // the runtime performs is the creature one, so every branch of the
    // recipient must be a creature.
    let creature = super::TargetNominal::CardType(super::ObjectCardType::Creature);
    cursor.require(
        match &damage.recipient {
            super::DamageRecipientNode::Targets(targets) => targets
                .slots
                .first()
                .is_some_and(|slot| super::selector_names_nominals(&slot.selector, &[creature])),
            _ => false,
        },
        "a creature recipient (excess over loyalty or defense is not read)",
    )?;
    cursor.enter("sequence.excess-damage-redirect.relation");
    cursor.consume("controller")?;
    cursor.consume("instead")?;
    cursor.enter("sequence.excess-damage-redirect.end");
    cursor.require(
        matches!(cursor.peek(), None | Some(".")),
        "the end of the excess damage rider",
    )?;
    damage.excess_to_recipient_controller = true;
    Ok(())
}

/// `deals X damage to target player and each creature that player
/// controls.`: the conjunct after `and` is a recipient group whose verb,
/// source and amount are the previous damage action's (coordination
/// ellipsis). The parent supplies that action; this child never invents a
/// source. The conjunct is read after the previous action is recorded, so
/// `that player` names the target that action declared (CR 608.2c).
///
/// Transactional: the conjunct must be one complete recipient group. Only
/// an amount whose value cannot change between the two damage events (a
/// literal or `X`) is shared; a declared or divided target group is a new
/// declaration, never an elided recipient.
pub(in crate::oracle::canonical) fn recognize_gapped_damage_recipient(
    cursor: &mut OracleTokenCursor<'_>,
    previous: &super::DamageEffectNode,
    source: super::PermanentOperandNode,
) -> MachineResult<super::DamageEffectNode> {
    cursor.enter("effect.damage.gapped-recipient");
    cursor.require(
        matches!(
            previous.amount,
            NumericExpression::Atom(_) | NumericExpression::SourceCastX
        ),
        "a literal or `X` amount the elided damage conjunct shares",
    )?;
    let recipient = super::with_damage_source_subject(cursor, &source, |cursor| {
        super::recognize_damage_recipient_group(cursor)
    })?;
    cursor.enter("effect.damage.gapped-recipient.group");
    cursor.require(
        !matches!(
            recipient,
            super::DamageRecipientNode::Targets(_) | super::DamageRecipientNode::Divided(_)
        ),
        "an undeclared recipient group after an elided damage verb",
    )?;
    // The group ends where a recipient group of the damage frame ends: the
    // sentence, a clause comma, another coordinator, or a postposed `where X`.
    cursor.enter("effect.damage.gapped-recipient.boundary");
    cursor.require(
        cursor.peek().is_none_or(|raw| {
            matches!(raw, "." | "," | ";")
                || raw.eq_ignore_ascii_case("and")
                || raw.eq_ignore_ascii_case("then")
                || raw.eq_ignore_ascii_case("where")
        }),
        "a recipient group ending its conjunct after the elided damage verb",
    )?;
    Ok(super::DamageEffectNode {
        source,
        amount: previous.amount.clone(),
        recipient,
        unpreventable: previous.unpreventable,
        excess_to_recipient_controller: false,
    })
}
