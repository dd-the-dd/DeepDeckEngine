use crate::oracle::canonical::automata::{VerbForm, VerbLemma, is_verb_form};
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    CounterEffectNode, DamageEffectNode, DamageRecipientNode, LocalEffectNode, NumericExpression,
    ObjectCardType, ObjectKind, SelectorPredicate, TargetCardinality, TargetSelector,
    ZoneChangeAction, ZoneChangeDestination, ZoneChangeEffectNode, ZoneChangeRegenerationPolicy,
    recognize_equal_to_amount_expression, recognize_numeric_expression, recognize_player_reference,
    recognize_target_list,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CounterState {
    Action,
    Target,
    Complete,
}

/// Recognizes one atomic counter effect whose recipient is a spell target.
/// Target syntax and predicate composition remain owned by `TargetList` and
/// `Selector`; this machine only commits the stack-spell domain.
pub(in crate::oracle::canonical) fn recognize_counter_effect(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<LocalEffectNode> {
    recognize_counter_effect_with_cardinality(cursor, false)
}

/// The counter action of the shared clause, whose lowering declares a
/// target collection: `counter up to two target spells` (CR 115.1, 601.2c)
/// keeps its slot's literal cardinality. A family parent that lowers one
/// scalar spell keeps `recognize_counter_effect`.
pub(in crate::oracle::canonical) fn recognize_counter_collection_effect(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<LocalEffectNode> {
    recognize_counter_effect_with_cardinality(cursor, true)
}

fn recognize_counter_effect_with_cardinality(
    cursor: &mut OracleTokenCursor<'_>,
    collection: bool,
) -> MachineResult<LocalEffectNode> {
    let mut state = CounterState::Action;
    let mut target = None;
    loop {
        state = match state {
            CounterState::Action => {
                cursor.enter("effect.counter.action");
                cursor.consume("counter")?;
                CounterState::Target
            }
            CounterState::Target => {
                cursor.enter("effect.counter.target");
                // `it` after a cast event (`Whenever an opponent casts a
                // spell, counter it`): the cast spell is the only object the
                // environment names; an object antecedent keeps priority and
                // is not a spell, so it is refused rather than reinterpreted.
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("it"))
                    && cursor.binding_environment().is_some_and(|environment| {
                        environment.frame.event_spell && environment.object.is_none()
                    })
                {
                    cursor.enter("effect.counter.event-spell-anaphor");
                    cursor.consume("it")?;
                    cursor.enter("effect.counter.complete");
                    return Ok(LocalEffectNode::CounterSpell(CounterEffectNode {
                        target: super::TargetListNode { slots: Vec::new() },
                        event_spell: true,
                        bound: None,
                        destination: None,
                    }));
                }
                // `that spell` / `that spell or ability`: a stack object a
                // binding of the frame or program names (CR 608.2c), never
                // a new declaration.
                if let Some((width, nominal)) = stack_object_nominal_at(cursor) {
                    let operand = resolve_bound_stack_object(cursor, nominal)?;
                    cursor.advance_to(cursor.position() + width)?;
                    cursor.enter("effect.counter.complete");
                    return Ok(LocalEffectNode::CounterSpell(match operand {
                        BoundStackOperand::EventSpell => CounterEffectNode {
                            target: super::TargetListNode { slots: Vec::new() },
                            event_spell: true,
                            bound: None,
                            destination: None,
                        },
                        BoundStackOperand::Bound(bound) => CounterEffectNode {
                            target: super::TargetListNode { slots: Vec::new() },
                            event_spell: false,
                            bound: Some(bound),
                            destination: None,
                        },
                    }));
                }
                let targets = recognize_target_list(cursor)?;
                cursor.enter("effect.counter.target-domain");
                cursor.require(
                    targets.slots.len() == 1,
                    "exactly one target slot for a counter effect",
                )?;
                let slot = targets.slots.first().expect("validated one counter target");
                cursor.require(
                    slot.cardinality == TargetCardinality::EXACTLY_ONE
                        || (collection && slot.count.is_none()),
                    "exactly one required spell target",
                )?;
                cursor.require(
                    stack_domain_selector_supported(&slot.selector),
                    "a spell or stack-item selector",
                )?;
                target = Some(targets);
                CounterState::Complete
            }
            CounterState::Complete => {
                cursor.enter("effect.counter.complete");
                return Ok(LocalEffectNode::CounterSpell(CounterEffectNode {
                    target: cursor.require_value(target, "a populated counter target")?,
                    event_spell: false,
                    bound: None,
                    destination: None,
                }));
            }
        };
    }
}

/// A spell-only target selector (`target spell`, `target spell an opponent
/// controls`): declarable among spells and never among permanents.
pub(in crate::oracle::canonical) fn exiled_spell_selector(selector: &TargetSelector) -> bool {
    match selector {
        TargetSelector::Object(predicate) | TargetSelector::ControlledObject { predicate, .. } => {
            !selector.is_permanent_target() && spell_selector_supported(predicate)
        }
        _ => false,
    }
}

/// The stack object a counter or copy instruction names through a binding
/// of its frame or program (CR 608.2c): never a new declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum BoundStackObjectNode {
    /// `that spell` / `that spell or ability` after a targeting event
    /// (`Whenever this creature becomes the target of a spell or ability an
    /// opponent controls`, CR 115.1, 603.2): the stack object whose
    /// targeting the event records. `spell_only` is the written `that
    /// spell`: only a spell is acted on.
    TargetingStackObject { spell_only: bool },
    /// `that spell [or ability]` naming the singular stack-object target an
    /// earlier instruction of the same program declared (`Choose target
    /// spell. Counter that spell`, a replaced `Counter target spell`
    /// restated by its `instead` sentence, CR 601.2c, 608.2c). `spell_only`
    /// is set when the declaring selector admits only spells.
    DeclaredTarget {
        binding: super::TargetBinding,
        spell_only: bool,
    },
}

/// The nominal of a definite stack-object anaphor (`that spell`, `that
/// spell or ability`, `that ability`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum StackObjectNominal {
    Spell,
    SpellOrAbility,
    Ability,
}

/// What a definite stack-object anaphor resolved to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum BoundStackOperand {
    /// The spell the triggering cast record binds (the historical
    /// `event_spell` form).
    EventSpell,
    Bound(BoundStackObjectNode),
}

