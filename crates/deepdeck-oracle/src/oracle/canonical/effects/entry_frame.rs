//! Lowering of the shared entry-replacement frame (CR 614.1c-e, 614.12,
//! 707.9) to one `wouldEnterBattlefield` replacement of the current source.
//!
//! Each element of the frame lowers to its own replacement primitive and the
//! primitives compose in one ordered program: a copy (`copyEnteringPermanent`)
//! precedes the entering state (`setEnteringState`), counters
//! (`putEnteringCounters`) and the stored choice (`storeDecision`). A choice
//! stores its value on the permanent under the decision id of its binding,
//! which later abilities of the same face read (`entry_choice_binding.rs`).
//! An element the runtime cannot apply fails here with its own state; no
//! element is dropped.
use super::super::*;
use crate::oracle::characteristic_vocabulary::{
    CardColor, ORACLE_CARD_TYPES, type_line_has_permanent_card_type,
};
use crate::oracle::syntax::AbilityInput;

/// The outcome of a shared replacement frame for one ability.
pub(in crate::oracle::canonical) enum ReplacementFrameAttempt {
    Parsed(CanonicalRuleDraft),
    /// The frame read its source and entry verb, then failed.
    Committed(MachineFailure),
    NotClaimed,
}

const OPTIONAL_ENTRY_DECISION: &str = "optionalEntryReplacement";
const ENTRY_COPY_DECISION: &str = "entryCopy";
const ENTRY_GRAVEYARD_COPY_DECISION: &str = "graveyardEntryCopy";
const ENTRY_REVEAL_DECISION: &str = "entryReveal";
const ENTRY_BEHOLD_DECISION: &str = "entryBehold";
const ENTRY_COST_DECISION: &str = "entryCost";
const BASIC_LAND_TYPES: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];

pub(in crate::oracle::canonical) fn try_parse_entry_frame(
    input: &AbilityInput<'_>,
) -> ReplacementFrameAttempt {
    let mut cursor = OracleTokenCursor::new("entry-frame", input.tokens);
    let node = match try_recognize_entry_frame(
        &mut cursor,
        input.name_links,
        input.name_resolution_failure,
    ) {
        ChildOutcome::Matched(node) => node,
        ChildOutcome::Committed(failure) => return ReplacementFrameAttempt::Committed(failure),
        ChildOutcome::NoMatch(_) => return ReplacementFrameAttempt::NotClaimed,
    };
    match lower_entry_frame(&mut cursor, input, &node) {
        Ok(draft) => ReplacementFrameAttempt::Parsed(draft),
        Err(failure) => ReplacementFrameAttempt::Committed(failure),
    }
}

/// The decision producing the value a choice stores (CR 614.12).
fn lower_entry_choice_decision(choice: &EntryChoiceNode) -> Value {
    let binding = choice.domain.binding();
    let mut decision = json!({
        "id": binding.decision_id(),
        "kind": binding.decision_kind(),
        // The entering permanent's controller chooses (CR 614.12); the
        // entry choice reader produces no other chooser.
        "player": controller(),
    });
    match &choice.domain {
        EntryChoiceDomain::Color { excluded } => {
            decision["options"] = json!(
                [
                    CardColor::White,
                    CardColor::Blue,
                    CardColor::Black,
                    CardColor::Red,
                    CardColor::Green,
                ]
                .into_iter()
                .filter(|color| !excluded.contains(color))
                .map(CardColor::ir_symbol)
                .collect::<Vec<_>>()
            );
        }
        EntryChoiceDomain::CreatureType => {}
        EntryChoiceDomain::BasicLandType => decision["options"] = json!(BASIC_LAND_TYPES),
        EntryChoiceDomain::CardType { excluded } => {
            decision["options"] = json!(
                ORACLE_CARD_TYPES
                    .iter()
                    .filter(|card_type| !excluded.contains(card_type))
                    .map(|card_type| card_type.ir_name())
                    .collect::<Vec<_>>()
            );
        }
        EntryChoiceDomain::Player { opponents_only } => {
            decision["opponentsOnly"] = json!(opponents_only);
        }
        EntryChoiceDomain::NumberAtRandom { values } => {
            decision["selection"] = json!("random");
            decision["values"] = json!(values);
        }
        EntryChoiceDomain::Number { minimum, maximum } => {
            decision["minimum"] = json!(minimum);
            if let Some(maximum) = maximum {
                decision["maximum"] = json!(maximum);
            }
        }
    }
    decision
}