/// `that spell`, `that spell or ability`, `that ability` at the cursor and
/// its width. Lexical lookahead only; a genitive (`that spell's`) is not
/// this anaphor.
pub(in crate::oracle::canonical) fn stack_object_nominal_at(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(usize, StackObjectNominal)> {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    if !word(0, "that") {
        return None;
    }
    if word(1, "spell") {
        if word(2, "or") && word(3, "ability") {
            return Some((4, StackObjectNominal::SpellOrAbility));
        }
        return Some((2, StackObjectNominal::Spell));
    }
    word(1, "ability").then_some((2, StackObjectNominal::Ability))
}

/// The binding a definite stack-object anaphor names, nearest first (CR
/// 608.2c): the singular stack-object target an earlier instruction of the
/// program declared, then the spell a cast event records, then the stack
/// object a targeting event records. The nominal must follow from the
/// antecedent's own selector; a mismatch, or no antecedent at all, is an
/// explicit failure here instead of a reinterpretation.
pub(in crate::oracle::canonical) fn resolve_bound_stack_object(
    cursor: &mut OracleTokenCursor<'_>,
    nominal: StackObjectNominal,
) -> MachineResult<BoundStackOperand> {
    let environment = super::installed_binding_environment(cursor);
    if let Some(declared) = environment
        .declared_target
        .as_ref()
        .filter(|declared| stack_domain_selector_supported(&declared.selector))
        .or_else(|| super::step_stack_target(&environment))
    {
        cursor.enter("effect.stack-object.declared-target");
        let spell_only = exiled_spell_selector(&declared.selector);
        cursor.require(
            match nominal {
                StackObjectNominal::Spell => spell_only,
                StackObjectNominal::SpellOrAbility => true,
                StackObjectNominal::Ability => stack_ability_selector(&declared.selector),
            },
            "a declared stack-object target whose selector guarantees the anaphor's nominal",
        )?;
        return Ok(BoundStackOperand::Bound(
            BoundStackObjectNode::DeclaredTarget {
                binding: declared.binding,
                spell_only,
            },
        ));
    }
    if environment.frame.event_spell && nominal == StackObjectNominal::Spell {
        cursor.enter("effect.counter.event-spell");
        return Ok(BoundStackOperand::EventSpell);
    }
    cursor.enter("effect.stack-object.targeting-event");
    cursor.require(
        environment.frame.targeting_stack,
        "a cast event, a targeting event or a declared stack-object target that the anaphor names",
    )?;
    // The targeting event's own selector is not published to the program:
    // `that ability` has no proved nominal, while `that spell` acts only on
    // a spell (`counterSpell` leaves an ability alone, CR 701.6a).
    cursor.require(
        nominal != StackObjectNominal::Ability,
        "`that spell` or `that spell or ability` after a targeting event",
    )?;
    Ok(BoundStackOperand::Bound(
        BoundStackObjectNode::TargetingStackObject {
            spell_only: nominal == StackObjectNominal::Spell,
        },
    ))
}

/// A stack-item selector that admits only abilities (`target activated or
/// triggered ability`, CR 113.1).
fn stack_ability_selector(selector: &TargetSelector) -> bool {
    fn ability_only(predicate: &super::StackItemPredicate) -> bool {
        match predicate {
            super::StackItemPredicate::Ability(_) => true,
            super::StackItemPredicate::Union(operands) => {
                !operands.is_empty() && operands.iter().all(ability_only)
            }
            super::StackItemPredicate::Intersection(operands) => operands.iter().any(ability_only),
            _ => false,
        }
    }
    match selector {
        TargetSelector::StackItem(predicate) => ability_only(predicate),
        TargetSelector::Union(branches) => {
            !branches.is_empty() && branches.iter().all(stack_ability_selector)
        }
        _ => false,
    }
}

/// Whether a spell selector compares a number (`with mana value 4 or
/// less`): the stack lowering does not prove those filters.
fn spell_selector_has_numeric_filter(selector: &TargetSelector) -> bool {
    match selector {
        TargetSelector::Object(predicate) | TargetSelector::ControlledObject { predicate, .. } => {
            predicate.contains_numeric_comparison()
        }
        _ => false,
    }
}

pub(in crate::oracle::canonical) fn stack_domain_selector_supported(
    selector: &TargetSelector,
) -> bool {
    match selector {
        // `target instant spell, sorcery spell, activated ability, or
        // triggered ability` (CR 115.1, 113.1): one slot whose alternatives
        // are each a spell or a stack-item selector.
        TargetSelector::Union(branches) => {
            !branches.is_empty() && branches.iter().all(stack_domain_selector_supported)
        }
        TargetSelector::Object(predicate) | TargetSelector::ControlledObject { predicate, .. } => {
            spell_selector_supported(predicate)
        }
        TargetSelector::StackItem(_) => true,
        TargetSelector::Any | TargetSelector::Player(_) => false,
    }
}

/// A spell target (CR 115.1): the shared domain authority, not a local
/// whitelist of predicate atoms.
fn spell_selector_supported(predicate: &SelectorPredicate) -> bool {
    predicate.is_declarable_target_in(ObjectKind::Spell)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DamageState {
    Amount,
    Resource,
    Destination,
    Selector,
    Conjunction,
    Complete,
}

#[derive(Default)]
struct DamageMemory {
    amount: Option<NumericExpression>,
    recipients: Vec<DamageRecipientNode>,
    /// `half AMOUNT damage, rounded up|down`: the amount is read before the
    /// noun and its rounding (CR 107.1a) follows the noun.
    rounding_follows: bool,
    /// `double that damage`: the amount phrase already read the noun.
    noun_read: bool,
}

/// `double|twice|triple that damage` written right before the `instead` of
/// a replacing sentence (`replacing_instead_at`): the scale of the restated
/// amount. Anywhere else the phrase is not this amount and the shared
/// arithmetic reader keeps it.
fn restated_damage_scale(cursor: &OracleTokenCursor<'_>) -> Option<i64> {
    let scale = match cursor.peek()?.to_ascii_lowercase().as_str() {
        "double" | "twice" => 2,
        "triple" | "thrice" => 3,
        _ => return None,
    };
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    (word(1, "that")
        && word(2, "damage")
        && super::installed_binding_environment(cursor)
            .frame
            .replacing_instead_at
            == Some(cursor.position() + 3))
    .then_some(scale)
}

/// `equal to EXPR` after `damage`, either before or after the recipient
/// (`deals damage equal to E to R` / `deals damage to R equal to E`). The
/// amount is the shared numeric expression; the clause subject of the
/// binding environment (the damage source) is the only antecedent a
/// possessive `its` may name inside this frame.
fn recognize_damage_equal_amount(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("effect.damage.equal-amount");
    recognize_clause_subject_equal_amount(cursor)
}

/// `equal to EXPR` inside a clause whose subject the parent installed in
/// the binding environment (`with_clause_subject`): that subject is the
/// only antecedent of a possessive `its` (`deals damage equal to its
/// power`, `with power and toughness each equal to its mana value`).
pub(in crate::oracle::canonical) fn recognize_clause_subject_equal_amount(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    let subject = cursor
        .binding_environment()
        .and_then(|environment| environment.subject);
    match subject {
        Some(super::PermanentEffectReference::Source(reference)) => {
            cursor.consume_phrase(&["equal", "to"])?;
            recognize_equal_to_amount_expression(cursor, Some(reference))
        }
        // The shared primary expression owns `equal to` and resolves `its`
        // through the subject's declared target slot.
        Some(super::PermanentEffectReference::Target(binding)) => {
            super::recognize_numeric_primary_expression(cursor, Some(binding))
        }
        _ => {
            cursor.consume_phrase(&["equal", "to"])?;
            recognize_equal_to_amount_expression(cursor, None)
        }
    }
}

pub(in crate::oracle::canonical) fn recognize_damage_effect(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<LocalEffectNode> {
    recognize_damage_effect_with_source_antecedent(cursor, name_links, name_failure, None)
}

/// The enclosing typed ability supplies source identity; a pronoun never creates it.
pub(in crate::oracle::canonical) fn recognize_damage_effect_with_source_antecedent(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    source_antecedent: Option<super::PermanentEffectReference>,
) -> MachineResult<LocalEffectNode> {
    recognize_damage_effect_with_agreement(
        cursor,
        name_links,
        name_failure,
        source_antecedent,
        super::SubjectVerbAgreement::Finite,
    )
}

/// The same damage frame; the subject's frame chooses `deals` or, after a
/// causative `have`, the bare `deal` (`have it deal 4 damage to any target`).
pub(in crate::oracle::canonical) fn recognize_damage_effect_with_agreement(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    source_antecedent: Option<super::PermanentEffectReference>,
    agreement: super::SubjectVerbAgreement,
) -> MachineResult<LocalEffectNode> {
    cursor.enter("effect.damage.source");
    let source = super::recognize_damage_source_operand(
        cursor,
        name_links,
        name_failure,
        source_antecedent,
    )?;
    recognize_damage_predicate(cursor, source, agreement).map(LocalEffectNode::DealDamage)
}

/// `deals AMOUNT damage to RECIPIENTS` after an already recognized source:
/// the shared clause with the subject's agreement (`deals`, or the bare
/// `deal` after a causative) and the effect policy of the damage frame. The
/// subject reader (ability source or permanent subject) owns the source.
pub(in crate::oracle::canonical) fn recognize_damage_predicate(
    cursor: &mut OracleTokenCursor<'_>,
    source: super::PermanentOperandNode,
    agreement: super::SubjectVerbAgreement,
) -> MachineResult<DamageEffectNode> {
    cursor.enter("effect.damage.action");
    let frame = super::damage_effect_clause_frame(agreement);
    let clause = super::with_damage_source_subject(cursor, &source, |cursor| {
        super::recognize_clause(cursor, &frame).into_result()
    })?
    .ok_or_else(|| cursor.fail("a damage clause (`deals` AMOUNT `damage to` RECIPIENT)"))?;
    let super::ClauseAction::DealDamage(super::DamageClauseArguments::Effect(arguments)) =
        clause.action
    else {
        return Err(cursor.fail("the effect arguments of the damage frame"));
    };
    Ok(DamageEffectNode {
        source,
        amount: arguments.amount,
        recipient: arguments.recipient,
        unpreventable: false,
        excess_to_recipient_controller: false,
    })
}

/// The effect arguments of a damage clause: amount, resource and recipients.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct DamageEffectArguments {
    pub amount: NumericExpression,
    pub recipient: DamageRecipientNode,
}

/// `AMOUNT damage to RECIPIENTS` / `damage equal to E to R` after the verb.
pub(in crate::oracle::canonical) fn recognize_damage_effect_arguments(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<DamageEffectArguments> {
    recognize_damage_frame(cursor)
}

/// `... and AMOUNT damage to RECIPIENT`: a gapped damage predicate whose
/// subject and verb are the previous damage action's (coordination ellipsis).
/// The parent supplies that source; this child never invents one.
pub(in crate::oracle::canonical) fn recognize_gapped_damage_predicate(
    cursor: &mut OracleTokenCursor<'_>,
    source: super::PermanentOperandNode,
) -> MachineResult<DamageEffectNode> {
    cursor.enter("effect.damage.gapped");
    // `and an additional N damage to R` (Kaervek's Hex): `additional` only
    // marks the conjunct as further damage of the same source; the amount is
    // N, dealt by its own action after the first one.
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("an"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("additional"))
    {
        cursor.consume_phrase(&["an", "additional"])?;
        cursor.enter("effect.damage.gapped.additional-amount");
        cursor.require(
            cursor
                .peek()
                .is_some_and(|raw| !raw.eq_ignore_ascii_case("damage")),
            "an explicit amount after `an additional`",
        )?;
    }
    cursor.require(
        cursor
            .peek()
            .is_some_and(|raw| !raw.eq_ignore_ascii_case("damage"))
            && (1..4).any(|offset| {
                cursor
                    .peek_ahead(offset)
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("damage"))
            }),
        "an amount followed by `damage`",
    )?;
    let arguments = super::with_damage_source_subject(cursor, &source, |cursor| {
        recognize_damage_frame_with(cursor, true)
    })?;
    Ok(DamageEffectNode {
        source,
        amount: arguments.amount,
        recipient: arguments.recipient,
        unpreventable: false,
        excess_to_recipient_controller: false,
    })
}

fn recognize_damage_frame(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<DamageEffectArguments> {
    recognize_damage_frame_with(cursor, false)
}

/// `AMOUNT damage to RECIPIENTS`. A gapped conjunct (`and 1 additional
/// damage to R`) may mark its amount as further damage of the same source
/// with `additional` before the noun; the first predicate of a clause never
/// reads that marker.
fn recognize_damage_frame_with(
    cursor: &mut OracleTokenCursor<'_>,
    gapped: bool,
) -> MachineResult<DamageEffectArguments> {
    let mut state = DamageState::Amount;
    let mut memory = DamageMemory::default();
    loop {
        state = match state {
            DamageState::Amount => {
                cursor.enter("effect.damage.amount");
                // `deals damage equal to ...` defers the amount to its
                // `equal to` clause; otherwise the amount precedes `damage`.
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("half"))
                {
                    // `half X damage, rounded up, to R` (CR 107.1a): the
                    // operand precedes the noun, the stated rounding follows
                    // it. The shared half reader owns the other order.
                    cursor.enter("effect.damage.amount.half");
                    cursor.consume("half")?;
                    let operand = recognize_numeric_expression(cursor, None)?;
                    memory.amount = Some(NumericExpression::Divide {
                        left: Box::new(operand),
                        right: Box::new(NumericExpression::from(2)),
                        rounding: super::NumericRounding::Down,
                    });
                    memory.rounding_follows = true;
                } else if let Some(scale) = restated_damage_scale(cursor) {
                    // `If COND, NAME deals double that damage instead.` (CR
                    // 608.2c): the replacing sentence scales the amount of
                    // the damage action it replaces, which is not performed.
                    cursor.enter("effect.damage.amount.restated");
                    let restated = super::installed_binding_environment(cursor)
                        .restated_damage_amount
                        .ok_or_else(|| {
                            cursor.fail(
                                "a replaced damage action whose amount `that damage` restates",
                            )
                        })?;
                    let word = cursor.peek().unwrap_or_default().to_owned();
                    cursor.consume(&word)?;
                    cursor.consume_phrase(&["that", "damage"])?;
                    memory.amount = Some(NumericExpression::Multiply {
                        left: Box::new(NumericExpression::from(scale)),
                        right: Box::new(restated),
                    });
                    memory.noun_read = true;
                } else if !cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("damage"))
                {
                    // The shared arithmetic grammar: literals, X, event-bound
                    // `that much`, and their arithmetic (CR 120.3).
                    memory.amount = Some(recognize_numeric_expression(cursor, None)?);
                }
                DamageState::Resource
            }
            DamageState::Resource => {
                cursor.enter("effect.damage.resource");
                if gapped
                    && memory.amount.is_some()
                    && cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("additional"))
                {
                    cursor.consume("additional")?;
                }
                if !std::mem::take(&mut memory.noun_read) {
                    cursor.consume("damage")?;
                }
                if std::mem::take(&mut memory.rounding_follows) {
                    cursor.enter("effect.damage.amount.rounding");
                    cursor.consume_phrase(&[",", "rounded"])?;
                    let stated = match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
                        Some("up") => super::NumericRounding::Up,
                        Some("down") => super::NumericRounding::Down,
                        _ => return Err(cursor.fail("`rounded up` or `rounded down`")),
                    };
                    cursor.advance_to(cursor.position() + 1)?;
                    // The comma closing the parenthetical rounding.
                    if cursor.peek() == Some(",") {
                        cursor.consume(",")?;
                    }
                    if let Some(NumericExpression::Divide { rounding, .. }) = memory.amount.as_mut()
                    {
                        *rounding = stated;
                    }
                }
                if memory.amount.is_none()
                    && cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("equal"))
                {
                    memory.amount = Some(recognize_damage_equal_amount(cursor)?);
                }
                DamageState::Destination
            }
            DamageState::Destination => {
                cursor.enter("effect.damage.destination");
                let environment = super::installed_binding_environment(cursor);
                if environment.frame.replacing_instead_at == Some(cursor.position()) {
                    // `If COND, NAME deals 4 damage instead.`: the replacing
                    // sentence restates the replaced damage's recipient
                    // (CR 608.2c); the replacing parent owns `instead`.
                    cursor.enter("effect.damage.restated-recipient");
                    let recipient = environment.restated_damage_recipient.ok_or_else(|| {
                        cursor.fail(
                            "a replaced damage action with one recipient that `instead` restates",
                        )
                    })?;
                    memory.recipients.push(recipient);
                    DamageState::Complete
                } else {
                    cursor.consume("to")?;
                    DamageState::Selector
                }
            }
            DamageState::Selector => {
                cursor.enter("effect.damage.selector");
                memory
                    .recipients
                    .push(recognize_damage_recipient_group(cursor)?);
                DamageState::Conjunction
            }
            DamageState::Conjunction => {
                // `and each player`: another recipient group of the same
                // damage, read transactionally. A group must end at a frame
                // boundary; otherwise `and` belongs to the enclosing sequence.
                let mut trial = cursor.clone();
                trial.enter("effect.damage.recipient-conjunction");
                // `each opponent and each creature they control`: `they` is
                // the distributive player of the preceding player-set group
                // (CR 608.2c), read as the acting player of that group.
                let population = match memory.recipients.last() {
                    Some(DamageRecipientNode::PlayerSet(players)) => Some(*players),
                    _ => None,
                };
                if trial
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
                    && trial.consume("and").is_ok()
                    && let Ok(group) = match population {
                        Some(_) => super::read_with_acting_player(
                            &mut trial,
                            recognize_damage_recipient_group,
                        ),
                        None => recognize_damage_recipient_group(&mut trial),
                    }
                    && let Some(group) = distribute_over_player_set(group, population)
                    && damage_recipient_boundary(&trial)
                {
                    *cursor = trial;
                    memory.recipients.push(group);
                    DamageState::Conjunction
                } else {
                    DamageState::Complete
                }
            }
            DamageState::Complete => {
                if memory.amount.is_none() {
                    cursor.enter("effect.damage.postposed-amount");
                    cursor.require(
                        cursor
                            .peek()
                            .is_some_and(|raw| raw.eq_ignore_ascii_case("equal")),
                        "`equal to` and the amount of damage",
                    )?;
                    // The player dealt the damage is the acting player of a
                    // distributive `they` in the amount (CR 608.2c).
                    let acting = matches!(
                        memory.recipients.as_slice(),
                        [group] if super::damage_recipient_names_player(group)
                    );
                    memory.amount = Some(if acting {
                        super::read_with_acting_player(cursor, recognize_damage_equal_amount)?
                    } else {
                        recognize_damage_equal_amount(cursor)?
                    });
                }
                cursor.enter("effect.damage.complete");
                let recipient = match memory.recipients.len() {
                    0 => return Err(cursor.fail("a populated damage recipient")),
                    1 => memory.recipients.remove(0),
                    _ => {
                        cursor.require(
                            !memory
                                .recipients
                                .iter()
                                .any(|group| matches!(group, DamageRecipientNode::Targets(_))),
                            "target-free recipient groups in a damage recipient conjunction",
                        )?;
                        // `that creature and each other creature`: `other`
                        // names the sibling group's object, not the source.
                        let names_object = memory
                            .recipients
                            .iter()
                            .any(|group| matches!(group, DamageRecipientNode::BoundObject(_)));
                        let other_collection = memory.recipients.iter().any(|group| {
                            matches!(group, DamageRecipientNode::EachPermanent(collection)
                                if collection.exclude_source)
                        });
                        cursor.require(
                            !(names_object && other_collection),
                            "an `other` collection whose antecedent is the source, not a sibling recipient",
                        )?;
                        DamageRecipientNode::All(memory.recipients)
                    }
                };
                return Ok(DamageEffectArguments {
                    amount: cursor.require_value(memory.amount, "a populated damage amount")?,
                    recipient,
                });
            }
        };
    }
}

/// A recipient collection read after a player-set group, with its `they
/// control` relation (the acting player of that group) restated as the
/// population's own relation: the permanents each opponent controls are
/// those an opponent controls, the permanents each player controls are
/// every permanent (CR 102.2, 108.4). A group without that relation is
/// returned unchanged; an acting-player relation over another population,
/// or anywhere but the collection's controller, has no restatement and
/// refuses the group.
fn distribute_over_player_set(
    group: DamageRecipientNode,
    population: Option<super::PlayerSetReferenceNode>,
) -> Option<DamageRecipientNode> {
    let acting = Some(super::ObjectControllerScope::Player(
        super::RelatedPlayer::Bound(super::BoundPlayerReference::ActingPlayer),
    ));
    let DamageRecipientNode::EachPermanent(mut collection) = group else {
        return Some(group);
    };
    // Without a preceding player-set group the acting player is the
    // enclosing frame's own (`For each player, ... to that player and each
    // creature that player controls`): nothing is restated.
    let Some(population) = population else {
        return Some(DamageRecipientNode::EachPermanent(collection));
    };
    if collection.objects.controller != acting {
        return Some(DamageRecipientNode::EachPermanent(collection));
    }
    collection.objects.controller = match population {
        super::PlayerSetReferenceNode::OpponentsOfAbilityController => {
            Some(super::ObjectControllerScope::OpponentOfAbilityController)
        }
        super::PlayerSetReferenceNode::EachPlayer => None,
        super::PlayerSetReferenceNode::OpponentsOtherThanEventPlayer
        | super::PlayerSetReferenceNode::OpponentsOfEventPlayer
        | super::PlayerSetReferenceNode::PlayersOtherThanEventPlayer => return None,
    };
    Some(DamageRecipientNode::EachPermanent(collection))
}