/// The copy decision and its replacement operation (CR 707.9). The copied
/// permanent is chosen among battlefield permanents matching the shared
/// query; the stated exceptions modify the copiable values it gets.
fn lower_entry_copy(
    cursor: &mut OracleTokenCursor<'_>,
    copy: &EntryCopyNode,
    optional: bool,
    tapped: bool,
) -> MachineResult<(Value, Value)> {
    if let Some(graveyard) = copy.graveyard {
        return lower_entry_graveyard_copy(cursor, copy, graveyard, optional, tapped);
    }
    cursor.enter("replacement.entry-frame.copy.lowering");
    cursor.require(
        !copy.object.exclude_source,
        "a copied permanent without a source exclusion (the source is not yet on the battlefield)",
    )?;
    cursor.require(
        domain_filter_is_representable(&copy.object.predicate),
        "a copied-permanent predicate representable without erasing a Boolean branch",
    )?;
    let filter = lower_permanent_object_predicate(&copy.object.predicate);
    cursor.require(
        !filter.is_null(),
        "a copied-permanent predicate that constrains the battlefield permanent",
    )?;
    let controlled = match copy.object.controller {
        None => false,
        Some(ObjectControllerScope::AbilityController) => true,
        Some(_) => {
            return Err(cursor.fail(
                "a copied permanent on the battlefield or one you control (the entry choice reads no other controller)",
            ));
        }
    };
    let mut decision = json!({
        "id": ENTRY_COPY_DECISION,
        "kind": "chooseBattlefieldPermanent",
        "optional": optional,
        "where": filter,
    });
    if controlled {
        decision["controlledByEnteringController"] = json!(true);
    }
    let mut operation = json!({
        "kind": "copyEnteringPermanent",
        "decisionId": ENTRY_COPY_DECISION,
        "tapped": tapped,
    });
    // CR 707.9b: the exceptions are the shared copiable-value modification
    // list every copy applies (token, stack and entry copies). `isn't
    // legendary` and granted keywords alone keep their established fields;
    // any other exception puts the whole list in `except`.
    cursor.enter("replacement.entry-frame.copy-exception.runtime");
    // The counters are put as the copy enters (CR 614.12), beside its
    // copiable values.
    if !copy.exceptions.entry_counters.is_empty() {
        operation["counters"] = Value::Array(lower_copy_entry_counters(
            cursor,
            &copy.exceptions.entry_counters,
        )?);
    }
    let copiable = TokenCopyExceptionsNode {
        entry_counters: Vec::new(),
        ..copy.exceptions.clone()
    };
    let except = lower_copy_exception_list(&copiable).map_err(|expected| cursor.fail(expected))?;
    let legacy = except.iter().all(|exception| {
        matches!(exception["kind"].as_str(), Some("grantKeyword"))
            || (exception["kind"] == "removeSupertype" && exception["supertype"] == "Legendary")
    });
    if !legacy {
        operation["except"] = Value::Array(except);
        return Ok((decision, operation));
    }
    if copy.exceptions.not_legendary {
        operation["removeLegendary"] = json!(true);
    }
    let keywords = except
        .iter()
        .filter(|exception| exception["kind"] == "grantKeyword")
        .map(|exception| exception["keyword"].clone())
        .collect::<Vec<_>>();
    if !keywords.is_empty() {
        operation["grantKeywords"] = Value::Array(keywords);
    }
    Ok((decision, operation))
}

/// The counters an entering copy's exceptions state, each with the card
/// type the copy must have as it enters (`where`).
fn lower_copy_entry_counters(
    cursor: &mut OracleTokenCursor<'_>,
    exceptions: &[CopyEntryCountersNode],
) -> MachineResult<Vec<Value>> {
    let mut lowered = Vec::new();
    for exception in exceptions {
        for counter in &exception.counters {
            let count = cursor.require_value(
                lower_numeric_expression(&counter.count),
                "a counter quantity the entry replacement can evaluate",
            )?;
            let mut entry = json!({ "counter": counter.counter.as_str(), "count": count });
            if let Some(stated) = exception.card_type {
                entry["where"] = card_type(stated.ir_name());
            }
            lowered.push(entry);
        }
    }
    Ok(lowered)
}

/// The copy of a card chosen in a graveyard (CR 400.1, 707.2): the decision
/// chooses among the cards of the stated graveyards matching the shared card
/// query, and the replacement copies the chosen card's copiable values. The
/// exceptions are the shared copiable-value list; the replacement applies a
/// stated name, literal base power and toughness, added subtypes and granted
/// keywords. Any other exception fails here. `tapped` applies only when a
/// card is copied (CR 614.1c), as for a permanent copy.
fn lower_entry_graveyard_copy(
    cursor: &mut OracleTokenCursor<'_>,
    copy: &EntryCopyNode,
    graveyard: EntryCopyGraveyard,
    optional: bool,
    tapped: bool,
) -> MachineResult<(Value, Value)> {
    cursor.enter("replacement.entry-frame.graveyard-copy.lowering");
    cursor.require(
        copy.object.controller.is_none() && !copy.object.exclude_source,
        "a copied graveyard card without a controller or source exclusion",
    )?;
    cursor.require(
        domain_filter_is_representable(&copy.object.predicate),
        "a copied-card predicate representable without erasing a Boolean branch",
    )?;
    let filter = lower_card_object_predicate(&copy.object.predicate);
    cursor.require(
        !filter.is_null(),
        "a copied-card predicate that constrains the graveyard card",
    )?;
    let mut decision = json!({
        "id": ENTRY_GRAVEYARD_COPY_DECISION,
        "kind": "chooseGraveyardCard",
        "optional": optional,
        "where": filter,
    });
    if graveyard == EntryCopyGraveyard::Controller {
        decision["graveyardOf"] = json!("enteringController");
    }
    let mut operation = json!({
        "kind": "copyEnteringGraveyardCard",
        "decisionId": ENTRY_GRAVEYARD_COPY_DECISION,
        // `enter tapped as a copy`: tapped only when a card is copied, as
        // for a permanent copy.
        "tapped": tapped,
    });
    cursor.enter("replacement.entry-frame.graveyard-copy.exception");
    let exceptions =
        lower_copy_exception_list(&copy.exceptions).map_err(|expected| cursor.fail(expected))?;
    let mut keywords = Vec::new();
    for exception in exceptions {
        match exception["kind"].as_str() {
            Some("setName") => operation["name"] = exception["name"].clone(),
            Some("setBasePowerToughness")
                if exception["power"]["kind"] == "integer"
                    && exception["toughness"]["kind"] == "integer" =>
            {
                operation["basePower"] = exception["power"].clone();
                operation["baseToughness"] = exception["toughness"].clone();
            }
            Some("addSubtypes") => operation["addTypes"] = exception["subtypes"].clone(),
            Some("grantKeyword") => keywords.push(exception["keyword"].clone()),
            _ => {
                return Err(cursor.fail(
                    "a graveyard-copy exception the entry copy applies: a name, literal base power and toughness, added subtypes or keywords",
                ));
            }
        }
    }
    if !keywords.is_empty() {
        operation["grantKeywords"] = Value::Array(keywords);
    }
    Ok((decision, operation))
}

/// The entering state's own operations: `setEnteringState` for `tapped`,
/// one `putEnteringCounters` per counter kind and `grantEnteringKeywords`
/// for the keyword abilities it enters with (CR 614.1c). A copy carries its
/// own tapped state, so the caller passes `tapped` only without one.
pub(super) fn lower_entering_state_operations(
    cursor: &mut OracleTokenCursor<'_>,
    tapped: bool,
    counters: &[EntryCounterNode],
    keywords: &[GrantedKeyword],
    abilities: &[QuotedAbilityNode],
) -> MachineResult<Vec<Value>> {
    let mut operations = Vec::new();
    if tapped {
        operations.push(json!({
            "kind": "setEnteringState",
            "object": self_ref(),
            "tapped": true,
        }));
    }
    for counter in counters {
        cursor.enter("replacement.entry-frame.counters.lowering");
        let count = cursor.require_value(
            lower_numeric_expression(&counter.count),
            "a counter quantity the entry replacement can evaluate",
        )?;
        operations.push(json!({
            "kind": "putEnteringCounters",
            "counter": counter.counter.as_str(),
            "count": count,
        }));
    }
    if !keywords.is_empty() {
        operations.push(json!({
            "kind": "grantEnteringKeywords",
            "keywords": keywords
                .iter()
                .map(|keyword| keyword.canonical_name())
                .collect::<Vec<_>>(),
        }));
    }
    if !abilities.is_empty() {
        operations.push(json!({
            "kind": "grantEnteringAbilities",
            "abilities": abilities
                .iter()
                .map(|ability| ability.rule.clone())
                .collect::<Vec<_>>(),
        }));
    }
    Ok(operations)
}