/// Tokens that may follow a complete recipient group inside a damage frame.
fn damage_recipient_boundary(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor.peek().is_none_or(|raw| {
        matches!(raw, "." | "," | ";")
            || raw.eq_ignore_ascii_case("and")
            || raw.eq_ignore_ascii_case("equal")
            || raw.eq_ignore_ascii_case("where")
    })
}

/// One recipient group: `you`, a player set (`each opponent`), a permanent
/// collection (`each [other] creature [you don't control]`) or targets.
pub(in crate::oracle::canonical) fn recognize_damage_recipient_group(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<DamageRecipientNode> {
    if let Some(reference) = super::recognize_damage_recipient_reference(cursor) {
        return reference;
    }
    if cursor
        .peek()
        .is_some_and(|token| token.eq_ignore_ascii_case("you"))
    {
        return Ok(DamageRecipientNode::Player(recognize_player_reference(
            cursor, None,
        )?));
    }
    // `that permanent or player` / `that player or permanent`: the declared
    // slot that may be either; a damage recipient is the one operand that
    // accepts both (CR 120.1). Read before `that player`, which would claim
    // the second form's first noun.
    if super::any_target_union_starts(cursor) {
        let environment = super::installed_binding_environment(cursor);
        return super::recognize_any_target_union_reference(cursor, &environment)
            .map(DamageRecipientNode::BoundObject);
    }
    // A player or object the enclosing frame and program already bound.
    if super::bound_player_reference_starts(cursor) {
        let environment = super::installed_binding_environment(cursor);
        return super::recognize_bound_player_reference(cursor, &environment)
            .map(DamageRecipientNode::BoundPlayer);
    }
    if super::bound_object_reference_starts(cursor) {
        let environment = super::installed_binding_environment(cursor);
        return super::recognize_bound_object_reference(cursor, &environment)
            .map(DamageRecipientNode::BoundObject);
    }
    // `each other player`, `each opponent who attacked this turn`: a
    // restricted player population (`damage_clause.rs`).
    if super::damage_player_population_starts(cursor) {
        return super::recognize_damage_player_population(cursor)
            .map(|query| DamageRecipientNode::Population(Box::new(query)));
    }
    // `to each of those creatures`, `to them`: the object set the preceding
    // action declared or produced (CR 608.2c); each member is dealt the full
    // amount. The shared object-set reader validates number and nominal.
    if super::object_set_reference_starts(cursor)
        && cursor.peek().is_some_and(|raw| {
            ["each", "they", "them", "those"]
                .iter()
                .any(|head| raw.eq_ignore_ascii_case(head))
        })
    {
        let environment = super::installed_binding_environment(cursor);
        let operand = super::recognize_object_set_reference(cursor, &environment)?;
        cursor.enter("effect.damage.object-set.recipient");
        return match operand {
            super::PermanentOperandNode::BoundReference(reference) => {
                Ok(DamageRecipientNode::BoundObject(reference))
            }
            _ => Err(cursor.fail("an object set bound by an earlier action of this program")),
        };
    }
    // `each other opponent`: the opponents but the one the event names.
    if super::other_opponents_starts(cursor) {
        return Ok(DamageRecipientNode::PlayerSet(
            super::recognize_other_opponents_of_event_player(cursor)?,
        ));
    }
    if cursor.peek().is_some_and(|token| {
        token.eq_ignore_ascii_case("each")
            && cursor.peek_ahead(1).is_some_and(|role| {
                role.eq_ignore_ascii_case("player") || role.eq_ignore_ascii_case("opponent")
            })
            || token.eq_ignore_ascii_case("your")
    }) {
        return Ok(DamageRecipientNode::PlayerSet(
            super::recognize_player_set_reference(cursor)?,
        ));
    }
    // `each of two target creatures`, `each of up to three targets`: each
    // declared target is dealt the full amount (CR 115.1, 120.1). The
    // distributive determiner owns no collection; the target list follows.
    let distributive_targets = cursor
        .peek()
        .is_some_and(|token| token.eq_ignore_ascii_case("each"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|token| token.eq_ignore_ascii_case("of"))
        && (cursor.peek_ahead(2).is_some_and(|token| {
            token.eq_ignore_ascii_case("target") || token.eq_ignore_ascii_case("up")
        }) || cursor
            .token_slice(cursor.position() + 2, cursor.position() + 3)
            .first()
            .is_some_and(|token| token.token_type == "quantity"));
    if distributive_targets {
        cursor.enter("effect.damage.distributive-targets");
        cursor.consume_phrase(&["each", "of"])?;
    } else if cursor
        .peek()
        .is_some_and(|token| token.eq_ignore_ascii_case("each"))
    {
        cursor.consume("each")?;
        // The shared collection grammar owns head coordination, a shared
        // trailing controller (`each creature and planeswalker your
        // opponents control`) and the `other` source exclusion.
        let objects = super::recognize_object_collection(cursor)?;
        let exclude_source = objects.exclude_source;
        cursor.enter("effect.damage.collection.validation");
        cursor.require(
            objects.denotes_battlefield_permanents(),
            "a collection explicitly anchored in the battlefield-permanent domain",
        )?;
        cursor.require(
            damageable_object_predicate(&objects.predicate),
            "a damageable permanent collection",
        )?;
        return Ok(DamageRecipientNode::EachPermanent(
            super::DamageCollectionNode {
                objects,
                exclude_source,
            },
        ));
    }
    // A player slot's relative restriction (`target player who attacked
    // this turn`) is lowered onto the slot's candidates with the slot.
    let targets = super::recognize_target_list_with_choosers_and_player_restrictions(
        cursor,
        super::TargetCountSupport::Literal,
        super::TargetChooserSupport::Delegated,
    )?;
    cursor.enter("effect.damage.selector.validation");
    cursor.require(
        targets.slots.len() == 1,
        "exactly one target slot for a single-recipient damage effect",
    )?;
    cursor.require(
        targets
            .slots
            .first()
            .is_some_and(|slot| damage_target_supported(&slot.selector)),
        "a player, any target, or a damageable permanent selector",
    )?;
    Ok(DamageRecipientNode::Targets(targets))
}

pub(in crate::oracle::canonical) fn damage_target_supported(selector: &TargetSelector) -> bool {
    match selector {
        TargetSelector::Any | TargetSelector::Player(_) => true,
        TargetSelector::Union(branches) => {
            !branches.is_empty() && branches.iter().all(damage_target_supported)
        }
        TargetSelector::Object(predicate) | TargetSelector::ControlledObject { predicate, .. } => {
            damageable_object_predicate(predicate)
        }
        TargetSelector::StackItem(_) => false,
    }
}

fn damageable_object_predicate(predicate: &SelectorPredicate) -> bool {
    match predicate {
        SelectorPredicate::CardType(
            ObjectCardType::Creature | ObjectCardType::Planeswalker | ObjectCardType::Battle,
        ) => true,
        SelectorPredicate::IsCommander
        | SelectorPredicate::IsToken
        | SelectorPredicate::CardType(_)
        | SelectorPredicate::Subtype(_)
        | SelectorPredicate::CharacteristicBatch(_)
        | SelectorPredicate::Color(_)
        | SelectorPredicate::ColorQuantity(_)
        | SelectorPredicate::Supertype(_)
        | SelectorPredicate::ExactManaCost(_)
        | SelectorPredicate::Status(_)
        | SelectorPredicate::Designation(_)
        | SelectorPredicate::OwnedByAbilityController { .. }
        | SelectorPredicate::PermanentCard
        | SelectorPredicate::HasCounter(_)
        | SelectorPredicate::HasKeyword(_)
        | SelectorPredicate::NumericComparison { .. }
        | SelectorPredicate::ObjectKind(_)
        | SelectorPredicate::ChosenCreatureType
        | SelectorPredicate::ChosenColor
        | SelectorPredicate::Relation(_)
        | SelectorPredicate::Qualifier(_)
        | SelectorPredicate::Not(_) => false,
        SelectorPredicate::Intersection(operands) => {
            operands.iter().any(damageable_object_predicate)
        }
        SelectorPredicate::Union(operands) => {
            !operands.is_empty() && operands.iter().all(damageable_object_predicate)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ZoneChangeState {
    Action,
    Target,
    DestinationRelation,
    DestinationObject,
    DestinationPlayerRole,
    DestinationZone,
    Complete,
}

/// Recognizes an atomic targeted battlefield zone change. Target-list grammar
/// remains shared; this machine owns the action, permanent-domain constraint,
/// and any explicit destination relation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ZoneChangeTargetSupport {
    Scalar,
    /// The parent lowers every target slot of the list and plural slots as
    /// one target collection (destroy, exile, or return to hand).
    TargetCollection,
}

/// Independent from target cardinality: a parent must have a proved lowerer
/// for every object domain it explicitly enables.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ZoneChangeDomains {
    #[default]
    Battlefield,
    SpellOrBattlefield,
}

pub(in crate::oracle::canonical) fn recognize_zone_change_effect(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<LocalEffectNode> {
    recognize_zone_change_effect_with_support(cursor, ZoneChangeTargetSupport::Scalar)
}

/// A parent may opt into the existing plural destroy operand. All other
/// consumers and actions retain the scalar contract by default.
pub(in crate::oracle::canonical) fn recognize_zone_change_effect_with_support(
    cursor: &mut OracleTokenCursor<'_>,
    support: ZoneChangeTargetSupport,
) -> MachineResult<LocalEffectNode> {
    recognize_zone_change_effect_with_policy(cursor, support, ZoneChangeDomains::Battlefield)
}

/// Shared recognition with a caller-owned domain policy. Destroy and Exile
/// remain battlefield-only under every policy; only Return may use spells.
pub(in crate::oracle::canonical) fn recognize_zone_change_effect_with_policy(
    cursor: &mut OracleTokenCursor<'_>,
    support: ZoneChangeTargetSupport,
    domains: ZoneChangeDomains,
) -> MachineResult<LocalEffectNode> {
    let mut state = ZoneChangeState::Action;
    let mut action = None;
    let mut target = None;
    let mut related: Option<super::PermanentSelectionOperandNode> = None;
    // `airbend OBJECTS` reads the exile operand; the parent adds the cast
    // permission the keyword action defines.
    let mut airbend = false;
    loop {
        state = match state {
            ZoneChangeState::Action => {
                cursor.enter("effect.zone-change.action");
                action = Some(match cursor.peek() {
                    Some(raw) if is_verb_form(&raw, VerbLemma::Airbend, VerbForm::Base) => {
                        cursor.consume(
                            crate::oracle::canonical::automata::verb_entry(VerbLemma::Airbend)
                                .surface(VerbForm::Base),
                        )?;
                        airbend = true;
                        ZoneChangeAction::Exile
                    }
                    Some(raw) if is_verb_form(&raw, VerbLemma::Exile, VerbForm::Base) => {
                        cursor.consume(
                            crate::oracle::canonical::automata::verb_entry(VerbLemma::Exile)
                                .surface(VerbForm::Base),
                        )?;
                        ZoneChangeAction::Exile
                    }
                    Some(raw) if raw.eq_ignore_ascii_case("destroy") => {
                        cursor.consume("destroy")?;
                        ZoneChangeAction::Destroy
                    }
                    Some(raw) if is_verb_form(&raw, VerbLemma::Return, VerbForm::Base) => {
                        cursor.consume(
                            crate::oracle::canonical::automata::verb_entry(VerbLemma::Return)
                                .surface(VerbForm::Base),
                        )?;
                        ZoneChangeAction::Move(ZoneChangeDestination::OwnerHand)
                    }
                    // `put` in its object-to-zone frame (the clause chooses
                    // it over the counters frame); the library position is
                    // read with the destination.
                    _ if crate::oracle::canonical::automata::lemma_at(
                        cursor,
                        VerbLemma::Put,
                        crate::oracle::canonical::automata::VerbAgreement::Base,
                    ) =>
                    {
                        crate::oracle::canonical::automata::consume_lemma(
                            cursor,
                            VerbLemma::Put,
                            crate::oracle::canonical::automata::VerbAgreement::Base,
                        )?;
                        ZoneChangeAction::Move(ZoneChangeDestination::OwnerLibrary(
                            super::LibraryPosition::Top,
                        ))
                    }
                    _ => return Err(cursor.fail("`exile`, `destroy`, `return`, or `put`")),
                });
                ZoneChangeState::Target
            }
            ZoneChangeState::Target => {
                cursor.enter("effect.zone-change.target");
                if support == ZoneChangeTargetSupport::TargetCollection
                    && matches!(
                        action,
                        Some(ZoneChangeAction::Move(ZoneChangeDestination::OwnerHand))
                    )
                    && cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("to"))
                {
                    return recognize_preposed_owner_hand_return(cursor);
                }
                let targets = if support == ZoneChangeTargetSupport::TargetCollection {
                    // The shared verb operand: a reference, declared targets
                    // (with typed counts), card targets from an explicit
                    // origin, a library position or a quantified query.
                    let operand = recognize_verb_object_operand(
                        cursor,
                        VerbObjectOperandExpectation::OBJECT_TO_ZONE,
                    )?;
                    match operand {
                        VerbObjectOperandNode::Targets(targets) => targets,
                        operand => {
                            let action =
                                cursor.require_value(action, "a populated zone-change action")?;
                            let node = recognize_untargeted_zone_change(cursor, action, operand)?;
                            return if airbend {
                                airbend_untargeted_exile(cursor, node)
                            } else {
                                Ok(node)
                            };
                        }
                    }
                } else {
                    super::recognize_target_list_with_choosers(
                        cursor,
                        super::TargetCountSupport::Literal,
                        super::TargetChooserSupport::Delegated,
                    )?
                };
                // `exile target spell`, `exile any number of target spells`
                // (CR 406.2, 115.1): a spell-only slot under a parent that
                // enables spells is exiled from the stack; the slot keeps
                // its cardinality. A spell/permanent union stays Return's.
                if domains == ZoneChangeDomains::SpellOrBattlefield
                    && action == Some(ZoneChangeAction::Exile)
                    && let [slot] = targets.slots.as_slice()
                    && exiled_spell_selector(&slot.selector)
                {
                    cursor.enter("effect.zone-change.target.exiled-spell");
                    cursor.require(
                        slot.cardinality.maximum == 1
                            || support == ZoneChangeTargetSupport::TargetCollection,
                        "a scalar exiled spell or a target collection supported by this parent",
                    )?;
                    cursor.require(
                        !spell_selector_has_numeric_filter(&slot.selector),
                        "an exiled spell selector without unproved numeric stack filters",
                    )?;
                    target = Some(targets);
                    cursor.enter("effect.zone-change.complete");
                    let node = ZoneChangeEffectNode {
                        action: cursor.require_value(action, "a populated zone-change action")?,
                        target: cursor.require_value(target, "a populated zone-change target")?,
                        regeneration: ZoneChangeRegenerationPolicy::Allowed,
                        until: None,
                        related: None,
                    };
                    return Ok(if airbend {
                        LocalEffectNode::Airbend(node)
                    } else {
                        LocalEffectNode::ZoneChange(node)
                    });
                }
                cursor.enter("effect.zone-change.target.validation");
                // CR 601.2c: one instruction may name several target slots
                // (`target A and target B`) and each slot has its
                // own cardinality. Only a parent that lowers the resulting
                // target collection opts in; others keep one scalar object.
                cursor.require(
                    targets.slots.len() == 1
                        || support == ZoneChangeTargetSupport::TargetCollection,
                    "exactly one target slot for a single-object zone change",
                )?;
                cursor.require(
                    targets.slots.iter().all(|slot| {
                        slot.cardinality.maximum == 1
                            || support == ZoneChangeTargetSupport::TargetCollection
                    }),
                    "a scalar zone change or a target collection supported by this parent",
                )?;
                for slot in targets.slots.iter().skip(1) {
                    // A later slot's `other` relates it to the earlier target
                    // slots (CR 115.3): the shared slot lowering marks its
                    // candidates `otherThanEarlierTargets`, which the card
                    // composition resolves against the earlier declarations.
                    // The spell/permanent union stays a single-slot form.
                    cursor.require(
                        slot.selector.is_permanent_target(),
                        "a permanent target selector",
                    )?;
                }
                let selector = &targets.slots[0].selector;
                if domains == ZoneChangeDomains::SpellOrBattlefield
                    && targets.slots.len() == 1
                    && targets.slots[0].cardinality.maximum == 1
                    && matches!(
                        action,
                        Some(
                            ZoneChangeAction::Move(ZoneChangeDestination::OwnerHand)
                                | ZoneChangeAction::Exile
                        )
                    )
                {
                    // Preserve the prior permanent-only language/IR fastpath.
                    // Return and Exile opt into the bounded spell/permanent
                    // union.
                    if !selector.is_permanent_target() {
                        super::validate_spell_or_permanent_target(selector).map_err(|error| {
                            cursor.enter(match error {
                                super::TargetDomainProjectionError::UnprovedNumericStackFilter => "effect.zone-change.target.numeric-stack-support",
                                super::TargetDomainProjectionError::TooManyAlternatives => "effect.zone-change.target.domain-complexity-support",
                                _ => "effect.zone-change.target.domain-support",
                            });
                            cursor.fail("a positively grounded spell/permanent target without unproved numeric stack filters")
                        })?;
                    }
                } else {
                    cursor.require(
                        selector.is_permanent_target(),
                        "a permanent target selector",
                    )?;
                }
                target = Some(targets);
                match action {
                    Some(ZoneChangeAction::Move(ZoneChangeDestination::OwnerHand)) => {
                        ZoneChangeState::DestinationRelation
                    }
                    Some(ZoneChangeAction::Move(ZoneChangeDestination::OwnerLibrary(_))) => {
                        cursor.enter("effect.zone-change.library.scalar");
                        cursor.require(
                            !target_collection_is_plural(target.as_ref()),
                            "one target permanent put into its owner's library",
                        )?;
                        cursor.enter("effect.zone-change.library.position");
                        let into = cursor
                            .peek()
                            .is_some_and(|raw| raw.eq_ignore_ascii_case("into"));
                        let position = if into {
                            // `into its owner's library ORDINAL from the top`:
                            // the position follows the library (read below).
                            cursor.consume("into")?;
                            super::LibraryPosition::Top
                        } else if cursor.consume_phrase(&["on", "top", "of"]).is_ok() {
                            super::LibraryPosition::Top
                        } else if cursor
                            .consume_phrase(&[
                                "on", "your", "choice", "of", "the", "top", "or", "bottom", "of",
                            ])
                            .is_ok()
                        {
                            // The instruction's controller chooses the
                            // position while it resolves (CR 608.2d).
                            super::LibraryPosition::ControllerChoiceTopOrBottom
                        } else {
                            cursor.consume_phrase(&["on", "the", "bottom", "of"])?;
                            super::LibraryPosition::Bottom
                        };
                        action = Some(ZoneChangeAction::Move(ZoneChangeDestination::OwnerLibrary(
                            position,
                        )));
                        cursor.enter("effect.zone-change.library.owner");
                        if cursor
                            .peek()
                            .is_some_and(|raw| raw.eq_ignore_ascii_case("your"))
                        {
                            // `put target permanent you own on the bottom of
                            // your library`: a permanent goes to its owner's
                            // library whatever possessive is written (CR
                            // 400.3), the same destination as `its owner's`.
                            cursor.consume("your")?;
                        } else {
                            cursor.consume("its")?;
                            let owner = cursor
                                .peek()
                                .filter(|raw| {
                                    raw.eq_ignore_ascii_case("owner's")
                                        || raw.eq_ignore_ascii_case("owner\u{2019}s")
                                })
                                .map(ToOwned::to_owned)
                                .ok_or_else(|| cursor.fail("`owner's`"))?;
                            cursor.consume(&owner)?;
                        }
                        cursor.consume("library")?;
                        if into {
                            cursor.enter("effect.zone-change.library.beneath-top");
                            let position = super::try_recognize_beneath_top_position(cursor)?
                                .ok_or_else(|| {
                                    cursor.fail("`ORDINAL from the top` after `into` a library")
                                })?;
                            action = Some(ZoneChangeAction::Move(
                                ZoneChangeDestination::OwnerLibrary(position),
                            ));
                        }
                        ZoneChangeState::Complete
                    }
                    _ => ZoneChangeState::Complete,
                }
            }
            ZoneChangeState::DestinationRelation => {
                if support == ZoneChangeTargetSupport::TargetCollection
                    && related_collection_follows(cursor)
                {
                    let declared = cursor.require_value(
                        target.as_ref(),
                        "a populated zone-change target before its related collection",
                    )?;
                    related = Some(recognize_related_collection(cursor, declared)?);
                }
                cursor.enter("effect.zone-change.destination.relation");
                cursor.consume("to")?;
                ZoneChangeState::DestinationObject
            }
            ZoneChangeState::DestinationObject => {
                cursor.enter("effect.zone-change.destination.object");
                let plural = target_collection_is_plural(target.as_ref()) || related.is_some();
                // `return target permanent you both own and control to your
                // hand`: a permanent goes to its owner's hand whatever
                // possessive is written (CR 400.3), as for a library above.
                if !plural
                    && cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("your"))
                    && cursor
                        .peek_ahead(1)
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("hand"))
                {
                    cursor.consume("your")?;
                    state = ZoneChangeState::DestinationZone;
                    continue;
                }
                // The possessive agrees with the target collection: one
                // scalar object is `its`, a collection is `their`.
                cursor.consume(if plural { "their" } else { "its" })?;
                ZoneChangeState::DestinationPlayerRole
            }
            ZoneChangeState::DestinationPlayerRole => {
                cursor.enter("effect.zone-change.destination.player-role");
                let plural = target_collection_is_plural(target.as_ref()) || related.is_some();
                let owner = cursor
                    .peek()
                    .filter(|raw| {
                        raw.eq_ignore_ascii_case("owner's")
                            || raw.eq_ignore_ascii_case("owner’s")
                            || (plural
                                && (raw.eq_ignore_ascii_case("owners'")
                                    || raw.eq_ignore_ascii_case("owners’")))
                    })
                    .map(ToOwned::to_owned)
                    .ok_or_else(|| cursor.fail("`owner's`"))?;
                cursor.consume(&owner)?;
                ZoneChangeState::DestinationZone
            }
            ZoneChangeState::DestinationZone => {
                cursor.enter("effect.zone-change.destination.zone");
                if (target_collection_is_plural(target.as_ref()) || related.is_some())
                    && cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("hands"))
                {
                    cursor.consume("hands")?;
                } else {
                    cursor.consume("hand")?;
                }
                ZoneChangeState::Complete
            }
            ZoneChangeState::Complete => {
                cursor.enter("effect.zone-change.complete");
                let node = ZoneChangeEffectNode {
                    action: cursor.require_value(action, "a populated zone-change action")?,
                    target: cursor.require_value(target, "a populated zone-change target")?,
                    regeneration: ZoneChangeRegenerationPolicy::Allowed,
                    until: None,
                    related,
                };
                if airbend {
                    cursor.enter("effect.zone-change.airbend");
                    cursor.require(
                        node.related.is_none(),
                        "the airbended objects alone, without a related operand",
                    )?;
                    return Ok(LocalEffectNode::Airbend(node));
                }
                return Ok(LocalEffectNode::ZoneChange(node));
            }
        };
    }
}

/// `airbend REFERENCE | all QUERY | a QUERY` (CR 701.65a): the exile of the
/// same operand, marked so its lowering adds the {2} cast permission of every
/// exiled card. An operand whose exile cannot record the exiled cards fails
/// here: the permission is never dropped.
fn airbend_untargeted_exile(
    cursor: &mut OracleTokenCursor<'_>,
    node: LocalEffectNode,
) -> MachineResult<LocalEffectNode> {
    cursor.enter("effect.zone-change.airbend.operand");
    match node {
        LocalEffectNode::ReferencedPermanentAction(mut node) if node.partitive.is_none() => {
            node.airbend = true;
            Ok(LocalEffectNode::ReferencedPermanentAction(node))
        }
        LocalEffectNode::SelectedPermanents(mut node) => {
            node.airbend = true;
            Ok(LocalEffectNode::SelectedPermanents(node))
        }
        _ => Err(cursor.fail(
            "a bound permanent, a collection or a choice of permanents, whose exile records the airbended cards",
        )),
    }
}

/// The zone action over a non-target operand of the shared verb operand:
/// a bound reference, a universal collection, a resolution choice, declared
/// card targets from an explicit origin, or a library position. Each pair
/// maps to the one typed node whose lowering already executes it; any other
/// pair fails explicitly on this state instead of being approximated.
fn recognize_untargeted_zone_change(
    cursor: &mut OracleTokenCursor<'_>,
    action: ZoneChangeAction,
    operand: VerbObjectOperandNode,
) -> MachineResult<LocalEffectNode> {
    use super::ReferencedPermanentAction as Referenced;
    let plural = operand.is_plural();
    match (action, operand) {
        (ZoneChangeAction::Destroy, VerbObjectOperandNode::Reference(object)) => {
            cursor.enter("effect.zone-change.reference.destroy");
            let cannot_regenerate = super::recognize_scalar_regeneration_amendment(cursor)?;
            Ok(LocalEffectNode::ReferencedPermanentAction(
                super::ReferencedPermanentActionNode {
                    object,
                    cannot_regenerate,
                    action: Referenced::Destroy,
                    until: None,
                    partitive: None,
                    airbend: false,
                },
            ))
        }
        // `return that creature to its owner's hand` (CR 400.3): the bound
        // permanent the program or its event named, never a declaration.
        (
            ZoneChangeAction::Move(ZoneChangeDestination::OwnerHand),
            VerbObjectOperandNode::Reference(object),
        ) => {
            cursor.enter("effect.zone-change.reference.return");
            recognize_owner_hand_destination(cursor, false)?;
            Ok(LocalEffectNode::ReferencedPermanentAction(
                super::ReferencedPermanentActionNode {
                    object,
                    cannot_regenerate: false,
                    action: Referenced::ReturnToOwnerHand,
                    until: None,
                    partitive: None,
                    airbend: false,
                },
            ))
        }
        (ZoneChangeAction::Exile, VerbObjectOperandNode::Reference(object)) => {
            cursor.enter("effect.zone-change.reference.exile");
            Ok(LocalEffectNode::ReferencedPermanentAction(
                super::ReferencedPermanentActionNode {
                    object,
                    cannot_regenerate: false,
                    action: Referenced::Exile,
                    until: None,
                    partitive: None,
                    airbend: false,
                },
            ))
        }
        // `destroy one of them chosen at random`, `exile two of those
        // creatures` (CR 608.2c, 608.2d): members chosen among the bound set
        // on resolution, then the zone action on the chosen members.
        (
            ZoneChangeAction::Destroy | ZoneChangeAction::Exile,
            VerbObjectOperandNode::Partitive {
                reference,
                selection,
            },
        ) => {
            cursor.enter("effect.zone-change.partitive");
            let destroy = action == ZoneChangeAction::Destroy;
            let cannot_regenerate = match (destroy, selection.count == 1) {
                (false, _) => false,
                (true, true) => super::recognize_scalar_regeneration_amendment(cursor)?,
                (true, false) => super::recognize_plural_regeneration_amendment(cursor)?,
            };
            Ok(LocalEffectNode::ReferencedPermanentAction(
                super::ReferencedPermanentActionNode {
                    object: reference,
                    cannot_regenerate,
                    action: if destroy {
                        Referenced::Destroy
                    } else {
                        Referenced::Exile
                    },
                    until: None,
                    partitive: Some(selection),
                    airbend: false,
                },
            ))
        }
        // `destroy a creature you control`, `destroy the creature with the
        // least power` (CR 608.2d): the chosen permanents are destroyed,
        // with the regeneration amendment of their number and the tie
        // chooser of a definite superlative.
        (ZoneChangeAction::Destroy, VerbObjectOperandNode::Selection(operand)) => {
            cursor.enter("effect.zone-change.selection.destroy");
            let cannot_regenerate = if plural {
                super::recognize_plural_regeneration_amendment(cursor)?
            } else {
                super::recognize_scalar_regeneration_amendment(cursor)?
            };
            super::recognize_superlative_tie_rider(cursor, &operand)?;
            Ok(LocalEffectNode::SelectedPermanents(
                super::SelectedPermanentsEffectNode {
                    action: super::SelectedPermanentAction::Destroy { cannot_regenerate },
                    operand,
                    until: None,
                    airbend: false,
                },
            ))
        }
        (
            ZoneChangeAction::Destroy,
            VerbObjectOperandNode::Collection {
                objects,
                exclude_source,
            },
        ) => {
            cursor.enter("effect.zone-change.collection.destroy");
            let cannot_regenerate = super::recognize_plural_regeneration_amendment(cursor)?;
            Ok(LocalEffectNode::DestroyCollection(
                super::DestroyPermanentCollectionEffectNode {
                    objects,
                    exclude_source,
                    cannot_regenerate,
                },
            ))
        }
        (
            ZoneChangeAction::Move(ZoneChangeDestination::OwnerHand),
            VerbObjectOperandNode::Collection { objects, .. },
        ) => {
            cursor.enter("effect.zone-change.collection.return");
            recognize_owner_hand_destination(cursor, plural)?;
            Ok(LocalEffectNode::SelectedPermanents(
                super::SelectedPermanentsEffectNode {
                    action: super::SelectedPermanentAction::ReturnToOwnerHand,
                    operand: super::PermanentSelectionOperandNode {
                        bounds: None,
                        query: objects,
                        definite_superlative: false,
                    },
                    until: None,
                    airbend: false,
                },
            ))
        }
        (
            ZoneChangeAction::Move(ZoneChangeDestination::OwnerHand),
            VerbObjectOperandNode::Selection(operand),
        ) => {
            cursor.enter("effect.zone-change.selection.return");
            recognize_owner_hand_destination(cursor, plural)?;
            super::recognize_superlative_tie_rider(cursor, &operand)?;
            Ok(LocalEffectNode::SelectedPermanents(
                super::SelectedPermanentsEffectNode {
                    action: super::SelectedPermanentAction::ReturnToOwnerHand,
                    operand,
                    until: None,
                    airbend: false,
                },
            ))
        }
        // `exile all|each QUERY` and `exile a|N|up to N QUERY`: the same
        // selection operand as return/untap, with the exile action.
        (ZoneChangeAction::Exile, VerbObjectOperandNode::Collection { objects, .. }) => {
            cursor.enter("effect.zone-change.collection.exile");
            Ok(LocalEffectNode::SelectedPermanents(
                super::SelectedPermanentsEffectNode {
                    action: super::SelectedPermanentAction::Exile,
                    operand: super::PermanentSelectionOperandNode {
                        bounds: None,
                        query: objects,
                        definite_superlative: false,
                    },
                    until: None,
                    airbend: false,
                },
            ))
        }
        (ZoneChangeAction::Exile, VerbObjectOperandNode::Selection(operand)) => {
            cursor.enter("effect.zone-change.selection.exile");
            super::recognize_superlative_tie_rider(cursor, &operand)?;
            Ok(LocalEffectNode::SelectedPermanents(
                super::SelectedPermanentsEffectNode {
                    action: super::SelectedPermanentAction::Exile,
                    operand,
                    until: None,
                    airbend: false,
                },
            ))
        }
        (
            ZoneChangeAction::Exile | ZoneChangeAction::Move(ZoneChangeDestination::OwnerHand),
            VerbObjectOperandNode::CardTargets(target),
        ) => {
            cursor.enter("effect.zone-change.card-targets.destination");
            let verb = if action == ZoneChangeAction::Exile {
                "exile"
            } else {
                "return"
            };
            let destination = super::recognize_card_action_destination(cursor, verb)?;
            Ok(LocalEffectNode::CardAction(super::CardActionNode::Move {
                cards: super::CardOperandNode::Targets(target),
                destination,
            }))
        }
        (ZoneChangeAction::Exile, VerbObjectOperandNode::LibraryTop(top)) => {
            cursor.enter("effect.zone-change.library-position.exile");
            let destination = super::recognize_card_action_destination(cursor, "exile")?;
            Ok(LocalEffectNode::CardAction(super::CardActionNode::Move {
                cards: super::CardOperandNode::LibraryTop(top),
                destination,
            }))
        }
        (_, VerbObjectOperandNode::Targets(_)) => {
            Err(cursor.fail("declared targets read by the targeted zone change"))
        }
        _ => {
            cursor.enter("effect.zone-change.operand-capability");
            Err(cursor.fail(
                "an operand this zone action lowers: a bound reference to destroy or exile, a collection to destroy or return, a chosen permanent to return, card targets or a library position",
            ))
        }
    }
}