/// The `if` / `unless` condition checked as the permanent enters, read by
/// the shared sentence-condition lowering with no bound objects.
pub(super) fn lower_entry_condition(
    cursor: &mut OracleTokenCursor<'_>,
    clause: &SourceEntryConditionNode,
) -> MachineResult<Value> {
    cursor.enter("replacement.entry-frame.condition-lowering");
    let condition = lower_sentence_condition(
        cursor,
        &clause.condition,
        &ConditionObjectBindings {
            permanent_targets: &[],
            card_targets: &[],
            card_focus: None,
            previous_action_result: None,
        },
    )?;
    Ok(if clause.unless {
        negation(condition)
    } else {
        condition
    })
}

/// How the controller performs an optional entry cost the entry replacement
/// runtime applies.
enum EntryCostChoice<'a> {
    /// Reveal one chosen card from their hand (`chooseRevealCard`).
    Reveal(&'a ObjectPredicate),
    /// Behold one object with a quality (CR 701.4a): choose a permanent
    /// with it they control or reveal a card with it from their hand
    /// (`chooseBehold`).
    Behold(&'a ObjectPredicate),
    /// Any other cost the shared resolution cost program pays (`pay 3
    /// life`, `return a nonland permanent you control to its owner's hand`):
    /// a `payEntryCost` decision, offered with a decline (CR 614.12).
    Paid(Value),
}

/// The optional entry costs the entry replacement runtime applies: one card
/// the controller chooses to reveal from their hand, one beholding, or a
/// cost the shared resolution cost program pays. Every other payment action
/// stays an explicit engine gap of that program; none is approximated.
fn entry_cost_choice<'a>(
    cursor: &mut OracleTokenCursor<'_>,
    cost: &'a PaymentActionNode,
) -> MachineResult<EntryCostChoice<'a>> {
    cursor.enter("replacement.entry-cost.runtime");
    match cost {
        PaymentActionNode::Reveal {
            objects:
                PaymentObjectsNode::Chosen(ChosenPaymentObjectsNode {
                    count: CostQuantity::Exactly(NumericAtom::Integer(1)),
                    exclude_source: false,
                    filter: PaymentObjectFilter::Cards(filter),
                    method: CollectionSelectionMethod::Choice,
                }),
            origin: Some(PaymentOriginZone::Hand),
        } => Ok(EntryCostChoice::Reveal(filter)),
        PaymentActionNode::KeywordAction(KeywordActionPaymentNode::Behold {
            count: 1,
            quality,
            ..
        }) => Ok(EntryCostChoice::Behold(quality)),
        PaymentActionNode::Reveal { .. } => Err(cursor.engine_gap(
            crate::oracle::canonical::engine_gap::EngineGap::ResolutionCostAction,
            "an optional entry cost the entry replacement applies: revealing one chosen card from your hand, beholding one object, or a resolution cost",
        )),
        _ => {
            let program = resolution_cost_from_payment(cursor, cost.clone())?;
            cursor.enter("replacement.entry-cost.resolution-cost");
            let program = lower_resolution_cost(&program).map_err(|expected| cursor.fail(expected))?;
            Ok(EntryCostChoice::Paid(program))
        }
    }
}

/// The card filter of a revealed or beheld card.
fn entry_cost_card_filter(
    cursor: &mut OracleTokenCursor<'_>,
    card: &ObjectPredicate,
) -> MachineResult<Value> {
    cursor.enter("replacement.entry-cost.lowering");
    cursor.require(
        domain_filter_is_representable(card),
        "a revealed-card predicate representable without erasing a Boolean branch",
    )?;
    let filter = lower_card_object_predicate(card);
    cursor.require(
        !filter.is_null(),
        "a revealed-card predicate that constrains the card",
    )?;
    Ok(filter)
}