/// `return to its|their owner's|owners' hand(s) QUANTIFIED-PERMANENTS`
/// (`Return to their owners' hands all creatures with toughness 2 or
/// less`): a heavy quantified operand written after its destination. The
/// same two children as the ordinary order, reversed: the owner-hand
/// destination, then the shared object-to-zone operand, which must be a
/// universal collection or a resolution selection (a declared target is
/// never shifted). `their owners' hands` agrees with a plural operand; a
/// singular possessive admits a distributive `each` (CR 400.3: each
/// permanent goes to its own owner's hand).
fn recognize_preposed_owner_hand_return(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<LocalEffectNode> {
    cursor.enter("effect.zone-change.preposed-destination");
    let plural_destination = cursor
        .peek_ahead(1)
        .is_some_and(|raw| raw.eq_ignore_ascii_case("their"));
    recognize_owner_hand_destination(cursor, plural_destination)?;
    cursor.enter("effect.zone-change.preposed-destination.operand");
    let operand =
        recognize_verb_object_operand(cursor, VerbObjectOperandExpectation::OBJECT_TO_ZONE)?;
    cursor.enter("effect.zone-change.preposed-destination.agreement");
    cursor.require(
        !plural_destination || operand.is_plural(),
        "a plural operand after `their owners' hands`",
    )?;
    let operand = match operand {
        VerbObjectOperandNode::Collection { objects, .. } => super::PermanentSelectionOperandNode {
            bounds: None,
            query: objects,
            definite_superlative: false,
        },
        VerbObjectOperandNode::Selection(operand) => operand,
        _ => {
            return Err(cursor.fail(
                "a universal permanent collection or a resolution choice after a preposed destination",
            ));
        }
    };
    Ok(LocalEffectNode::SelectedPermanents(
        super::SelectedPermanentsEffectNode {
            action: super::SelectedPermanentAction::ReturnToOwnerHand,
            operand,
            until: None,
            airbend: false,
        },
    ))
}

/// `to its|their owner's|owners' hand(s)` (CR 400.3): the possessive
/// agrees with the operand's number.
fn recognize_owner_hand_destination(
    cursor: &mut OracleTokenCursor<'_>,
    plural: bool,
) -> MachineResult<()> {
    cursor.enter("effect.zone-change.destination.relation");
    cursor.consume("to")?;
    cursor.enter("effect.zone-change.destination.object");
    // `return that creature to your hand`: a permanent goes to its owner's
    // hand whatever possessive is written (CR 400.3).
    if !plural
        && cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("your"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("hand"))
    {
        cursor.consume("your")?;
        cursor.enter("effect.zone-change.destination.zone");
        return cursor.consume("hand");
    }
    // `return all artifacts target player owns to their hand`: `their`
    // names one player, and every returned permanent still goes to its own
    // owner's hand whatever possessive is written (CR 400.3).
    if plural
        && cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("their"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("hand"))
    {
        cursor.consume("their")?;
        cursor.enter("effect.zone-change.destination.zone");
        return cursor.consume("hand");
    }
    let pronoun = cursor
        .peek()
        .filter(|raw| {
            raw.eq_ignore_ascii_case("its") || (plural && raw.eq_ignore_ascii_case("their"))
        })
        .map(ToOwned::to_owned)
        .ok_or_else(|| cursor.fail("`its`, or `their` for a plural operand"))?;
    cursor.consume(&pronoun)?;
    cursor.enter("effect.zone-change.destination.player-role");
    let owner = cursor
        .peek()
        .filter(|raw| {
            ["owner's", "owner\u{2019}s"]
                .iter()
                .any(|form| raw.eq_ignore_ascii_case(form))
                || (plural
                    && ["owners'", "owners\u{2019}"]
                        .iter()
                        .any(|form| raw.eq_ignore_ascii_case(form)))
        })
        .map(ToOwned::to_owned)
        .ok_or_else(|| cursor.fail("`owner's`"))?;
    cursor.consume(&owner)?;
    cursor.enter("effect.zone-change.destination.zone");
    if plural
        && cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("hands"))
    {
        cursor.consume("hands")
    } else {
        cursor.consume("hand")
    }
}