/// `you may COST. If you do|don't, SOURCE enters STATE [CONDITION].`: the
/// cost is one decision; the stated outcome of that decision, and the
/// state's own condition, gate the shared entering-state operations.
fn lower_entry_optional_cost(
    cursor: &mut OracleTokenCursor<'_>,
    node: &EntryOptionalCostNode,
) -> MachineResult<(Value, Value)> {
    let choice = entry_cost_choice(cursor, &node.cost)?;
    let (decision, performed) = match choice {
        EntryCostChoice::Reveal(card) => {
            let filter = entry_cost_card_filter(cursor, card)?;
            let decision = json!({
                "id": ENTRY_REVEAL_DECISION,
                "kind": "chooseRevealCard",
                "where": filter.clone(),
                "minimum": integer(0),
                "maximum": integer(1),
            });
            let revealed = json!({
                "kind": "countDecisionCardsMatching",
                "decisionId": ENTRY_REVEAL_DECISION,
                "where": filter,
            });
            let performed = json!({
                "kind": "compare",
                "operator": ">",
                "left": revealed,
                "right": integer(0),
            });
            (decision, performed)
        }
        // CR 701.4a: beholding chooses one permanent or reveals one card;
        // it was done when the choice names an object.
        EntryCostChoice::Behold(card) => {
            let filter = entry_cost_card_filter(cursor, card)?;
            let decision = json!({
                "id": ENTRY_BEHOLD_DECISION,
                "kind": "chooseBehold",
                "where": filter,
            });
            let beheld = json!({
                "kind": "selectionNotEmpty",
                "selection": decision_result(ENTRY_BEHOLD_DECISION),
            });
            (decision, beheld)
        }
        // CR 614.12: the cost is paid, or declined, as the permanent enters.
        EntryCostChoice::Paid(cost) => {
            let decision = json!({
                "id": ENTRY_COST_DECISION,
                "kind": "payEntryCost",
                "cost": cost,
                "optional": true,
            });
            let paid = json!({
                "kind": "costWasPaid",
                "decisionId": ENTRY_COST_DECISION,
                "value": true,
            });
            (decision, paid)
        }
    };
    let outcome = match node.outcome {
        PerformanceOutcome::Declined => {
            match performed["kind"].as_str().map(str::to_owned).as_deref() {
                // The historical reveal comparison keeps its own negated form.
                Some("compare") => {
                    let mut declined = performed;
                    declined["operator"] = json!("==");
                    declined
                }
                Some("costWasPaid") => {
                    let mut declined = performed;
                    declined["value"] = json!(false);
                    declined
                }
                _ => negation(performed),
            }
        }
        _ => performed,
    };
    cursor.enter("replacement.entry-cost.outcome-state");
    cursor.require(
        node.state.copy.is_none(),
        "an outcome entering state without a copy (the copy choice is made before the cost)",
    )?;
    let operations = lower_entering_state_operations(
        cursor,
        node.state.tapped,
        &node.state.counters,
        &node.state.keywords,
        &node.state.abilities,
    )?;
    let condition = match &node.state.condition {
        Some(clause) => and(vec![outcome, lower_entry_condition(cursor, clause)?]),
        None => outcome,
    };
    let operation = json!({
        "kind": "conditional",
        "condition": condition,
        "then": operations,
        "else": [],
    });
    Ok((decision, operation))
}

fn lower_entry_frame(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    node: &EntryFrameNode,
) -> MachineResult<CanonicalRuleDraft> {
    cursor.enter("replacement.entry-frame.validation");
    cursor.require(
        type_line_has_permanent_card_type(input.face_type_line),
        "a permanent card face for an entering source",
    )?;
    let mut decisions = Vec::new();
    let mut replacement = Vec::new();
    let mut conditions = Vec::new();
    // Whether the optional entry choice was made (CR 614.1c), which an
    // `If you do|don't` / `When you do` continuation reads.
    let mut performed = None;
    let mut copied_card_decision = None;
    if let Some(copy) = &node.copy {
        let (decision, operation) = lower_entry_copy(cursor, copy, node.optional, node.tapped)?;
        if node.optional
            && let Some(id) = decision["id"].as_str()
        {
            performed = Some(json!({
                "kind": "selectionNotEmpty",
                "selection": decision_result(id),
            }));
            if copy.graveyard.is_some() {
                copied_card_decision = Some(id.to_string());
            }
        }
        decisions.push(decision);
        replacement.push(operation);
    } else if node.optional {
        // CR 614.1c: the controller chooses, as it enters, whether the
        // optional replacement applies.
        decisions.push(json!({ "id": OPTIONAL_ENTRY_DECISION, "kind": "chooseWhether" }));
        let chosen = json!({
            "kind": "decisionWas",
            "decisionId": OPTIONAL_ENTRY_DECISION,
            "value": true,
        });
        // With a continuation, the choice gates only the frame's own
        // modification: an `If you don't` sentence applies when it is not
        // made, so the choice cannot gate the whole replacement.
        if node.continuations.is_empty() {
            conditions.push(chosen);
        } else {
            performed = Some(chosen);
        }
    }
    let state_operations = lower_entering_state_operations(
        cursor,
        node.tapped && node.copy.is_none(),
        &node.counters,
        &node.keywords,
        &node.abilities,
    )?;
    match (
        &performed,
        node.copy.is_none() && !node.continuations.is_empty(),
    ) {
        (Some(chosen), true) if !state_operations.is_empty() => {
            replacement.push(json!({
                "kind": "conditional",
                "condition": chosen.clone(),
                "then": state_operations,
                "else": [],
            }));
        }
        _ => replacement.extend(state_operations),
    }
    if let Some(optional_cost) = &node.optional_cost {
        let (decision, operation) = lower_entry_optional_cost(cursor, optional_cost)?;
        decisions.push(decision);
        replacement.push(operation);
    }
    if let Some(counted) = &node.counted_action {
        let (decision, operations) = lower_entry_counted_action(cursor, counted)?;
        decisions.push(decision);
        replacement.extend(operations);
    }
    if let Some(choice) = &node.choice {
        cursor.enter("replacement.entry-choice.lowering");
        cursor.require(
            choice.player == LocalPlayerReference::Controller,
            "the entering permanent's controller as the chooser (CR 614.12)",
        )?;
        decisions.push(lower_entry_choice_decision(choice));
        replacement.push(json!({
            "kind": "storeDecision",
            "decisionId": choice.domain.binding().decision_id(),
        }));
    }
    if let Some(clause) = &node.condition {
        conditions.push(lower_entry_condition(cursor, clause)?);
    }
    replacement.extend(lower_entry_continuations(
        cursor,
        &node.continuations,
        performed.as_ref(),
        copied_card_decision.as_deref(),
    )?);
    cursor.enter("replacement.entry-frame.program");
    cursor.require(
        !replacement.is_empty(),
        "at least one entry replacement operation",
    )?;
    let mut rule = json!({
        "kind": "replacementEffect",
        "source": self_ref(),
        "event": { "kind": "wouldEnterBattlefield", "object": self_ref() },
        "replacement": replacement,
    });
    if !decisions.is_empty() {
        rule["decisions"] = Value::Array(decisions);
    }
    match conditions.len() {
        0 => {}
        1 => rule["condition"] = conditions.remove(0),
        _ => rule["condition"] = and(conditions),
    }
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");
    Ok(draft(
        rule,
        &[
            "Recognize the entering source and each entry element independently",
            "Compose copy, entering state, counters, optional cost outcome and stored choice primitives",
            "Apply one ordered entering replacement program",
            &trace,
        ],
    ))
}