/// `and all|each QUERY` after the declared target of a return: a universal
/// collection coordinated with that target. Pure lookahead.
fn related_collection_follows(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("all") || raw.eq_ignore_ascii_case("each"))
}

/// `TARGET and all|each QUERY` (`Return target creature and all Auras
/// attached to it to their owners' hands`): the second operand of one
/// object-to-zone instruction is the shared universal collection, read
/// with the action's own declared slot as the singular object antecedent,
/// so `it` / `that permanent` and `other` name that target (CR 608.2c).
/// Both operands move together (CR 608.2b: an illegal target leaves the
/// rest of the instruction to the resolution rules). The slot must be one
/// required permanent target; a choice, a reference or another target list
/// in the second position fails here instead of being approximated.
fn recognize_related_collection(
    cursor: &mut OracleTokenCursor<'_>,
    declared: &super::TargetListNode,
) -> MachineResult<super::PermanentSelectionOperandNode> {
    cursor.enter("effect.zone-change.related-set");
    let [slot] = declared.slots.as_slice() else {
        return Err(cursor.fail("one declared target slot before a coordinated related collection"));
    };
    cursor.require(
        slot.cardinality == TargetCardinality::EXACTLY_ONE
            && slot.count.is_none()
            && slot.selector.is_permanent_target(),
        "exactly one required target permanent before a coordinated related collection",
    )?;
    cursor.consume("and")?;
    cursor.enter("effect.zone-change.related-set.operand");
    let mut environment = cursor.binding_environment().cloned().unwrap_or_default();
    // The slot this action declares: the sequence installs the action's own
    // index; a standalone instruction is action zero of its ability.
    let effect_index = environment.effect_index.unwrap_or(0);
    environment.object = Some(super::ObjectSubjectAntecedent {
        reference: super::PermanentEffectReference::Target(super::TargetBinding {
            effect_index,
            slot_index: 0,
        }),
        selector: Some(slot.selector.clone()),
    });
    environment.local_object_scope = true;
    environment.object_producer = None;
    environment.result_object = None;
    environment.objects = None;
    let enclosing = cursor.replace_binding_environment(Some(std::sync::Arc::new(environment)));
    let operand =
        recognize_verb_object_operand(cursor, VerbObjectOperandExpectation::OBJECT_TO_ZONE);
    cursor.replace_binding_environment(enclosing);
    let operand = operand?;
    cursor.enter("effect.zone-change.related-set.kind");
    match operand {
        VerbObjectOperandNode::Collection { objects, .. } => {
            Ok(super::PermanentSelectionOperandNode {
                bounds: None,
                query: objects,
                definite_superlative: false,
            })
        }
        _ => Err(cursor.fail(
            "a universal permanent collection (`all|each QUERY`) coordinated with the declared target",
        )),
    }
}