/// The replacement operations of the sentences after an entry sentence
/// (CR 614.1c, 603.12). Each is one primitive of the same ordered entry
/// program: a conditional entering state, an entering state gated by the
/// outcome of the optional entry choice (`performed`, absent for a
/// mandatory entry), or the reflexive ability that choice creates. A
/// reflexive ability whose program names the copied card reads it through
/// the copy decision (`copied_card_decision`) as the card of its event.
pub(super) fn lower_entry_continuations(
    cursor: &mut OracleTokenCursor<'_>,
    continuations: &[EntryContinuationNode],
    performed: Option<&Value>,
    copied_card_decision: Option<&str>,
) -> MachineResult<Vec<Value>> {
    let mut operations = Vec::new();
    for continuation in continuations {
        match continuation {
            EntryContinuationNode::Conditional { condition, state } => {
                let condition = lower_entry_condition(cursor, condition)?;
                let then = lower_continuation_state(cursor, state)?;
                operations.push(json!({
                    "kind": "conditional",
                    "condition": condition,
                    "then": then,
                    "else": [],
                }));
            }
            EntryContinuationNode::Outcome { outcome, state } => {
                cursor.enter("replacement.entry-continuation.outcome-lowering");
                let performed = cursor.require_value(
                    performed,
                    "an optional entry choice whose outcome the connector reads",
                )?;
                let condition = match outcome {
                    PerformanceOutcome::Declined => negation(performed.clone()),
                    _ => performed.clone(),
                };
                let then = lower_continuation_state(cursor, state)?;
                operations.push(json!({
                    "kind": "conditional",
                    "condition": condition,
                    "then": then,
                    "else": [],
                }));
            }
            EntryContinuationNode::Reflexive(program) => {
                cursor.enter("replacement.entry-continuation.reflexive-lowering");
                let performed = cursor.require_value(
                    performed,
                    "an optional entry choice that creates the reflexive ability",
                )?;
                let ability = lower_reflexive_entry_ability(cursor, program)?;
                let mut operation = json!({
                    "kind": "createReflexiveTrigger",
                    "source": self_ref(),
                    "controller": controller(),
                    "ability": ability,
                });
                if program.copied_card.is_some() {
                    let decision = cursor.require_value(
                        copied_card_decision,
                        "the copy decision that chose the card the reflexive ability names",
                    )?;
                    operation["eventCards"] = decision_result(decision);
                }
                operations.push(json!({
                    "kind": "conditional",
                    "condition": performed.clone(),
                    "then": [operation],
                    "else": [],
                }));
            }
        }
    }
    Ok(operations)
}

/// The entering state of a continuation: its own operations, never a copy.
fn lower_continuation_state(
    cursor: &mut OracleTokenCursor<'_>,
    state: &EnteringStateNode,
) -> MachineResult<Vec<Value>> {
    cursor.enter("replacement.entry-continuation.state-lowering");
    cursor.require(
        state.copy.is_none() && state.condition.is_none(),
        "a continuation entering state without a copy or a condition of its own",
    )?;
    let operations = lower_entering_state_operations(
        cursor,
        state.tapped,
        &state.counters,
        &state.keywords,
        &state.abilities,
    )?;
    cursor.require(
        !operations.is_empty(),
        "at least one entering-state operation",
    )?;
    Ok(operations)
}

/// The reflexive ability an optional entry choice creates (CR 603.12): the
/// shared program lowering, with the copied card as the card of its event
/// (`triggeringCard`), read only while it is still in its graveyard (CR
/// 400.7). It declares nothing: the ability is created as the permanent
/// enters, outside a resolving ability that could choose its targets.
fn lower_reflexive_entry_ability(
    cursor: &mut OracleTokenCursor<'_>,
    program: &ReflexiveEntryProgram,
) -> MachineResult<Value> {
    let enclosing =
        cursor.replace_binding_environment(Some(std::sync::Arc::new(BindingEnvironment {
            frame: FrameBindings {
                event_card: program.copied_card,
                ..FrameBindings::default()
            },
            ..BindingEnvironment::default()
        })));
    let lowered = lower_effect_program(cursor, &program.program);
    cursor.replace_binding_environment(enclosing);
    let lowered = lowered?;
    cursor.enter("replacement.entry-continuation.reflexive-program");
    cursor.require(
        lowered.decisions.is_empty(),
        "a reflexive entry ability without targets or declarations of its own",
    )?;
    cursor.require(
        !lowered.effects.is_empty(),
        "at least one executable action in the reflexive ability",
    )?;
    Ok(json!({
        "kind": "triggeredAbility",
        "source": self_ref(),
        "event": { "kind": "reflexiveTriggerCreated", "object": self_ref() },
        "effects": lowered.effects,
    }))
}

/// The shared replacement frames (an entry replacement, then a replaced
/// event), tried for an ability no historical family completed.
pub(in crate::oracle::canonical) fn try_parse_replacement_frame(
    input: &AbilityInput<'_>,
) -> ReplacementFrameAttempt {
    match try_parse_entry_frame(input) {
        ReplacementFrameAttempt::NotClaimed => {
            match try_parse_static_land_mana_replacement(input) {
                ReplacementFrameAttempt::NotClaimed => try_parse_event_replacement(input),
                outcome => outcome,
            }
        }
        outcome => outcome,
    }
}

#[cfg(test)]
#[path = "entry_frame_tests.rs"]
mod tests;