/// True when the parsed target list denotes more than one object: several
/// slots or one slot whose maximum exceeds one.
fn target_collection_is_plural(target: Option<&super::TargetListNode>) -> bool {
    target.is_some_and(|target| {
        target.slots.len() > 1 || target.slots.iter().any(|slot| slot.cardinality.maximum > 1)
    })
}

/// `except for QUERY` closing a mass operand (`return all creatures to
/// their owners' hands except for Merfolk, Krakens, and Serpents`): the
/// excepted objects are removed from the whole collection (CR 608.2c). The
/// exception is the shared object query, coordinated lists included, and
/// becomes the complement conjunct of the collection's predicate. It
/// applies to `all QUERY` only: a counted choice has no exception, and an
/// exception with a controller relation or a source exclusion of its own
/// fails explicitly instead of being dropped. Without `except for` the
/// operand is returned unchanged with the cursor in place.
pub(in crate::oracle::canonical) fn recognize_mass_exception_tail(
    cursor: &mut OracleTokenCursor<'_>,
    mut operand: super::PermanentSelectionOperandNode,
) -> MachineResult<super::PermanentSelectionOperandNode> {
    let starts = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("except"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("for"));
    if !starts {
        return Ok(operand);
    }
    cursor.enter("effect.mass-exception.introducer");
    cursor.require(
        operand.bounds.is_none(),
        "`except for` after a collection of all matching objects",
    )?;
    cursor.consume_phrase(&["except", "for"])?;
    // The excepted objects form one list whose members are each a shared
    // object query. `and` closes an exception list as a union (`except for
    // Giants, Wizards, and lands` spares every Giant, Wizard and land), just
    // as `or` closes the query's own list.
    let mut members = Vec::new();
    loop {
        cursor.enter("effect.mass-exception.query");
        let excepted = super::recognize_object_query(cursor)?;
        cursor.require(
            excepted.controller.is_none() && !excepted.exclude_source,
            "an excepted object query without its own controller or source relation",
        )?;
        members.push(excepted.predicate);
        cursor.enter("effect.mass-exception.list");
        let comma = cursor.peek().is_some_and(|raw| raw == ",");
        let connector_at = usize::from(comma);
        let closes = cursor
            .peek_ahead(connector_at)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("and") || raw.eq_ignore_ascii_case("or"));
        if closes {
            if comma {
                cursor.consume(",")?;
            }
            let connector = cursor.peek().expect("checked connector").to_string();
            cursor.consume(&connector)?;
            cursor.enter("effect.mass-exception.query");
            let last = super::recognize_object_query(cursor)?;
            cursor.require(
                last.controller.is_none() && !last.exclude_source,
                "an excepted object query without its own controller or source relation",
            )?;
            members.push(last.predicate);
            break;
        }
        if comma && members.len() < 16 {
            let checkpoint = cursor.checkpoint();
            cursor.consume(",")?;
            if cursor.peek().is_some_and(|raw| raw != "." && raw != ",") {
                continue;
            }
            cursor.rollback(checkpoint);
        }
        cursor.require(
            members.len() == 1,
            "`and`/`or` closing the comma-separated exception list",
        )?;
        break;
    }
    let excepted = if members.len() == 1 {
        members.pop().expect("one member")
    } else {
        super::ObjectPredicate::Union(members)
    };
    operand.query.predicate = super::ObjectPredicate::Intersection(vec![
        operand.query.predicate,
        super::ObjectPredicate::Not(Box::new(excepted)),
    ]);
    Ok(operand)
}

#[path = "verb_object_operand.rs"]
mod verb_object_operand;
pub(in crate::oracle::canonical) use verb_object_operand::*;

#[cfg(test)]
#[path = "zone_change_effect_tests.rs"]
mod zone_change_tests;

#[cfg(test)]
#[path = "zone_change_domain_policy_tests.rs"]
mod zone_change_domain_policy_tests;

#[cfg(test)]
#[path = "player_damage_recipient_tests.rs"]
mod player_damage_recipient_tests;
