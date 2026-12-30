//! Shared event lowering for the generic triggered-program parent.
//! Event recognition never implies that its runtime semantics are supported.

use super::super::*;

/// One source transition, or the `oneOf` form used by permanent transitions
/// for a union such as `enters or dies`. Branch order is the written order.
pub(in crate::oracle::canonical) fn lower_source_transition_event(
    envelope: &SourceTriggerEnvelopeNode,
) -> Value {
    let events: Vec<Value> = envelope
        .events()
        .into_iter()
        .map(|event| {
            let kind = match event {
                SourceTriggerEventKind::Entered => "enterBattlefield",
                SourceTriggerEventKind::Died => "permanentDied",
                SourceTriggerEventKind::Tapped => "permanentTapped",
                // CR 701.28: the transformed source's own abilities, read
                // after the transformation, observe its turning face.
                SourceTriggerEventKind::Transformed => "permanentTransformed",
                // CR 716.2a: the source Class's level became the written one.
                SourceTriggerEventKind::ClassLeveled(level) => {
                    return json!({"kind": "classLeveled", "object": self_ref(), "level": level});
                }
            };
            json!({"kind": kind, "object": self_ref()})
        })
        .collect();
    if envelope.is_union() {
        json!({"kind": "oneOf", "events": events})
    } else {
        events.into_iter().next().expect("one source transition")
    }
}

pub(in crate::oracle::canonical) fn lower_generic_trigger_event(
    cursor: &mut OracleTokenCursor<'_>,
    event: &GenericTriggerEventNode,
) -> MachineResult<Value> {
    cursor.enter("trigger.program.event-lowering");
    match event {
        GenericTriggerEventNode::SourceTransition(envelope) => {
            cursor.require(
                envelope.source == LocalObjectReference::SourceSelf,
                "the current source as transition subject",
            )?;
            Ok(lower_source_transition_event(envelope))
        }
        GenericTriggerEventNode::SpellCast(event) => {
            // Numeric characteristics are read on the cast record: mana
            // value with the announced X (CR 202.3e), the card's power and
            // toughness. The right side is a literal or an amount the engine
            // binds for the source as the event is matched (its counters,
            // an amount relative to its controller).
            if event.query.predicate.contains_numeric_comparison() {
                cursor.enter("trigger.spell-cast.numeric-stack-context");
                cursor.require(
                    source_bound_numeric_comparisons(&event.query.predicate),
                    "a spell characteristic compared with a literal number or a source-bound amount",
                )?;
            }
            let predicate =
                lower_spell_object_predicate(&event.query.predicate).unwrap_or(Value::Null);
            let mut lowered = json!({"kind": "spellCast", "where": predicate});
            match event.caster {
                SpellCastEventCaster::Controller => lowered["player"] = controller(),
                SpellCastEventCaster::AnyPlayer => lowered["anyPlayer"] = json!(true),
                SpellCastEventCaster::Opponent => {
                    lowered["opponentOfSourceController"] = json!(true);
                }
            }
            if let Some(ordinal) = &event.ordinal {
                // A matching-spell ordinal counts the caster's logged spells
                // this turn that satisfy the same predicate; the log keeps
                // type line and name only.
                cursor.enter("trigger.spell-cast.ordinal-basis-support");
                cursor.require(
                    ordinal.basis == SpellCastOrdinalBasis::AllSpellsByCasterThisTurn
                        || spell_history_predicate(&event.query.predicate),
                    "an ordinal over spells whose type line or name the spell history records",
                )?;
                lowered["spellCastOrdinal"] = json!(ordinal.value);
                // `the fourth spell of a turn`: every player's spells.
                if ordinal.scope == SpellCastOrdinalScope::Turn {
                    lowered["spellCastOrdinalScope"] = json!("turn");
                }
                // `their first spell of the game`: the caster's spells since
                // the game began, read by the game-scoped cast ordinal.
                if ordinal.period == CastHistoryPeriod::Game {
                    lowered["spellCastOrdinalPeriod"] = json!("game");
                }
            }
            if event.source_spell {
                // CR 601.2i: the cast spell's own ability, from the stack.
                lowered["sourceIsSelf"] = json!(true);
            }
            if let Some(targets) = &event.targets {
                lowered["targets"] = lower_spell_targets(cursor, targets)?;
            }
            // The cast record carries the zone the spell was cast from.
            if let Some(origin) = event.origin {
                let field = if origin.excluded {
                    "fromZoneNot"
                } else {
                    "fromZone"
                };
                lowered[field] = json!(origin.zone);
                if origin.own_zone && !origin.excluded {
                    lowered["fromOwnZone"] = json!(true);
                }
            }
            match event.turn {
                Some(SpellTurnNode::ControllerTurn) => {
                    lowered["duringControllerTurn"] = json!(true)
                }
                Some(SpellTurnNode::OpponentTurn) => lowered["duringOpponentTurn"] = json!(true),
                None => {}
            }
            if event.during_combat {
                lowered["duringCombat"] = json!(true);
            }
            // Facts of the cast record (CR 601.2b-f): the kicker paid, the
            // prepared copy, the casting choice, the card's starting deck.
            for fact in &event.record {
                match fact {
                    SpellCastRecordFact::Kicked => lowered["kicked"] = json!(true),
                    SpellCastRecordFact::Prepared => lowered["preparedOnly"] = json!(true),
                    SpellCastRecordFact::FromStartingDeck(from) => {
                        lowered["fromStartingDeck"] = json!(from);
                    }
                    SpellCastRecordFact::OtherThanSource => {
                        lowered["excludeSource"] = json!(true);
                    }
                    SpellCastRecordFact::Choice(choice) => {
                        let mut lowered_choice = match choice {
                            CastChoice::Teamwork => json!({"choice": "teamwork"}),
                            CastChoice::AlternativeMode(mode) => {
                                json!({"choice": "alternativeCost", "mode": mode.ir_name()})
                            }
                            _ => {
                                cursor.enter("trigger.spell-cast.cast-choice-support");
                                return Err(cursor.fail(
                                    "a cast choice the cast pattern reads (teamwork, an alternative casting mode)",
                                ));
                            }
                        };
                        lowered_choice["kind"] = json!("castChoice");
                        lowered["castChoice"] = lowered_choice;
                    }
                }
            }
            if event.also_copy {
                cursor.enter("trigger.spell-cast.copy-support");
                cursor.require(
                    event.caster == SpellCastEventCaster::Controller
                        && event.ordinal.is_none()
                        && !event.during_combat,
                    "a spell copied by the ability controller (the copy observer's only player), in any phase",
                )?;
                let copied = json!({"kind": "spellCopied", "player": controller(), "where": lowered["where"].clone()});
                return Ok(json!({"kind": "oneOf", "events": [lowered, copied]}));
            }
            if event.also_cycle {
                // `When you cast or cycle this card` (CR 702.29): the source's
                // own cycling event, in written order after its cast.
                let cycled = json!({"kind": "sourceCycled", "object": self_ref()});
                return Ok(json!({"kind": "oneOf", "events": [lowered, cycled]}));
            }
            Ok(lowered)
        }
        GenericTriggerEventNode::Sacrificed(event) => lower_sacrifice_event(cursor, event),
        GenericTriggerEventNode::ActorObjectAlternatives(event) => {
            cursor.require(
                !event.actions.is_empty(),
                "at least one typed event alternative",
            )?;
            let events = event.actions.iter().map(|action| match action {
                ActorObjectEventAction::SacrificePermanent => lower_sacrifice_event(cursor, &SacrificeEventNode {
                    actor: event.actor, object: Some(event.object.clone()), exclude_source: event.exclude_source,
                    source: false, one_or_more: false,
                }),
                ActorObjectEventAction::CreateToken => {
                    cursor.enter("trigger.creation.actor-scope-support");
                    cursor.require(event.actor == EventActorScope::Controller,
                        "the source controller as token creator until other creation actor matchers are proved")?;
                    cursor.enter("trigger.creation.source-exclusion-support");
                    cursor.require(!event.exclude_source,
                        "a creation event without an unproved source exclusion")?;
                    require_stable_permanent_event_predicate(cursor, &event.object.predicate)?;
                    Ok(json!({"kind":"tokenCreated", "player":controller(),
                        "where":lower_permanent_object_predicate(&event.object.predicate)}))
                }
            }).collect::<MachineResult<Vec<_>>>()?;
            if events.len() == 1 {
                Ok(events.into_iter().next().expect("validated event"))
            } else {
                Ok(json!({"kind":"oneOf","events":events}))
            }
        }
        GenericTriggerEventNode::Step(event) => Ok(lower_step_event(*event)),
        GenericTriggerEventNode::PermanentTransition {
            kind,
            subjects,
            entry_state,
            origin,
            union_kind,
            during_combat,
        } => {
            cursor.require(
                !subjects.alternatives.is_empty(),
                "one or more permanent event subjects",
            )?;
            let mut events = Vec::new();
            for transition in std::iter::once(*kind).chain(*union_kind) {
                for subject in &subjects.alternatives {
                    let mut lowered = lower_transition_branch(cursor, transition, subject)?;
                    if let Some(state) = entry_state
                        && transition == PermanentTransitionKind::Entered
                    {
                        lowered["entryState"] =
                            json!({"tapped":*state==EntryStatePredicate::Tapped});
                    }
                    if let Some(origin) = origin
                        && transition == PermanentTransitionKind::Entered
                    {
                        lowered["fromZone"] = json!(origin.zone);
                    }
                    // CR 506.1: the zone-change record is read in the step it
                    // happened in.
                    if *during_combat {
                        lowered["duringCombat"] = json!(true);
                    }
                    events.push(lowered);
                }
            }
            if entry_state.is_some() {
                cursor.require(
                    *kind == PermanentTransitionKind::Entered,
                    "an entry observation only on a battlefield-entry event",
                )?;
            }
            if events.len() == 1 {
                Ok(events.into_iter().next().expect("one validated subject"))
            } else {
                Ok(json!({"kind": "oneOf", "events": events}))
            }
        }
        GenericTriggerEventNode::Local(event) => lower_local_event(cursor, event),
        GenericTriggerEventNode::Object(event) => lower_object_event(cursor, event),
        GenericTriggerEventNode::SourceEvent(event) => lower_source_event_union(cursor, event),
        GenericTriggerEventNode::CounterPlacement(event) => {
            lower_counter_placement_event(cursor, event)
        }
        GenericTriggerEventNode::BecameTarget(event) => Ok(lower_became_target_event(event)),
        GenericTriggerEventNode::ObjectAction(event) => lower_object_action_event(cursor, event),
        GenericTriggerEventNode::ObjectMove(event) => lower_object_move_event(cursor, event),
        GenericTriggerEventNode::Compound(members) => lower_compound_trigger_event(cursor, members),
        GenericTriggerEventNode::Conditioned { .. } => {
            // A single occurrence's condition belongs to the ability
            // (`eventCondition`); the envelope hoists it before lowering.
            cursor.enter("trigger.event-condition.owner");
            Err(cursor.fail("an event-time condition owned by the triggered ability"))
        }
        GenericTriggerEventNode::SourceCounterState(event) => {
            lower_source_counter_state_event(cursor, event)
        }
        GenericTriggerEventNode::StateCondition(condition) => {
            lower_state_trigger_event(cursor, condition)
        }
    }
}

/// `a creature you control exploits a nontoken creature` (CR 702.110b): the
/// keyword-action pattern the runtime publishes when the subject's exploit
/// ability sacrifices the counterpart (`crates/deepdeck-engine-runtime/src/engine/keyword_actions.rs`). The
/// subject is the acting permanent with its controller relation and
/// predicate; the counterpart keeps the characteristics its sacrifice record
/// holds.
fn lower_object_action_event(
    cursor: &mut OracleTokenCursor<'_>,
    event: &ObjectActionEventNode,
) -> MachineResult<Value> {
    cursor.enter("trigger.object-action.subject-support");
    let subject = &event.subject;
    let predicate = &subject.query.predicate;
    cursor.require(
        !predicate.contains_numeric_comparison() && domain_filter_is_representable(predicate),
        "a representable acting-permanent predicate without numeric characteristics",
    )?;
    let mut object = json!({"kind": "permanents"});
    match subject.query.controller {
        None => {}
        Some(
            scope @ (ObjectControllerScope::AbilityController
            | ObjectControllerScope::OpponentOfAbilityController),
        ) => object["controller"] = lower_object_controller_scope(scope),
        Some(_) => {
            return Err(cursor.fail("a controller relation of the acting permanent to you"));
        }
    }
    if *predicate != ObjectPredicate::ObjectKind(ObjectKind::Permanent) {
        let filter = lower_permanent_object_predicate(predicate);
        cursor.require(!filter.is_null(), "a lowered acting-permanent predicate")?;
        object["where"] = filter;
    }
    if subject.exclude_source || subject.query.exclude_source {
        object["excludeSource"] = json!(true);
    }
    cursor.enter("trigger.object-action.counterpart-support");
    let counterpart = &event.counterpart;
    if counterpart.controller.is_some()
        || counterpart.predicate.contains_numeric_comparison()
        || !domain_filter_is_representable(&counterpart.predicate)
    {
        return Err(engine_gap(
            cursor,
            "an engine event matcher for an acted-on object without controller or numeric characteristics",
        ));
    }
    let filter = lower_permanent_object_predicate(&counterpart.predicate);
    cursor.require(!filter.is_null(), "a lowered acted-on permanent predicate")?;
    Ok(json!({
        "kind": "eventPattern",
        "lemma": event.verb.pattern_lemma(),
        "subject": {"object": object},
        "counterpart": {"where": filter},
    }))
}

/// `a creature is exiled from the battlefield`, `another nonland permanent
/// you control is returned to its owner's hand`: the generic departure move
/// pattern with its destination, read on the last-known permanent (CR
/// 603.10a); `one or more` is one trigger per simultaneous event (CR
/// 603.2c).
fn lower_object_move_event(
    cursor: &mut OracleTokenCursor<'_>,
    event: &ObjectMoveEventNode,
) -> MachineResult<Value> {
    cursor.enter("trigger.object-move.subject-support");
    let subject = &event.subject;
    let predicate = &subject.query.predicate;
    cursor.require(
        !predicate.contains_numeric_comparison() && domain_filter_is_representable(predicate),
        "a representable moved-permanent predicate without numeric characteristics",
    )?;
    let mut object = json!({"kind": "permanents"});
    match subject.query.controller {
        None => {}
        Some(
            scope @ (ObjectControllerScope::AbilityController
            | ObjectControllerScope::OpponentOfAbilityController),
        ) => object["controller"] = lower_object_controller_scope(scope),
        Some(_) => {
            return Err(
                cursor.fail("a moved permanent with any controller, yours or an opponent's")
            );
        }
    }
    if *predicate != ObjectPredicate::ObjectKind(ObjectKind::Permanent) {
        let filter = lower_permanent_object_predicate(predicate);
        cursor.require(!filter.is_null(), "a lowered moved-permanent predicate")?;
        object["where"] = filter;
    }
    if subject.exclude_source || subject.query.exclude_source {
        object["excludeSource"] = json!(true);
    }
    let mut lowered = json!({
        "kind": "eventPattern",
        "lemma": "move",
        "subject": {"object": object},
        "from": "battlefield",
        "to": event.destination.zone(),
    });
    if matches!(subject.multiplicity, EventMultiplicity::PerEvent { .. }) {
        lowered["aggregation"] = json!("oneOrMore");
    }
    Ok(lowered)
}

/// Event kinds whose matcher evaluates a member's own `eventCondition` as
/// the occurrence is observed. A compound member with an event-time
/// condition of another kind has no evaluator: the publication of a list
/// does not know which member matched.
const MEMBER_EVENT_CONDITION_KINDS: [&str; 2] = ["controlledCreaturesAttacked", "turnedFaceUp"];

/// A trigger condition list (CR 603.2): every member through the same
/// event lowering, flattened into one `oneOf` in written order. The rule
/// triggers once for each occurrence that matches any member.
fn lower_compound_trigger_event(
    cursor: &mut OracleTokenCursor<'_>,
    members: &[GenericTriggerEventNode],
) -> MachineResult<Value> {
    cursor.enter("trigger.compound.members");
    cursor.require(
        members.len() >= 2,
        "at least two trigger conditions in a list",
    )?;
    let mut events = Vec::new();
    for member in members {
        let (event, condition) = match member {
            GenericTriggerEventNode::Conditioned { event, condition } => {
                (event.as_ref(), Some(condition))
            }
            event => (event, None),
        };
        cursor.require(
            !matches!(event, GenericTriggerEventNode::Compound(_)),
            "a flat trigger condition list",
        )?;
        let mut lowered = lower_generic_trigger_event(cursor, event)?;
        // The first-occurrence history is kept per rule, not per member.
        if lowered.get("firstTimeEachTurn").is_some() {
            return Err(engine_gap(
                cursor,
                "an engine event matcher for `for the first time each turn` on a member of a trigger condition list",
            ));
        }
        if let Some(condition) = condition {
            let kind = lowered["kind"].as_str().unwrap_or_default();
            if !MEMBER_EVENT_CONDITION_KINDS.contains(&kind) {
                return Err(engine_gap(
                    cursor,
                    "an engine matcher that evaluates this member's event-time condition",
                ));
            }
            lowered["eventCondition"] = lower_event_time_condition(cursor, condition)?;
        }
        if lowered["kind"] == "oneOf" {
            let members = lowered["events"]
                .as_array()
                .cloned()
                .ok_or_else(|| cursor.fail("a lowered event union"))?;
            events.extend(members);
        } else {
            events.push(lowered);
        }
    }
    Ok(json!({"kind": "oneOf", "events": events}))
}

/// The event-time condition (CR 603.2): the turn owner and the `while`
/// condition, each lowered by the shared condition lowering, evaluated once
/// as the event occurs. Never the intervening `if` (CR 603.4).
pub(in crate::oracle::canonical) fn lower_event_time_condition(
    cursor: &mut OracleTokenCursor<'_>,
    node: &EventTimeConditionNode,
) -> MachineResult<Value> {
    cursor.enter("trigger.event-condition.lowering");
    // The occurrence ordinal belongs to the event pattern
    // (`lower_event_time_modifiers`); a parent that lowers only the state
    // part (a delayed trigger, a member of a trigger condition list) has no
    // history to evaluate it and never drops it.
    if node.first_occurrence {
        return Err(engine_gap(
            cursor,
            "an engine event matcher for `for the first time each turn` on this event",
        ));
    }
    let mut operands = Vec::new();
    match node.turn_owner {
        Some(EventTurnOwner::ControllerTurn) => {
            operands.push(json!({"kind": "duringControllerTurn", "player": controller()}));
        }
        Some(EventTurnOwner::OpponentTurn) => operands.push(json!({"kind": "notYourTurn"})),
        None => {}
    }
    if let Some(condition) = &node.condition {
        operands.push(lower_sentence_condition(
            cursor,
            condition,
            &ConditionObjectBindings {
                permanent_targets: &[],
                card_targets: &[],
                card_focus: None,
                previous_action_result: None,
            },
        )?);
    }
    match operands.len() {
        0 => Err(cursor.fail("a turn owner or a `while` condition")),
        1 => Ok(operands.pop().expect("one operand")),
        _ => Ok(json!({"kind": "and", "operands": operands})),
    }
}

/// The event-time modifiers of a single occurrence: the occurrence ordinal
/// (`for the first time each turn`) on the lowered event pattern, and the
/// state part (turn owner, `while`) as the ability's `eventCondition`.
pub(in crate::oracle::canonical) fn lower_event_time_modifiers(
    cursor: &mut OracleTokenCursor<'_>,
    mut event: Value,
    node: &EventTimeConditionNode,
) -> MachineResult<(Value, Option<Value>)> {
    if node.first_occurrence {
        event = apply_source_first_occurrence(cursor, event)?;
    }
    let state = EventTimeConditionNode {
        first_occurrence: false,
        ..node.clone()
    };
    let condition = if state.has_state() {
        Some(lower_event_time_condition(cursor, &state)?)
    } else {
        None
    };
    Ok((event, condition))
}

/// Whether the lowered pattern observes one occurrence that only the
/// ability's own source can undergo or perform: damage dealt to the source,
/// counters put on the source, the source becoming tapped, combat damage
/// the source deals to a player.
/// Every such occurrence happens while the source object exists, so its
/// first one this turn is the first one the source observes (CR 400.7: a
/// new object starts a new history).
fn source_scoped_occurrence(event: &Value) -> bool {
    match event["kind"].as_str() {
        Some("permanentDealtDamage" | "countersPlaced" | "permanentTapped") => {
            event["object"]["kind"] == "self"
        }
        Some("combatDamageToPlayer") => event["source"]["kind"] == "self",
        _ => false,
    }
}

/// `for the first time each turn` on a source-scoped pattern: the runtime
/// keeps the first occurrence per source object and turn
/// (`object_event_history.rs`). Any other kind has no such history.
fn apply_source_first_occurrence(
    cursor: &mut OracleTokenCursor<'_>,
    mut event: Value,
) -> MachineResult<Value> {
    cursor.enter("trigger.event.first-occurrence");
    if event.get("firstTimeEachTurn").is_some() || !source_scoped_occurrence(&event) {
        return Err(engine_gap(
            cursor,
            "an engine event matcher for `for the first time each turn` on this event",
        ));
    }
    event["firstTimeEachTurn"] = json!(true);
    Ok(event)
}

/// `SOURCE has no|N or more COUNTERS on it` (CR 603.8): the engine's state
/// trigger, whose condition compares the source's counter count.
fn lower_source_counter_state_event(
    cursor: &mut OracleTokenCursor<'_>,
    event: &SourceCounterStateNode,
) -> MachineResult<Value> {
    cursor.enter("trigger.counter-state.source-support");
    cursor.require(
        event.source == LocalObjectReference::SourceSelf,
        "the current source as the counter holder",
    )?;
    let (operator, value) = match event.comparison {
        CounterStateComparison::None => ("==", 0),
        CounterStateComparison::AtLeast(minimum) => (">=", minimum),
        CounterStateComparison::AtMost(maximum) => ("<=", maximum),
        CounterStateComparison::Exactly(value) => ("==", value),
    };
    Ok(json!({
        "kind": "stateConditionMet",
        "condition": {
            "kind": "compare",
            "left": {"kind": "countCounters", "object": self_ref(), "counter": event.counter.as_str()},
            "operator": operator,
            "right": {"kind": "integer", "value": value},
        },
    }))
}

/// One placement of one counter kind on one permanent is one runtime event
/// (`countersPlaced`); a `one or more` trigger observes it once per permanent
/// (CR 122.6, 603.2c). Unproved scopes fail instead of widening the matcher.
fn lower_counter_placement_event(
    cursor: &mut OracleTokenCursor<'_>,
    event: &CounterPlacementEventNode,
) -> MachineResult<Value> {
    cursor.enter("trigger.counters.kind-support");
    // The runtime publishes each counter kind separately, so an any-kind
    // batch could trigger once per kind of one simultaneous placement.
    let counter = event.counter.as_ref().ok_or_else(|| {
        cursor.fail("a named counter kind (no any-kind placement batch is proved)")
    })?;
    let mut lowered = json!({
        "kind": "countersPlaced",
        "player": controller(),
        "counter": counter.as_str(),
    });
    // The singular forms select which counters of one placement occur: each
    // counter put (CR 122.6), or the counter of the written rank.
    match event.occurrence {
        CounterPlacementOccurrence::Placement => {}
        CounterPlacementOccurrence::EachCounter => lowered["perCounter"] = json!(true),
        CounterPlacementOccurrence::Ordinal(rank) => lowered["reachesCount"] = json!(rank),
    }
    cursor.enter("trigger.counters.placer-support");
    match event.placed_by {
        None => {}
        Some(EventActorScope::Controller) => lowered["placedBy"] = controller(),
        Some(_) => {
            return Err(cursor.fail(
                "the ability controller as placing player (the runtime matches only that placer)",
            ));
        }
    }
    cursor.enter("trigger.counters.recipient-support");
    match &event.recipient {
        CounterRecipient::Source(source) => {
            cursor.require(
                *source == LocalObjectReference::SourceSelf,
                "the current source as counter recipient",
            )?;
            lowered["object"] = self_ref();
        }
        CounterRecipient::Query {
            query,
            exclude_source,
        } => {
            cursor.require(
                !query.predicate.contains_numeric_comparison()
                    && domain_filter_is_representable(&query.predicate),
                "a representable recipient predicate without numeric characteristics",
            )?;
            let filter = lower_permanent_object_predicate(&query.predicate);
            cursor.require(!filter.is_null(), "a lowered recipient predicate")?;
            lowered["where"] = filter;
            match query.controller {
                Some(ObjectControllerScope::AbilityController) => {}
                None => lowered["anyController"] = json!(true),
                Some(_) => {
                    return Err(cursor.fail(
                        "a recipient you control or any recipient (no other controller matcher)",
                    ));
                }
            }
            if *exclude_source {
                lowered["excludeSource"] = json!(true);
            }
        }
    }
    Ok(lowered)
}

/// Each source verb maps to the runtime matcher that observes the source
/// object itself; a union becomes `oneOf` in written order. Verbs without an
/// inspected self matcher fail explicitly instead of widening the subject.
fn lower_source_event_union(
    cursor: &mut OracleTokenCursor<'_>,
    event: &SourceEventUnionNode,
) -> MachineResult<Value> {
    cursor.enter("trigger.source-event.subject-support");
    cursor.require(
        event.source == LocalObjectReference::SourceSelf && !event.verbs.is_empty(),
        "the current source as event subject",
    )?;
    // The source's attachment, crew and plot states keep their own records.
    if let Some(lowered) = lower_source_state_change(cursor, event) {
        return lowered;
    }
    // A modified verb is a generic event pattern (docs/oracle-event-model.md);
    // a modifier the runtime matcher cannot evaluate is an engine gap,
    // reported apart from grammar and never dropped.
    if !event.modifiers.is_empty() {
        return lower_source_event_patterns(cursor, event);
    }
    cursor.enter("trigger.source-event.verb-support");
    let events = event
        .verbs
        .iter()
        .map(|verb| {
            let object = self_ref();
            Ok(match verb {
                SourceEventVerb::Entered => json!({"kind": "enterBattlefield", "object": object}),
                SourceEventVerb::Died => json!({"kind": "permanentDied", "object": object}),
                SourceEventVerb::Attacked => json!({"kind": "declaredAttacker", "object": object}),
                SourceEventVerb::Blocked => json!({"kind": "declaredBlocker", "object": object}),
                SourceEventVerb::BecameTapped => {
                    json!({"kind": "permanentTapped", "object": object})
                }
                // CR 603.10a: leaves-the-battlefield abilities look back.
                SourceEventVerb::LeftBattlefield => {
                    json!({"kind": "permanentLeftBattlefield", "object": object})
                }
                // A card's own `from anywhere` ability, matched as it arrives.
                SourceEventVerb::PutIntoGraveyardFromAnywhere => json!({
                    "kind": "eventPattern",
                    "lemma": "move",
                    "subject": {"object": object},
                    "to": "graveyard",
                }),
                SourceEventVerb::PutIntoGraveyardFromZone(zone) => json!({
                    "kind": "eventPattern",
                    "lemma": "move",
                    "subject": {"object": object},
                    "from": zone,
                    "to": "graveyard",
                }),
                // CR 603.10a: look-back on the exiled source.
                SourceEventVerb::PutIntoExileFromBattlefield => json!({
                    "kind": "permanentLeftBattlefield",
                    "object": object,
                    "destination": "exile",
                }),
                SourceEventVerb::PutIntoGraveyardFromBattlefield => json!({
                    "kind": "permanentLeftBattlefield",
                    "object": object,
                    "destination": "graveyard",
                }),
                // CR 400.3: `your graveyard` is the graveyard of the
                // ability's controller, the departed source's owner.
                SourceEventVerb::PutIntoOwnGraveyardFromBattlefield => json!({
                    "kind": "eventPattern",
                    "lemma": "move",
                    "subject": {"object": object},
                    "from": "battlefield",
                    "to": "graveyard",
                    "ownership": "owned",
                }),
                // CR 509.1h: once per combat, when the first blocker is declared.
                SourceEventVerb::BecameBlocked => {
                    json!({"kind": "permanentBecameBlocked", "object": object})
                }
                // CR 708.8: the face-down source is turned face up.
                SourceEventVerb::TurnedFaceUp => {
                    json!({"kind": "turnedFaceUp", "object": object})
                }
                // CR 701.26b: the source becomes untapped, whatever untaps it.
                SourceEventVerb::BecameUntapped => {
                    json!({"kind": "permanentUntapped", "object": object})
                }
                // CR 701.37b, 702.112b: the action that gives the designation.
                SourceEventVerb::BecameDesignated(designation) => json!({
                    "kind": "designationGained",
                    "object": object,
                    "designation": designation.flag(),
                }),
                // Read only with its counterpart, as an event pattern.
                SourceEventVerb::Exploited => {
                    return Err(cursor.fail("`exploits` with the exploited object"));
                }
                // Read only with its targeting stack object (a modifier).
                SourceEventVerb::BecameTarget => {
                    return Err(cursor.fail("`becomes the target of` with its stack object"));
                }
                // Lowered by `lower_source_state_change` before this table.
                SourceEventVerb::BecameCrewed
                | SourceEventVerb::BecamePlotted
                | SourceEventVerb::BecameAttached
                | SourceEventVerb::BecameUnattached => {
                    return Err(cursor.fail("a source state change outside a verb union"));
                }
            })
        })
        .collect::<MachineResult<Vec<_>>>()?;
    Ok(if events.len() == 1 {
        events.into_iter().next().expect("one source event")
    } else {
        json!({"kind": "oneOf", "events": events})
    })
}

fn is_source_state_change(verb: SourceEventVerb) -> bool {
    matches!(
        verb,
        SourceEventVerb::BecameCrewed
            | SourceEventVerb::BecamePlotted
            | SourceEventVerb::BecameAttached
            | SourceEventVerb::BecameUnattached
    )
}

/// `becomes crewed` (CR 702.122c), `becomes plotted` (CR 702.170d) and
/// `becomes attached to|unattached from OBJECT` (CR 701.3): one record of
/// the source's own state change. The attachment's permanent is a typed
/// `host` filter read on the battlefield and bound as the triggering
/// permanent. `None` when the event has no such verb.
fn lower_source_state_change(
    cursor: &mut OracleTokenCursor<'_>,
    event: &SourceEventUnionNode,
) -> Option<MachineResult<Value>> {
    if !event.verbs.iter().copied().any(is_source_state_change) {
        return None;
    }
    cursor.enter("trigger.source-event.state-change-support");
    let [verb] = event.verbs.as_slice() else {
        return Some(Err(engine_gap(
            cursor,
            "an engine event matcher for a union of a source state change with another verb",
        )));
    };
    if event
        .modifiers
        .iter()
        .any(|modifier| !matches!(modifier, SourceEventModifier::AttachmentHost(_)))
    {
        return Some(Err(engine_gap(
            cursor,
            "an engine event matcher for a modified attachment, crew or plot state of the source",
        )));
    }
    let host = event.modifiers.iter().find_map(|modifier| match modifier {
        SourceEventModifier::AttachmentHost(node) if node.verb == *verb => Some(node),
        _ => None,
    });
    let kind = match verb {
        SourceEventVerb::BecameCrewed => {
            return Some(Ok(json!({"kind": "permanentCrewed", "object": self_ref()})));
        }
        SourceEventVerb::BecamePlotted => {
            return Some(Ok(json!({"kind": "cardPlotted", "object": self_ref()})));
        }
        SourceEventVerb::BecameAttached => "permanentAttached",
        _ => "permanentUnattached",
    };
    Some(lower_attachment_host_event(cursor, kind, host))
}

fn lower_attachment_host_event(
    cursor: &mut OracleTokenCursor<'_>,
    kind: &'static str,
    host: Option<&EventCounterpartNode>,
) -> MachineResult<Value> {
    {
        let host = host.ok_or_else(|| cursor.fail("the permanent of the attachment event"))?;
        let predicate = &host.query.predicate;
        // `another permanent` (`exclude_source`) has no host matcher field:
        // it is refused rather than dropped.
        if host.query.controller.is_some()
            || host.query.exclude_source
            || predicate.contains_numeric_comparison()
            || !domain_filter_is_representable(predicate)
        {
            return Err(engine_gap(
                cursor,
                "an engine event matcher for an attachment permanent without controller or numeric characteristics",
            ));
        }
        let mut lowered = json!({"kind": kind, "object": self_ref()});
        // `a permanent` admits every host; any other query is its filter.
        if *predicate != ObjectPredicate::ObjectKind(ObjectKind::Permanent) {
            let filter = lower_permanent_object_predicate(predicate);
            if filter.is_null() {
                return Err(engine_gap(
                    cursor,
                    "a lowered attachment-permanent predicate",
                ));
            }
            lowered["host"] = json!({"where": filter});
        }
        Ok(lowered)
    }
}

fn predicate_reads_ownership(predicate: &ObjectPredicate) -> bool {
    match predicate {
        ObjectPredicate::OwnedByAbilityController { .. } => true,
        ObjectPredicate::Not(operand) => predicate_reads_ownership(operand),
        ObjectPredicate::Intersection(operands) | ObjectPredicate::Union(operands) => {
            operands.iter().any(predicate_reads_ownership)
        }
        _ => false,
    }
}

fn engine_gap(cursor: &mut OracleTokenCursor<'_>, expected: &str) -> MachineFailure {
    cursor.enter("trigger.event.engine-gap");
    cursor.engine_gap(
        crate::oracle::canonical::engine_gap::EngineGap::EventMatcher,
        expected,
    )
}

/// `during your turn` / `during an opponent's turn` on a combat pattern: the
/// record's turn owner relative to the ability controller (CR 500.1). The
/// field names are the cast pattern's (`cast_events.rs`).
fn apply_turn_owner(pattern: &mut Value, owner: Option<EventTurnOwner>) {
    match owner {
        Some(EventTurnOwner::ControllerTurn) => pattern["duringControllerTurn"] = json!(true),
        Some(EventTurnOwner::OpponentTurn) => pattern["duringOpponentTurn"] = json!(true),
        None => {}
    }
}

/// The modifiers of a quantified object event that its lowering does not
/// evaluate: a recognized modifier is an engine gap, never dropped.
fn reject_object_event_modifiers(
    cursor: &mut OracleTokenCursor<'_>,
    event: &ObjectEventNode,
) -> MachineResult<()> {
    if event.alone {
        return Err(engine_gap(
            cursor,
            "an engine event matcher for `alone` on this object event",
        ));
    }
    // The zone-change patterns of an entry or a death read the step the
    // record happened in (`during combat`).
    let mut modifiers = event.modifiers;
    if matches!(event.verb, ObjectEventVerb::Enter | ObjectEventVerb::Die) {
        modifiers.during_combat = false;
    }
    // The departure and arrival patterns read their own event slots: the
    // destination of a departure (`without dying`) and the excluded origin
    // of an arrival (`from anywhere other than ZONE`).
    if event.verb == ObjectEventVerb::LeaveBattlefield {
        modifiers.without_dying = false;
    }
    if matches!(event.verb, ObjectEventVerb::PutIntoGraveyard(..)) {
        modifiers.excluded_origin = None;
    }
    // The grouped attack of one attacked player evaluates the attackers
    // left unblocked (`attack you and aren't blocked`, CR 509.1h).
    if event.verb == ObjectEventVerb::Attack && !event.attacked.is_empty() {
        modifiers.not_blocked = false;
    }
    match modifiers.first_modifier_name() {
        Some(name) => Err(engine_gap(
            cursor,
            &format!("an engine event matcher for {name} on this object event"),
        )),
        None => Ok(()),
    }
}

/// The source as the subject of a combat event pattern, with the typed
/// modifiers the runtime matcher evaluates: `alone` (CR 506.5), `and isn't
/// blocked` (CR 509.1h), a block counterpart (CR 509.3b, 509.3d) and the
/// per-turn ordinal of attacks and blocks.
fn lower_source_event_patterns(
    cursor: &mut OracleTokenCursor<'_>,
    event: &SourceEventUnionNode,
) -> MachineResult<Value> {
    let first_time = event
        .modifiers
        .contains(&SourceEventModifier::FirstTimeEachTurn);
    let not_blocked = event.modifiers.contains(&SourceEventModifier::NotBlocked);
    let turn_owner = event.modifiers.iter().find_map(|modifier| match modifier {
        SourceEventModifier::DuringTurn(owner) => Some(*owner),
        _ => None,
    });
    if not_blocked && event.verbs != [SourceEventVerb::Attacked] {
        return Err(engine_gap(
            cursor,
            "an engine event matcher for `and isn't blocked` after an event other than one attack",
        ));
    }
    let during_combat = event.modifiers.contains(&SourceEventModifier::DuringCombat);
    let mut events = Vec::new();
    for verb in &event.verbs {
        // CR 506.1: the source's entry or death in a combat step, read by
        // the zone-change record of that step.
        if during_combat {
            let other_modifier = event.modifiers.iter().any(|modifier| {
                !matches!(
                    modifier,
                    SourceEventModifier::DuringCombat | SourceEventModifier::EnteredFrom(_)
                )
            });
            let kind = match verb {
                SourceEventVerb::Entered if !other_modifier => "enterBattlefield",
                SourceEventVerb::Died if !other_modifier => "permanentDied",
                _ => {
                    return Err(engine_gap(
                        cursor,
                        "an engine event matcher for `during combat` on an event other than the source's entry or death",
                    ));
                }
            };
            let mut lowered = json!({"kind": kind, "object": self_ref(), "duringCombat": true});
            if *verb == SourceEventVerb::Entered
                && let Some(origin) = event.modifiers.iter().find_map(|modifier| match modifier {
                    SourceEventModifier::EnteredFrom(origin) => Some(origin),
                    _ => None,
                })
            {
                lowered["fromZone"] = json!(origin.zone);
            }
            events.push(lowered);
            continue;
        }
        // The source entering from a written zone: the entry matcher reads
        // the origin the engine recorded on the entering object.
        if *verb == SourceEventVerb::Entered
            && let Some(origin) = event.modifiers.iter().find_map(|modifier| match modifier {
                SourceEventModifier::EnteredFrom(origin) => Some(origin),
                _ => None,
            })
        {
            if first_time {
                return Err(engine_gap(
                    cursor,
                    "an engine event matcher for `for the first time each turn` on an entry",
                ));
            }
            events.push(json!({
                "kind": "enterBattlefield",
                "object": self_ref(),
                "fromZone": origin.zone,
            }));
            continue;
        }
        // CR 115.1: the source as the targeted object, observed by the
        // generic targeting matcher with the stack-object selector.
        if *verb == SourceEventVerb::BecameTarget {
            let stack = event
                .modifiers
                .iter()
                .find_map(|modifier| match modifier {
                    SourceEventModifier::TargetingStack(stack) => Some(stack),
                    _ => None,
                })
                .ok_or_else(|| cursor.fail("`becomes the target of` with its stack object"))?;
            if turn_owner.is_some() {
                return Err(engine_gap(
                    cursor,
                    "an engine event matcher for a targeting event with a turn owner",
                ));
            }
            let mut lowered = lower_source_became_target_event(stack);
            if first_time {
                // The runtime counts the logged targeting events of the
                // source whose stack object satisfied the same selector.
                lowered["turnOrdinal"] = json!(1);
            }
            events.push(lowered);
            continue;
        }
        let alone = *verb == SourceEventVerb::Attacked
            && event
                .modifiers
                .contains(&SourceEventModifier::AttackingAlone);
        // The attacked object is an attribute of the attack record only.
        let attacked = event.modifiers.iter().find_map(|modifier| match modifier {
            SourceEventModifier::AttackedRecipients(recipients)
                if *verb == SourceEventVerb::Attacked =>
            {
                Some(recipients.as_slice())
            }
            _ => None,
        });
        if attacked.is_some() && not_blocked {
            return Err(engine_gap(
                cursor,
                "an engine event matcher for an attacked recipient of an unblocked attacker",
            ));
        }
        let counterpart = event.modifiers.iter().find_map(|modifier| match modifier {
            SourceEventModifier::Counterpart(node) if node.verb == *verb => Some(node),
            _ => None,
        });
        // CR 702.110b: the keyword action published when the source's exploit
        // ability sacrifices the counterpart (crates/deepdeck-engine-runtime/src/engine/keyword_actions.rs).
        if *verb == SourceEventVerb::Exploited {
            let counterpart =
                counterpart.ok_or_else(|| cursor.fail("`exploits` with the exploited object"))?;
            if first_time
                || turn_owner.is_some()
                || counterpart.one_or_more
                || counterpart.query.controller.is_some()
                || counterpart.query.predicate.contains_numeric_comparison()
                || !domain_filter_is_representable(&counterpart.query.predicate)
            {
                return Err(engine_gap(
                    cursor,
                    "an engine event matcher for an exploited object without controller, numeric characteristics or a turn ordinal",
                ));
            }
            let filter = lower_permanent_object_predicate(&counterpart.query.predicate);
            if filter.is_null() {
                return Err(engine_gap(cursor, "a lowered exploited-object predicate"));
            }
            events.push(json!({
                "kind": "eventPattern",
                "lemma": "exploit",
                "subject": {"object": self_ref()},
                "counterpart": {"where": filter},
            }));
            continue;
        }
        let (lemma, role) = match verb {
            SourceEventVerb::Attacked if not_blocked => ("becomeUnblocked", "attacker"),
            SourceEventVerb::Attacked => ("attack", "attacker"),
            SourceEventVerb::Blocked => ("block", "blocker"),
            SourceEventVerb::BecameBlocked => ("block", "attacker"),
            _ if first_time => {
                return Err(engine_gap(
                    cursor,
                    "an engine event matcher for `for the first time each turn` on an attack or a block",
                ));
            }
            _ if turn_owner.is_some() => {
                return Err(engine_gap(
                    cursor,
                    "an engine event matcher for a turn owner on an event other than an attack or a block",
                ));
            }
            // An unmodified verb of a modified union keeps its own matcher.
            _ => {
                events.push(lower_source_event_union(
                    cursor,
                    &SourceEventUnionNode {
                        source: event.source,
                        verbs: vec![*verb],
                        modifiers: Vec::new(),
                    },
                )?);
                continue;
            }
        };
        if !alone
            && counterpart.is_none()
            && attacked.is_none()
            && !first_time
            && !not_blocked
            && turn_owner.is_none()
        {
            events.push(lower_source_event_union(
                cursor,
                &SourceEventUnionNode {
                    source: event.source,
                    verbs: vec![*verb],
                    modifiers: Vec::new(),
                },
            )?);
            continue;
        }
        let mut pattern = json!({
            "kind": "eventPattern",
            "lemma": lemma,
            "subject": {"role": role, "object": self_ref()},
        });
        if alone {
            pattern["attackingAlone"] = json!(true);
        }
        if not_blocked {
            pattern["declaredAttacker"] = json!(true);
        }
        if first_time {
            // The runtime records the ordinal of the attacker of an attack and
            // of both combatants of a block (the attacker counts the combats
            // it became blocked in); an unblocked record carries none. Per
            // pair, `becomes blocked by X` has no first-pair ordinal.
            if not_blocked || (*verb == SourceEventVerb::BecameBlocked && counterpart.is_some()) {
                return Err(engine_gap(
                    cursor,
                    "an engine event matcher for `for the first time each turn` on an attack or a block",
                ));
            }
            pattern["turnOrdinal"] = json!(1);
        }
        apply_turn_owner(&mut pattern, turn_owner);
        if let Some(recipients) = attacked {
            pattern["attacked"] = lower_attacked_recipients(cursor, recipients)?;
        }
        if let Some(counterpart) = counterpart {
            if counterpart.query.controller.is_some()
                || counterpart.query.predicate.contains_numeric_comparison()
                || !domain_filter_is_representable(&counterpart.query.predicate)
            {
                return Err(engine_gap(
                    cursor,
                    "an engine event matcher for a block counterpart without controller or numeric characteristics",
                ));
            }
            let filter = lower_permanent_object_predicate(&counterpart.query.predicate);
            if filter.is_null() {
                return Err(engine_gap(cursor, "a lowered block counterpart predicate"));
            }
            let mut lowered = json!({
                "role": if role == "attacker" { "blocker" } else { "attacker" },
                "where": filter,
            });
            if counterpart.one_or_more {
                lowered["oneOrMore"] = json!(true);
            }
            pattern["counterpart"] = lowered;
        }
        events.push(pattern);
    }
    Ok(if events.len() == 1 {
        events.into_iter().next().expect("one source event")
    } else {
        json!({"kind": "oneOf", "events": events})
    })
}

/// A departure of a permanent with any controller, or an opponent's: the
/// generic zone-change pattern, read on the last-known object (CR 603.10a).
fn lower_departure_move_pattern(
    cursor: &mut OracleTokenCursor<'_>,
    event: &ObjectEventNode,
) -> MachineResult<Value> {
    let subject = &event.subject;
    cursor.require(
        !subject.query.predicate.contains_numeric_comparison()
            && domain_filter_is_representable(&subject.query.predicate),
        "a representable departing-permanent predicate without numeric characteristics",
    )?;
    let mut object = json!({"kind": "permanents"});
    match subject.query.controller {
        None => {}
        Some(ObjectControllerScope::AbilityController) => object["controller"] = controller(),
        Some(ObjectControllerScope::OpponentOfAbilityController) => {
            object["controller"] = json!({"kind": "opponentsOf", "player": controller()});
        }
        Some(_) => {
            return Err(cursor.fail("a departing permanent with any controller or an opponent"));
        }
    }
    if subject.query.predicate != ObjectPredicate::ObjectKind(ObjectKind::Permanent) {
        let filter = lower_permanent_object_predicate(&subject.query.predicate);
        cursor.require(!filter.is_null(), "a lowered departing-permanent predicate")?;
        object["where"] = filter;
    }
    if subject.exclude_source {
        object["excludeSource"] = json!(true);
    }
    let mut lowered = json!({
        "kind": "eventPattern",
        "lemma": "move",
        "subject": {"object": object},
        "from": "battlefield",
    });
    // The destination zone, with the owner relation of a written graveyard
    // (`your graveyard`: the card's owner is the ability controller, CR
    // 400.3), a relation of the move pattern and never a characteristic.
    match event.verb {
        ObjectEventVerb::PutIntoGraveyardFromBattlefield => lowered["to"] = json!("graveyard"),
        ObjectEventVerb::PutIntoGraveyard(owner, _) => {
            lowered["to"] = json!("graveyard");
            match owner {
                GraveyardOwner::Any => {}
                GraveyardOwner::Controller => lowered["ownership"] = json!("owned"),
                GraveyardOwner::Opponent => lowered["ownership"] = json!("notOwned"),
            }
        }
        ObjectEventVerb::PutIntoExile(_) => lowered["to"] = json!("exile"),
        _ => {}
    }
    // An excluded origin qualifies an arrival from another zone than the
    // battlefield; a departure has its one origin.
    if event.modifiers.excluded_origin.is_some() {
        cursor.enter("trigger.object-event.departure-origin");
        return Err(cursor.fail("a battlefield departure without an excluded origin"));
    }
    // `leaves the battlefield without dying` (CR 700.4): the same departure
    // whose destination is not a graveyard, a field of the move pattern.
    if event.modifiers.without_dying {
        cursor.enter("trigger.object-event.without-dying");
        cursor.require(
            event.verb == ObjectEventVerb::LeaveBattlefield,
            "`without dying` on a departure to any zone",
        )?;
        lowered["withoutDying"] = json!(true);
    }
    // `one or more`: one trigger per simultaneous event (CR 603.2c).
    if matches!(
        event.subject.multiplicity,
        EventMultiplicity::PerEvent { .. }
    ) {
        lowered["aggregation"] = json!("oneOrMore");
    }
    Ok(lowered)
}

/// A card arriving in a graveyard from any zone: the generic move pattern
/// read on the card in its new zone; `one or more` is one trigger per
/// simultaneous event (CR 603.2c).
fn lower_graveyard_arrival_pattern(
    cursor: &mut OracleTokenCursor<'_>,
    event: &ObjectEventNode,
    owner: GraveyardOwner,
    origin: Option<&'static str>,
) -> MachineResult<Value> {
    let subject = &event.subject;
    cursor.enter("trigger.object-event.graveyard-arrival");
    cursor.require(
        subject.query.controller.is_none()
            && subject.query.predicate.supports_domain(ObjectKind::Card)
            && !subject.query.predicate.contains_numeric_comparison()
            && domain_filter_is_representable(&subject.query.predicate),
        "a representable card predicate without a controller relation",
    )?;
    let mut object = json!({"kind": "cards"});
    // `another card`: the observer's own card is no arriving member.
    if subject.exclude_source {
        object["excludeSource"] = json!(true);
    }
    match owner {
        GraveyardOwner::Any => {}
        GraveyardOwner::Controller => object["owner"] = controller(),
        GraveyardOwner::Opponent => {
            object["owner"] = json!({"kind": "opponentsOf", "player": controller()});
        }
    }
    if subject.query.predicate != ObjectPredicate::ObjectKind(ObjectKind::Card) {
        let filter = lower_card_object_predicate(&subject.query.predicate);
        cursor.require(!filter.is_null(), "a lowered arriving-card predicate")?;
        object["where"] = filter;
    }
    let mut lowered = json!({
        "kind": "eventPattern",
        "lemma": "move",
        "subject": {"object": object},
        "to": "graveyard",
    });
    if let Some(origin) = origin {
        lowered["from"] = json!(origin);
    }
    // `from anywhere other than ZONE`: the arrival's excluded origin.
    if let Some(excluded) = event.modifiers.excluded_origin {
        cursor.require(
            origin.is_none(),
            "one origin relation: a written origin or an excluded origin",
        )?;
        lowered["fromNot"] = json!(excluded);
    }
    if matches!(subject.multiplicity, EventMultiplicity::PerEvent { .. }) {
        lowered["aggregation"] = json!("oneOrMore");
    }
    Ok(lowered)
}

/// Maps (verb, multiplicity) to the runtime matcher that already implements
/// that event grouping (CR 603.2c). The subject query is lowered by the shared
/// predicate lowerer. Combinations without an inspected batch matcher fail
/// explicitly rather than approximating a per-event trigger per object.
fn lower_object_event(
    cursor: &mut OracleTokenCursor<'_>,
    event: &ObjectEventNode,
) -> MachineResult<Value> {
    let subject = &event.subject;
    cursor.enter("trigger.object-event.threshold-support");
    if let EventMultiplicity::PerEvent { minimum } = subject.multiplicity {
        // The attack-declaration matcher counts the declared attackers.
        cursor.require(
            minimum == 1 || event.verb == ObjectEventVerb::Attack,
            "a `one or more` threshold (no runtime matcher counts larger event batches)",
        )?;
    }
    if !event.attacked.is_empty() && event.verb != ObjectEventVerb::Attack {
        return Err(cursor.fail("an attacked recipient only after an attack"));
    }
    let per_event = matches!(subject.multiplicity, EventMultiplicity::PerEvent { .. });
    // Only the per-attacker pattern evaluates the clause modifiers (`alone`,
    // `and isn't blocked`, the turn ordinal and the turn owner).
    if event.verb != ObjectEventVerb::Attack || per_event {
        reject_object_event_modifiers(cursor, event)?;
    }
    if let ObjectEventVerb::Enter | ObjectEventVerb::Die = event.verb {
        // The shared permanent-transition lowering owns subject, controller
        // and `other`; the runtime groups one event per instruction or
        // state-based-action pass.
        let transition = if event.verb == ObjectEventVerb::Enter {
            PermanentTransitionKind::Entered
        } else {
            PermanentTransitionKind::Died
        };
        cursor.enter("trigger.object-event.transition-subject");
        cursor.require(
            subject
                .query
                .predicate
                .supports_domain(ObjectKind::Permanent)
                && subject.query.predicate.has_nominal_head(),
            "a nominal battlefield-permanent subject",
        )?;
        let mut lowered = lower_transition_branch(
            cursor,
            transition,
            &PermanentDiedEventBranchNode::Filtered {
                predicate: subject.query.predicate.clone(),
                controller: subject.query.controller,
                exclude_source: subject.exclude_source,
            },
        )?;
        if per_event {
            lowered["aggregation"] = json!("oneOrMore");
        }
        if event.modifiers.during_combat {
            lowered["duringCombat"] = json!(true);
        }
        return Ok(lowered);
    }
    if let ObjectEventVerb::LeaveBattlefield | ObjectEventVerb::PutIntoGraveyardFromBattlefield =
        event.verb
    {
        // The departure matcher observes one permanent as it last existed on
        // the battlefield, with an explicit source exclusion (CR 603.10a).
        cursor.enter("trigger.object-event.departure-support");
        cursor.require(
            subject
                .query
                .predicate
                .supports_domain(ObjectKind::Permanent),
            "a permanent leaving the battlefield",
        )?;
        if per_event
            || subject.query.controller != Some(ObjectControllerScope::AbilityController)
            || event.modifiers.without_dying
        {
            return lower_departure_move_pattern(cursor, event);
        }
        let mut lowered = json!({
            "kind": "controlledPermanentLeftBattlefield",
            "player": controller(),
            "where": lower_permanent_object_predicate(&subject.query.predicate),
            "excludeSource": subject.exclude_source,
        });
        if event.verb == ObjectEventVerb::PutIntoGraveyardFromBattlefield {
            lowered["destination"] = json!("graveyard");
        }
        return Ok(lowered);
    }
    if let ObjectEventVerb::PutIntoGraveyard(owner, origin) = event.verb {
        // A permanent put into a graveyard left the battlefield: its
        // controller and the source exclusion are read on the last-known
        // permanent by the departure observers (CR 603.10a).
        if event.arrival_departs_battlefield() {
            cursor.enter("trigger.object-event.departure-support");
            return lower_departure_move_pattern(cursor, event);
        }
        return lower_graveyard_arrival_pattern(cursor, event, owner, origin);
    }
    if let ObjectEventVerb::PutIntoExile(_) = event.verb {
        cursor.enter("trigger.object-event.exile-arrival");
        if !event.arrival_departs_battlefield() {
            return Err(engine_gap(
                cursor,
                "an engine publication of cards put into exile from a zone other than the battlefield",
            ));
        }
        return lower_departure_move_pattern(cursor, event);
    }
    if event.verb == ObjectEventVerb::DealDamage
        || (event.verb == ObjectEventVerb::DealCombatDamageToPlayer && !per_event)
    {
        let established = DamageDealtComplement {
            kind: DamageKind::Combat,
            recipient: Some(DamageRecipient::Player(EventActorScope::AnyPlayer)),
            alternatives: Vec::new(),
            amount: None,
        };
        let complement = event.damage.as_ref().unwrap_or(&established);
        // `one or more SOURCES deal combat damage to you`: the received-combat
        // observer groups one combat damage step per damaged player.
        if per_event
            && complement.kind == DamageKind::Combat
            && complement.recipient == Some(DamageRecipient::Player(EventActorScope::Controller))
            && complement.amount.is_none()
            && subject.query.controller.is_none()
            && !subject.exclude_source
        {
            cursor.enter("trigger.dealt-damage.source-support");
            cursor.require(
                subject
                    .query
                    .predicate
                    .supports_domain(ObjectKind::Permanent)
                    && !subject.query.predicate.contains_numeric_comparison()
                    && domain_filter_is_representable(&subject.query.predicate),
                "a representable damage-source predicate",
            )?;
            let mut lowered = json!({"kind": "combatDamageReceived", "player": controller()});
            if subject.query.predicate != ObjectPredicate::ObjectKind(ObjectKind::Permanent) {
                let filter = lower_permanent_object_predicate(&subject.query.predicate);
                cursor.require(!filter.is_null(), "a lowered damage-source predicate")?;
                lowered["where"] = filter;
            }
            return Ok(lowered);
        }
        let source = lower_damage_subject_query(cursor, subject)?;
        let lowered = lower_damage_dealt_event(cursor, source, complement)?;
        return if per_event {
            lower_damage_source_batch(cursor, lowered)
        } else {
            Ok(lowered)
        };
    }
    if let Some(lowered) = lower_object_state_event(cursor, event)? {
        return Ok(lowered);
    }
    cursor.enter("trigger.object-event.source-exclusion-support");
    // The generic attack and turned-face-up patterns carry their own source
    // exclusion.
    cursor.require(
        !subject.exclude_source
            || (matches!(
                event.verb,
                ObjectEventVerb::Attack | ObjectEventVerb::TurnedFaceUp
            ) && !per_event)
            || generic_per_combatant_block(event),
        "an object event without an unproved source exclusion",
    )?;
    cursor.enter("trigger.object-event.verb-support");
    match event.verb {
        ObjectEventVerb::LeaveControllerGraveyard => {
            cursor.require(
                subject.query.controller.is_none()
                    && subject.query.predicate.supports_domain(ObjectKind::Card),
                "an uncontrolled card query for cards leaving a graveyard",
            )?;
            Ok(json!({
                "kind": "cardsLeftGraveyard",
                "player": controller(),
                "where": lower_card_object_predicate(&subject.query.predicate),
                "aggregation": if per_event { "oneOrMore" } else { "perCard" },
            }))
        }
        // One trigger per attacking creature (CR 508.3a): the generic attack
        // pattern with the subject's controller relation and predicate.
        ObjectEventVerb::Attack if !per_event => {
            cursor.enter("trigger.object-event.attack-subject");
            // `your commander attacks` (CR 903.3): the attacker's owner is
            // a relation of the attack pattern (`ownership`), split off the
            // shared predicate as for a permanent collection.
            let Some((attacker_predicate, ownership)) =
                split_collection_ownership(&subject.query.predicate)
            else {
                return Err(engine_gap(
                    cursor,
                    "an engine attack matcher for an attacker's owner nested in its predicate",
                ));
            };
            cursor.require(
                attacker_predicate.supports_domain(ObjectKind::Permanent)
                    && domain_filter_is_representable(&attacker_predicate),
                "a representable attacking-permanent predicate",
            )?;
            let mut object = json!({"kind": "permanents"});
            match subject.query.controller {
                None => {}
                Some(ObjectControllerScope::AbilityController) => {
                    object["controller"] = controller();
                }
                Some(ObjectControllerScope::OpponentOfAbilityController) => {
                    object["controller"] = json!({"kind": "opponentsOf", "player": controller()});
                }
                Some(
                    ObjectControllerScope::NotAbilityController
                    | ObjectControllerScope::EventPlayer
                    | ObjectControllerScope::Player(_),
                ) => {
                    return Err(cursor.fail("a positive controller relation for an attacker"));
                }
            }
            if attacker_predicate != ObjectPredicate::ObjectKind(ObjectKind::Permanent) {
                let filter = lower_permanent_object_predicate(&attacker_predicate);
                cursor.require(!filter.is_null(), "a lowered attacking-permanent predicate")?;
                object["where"] = filter;
            }
            if subject.exclude_source {
                object["excludeSource"] = json!(true);
            }
            let modifiers = event.modifiers;
            if modifiers.during_combat {
                return Err(engine_gap(
                    cursor,
                    "an engine event matcher for `during combat` on an attack",
                ));
            }
            // The unblocked record carries no per-turn ordinal.
            if modifiers.not_blocked && modifiers.first_time_each_turn {
                return Err(engine_gap(
                    cursor,
                    "an engine event matcher for `for the first time each turn` on an unblocked attacker",
                ));
            }
            // `attacks and isn't blocked`: the attacker became unblocked
            // (CR 509.1h); only a declared attacker attacked (CR 508.4).
            let lemma = if modifiers.not_blocked {
                "becomeUnblocked"
            } else {
                "attack"
            };
            let mut pattern = json!({
                "kind": "eventPattern",
                "lemma": lemma,
                "subject": {"role": "attacker", "object": object},
            });
            if event.alone {
                pattern["attackingAlone"] = json!(true);
            }
            if modifiers.not_blocked {
                pattern["declaredAttacker"] = json!(true);
            }
            if modifiers.first_time_each_turn {
                pattern["turnOrdinal"] = json!(1);
            }
            if let Some(ownership) = ownership {
                pattern["ownership"] = json!(ownership);
            }
            apply_turn_owner(&mut pattern, modifiers.turn_owner);
            if !event.attacked.is_empty() {
                pattern["attacked"] = lower_attacked_recipients(cursor, &event.attacked)?;
            }
            Ok(pattern)
        }
        ObjectEventVerb::TurnedFaceUp => {
            // One turned-face-up permanent per event (CR 708.8).
            cursor.enter("trigger.object-event.turned-face-up-subject");
            cursor.require(
                !per_event,
                "a singular turned-face-up subject (no one-or-more batch is proved)",
            )?;
            let mut object = json!({"kind": "permanents"});
            if let Some(filter) = lower_damage_permanent_query(cursor, &subject.query, &mut object)?
            {
                object["where"] = filter;
            }
            if subject.exclude_source {
                object["excludeSource"] = json!(true);
            }
            Ok(json!({"kind": "turnedFaceUp", "object": object}))
        }
        ObjectEventVerb::Attack | ObjectEventVerb::DealCombatDamageToPlayer => {
            cursor.require(
                per_event,
                "a `one or more` subject (per-object attack and damage matchers are separate)",
            )?;
            if !event.attacked.is_empty() {
                return lower_attackers_attacked_player(cursor, event);
            }
            cursor.require(
                subject
                    .query
                    .predicate
                    .supports_domain(ObjectKind::Permanent),
                "a permanent batch subject",
            )?;
            // The controller relation is an optional typed field of the
            // subject query (`one or more creatures attack`, `... your
            // opponents control attack`). The attack batch matcher counts the
            // attackers of the relation (`anyPlayer`, an opponent's, else the
            // ability controller's); the combat-damage batch counts only the
            // ability controller's permanents.
            let attack_relation = match (event.verb, subject.query.controller) {
                (_, Some(ObjectControllerScope::AbilityController)) => None,
                (ObjectEventVerb::Attack, None) => Some("anyPlayer"),
                (
                    ObjectEventVerb::Attack,
                    Some(ObjectControllerScope::OpponentOfAbilityController),
                ) => Some("opponentOfSourceController"),
                _ => {
                    return Err(engine_gap(
                        cursor,
                        "a one-or-more attack or combat-damage batch matcher for permanents of another controller relation",
                    ));
                }
            };
            let filter = lower_permanent_object_predicate(&subject.query.predicate);
            let minimum = match subject.multiplicity {
                EventMultiplicity::PerEvent { minimum } => minimum,
                EventMultiplicity::PerObject => 1,
            };
            let mut lowered = match event.verb {
                // One attack declaration is one event for all attackers; the
                // matcher counts the matching attackers (CR 508.1, 603.2c).
                ObjectEventVerb::Attack if minimum > 1 => json!({
                    "kind": "controlledCreaturesAttacked",
                    "player": controller(),
                    "where": filter,
                    "minimum": minimum,
                }),
                ObjectEventVerb::Attack => json!({
                    "kind": "controlledCreaturesAttacked",
                    "player": controller(),
                    "where": filter,
                }),
                // Simultaneous combat damage is grouped per damaged player.
                _ => json!({
                    "kind": "controlledCreaturesCombatDamageToPlayer",
                    "player": controller(),
                    "where": filter,
                }),
            };
            if let Some(relation) = attack_relation
                && let Some(object) = lowered.as_object_mut()
            {
                object.remove("player");
                object.insert(relation.to_string(), json!(true));
            }
            Ok(lowered)
        }
        // `one or more PERMANENTS block / become blocked`: the generic block
        // pattern, once per declare-blockers event (CR 509.1, 603.2c).
        ObjectEventVerb::Block | ObjectEventVerb::BecomeBlocked if per_event => {
            cursor.enter("trigger.object-event.block-batch");
            cursor.require(
                subject
                    .query
                    .predicate
                    .supports_domain(ObjectKind::Permanent)
                    && !subject.exclude_source
                    && domain_filter_is_representable(&subject.query.predicate),
                "a representable combatant predicate without source exclusion",
            )?;
            let mut object = json!({"kind": "permanents"});
            match subject.query.controller {
                None => {}
                Some(ObjectControllerScope::AbilityController) => {
                    object["controller"] = controller()
                }
                Some(ObjectControllerScope::OpponentOfAbilityController) => {
                    object["controller"] = json!({"kind": "opponentsOf", "player": controller()});
                }
                Some(
                    ObjectControllerScope::NotAbilityController
                    | ObjectControllerScope::EventPlayer
                    | ObjectControllerScope::Player(_),
                ) => {
                    return Err(cursor.fail("a positive controller relation for a combatant"));
                }
            }
            if subject.query.predicate != ObjectPredicate::ObjectKind(ObjectKind::Permanent) {
                let filter = lower_permanent_object_predicate(&subject.query.predicate);
                cursor.require(!filter.is_null(), "a lowered combatant predicate")?;
                object["where"] = filter;
            }
            let role = if event.verb == ObjectEventVerb::Block {
                "blocker"
            } else {
                "attacker"
            };
            Ok(json!({
                "kind": "eventPattern",
                "lemma": "block",
                "subject": {"role": role, "object": object},
                "aggregation": "oneOrMore",
            }))
        }
        // `a creature [an opponent controls] blocks`: the generic block
        // pattern with the subject's own controller relation, once per
        // combat for each blocker or each blocked attacker (CR 509.1a,
        // 509.1h, 509.3a, 509.3c).
        ObjectEventVerb::Block | ObjectEventVerb::BecomeBlocked
            if generic_per_combatant_block(event) =>
        {
            cursor.enter("trigger.object-event.block-subject");
            let object = lower_any_controller_permanents(cursor, subject, "a combatant")?;
            let role = if event.verb == ObjectEventVerb::Block {
                "blocker"
            } else {
                "attacker"
            };
            Ok(json!({
                "kind": "eventPattern",
                "lemma": "block",
                "subject": {"role": role, "object": object},
            }))
        }
        ObjectEventVerb::Block | ObjectEventVerb::BecomeBlocked => {
            // One trigger per blocking creature, or once per combat for each
            // attacking creature that becomes blocked (CR 509.1h).
            cursor.require(
                subject.query.controller == Some(ObjectControllerScope::AbilityController)
                    && subject
                        .query
                        .predicate
                        .supports_domain(ObjectKind::Permanent),
                "creatures the ability controller controls",
            )?;
            let kind = if event.verb == ObjectEventVerb::Block {
                "controlledCreatureDeclaredBlocker"
            } else {
                "controlledCreatureBecameBlocked"
            };
            Ok(json!({
                "kind": kind,
                "player": controller(),
                "where": lower_permanent_object_predicate(&subject.query.predicate),
            }))
        }
        ObjectEventVerb::LeaveBattlefield
        | ObjectEventVerb::PutIntoGraveyardFromBattlefield
        | ObjectEventVerb::PutIntoGraveyard(..)
        | ObjectEventVerb::PutIntoExile(_) => {
            unreachable!("zone changes are lowered before the per-verb support checks")
        }
        ObjectEventVerb::BeDealtDamage(damage) => {
            // One event per damaged object per damage event (CR 120.3, 603.2c).
            cursor.require(
                !per_event,
                "a singular damaged-object subject (the runtime has no one-or-more matcher for permanents dealt damage)",
            )?;
            // A damaged permanent of any controller or of an opponent: the
            // generic received-damage pattern, one occurrence per damaged
            // permanent and damage event, from any source (CR 120.3).
            if subject.query.controller != Some(ObjectControllerScope::AbilityController) {
                cursor.enter("trigger.object-event.damaged-permanent");
                let mut recipient = json!({"kind": "permanent"});
                if let Some(filter) =
                    lower_damage_permanent_query(cursor, &subject.query, &mut recipient)?
                {
                    recipient["where"] = filter;
                }
                let mut lowered = json!({
                    "kind": "eventPattern",
                    "lemma": "dealDamage",
                    "recipient": recipient,
                });
                apply_damage_event_kind(cursor, &mut lowered, damage)?;
                return Ok(lowered);
            }
            cursor.require(
                subject.query.controller == Some(ObjectControllerScope::AbilityController)
                    && subject
                        .query
                        .predicate
                        .supports_domain(ObjectKind::Permanent),
                "permanents the ability controller controls",
            )?;
            let mut lowered = json!({
                "kind": "controlledPermanentDealtDamage",
                "player": controller(),
                "where": lower_permanent_object_predicate(&subject.query.predicate),
            });
            apply_damage_event_kind(cursor, &mut lowered, damage)?;
            Ok(lowered)
        }
        ObjectEventVerb::Enter | ObjectEventVerb::Die => {
            unreachable!("entry and death are lowered by the shared transition branch")
        }
        ObjectEventVerb::DealDamage => {
            unreachable!("dealt damage is lowered by the shared damage-event branch")
        }
        ObjectEventVerb::BecomeTapped
        | ObjectEventVerb::BecomeUntapped
        | ObjectEventVerb::TappedForMana
        | ObjectEventVerb::PerformedKeywordAction(_) => {
            unreachable!("state events are lowered by the shared state-event branch")
        }
    }
}

/// The state events of an observed permanent: a tap or untap transition
/// (CR 701.26), a mana ability activation of the permanent (CR 106.11a) and
/// a completed keyword action of the permanent (CR 701.44, 701.50). Each is
/// one occurrence per permanent; the subject keeps its controller relation,
/// its predicate and `another`. `None` for every other verb.
fn lower_object_state_event(
    cursor: &mut OracleTokenCursor<'_>,
    event: &ObjectEventNode,
) -> MachineResult<Option<Value>> {
    let subject = &event.subject;
    let per_event = matches!(subject.multiplicity, EventMultiplicity::PerEvent { .. });
    Ok(Some(match event.verb {
        // `one or more PERMANENTS you control become tapped`: one event for
        // the permanents of one controller tapped together (CR 603.2c).
        ObjectEventVerb::BecomeTapped if per_event => {
            cursor.enter("trigger.object-event.tapped-batch");
            cursor.require(
                subject.query.controller == Some(ObjectControllerScope::AbilityController)
                    && !subject.exclude_source
                    && subject
                        .query
                        .predicate
                        .supports_domain(ObjectKind::Permanent)
                    && !subject.query.predicate.contains_numeric_comparison()
                    && domain_filter_is_representable(&subject.query.predicate),
                "permanents the ability controller controls, without source exclusion or numeric characteristics",
            )?;
            let filter = lower_permanent_object_predicate(&subject.query.predicate);
            cursor.require(!filter.is_null(), "a lowered tapped-permanent predicate")?;
            json!({
                "kind": "controlledPermanentsTapped",
                "player": {"kind": "controllerOf", "object": self_ref()},
                "where": filter,
            })
        }
        // One tapped or untapped permanent per transition: the observed
        // permanent pattern with the shared subject query (CR 701.26).
        ObjectEventVerb::BecomeTapped | ObjectEventVerb::BecomeUntapped => {
            cursor.enter("trigger.object-event.tap-transition");
            cursor.require(
                !per_event,
                "a singular untapped subject (no one-or-more untap batch is proved)",
            )?;
            let object =
                lower_any_controller_permanents(cursor, subject, "a tapped or untapped permanent")?;
            let kind = if event.verb == ObjectEventVerb::BecomeTapped {
                "permanentTapped"
            } else {
                "permanentUntapped"
            };
            json!({"kind": kind, "object": object})
        }
        // The mana-ability observer of the tapped permanent; its controller
        // is the acting player, matched by the subject's controller relation.
        ObjectEventVerb::TappedForMana => {
            cursor.enter("trigger.object-event.tapped-for-mana");
            cursor.require(
                !per_event && !subject.exclude_source,
                "one tapped permanent without a source exclusion",
            )?;
            let predicate = &subject.query.predicate;
            cursor.require(
                predicate.supports_domain(ObjectKind::Permanent)
                    && !predicate.contains_numeric_comparison()
                    && domain_filter_is_representable(predicate),
                "a representable tapped-permanent predicate without numeric characteristics",
            )?;
            let filter = lower_permanent_object_predicate(predicate);
            cursor.require(!filter.is_null(), "a lowered tapped-permanent predicate")?;
            let mut lowered = json!({
                "kind": "controlledPermanentManaAbilityActivated",
                "where": filter,
            });
            match subject.query.controller {
                None => lowered["anyPlayer"] = json!(true),
                Some(ObjectControllerScope::AbilityController) => {
                    lowered["player"] = controller();
                }
                Some(ObjectControllerScope::OpponentOfAbilityController) => {
                    lowered["player"] = json!({"kind": "opponentsOf", "player": controller()});
                }
                Some(_) => {
                    return Err(cursor.fail(
                        "a tapped permanent of any player, the ability controller or an opponent",
                    ));
                }
            }
            lowered
        }
        // The completion signal the keyword action's program emits with the
        // acting permanent (`explore_program.rs`, `keyword_action_programs.rs`).
        ObjectEventVerb::PerformedKeywordAction(action) => {
            cursor.enter("trigger.object-event.keyword-action");
            cursor.require(
                !per_event,
                "a singular acting permanent (no one-or-more keyword-action batch is proved)",
            )?;
            let ability_id = cursor.require_value(
                performed_keyword_action_signal(action),
                "a keyword action whose program signals its completion with the acting permanent",
            )?;
            let object = lower_any_controller_permanents(cursor, subject, "an acting permanent")?;
            json!({
                "kind": "abilityPerformed",
                "abilityId": ability_id,
                "player": {"kind": "eachPlayer"},
                "object": object,
            })
        }
        _ => return Ok(None),
    }))
}

/// The completion signal of a keyword action performed by a permanent: the
/// catalog's `afterActionCompletes` action id, for the actions whose
/// canonical program attaches the acting permanent to that signal.
fn performed_keyword_action_signal(action: PermanentKeywordAction) -> Option<&'static str> {
    if !matches!(
        action,
        PermanentKeywordAction::Explore | PermanentKeywordAction::Connive
    ) {
        return None;
    }
    let registration = crate::oracle::ability_catalog::lookup_registry(action.name())?;
    (registration.semantics.signal.policy
        == crate::oracle::ability_catalog::AbilitySignalPolicy::AfterActionCompletes)
        .then_some(())?;
    registration.semantics.signal.action_id.as_deref()
}

/// A per-object block event lowered by the generic block pattern: a subject
/// of any controller or an opponent's, or the ability controller's with a
/// source exclusion. The ability controller's own unexcluded subject keeps
/// its established historical matcher.
fn generic_per_combatant_block(event: &ObjectEventNode) -> bool {
    matches!(
        event.verb,
        ObjectEventVerb::Block | ObjectEventVerb::BecomeBlocked
    ) && event.subject.multiplicity == EventMultiplicity::PerObject
        && (event.subject.query.controller != Some(ObjectControllerScope::AbilityController)
            || event.subject.exclude_source)
}

/// The `permanents` object of a generic event pattern: the subject query's
/// optional controller relation (any player, the ability controller or an
/// opponent), its effective-characteristics predicate and `another`.
fn lower_any_controller_permanents(
    cursor: &mut OracleTokenCursor<'_>,
    subject: &QuantifiedEventSubjectNode,
    role: &str,
) -> MachineResult<Value> {
    cursor.require(
        subject
            .query
            .predicate
            .supports_domain(ObjectKind::Permanent)
            && domain_filter_is_representable(&subject.query.predicate),
        &format!("a representable {role} predicate"),
    )?;
    let mut object = json!({"kind": "permanents"});
    match subject.query.controller {
        None => {}
        Some(ObjectControllerScope::AbilityController) => object["controller"] = controller(),
        Some(ObjectControllerScope::OpponentOfAbilityController) => {
            object["controller"] = json!({"kind": "opponentsOf", "player": controller()});
        }
        Some(
            ObjectControllerScope::NotAbilityController
            | ObjectControllerScope::EventPlayer
            | ObjectControllerScope::Player(_),
        ) => {
            return Err(cursor.fail(&format!("a positive controller relation for {role}")));
        }
    }
    if subject.query.predicate != ObjectPredicate::ObjectKind(ObjectKind::Permanent) {
        let filter = lower_permanent_object_predicate(&subject.query.predicate);
        cursor.require(!filter.is_null(), &format!("a lowered {role} predicate"))?;
        object["where"] = filter;
    }
    if subject.exclude_source {
        object["excludeSource"] = json!(true);
    }
    Ok(object)
}

/// The damage source population of `a creature you control deals ...` (one
/// permanent per event) or `one or more creatures you control deal ...` (a
/// batch, see [`lower_damage_source_batch`]): a battlefield permanent
/// matching the query when it deals the damage. A batch of two or more
/// sources counts sources, which no damage matcher does.
fn lower_damage_subject_query(
    cursor: &mut OracleTokenCursor<'_>,
    subject: &QuantifiedEventSubjectNode,
) -> MachineResult<Value> {
    cursor.enter("trigger.dealt-damage.source-support");
    cursor.require(
        matches!(
            subject.multiplicity,
            EventMultiplicity::PerObject | EventMultiplicity::PerEvent { minimum: 1 }
        ),
        "one damage source or a one-or-more damage-source batch",
    )?;
    // `an instant or sorcery spell you control deals damage` (CR 120.1): a
    // spell dealing damage as it resolves.
    if subject.query.predicate.is_in_domain(ObjectKind::Spell)
        && !subject.query.predicate.has_domain(ObjectKind::Permanent)
    {
        return lower_damage_spell_subject(cursor, subject);
    }
    let mut source = json!({"kind": "permanents"});
    if let Some(filter) = lower_damage_permanent_query(cursor, &subject.query, &mut source)? {
        source["where"] = filter;
    }
    if subject.exclude_source {
        source["excludeSource"] = json!(true);
    }
    Ok(source)
}

/// A spell as a damage source (CR 120.1, 608.2): the damage family's
/// `spells` source, with the controller relation of the spell and a filter
/// on its card characteristics. One spell per occurrence; `another` names
/// no spell here.
fn lower_damage_spell_subject(
    cursor: &mut OracleTokenCursor<'_>,
    subject: &QuantifiedEventSubjectNode,
) -> MachineResult<Value> {
    cursor.enter("trigger.dealt-damage.spell-source");
    cursor.require(
        subject.multiplicity == EventMultiplicity::PerObject
            && !subject.exclude_source
            && !subject.query.exclude_source
            && !subject.query.predicate.contains_numeric_comparison(),
        "one spell source without a source exclusion or numeric characteristics",
    )?;
    let mut source = json!({"kind": "spells"});
    match subject.query.controller {
        None => {}
        Some(ObjectControllerScope::AbilityController) => source["controller"] = controller(),
        Some(ObjectControllerScope::OpponentOfAbilityController) => {
            source["controller"] = json!({"kind": "opponentsOf", "player": controller()});
        }
        Some(_) => {
            return Err(cursor.fail("a spell controlled by you or by an opponent"));
        }
    }
    // The pattern's own kind already names the spell domain.
    let spell = ObjectPredicate::ObjectKind(ObjectKind::Spell);
    let rest = match &subject.query.predicate {
        predicate if *predicate == spell => None,
        ObjectPredicate::Intersection(members) => {
            let mut rest = members
                .iter()
                .filter(|member| **member != spell)
                .cloned()
                .collect::<Vec<_>>();
            match rest.len() {
                0 => None,
                1 => rest.pop(),
                _ => Some(ObjectPredicate::Intersection(rest)),
            }
        }
        predicate => Some(predicate.clone()),
    };
    if let Some(rest) = rest {
        let filter = lower_card_object_predicate(&rest);
        cursor.require(!filter.is_null(), "a lowered spell-card predicate")?;
        source["where"] = filter;
    }
    Ok(source)
}

/// `a source [you control | an opponent controls]`, `another source` (CR
/// 120.1: a source of damage is any object): the damage family's `objects`
/// source, whose controller is the dealt-damage record's (its last known
/// information). Only a controller relative to the ability controller is
/// represented.
fn lower_damage_source_subject(
    cursor: &mut OracleTokenCursor<'_>,
    subject: &DamageSourceSubject,
) -> MachineResult<Value> {
    cursor.enter("trigger.dealt-damage.source-objects");
    let mut source = json!({"kind": "objects"});
    match subject.controller {
        None => {}
        Some(ObjectControllerScope::AbilityController) => source["controller"] = controller(),
        Some(ObjectControllerScope::OpponentOfAbilityController) => {
            source["controller"] = json!({"kind": "opponentsOf", "player": controller()});
        }
        Some(_) => {
            return Err(cursor.fail("a damage source controlled by you or by an opponent"));
        }
    }
    if subject.exclude_source {
        source["excludeSource"] = json!(true);
    }
    Ok(source)
}

/// A permanent query of a damage event: its effective-characteristics filter
/// and its controller relation as a player reference.
fn lower_damage_permanent_query(
    cursor: &mut OracleTokenCursor<'_>,
    query: &ObjectQueryNode,
    target: &mut Value,
) -> MachineResult<Option<Value>> {
    cursor.require(
        query.predicate.supports_domain(ObjectKind::Permanent)
            && !query.predicate.contains_numeric_comparison()
            && domain_filter_is_representable(&query.predicate),
        "a representable permanent predicate without numeric characteristics",
    )?;
    match query.controller {
        None => {}
        Some(ObjectControllerScope::AbilityController) => target["controller"] = controller(),
        Some(ObjectControllerScope::OpponentOfAbilityController) => {
            target["controller"] = json!({"kind": "opponentsOf", "player": controller()});
        }
        Some(
            ObjectControllerScope::NotAbilityController
            | ObjectControllerScope::EventPlayer
            | ObjectControllerScope::Player(_),
        ) => {
            return Err(cursor.fail("a positive controller relation for a damage event object"));
        }
    }
    if query.predicate == ObjectPredicate::ObjectKind(ObjectKind::Permanent) {
        return Ok(None);
    }
    let filter = lower_permanent_object_predicate(&query.predicate);
    cursor.require(!filter.is_null(), "a lowered permanent predicate")?;
    Ok(Some(filter))
}

/// `one or more SOURCES deal damage [to RECIPIENT]` (CR 603.2c): the
/// lowered single-source pattern with its sources gathered into one trigger
/// per simultaneous event (and per written recipient), the generic damage
/// pattern's `sourceBatch` aggregation. A recipient batch (`to one or more
/// creatures`) or an amount bound has no batch matcher: it stays explicit.
fn lower_damage_source_batch(
    cursor: &mut OracleTokenCursor<'_>,
    lowered: Value,
) -> MachineResult<Value> {
    cursor.enter("trigger.dealt-damage.source-batch-support");
    // `one or more SOURCES deal damage to one or more players` (CR 603.2c):
    // a player batch recipient (a per-source batch of player recipients)
    // joins the source batch: one trigger per simultaneous event, not one
    // per damaged player.
    let player_batch = lowered["aggregation"].as_str() == Some("oneOrMore")
        && lowered["recipient"]["kind"].as_str() == Some("player");
    cursor.require(
        (lowered.get("aggregation").is_none() || player_batch) && lowered.get("amount").is_none(),
        "a damage-source batch without a permanent recipient batch or an amount bound",
    )?;
    let mut pattern = json!({
        "kind": "eventPattern",
        "lemma": "dealDamage",
        "aggregation": "sourceBatch",
    });
    if player_batch {
        pattern["recipientBatch"] = json!(true);
    }
    for field in ["source", "recipient", "combatOnly", "noncombatOnly"] {
        if let Some(value) = lowered.get(field) {
            pattern[field] = value.clone();
        }
    }
    Ok(pattern)
}

/// `damageDealtBySource`: one trigger per damage event and recipient (CR
/// 120.1, 603.2c). The damage kind and the recipient are independent fields.
fn lower_damage_dealt_event(
    cursor: &mut OracleTokenCursor<'_>,
    source: Value,
    complement: &DamageDealtComplement,
) -> MachineResult<Value> {
    let mut lowered = json!({"kind": "damageDealtBySource", "source": source});
    match complement.kind {
        DamageKind::Any => {}
        DamageKind::Combat => lowered["combatOnly"] = json!(true),
        DamageKind::Noncombat => lowered["noncombatOnly"] = json!(true),
    }
    cursor.enter("trigger.dealt-damage.recipient-support");
    // Without a recipient one event can damage several objects and players
    // at once: the generic damage pattern triggers once per source and
    // simultaneous event, with the total amount (docs/oracle-event-model.md).
    let Some(recipient) = complement.recipient.as_ref() else {
        cursor.require(
            complement.amount.is_none(),
            "a damage amount bound with a written recipient",
        )?;
        let source = lowered["source"].take();
        let mut pattern = json!({"kind": "eventPattern", "lemma": "dealDamage", "source": source});
        for flag in ["combatOnly", "noncombatOnly"] {
            if let Some(value) = lowered.get(flag) {
                pattern[flag] = value.clone();
            }
        }
        return Ok(pattern);
    };
    lowered["recipient"] = match recipient {
        DamageRecipient::PermanentBatch(query) => {
            cursor.require(
                complement.amount.is_none(),
                "a damage amount bound on one recipient",
            )?;
            return lower_damage_recipient_batch(cursor, lowered, query);
        }
        DamageRecipient::Player(actor) => {
            json!({"kind": "player", "player": event_actor_player(*actor)})
        }
        // `deals combat damage to one or more players` (CR 603.2c): the
        // generic damage pattern, one trigger per source and simultaneous
        // event whatever the number of damaged players of the relation.
        DamageRecipient::PlayerBatch(actor) => {
            cursor.enter("trigger.dealt-damage.recipient-player-batch-support");
            cursor.require(
                complement.amount.is_none(),
                "a damage amount bound on one recipient",
            )?;
            let mut pattern = json!({
                "kind": "eventPattern",
                "lemma": "dealDamage",
                "source": lowered["source"].take(),
                "recipient": {"kind": "player", "player": event_actor_player(*actor)},
                "aggregation": "oneOrMore",
            });
            for flag in ["combatOnly", "noncombatOnly"] {
                if let Some(value) = lowered.get(flag) {
                    pattern[flag] = value.clone();
                }
            }
            return Ok(pattern);
        }
        DamageRecipient::Permanent(query) => {
            let mut recipient = json!({"kind": "permanent"});
            if let Some(filter) = lower_damage_permanent_query(cursor, query, &mut recipient)? {
                recipient["where"] = filter;
            }
            recipient
        }
        DamageRecipient::Source(source) => {
            cursor.enter("trigger.dealt-damage.recipient-source");
            cursor.require(
                *source == LocalObjectReference::SourceSelf,
                "the current source as damaged object",
            )?;
            json!({"kind": "self"})
        }
    };
    match complement.amount {
        None => Ok(lowered),
        Some(bound) => lower_damage_amount_bound(cursor, lowered, bound),
    }
}

/// `is dealt N or more damage`, `deals exactly N damage to RECIPIENT`: the
/// generic damage pattern with an amount bound. A passive bound reads the
/// recipient's total from every source in one simultaneous event (CR 120.3,
/// 603.2c); that total only grows, so it has no upper bound here.
fn lower_damage_amount_bound(
    cursor: &mut OracleTokenCursor<'_>,
    mut lowered: Value,
    bound: DamageAmountBound,
) -> MachineResult<Value> {
    cursor.enter("trigger.dealt-damage.amount-support");
    cursor.require(
        !(bound.recipient_total && bound.maximum.is_some()),
        "a recipient damage total without an upper bound",
    )?;
    lowered["kind"] = json!("eventPattern");
    lowered["lemma"] = json!("dealDamage");
    let mut amount = json!({"minimum": bound.minimum});
    if let Some(maximum) = bound.maximum {
        amount["maximum"] = json!(maximum);
    }
    lowered["amount"] = amount;
    if bound.recipient_total {
        lowered["amountScope"] = json!("recipientEvent");
    }
    Ok(lowered)
}

/// `deals damage to one or more PERMANENTS` (CR 603.2c): the generic damage
/// pattern with the shared recipient query, triggering once per source and
/// simultaneous event (`aggregation`), with the total amount dealt to the
/// matching permanents.
fn lower_damage_recipient_batch(
    cursor: &mut OracleTokenCursor<'_>,
    mut lowered: Value,
    query: &ObjectQueryNode,
) -> MachineResult<Value> {
    cursor.enter("trigger.dealt-damage.recipient-batch-support");
    let mut recipient = json!({"kind": "permanent"});
    if let Some(filter) = lower_damage_permanent_query(cursor, query, &mut recipient)? {
        recipient["where"] = filter;
    }
    let mut pattern = json!({
        "kind": "eventPattern",
        "lemma": "dealDamage",
        "source": lowered["source"].take(),
        "recipient": recipient,
        "aggregation": "oneOrMore",
    });
    for flag in ["combatOnly", "noncombatOnly"] {
        if let Some(value) = lowered.get(flag) {
            pattern[flag] = value.clone();
        }
    }
    Ok(pattern)
}

/// The attacked object of an attack pattern (CR 506.2, 508.1b): each
/// alternative through the shared player relation and permanent query.
fn lower_attacked_recipients(
    cursor: &mut OracleTokenCursor<'_>,
    recipients: &[AttackedRecipientNode],
) -> MachineResult<Value> {
    cursor.enter("trigger.attack.attacked-recipient-support");
    let alternatives = recipients
        .iter()
        .map(|recipient| match recipient {
            AttackedRecipientNode::Player(actor) => {
                Ok(json!({"kind": "player", "player": event_actor_player(*actor)}))
            }
            // The shared `filterPlayers` member condition (`quantifiedPlayer`
            // is the attacked player), on the player alternative.
            // A superlative (`the player with the most life or tied for
            // most life`) is the same population's `superlative`, measured
            // over every player when the attack is declared.
            AttackedRecipientNode::PlayerWhere { actor, query } => {
                cursor.enter("trigger.attack.attacked-player-predicate");
                let population = lower_player_population_query(query, None)
                    .map_err(|expected| cursor.fail(expected))?;
                let mut lowered = json!({
                    "kind": "player",
                    "player": event_actor_player(*actor),
                });
                for field in ["where", "superlative"] {
                    if let Some(value) = population.get(field) {
                        lowered[field] = value.clone();
                    }
                }
                cursor.require(
                    lowered.get("where").is_some() || lowered.get("superlative").is_some(),
                    "a member condition or superlative of the attacked player",
                )?;
                Ok(lowered)
            }
            AttackedRecipientNode::Permanent(query) => {
                let mut lowered = json!({"kind": "permanents"});
                if let Some(filter) = lower_damage_permanent_query(cursor, query, &mut lowered)? {
                    lowered["where"] = filter;
                }
                Ok(lowered)
            }
        })
        .collect::<MachineResult<Vec<_>>>()?;
    Ok(json!({"anyOf": alternatives}))
}

/// One attack declaration (CR 508.1): the attack-batch matcher counts the
/// attackers of the ability controller that match the shared query. With
/// the source coordinated (`SOURCE and at least N other creatures attack`),
/// the source must attack and is counted among the attackers.
fn lower_attack_declaration(
    cursor: &mut OracleTokenCursor<'_>,
    node: &AttackDeclarationNode,
) -> MachineResult<Value> {
    cursor.enter("trigger.attack-declaration.attacker-support");
    cursor.require(
        node.attacker == EventActorScope::Controller,
        "the ability controller as attacking player (the batch matcher counts only that player's attackers)",
    )?;
    let EventMultiplicity::PerEvent { minimum } = node.attackers.multiplicity else {
        return Err(cursor.fail("`N or more` attackers of one declaration"));
    };
    // `your commander` (CR 903.3): the attackers' owner is a relation of the
    // batch event (`ownership`), never a characteristic.
    let (predicate, ownership) = split_collection_ownership(&node.attackers.query.predicate)
        .ok_or_else(|| cursor.fail("an ownership relation at the top level of the attackers"))?;
    let predicate = &predicate;
    // `SOURCE and at least N other PREDICATE attack` (CR 702.149a): the
    // companions are counted apart from the source, so their predicate may
    // compare with the source's own characteristics (`with power greater
    // than this creature's power`), read when the attack is declared.
    let filtered_companions =
        node.source.is_some() && *predicate != ObjectPredicate::CardType(ObjectCardType::Creature);
    cursor.enter("trigger.attack-declaration.attackers-support");
    cursor.require(
        node.attackers.query.controller.is_none()
            && predicate.supports_domain(ObjectKind::Permanent)
            && (filtered_companions || !predicate.contains_numeric_comparison())
            && domain_filter_is_representable(predicate),
        "a representable attacker predicate without numeric characteristics",
    )?;
    let filter = lower_permanent_object_predicate(predicate);
    cursor.require(!filter.is_null(), "a lowered attacker predicate")?;
    let mut lowered = json!({
        "kind": "controlledCreaturesAttacked",
        "player": controller(),
        "where": filter,
    });
    if let Some(ownership) = ownership {
        cursor.enter("trigger.attack-declaration.ownership-support");
        cursor.require(
            node.source.is_none(),
            "attackers of one owner without the source among them",
        )?;
        lowered["ownership"] = json!(ownership);
    }
    if node.source_alternative {
        cursor.enter("trigger.attack-declaration.source-alternative-support");
        cursor.require(
            node.source.is_none() && minimum == 1 && !node.attackers.exclude_source,
            "one attacker, the source or a member of the query",
        )?;
        lowered["includesSource"] = json!(true);
    }
    match node.source {
        None => {
            if minimum > 1 {
                lowered["minimum"] = json!(minimum);
            }
            // `attack with one or more other creatures`: the observing
            // source is never one of the counted attackers (CR 109.1).
            if node.attackers.exclude_source {
                lowered["excludeSource"] = json!(true);
            }
        }
        Some(source) => {
            cursor.enter("trigger.attack-declaration.source-support");
            cursor.require(
                source == LocalObjectReference::SourceSelf,
                "the current source among the attackers",
            )?;
            lowered["sourceMustAttack"] = json!(true);
            if filtered_companions {
                // The companions are the other attackers that satisfy the
                // predicate; the source itself is never one of them.
                let companions = lowered
                    .as_object_mut()
                    .and_then(|fields| fields.remove("where"))
                    .unwrap_or(Value::Null);
                lowered["companions"] = json!({ "where": companions, "minimum": minimum });
            } else {
                // The unfiltered creature set counts the source and its
                // companions alike.
                lowered["minimum"] = json!(minimum + 1);
            }
        }
    }
    Ok(lowered)
}

/// Received-damage observers filter the damage kind with `combatOnly` or
/// `noncombatOnly` (CR 120.2); any damage sets neither.
fn apply_damage_event_kind(
    cursor: &mut OracleTokenCursor<'_>,
    lowered: &mut Value,
    damage: DamageKind,
) -> MachineResult<()> {
    cursor.enter("trigger.dealt-damage.kind-support");
    match damage {
        DamageKind::Any => {}
        DamageKind::Noncombat => lowered["noncombatOnly"] = json!(true),
        DamageKind::Combat => lowered["combatOnly"] = json!(true),
    }
    Ok(())
}

/// `that targets [only] T`: each alternative through the shared player and
/// permanent-query lowering (CR 115.1).
fn lower_spell_targets(
    cursor: &mut OracleTokenCursor<'_>,
    targets: &SpellTargetsNode,
) -> MachineResult<Value> {
    cursor.enter("trigger.spell-cast.target-support");
    let alternatives = targets
        .alternatives
        .iter()
        .map(|target| match target {
            SpellTargetNode::Source => Ok(json!({"kind": "self"})),
            SpellTargetNode::Player(actor) => {
                Ok(json!({"kind": "player", "player": event_actor_player(*actor)}))
            }
            SpellTargetNode::Permanent(query) => {
                let mut lowered = json!({"kind": "permanents"});
                if let Some(filter) = lower_damage_permanent_query(cursor, query, &mut lowered)? {
                    lowered["where"] = filter;
                }
                Ok(lowered)
            }
        })
        .collect::<MachineResult<Vec<_>>>()?;
    let mut lowered = json!({"only": targets.only, "anyOf": alternatives});
    // `only a single`: exactly one distinct target; absent otherwise so the
    // established target filters keep their shape.
    if targets.single {
        lowered["single"] = json!(true);
    }
    Ok(lowered)
}

/// The characteristics the spell-cast history records for each spell: its
/// type line (types, subtypes, supertypes) and name.
fn spell_history_predicate(predicate: &ObjectPredicate) -> bool {
    match predicate {
        ObjectPredicate::ObjectKind(ObjectKind::Spell)
        | ObjectPredicate::CardType(_)
        | ObjectPredicate::Subtype(_)
        | ObjectPredicate::Supertype(_)
        // The cast record also keeps the spell's colors and printed mana
        // cost (`a multicolored spell`, `a spell with {X} in its mana cost`).
        | ObjectPredicate::ColorQuantity(_)
        | ObjectPredicate::Qualifier(ObjectQualifier::ManaCostSymbol(
            ManaCostSymbolClass::VariableX,
        )) => true,
        // `outlaw`: a union of subtypes read on the recorded type line.
        ObjectPredicate::CharacteristicBatch(batch) => characteristic_batch_members(*batch)
            .iter()
            .all(|member| spell_history_predicate(&member.characteristic.predicate())),
        ObjectPredicate::Not(child) => spell_history_predicate(child),
        ObjectPredicate::Intersection(children) | ObjectPredicate::Union(children) => {
            !children.is_empty() && children.iter().all(spell_history_predicate)
        }
        _ => false,
    }
}

/// Only permanent-domain identity and token status survive this existing
/// departure observer unchanged. Characteristics require an effective LKI
/// snapshot and remain explicitly unsupported; the full predicate is retained.
fn stable_permanent_event_predicate(predicate: &ObjectPredicate) -> bool {
    match predicate {
        ObjectPredicate::ObjectKind(ObjectKind::Permanent) | ObjectPredicate::IsToken => true,
        ObjectPredicate::Not(child) => stable_permanent_event_predicate(child),
        ObjectPredicate::Intersection(children) | ObjectPredicate::Union(children) => {
            !children.is_empty() && children.iter().all(stable_permanent_event_predicate)
        }
        _ => false,
    }
}

fn require_stable_permanent_event_predicate(
    cursor: &mut OracleTokenCursor<'_>,
    predicate: &ObjectPredicate,
) -> MachineResult<()> {
    if predicate.contains_numeric_comparison() {
        cursor.enter("trigger.sacrifice.numeric-snapshot-support");
        return Err(cursor.fail("a predicate without numeric sacrificed-object characteristics until the LKI filter is proved"));
    }
    cursor.enter("trigger.sacrifice.characteristic-snapshot-support");
    cursor.require(stable_permanent_event_predicate(predicate)
        && domain_filter_is_representable(predicate),
        "a stable permanent/token identity predicate until effective object characteristics are captured")
}

/// The characteristics the engine captures when an object leaves the
/// battlefield (types, subtypes, colors, supertypes, token status, keywords;
/// docs/oracle-event-model.md). Numeric characteristics are not captured.
fn snapshot_permanent_event_predicate(predicate: &ObjectPredicate) -> bool {
    match predicate {
        ObjectPredicate::ObjectKind(ObjectKind::Permanent)
        | ObjectPredicate::IsToken
        | ObjectPredicate::CardType(_)
        | ObjectPredicate::Subtype(_)
        | ObjectPredicate::Color(_)
        | ObjectPredicate::Supertype(_)
        | ObjectPredicate::HasKeyword(_) => true,
        ObjectPredicate::Not(child) => snapshot_permanent_event_predicate(child),
        ObjectPredicate::Intersection(children) | ObjectPredicate::Union(children) => {
            !children.is_empty() && children.iter().all(snapshot_permanent_event_predicate)
        }
        _ => false,
    }
}

/// Shared by the generic event parent and the established sacrifice adapter.
/// The source alternative (`this Aura`, `SOURCE or another QUERY`) and the
/// object query are alternatives of one sacrifice pattern (CR 701.21a).
pub(in crate::oracle::canonical) fn lower_sacrifice_event(
    cursor: &mut OracleTokenCursor<'_>,
    event: &SacrificeEventNode,
) -> MachineResult<Value> {
    if event.actor == EventActorScope::Opponent {
        cursor.enter("trigger.sacrifice.actor-scope-support");
        return Err(
            cursor.fail("an accepted shared sacrifice matcher for the opponent actor scope")
        );
    }
    if event.one_or_more && (event.source || event.object.is_none()) {
        // The batch groups the sacrificed objects of one event; the source
        // alternative is one object, never a batch (CR 603.2c).
        return Err(engine_gap(
            cursor,
            "a one-or-more sacrifice batch of queried permanents without the source alternative",
        ));
    }
    let mut events = Vec::new();
    if event.source {
        // Only a permanent's controller sacrifices it, so `you sacrifice
        // this PERMANENT` is the source's own sacrifice, observed by the
        // source looking back (CR 603.10a).
        events.push(json!({"kind": "permanentSacrificed", "object": self_ref()}));
    }
    if let Some(object) = &event.object {
        events.push(lower_sacrificed_object(cursor, event, object)?);
    }
    cursor.enter("trigger.sacrifice.object");
    match events.len() {
        0 => Err(cursor.fail("a sacrificed source or object query")),
        1 => Ok(events.pop().expect("one sacrifice alternative")),
        _ => Ok(json!({"kind": "oneOf", "events": events})),
    }
}

fn lower_sacrificed_object(
    cursor: &mut OracleTokenCursor<'_>,
    event: &SacrificeEventNode,
    object: &ObjectQueryNode,
) -> MachineResult<Value> {
    if object.predicate.contains_numeric_comparison() {
        cursor.enter("trigger.sacrifice.numeric-snapshot-support");
        return Err(cursor.fail(
            "a predicate without numeric sacrificed-object characteristics (not captured at departure)",
        ));
    }
    // The engine reads the predicate on the effective characteristics
    // captured as the object left the battlefield (CR 603.10a).
    cursor.enter("trigger.sacrifice.characteristic-snapshot-support");
    cursor.require(
        snapshot_permanent_event_predicate(&object.predicate)
            && domain_filter_is_representable(&object.predicate),
        "a predicate over the characteristics captured at departure",
    )?;
    let mut lowered = json!({"kind":"permanentSacrificed", "where":lower_permanent_object_predicate(&object.predicate)});
    if event.actor == EventActorScope::Controller {
        lowered["player"] = controller();
    }
    // `one or more QUERY`: one occurrence per sacrifice event with at least
    // one matching permanent (CR 603.2c), claimed once per event.
    if event.one_or_more {
        lowered["aggregation"] = json!("oneOrMore");
    }
    if event.exclude_source {
        lowered["excludeSource"] = json!(true);
    }
    Ok(lowered)
}

fn lower_transition_branch(
    cursor: &mut OracleTokenCursor<'_>,
    transition: PermanentTransitionKind,
    branch: &PermanentDiedEventBranchNode,
) -> MachineResult<Value> {
    let kind = match transition {
        PermanentTransitionKind::Entered => "permanentEntered",
        PermanentTransitionKind::Died => "permanentDied",
    };
    match branch {
        PermanentDiedEventBranchNode::Source(LocalObjectReference::SourceSelf) => {
            let kind = if transition == PermanentTransitionKind::Entered {
                "enterBattlefield"
            } else {
                kind
            };
            Ok(json!({"kind": kind, "object": self_ref()}))
        }
        // An event of the permanent that granted a quoted ability: the
        // trigger matcher observes only its own source by `self`.
        PermanentDiedEventBranchNode::Source(LocalObjectReference::GrantingSource) => {
            Err(engine_gap(
                cursor,
                "an event of the ability's own source, not of its grantor",
            ))
        }
        PermanentDiedEventBranchNode::Filtered {
            predicate,
            controller: scope,
            exclude_source,
        } => {
            // `you own` / `you don't own` (CR 108.3): the moved object's
            // owner relative to the ability controller is a relation of the
            // zone-change pattern (`ownership`), never a characteristic. Only
            // a top-level relation is one; a nested one (`a creature you own
            // or a token`) has no single relation and stays an engine gap.
            let (predicate, ownership) = if predicate_reads_ownership(predicate) {
                match split_collection_ownership(predicate) {
                    Some((rest, Some(ownership))) => (rest, Some(ownership)),
                    _ => {
                        return Err(engine_gap(
                            cursor,
                            "a zone-change ownership relation at the top level of the object filter",
                        ));
                    }
                }
            } else {
                (predicate.clone(), None)
            };
            let predicate = &predicate;
            // `dealt damage by this creature this turn`: the departing
            // object's damage history, read by the zone-change matcher.
            let (predicate, damaged_by_source) = match split_source_damage_history(predicate) {
                None => (predicate.clone(), false),
                Some(Some(rest)) if transition == PermanentTransitionKind::Died => (rest, true),
                Some(_) => {
                    return Err(engine_gap(
                        cursor,
                        "a dying object's damage history relative to the source",
                    ));
                }
            };
            let mut lowered =
                json!({"kind": kind, "where": lower_permanent_object_predicate(&predicate)});
            if damaged_by_source {
                lowered["damagedBySourceThisTurn"] = json!(true);
            }
            if let Some(ownership) = ownership {
                lowered["ownership"] = json!(ownership);
            }
            match scope {
                Some(ObjectControllerScope::AbilityController) => lowered["player"] = controller(),
                Some(ObjectControllerScope::OpponentOfAbilityController) => {
                    lowered["player"] = json!({"kind": "opponentsOf", "player": controller()});
                }
                Some(
                    ObjectControllerScope::NotAbilityController
                    | ObjectControllerScope::EventPlayer
                    | ObjectControllerScope::Player(_),
                ) => {
                    cursor.enter("trigger.program.event-controller-support");
                    return Err(
                        cursor.fail("a supported positive permanent-event controller scope")
                    );
                }
                None if transition == PermanentTransitionKind::Entered => {
                    lowered["anyController"] = json!(true);
                }
                None => {}
            }
            if *exclude_source {
                lowered["excludeSource"] = json!(true);
            }
            Ok(lowered)
        }
    }
}

fn lower_local_event(
    cursor: &mut OracleTokenCursor<'_>,
    event: &LocalTriggerEventNode,
) -> MachineResult<Value> {
    match event {
        LocalTriggerEventNode::SourceEntered { source } => {
            cursor.require(
                *source == LocalObjectReference::SourceSelf,
                "the current entering source",
            )?;
            Ok(json!({"kind": "enterBattlefield", "object": self_ref()}))
        }
        LocalTriggerEventNode::SourceAttacked { source } => {
            cursor.require(
                *source == LocalObjectReference::SourceSelf,
                "the current attacking source",
            )?;
            Ok(json!({"kind": "declaredAttacker", "object": self_ref()}))
        }
        LocalTriggerEventNode::CombatDamageToPlayer { source, amount } => {
            cursor.require(
                *source == LocalObjectReference::SourceSelf
                    && *amount == EventNumericBinding::DamageAmount,
                "the current damage source and the runtime damageAmount event binding",
            )?;
            Ok(json!({"kind": "combatDamageToPlayer", "source": self_ref()}))
        }
        LocalTriggerEventNode::SourceDealtDamage {
            source,
            damage,
            amount,
        } => {
            cursor.require(
                *source == LocalObjectReference::SourceSelf
                    && *amount == EventNumericBinding::DamageAmount,
                "the current damaged source and the runtime damageAmount event binding",
            )?;
            let mut lowered = json!({"kind": "permanentDealtDamage", "object": self_ref()});
            apply_damage_event_kind(cursor, &mut lowered, *damage)?;
            Ok(lowered)
        }
        LocalTriggerEventNode::LastCounterRemoved { source, counter } => {
            cursor.require(
                *source == LocalObjectReference::SourceSelf,
                "the current source as the object losing its last counter",
            )?;
            Ok(json!({
                "kind": "counterRemoved",
                "object": self_ref(),
                "counter": counter.as_str(),
                "last": true,
            }))
        }
        // CR 122.1, 603.2c: the removal observer of the source's own
        // counters. Without `aggregation` each removed counter is one
        // occurrence; `oneOrMore` is one occurrence per removal.
        LocalTriggerEventNode::CounterRemoved {
            source,
            counter,
            occurrence,
        } => {
            cursor.enter("trigger.program.counter-removal-support");
            cursor.require(
                *source == LocalObjectReference::SourceSelf,
                "the current source as the object losing the counters",
            )?;
            let Some(counter) = counter else {
                return Err(engine_gap(
                    cursor,
                    "a counter-removal matcher for counters of any kind",
                ));
            };
            let mut lowered = json!({
                "kind": "counterRemoved",
                "object": self_ref(),
                "counter": counter.as_str(),
            });
            if *occurrence == CounterRemovalOccurrence::Removal {
                lowered["aggregation"] = json!("oneOrMore");
            }
            Ok(lowered)
        }
        LocalTriggerEventNode::SourceCycled { source } => {
            cursor.require(
                *source == LocalObjectReference::SourceSelf,
                "the current cycled source",
            )?;
            Ok(json!({"kind": "sourceCycled", "object": self_ref()}))
        }
        LocalTriggerEventNode::LandPlayed {
            player,
            exclude_source,
            from_exile,
        } => {
            cursor.enter("trigger.program.land-play.player-support");
            cursor.require(
                *player == LocalPlayerReference::Controller,
                "the source controller as land-playing player",
            )?;
            // The exile observer is the same land-play record whose origin
            // zone was exile (CR 305.1).
            let kind = if *from_exile {
                "landPlayedFromExile"
            } else {
                "landPlayed"
            };
            let mut lowered = json!({"kind": kind, "player": controller()});
            if *exclude_source {
                lowered["excludeSource"] = json!(true);
            }
            Ok(lowered)
        }
        LocalTriggerEventNode::CardDrawn { player, exception }
            if *player == PlayerPredicate::Opponent
                && *exception == Some(DrawEventException::FirstInEachDrawStep) =>
        {
            Ok(
                json!({"kind": "cardDrawn", "opponentOfSourceController": true, "exceptFirstInDrawStep": true}),
            )
        }
        LocalTriggerEventNode::OrdinalCardDrawn {
            player: LocalPlayerReference::Controller,
            ordinal,
            period: DrawPeriod::Turn,
        } if *ordinal > 0 => Ok(json!({
            "kind": "cardDrawn",
            "player": controller(),
            "drawOrdinal": ordinal,
        })),
        // The draw matcher counts the drawing player's draws this turn
        // (CR 121.2), whichever player draws.
        LocalTriggerEventNode::PlayerOrdinalCardDrawn { player, ordinal } => {
            cursor.enter("trigger.program.draw-ordinal");
            cursor.require(*ordinal > 0, "a positive draw ordinal")?;
            Ok(match player {
                PlayerPredicate::Any => {
                    json!({"kind": "cardDrawn", "anyPlayer": true, "drawOrdinal": ordinal})
                }
                PlayerPredicate::Opponent => json!({
                    "kind": "cardDrawn",
                    "opponentOfSourceController": true,
                    "drawOrdinal": ordinal,
                }),
            })
        }
        LocalTriggerEventNode::CardDrawn {
            player,
            exception: None,
        } => Ok(match player {
            PlayerPredicate::Any => json!({"kind": "cardDrawn", "anyPlayer": true}),
            PlayerPredicate::Opponent => {
                json!({"kind": "cardDrawn", "opponentOfSourceController": true})
            }
        }),
        LocalTriggerEventNode::PlayerEvent {
            actor,
            actions,
            one_or_more,
            card,
            permanent,
            first_time_each_turn,
        } => {
            let lowered = lower_player_event(
                cursor,
                *actor,
                actions,
                *one_or_more,
                card.as_ref(),
                permanent.as_ref(),
            )?;
            apply_first_time_each_turn(cursor, lowered, *first_time_each_turn)
        }
        LocalTriggerEventNode::AttackDeclaration(node) => lower_attack_declaration(cursor, node),
        // Aura and Equipment attachments share the attached-object selector
        // of the generic targeting matcher (CR 115.1).
        LocalTriggerEventNode::AttachedObjectTargeted { role: _, stack } => Ok(json!({
            "kind": "becameTarget",
            "object": {"kind": "attachedPermanent", "attachment": self_ref()},
            "targetingStackObject": lower_targeting_stack_selector(stack),
        })),
        // One received-damage record per damage event and recipient (CR
        // 120.3), from any source, observed by the attachment.
        LocalTriggerEventNode::AttachedObjectDealtDamage { role: _, damage } => {
            let mut lowered = json!({
                "kind": "eventPattern",
                "lemma": "dealDamage",
                "recipient": {"kind": "attachedPermanent", "attachment": self_ref()},
            });
            apply_damage_event_kind(cursor, &mut lowered, *damage)?;
            Ok(lowered)
        }
        LocalTriggerEventNode::AttachedObjectBlock {
            role: _,
            verb,
            counterpart,
        } => lower_attached_block_event(cursor, *verb, counterpart.as_ref()),
        // CR 603.10a: the attachment looks back at the departed object it was
        // attached to; the generic move pattern reads the destination.
        LocalTriggerEventNode::AttachedObjectDeparture {
            role: _,
            destination,
        } => {
            let mut lowered = json!({
                "kind": "eventPattern",
                "lemma": "move",
                "subject": {"object": {"kind": "attachedPermanent", "attachment": self_ref()}},
                "from": "battlefield",
            });
            if let Some(destination) = destination {
                lowered["to"] = json!(destination);
            }
            Ok(lowered)
        }
        LocalTriggerEventNode::AttachedObjectEvent {
            role: _,
            action,
            alone,
            attacked,
            ..
        } => {
            if *alone && *action != AttachedObjectEventAction::Attack {
                return Err(engine_gap(
                    cursor,
                    "an engine event matcher for `alone` on an attached event other than an attack",
                ));
            }
            // `equipped creature attacks RECIPIENT`: the generic attack
            // pattern of the attached attacker with its attacked object
            // (CR 506.2, 508.1b), the record the attachment observes.
            if !attacked.is_empty() {
                return Ok(json!({
                    "kind": "eventPattern",
                    "lemma": "attack",
                    "subject": {
                        "role": "attacker",
                        "object": {"kind": "attachedPermanent", "attachment": self_ref()},
                    },
                    "attacked": lower_attacked_recipients(cursor, attacked)?,
                }));
            }
            // The runtime resolves the subject from the source's attachment;
            // Aura and Equipment attachments share the same matcher.
            Ok(match action {
                AttachedObjectEventAction::DealCombatDamageToPlayer => {
                    json!({"kind": "attachedPermanentCombatDamageToPlayer"})
                }
                // CR 506.5: the attack-declaration record carries `alone`.
                AttachedObjectEventAction::Attack if *alone => {
                    json!({"kind": "attachedPermanentDeclaredAttacker", "attackingAlone": true})
                }
                AttachedObjectEventAction::Attack => {
                    json!({"kind": "attachedPermanentDeclaredAttacker"})
                }
                AttachedObjectEventAction::Die => json!({"kind": "attachedPermanentDied"}),
                AttachedObjectEventAction::BecomeTapped => {
                    json!({"kind": "attachedPermanentTapped", "attachment": self_ref()})
                }
                AttachedObjectEventAction::BecomeBlocked => {
                    json!({"kind": "attachedCreatureBecameBlocked", "attachment": self_ref()})
                }
                // The mana-ability observer of the enchanted permanent. A
                // program that adds mana makes it a triggered mana ability
                // (CR 605.1b); the trigger program refuses that form while
                // the checked mana discovery cannot type its context.
                AttachedObjectEventAction::TappedForMana => {
                    json!({"kind": "attachedPermanentManaAbilityActivated", "object": self_ref()})
                }
            })
        }
        LocalTriggerEventNode::DamageDealt {
            subject,
            complement,
        } => {
            let source = match subject {
                DamageDealer::Source(source) => {
                    cursor.enter("trigger.dealt-damage.source-support");
                    cursor.require(
                        *source == LocalObjectReference::SourceSelf,
                        "the current source as damage source",
                    )?;
                    json!({"kind": "self"})
                }
                // Aura and Equipment attachments share the attached matcher.
                DamageDealer::Attached(_) => {
                    json!({"kind": "attachedPermanent", "attachment": self_ref()})
                }
                DamageDealer::Sources(subject) => lower_damage_source_subject(cursor, subject)?,
            };
            lower_damage_dealt_event(cursor, source, complement)
        }
        LocalTriggerEventNode::CommandZone(event) => Ok(lower_command_zone_event(*event)),
        LocalTriggerEventNode::CardDrawn { .. }
        | LocalTriggerEventNode::OrdinalCardDrawn { .. } => {
            cursor.enter("trigger.program.local-event-support");
            Err(cursor.fail(
                "a local draw event with an inspected and accepted runtime player/ordinal contract",
            ))
        }
    }
}

/// The block of the attached object (CR 509.1a, 509.1h): once per combat
/// without a counterpart, once per block pair with one, the other combatant
/// read on its printed definition by the established attachment matchers.
fn lower_attached_block_event(
    cursor: &mut OracleTokenCursor<'_>,
    verb: AttachedBlockVerb,
    counterpart: Option<&ObjectQueryNode>,
) -> MachineResult<Value> {
    cursor.enter("trigger.attached-block.counterpart-support");
    let Some(counterpart) = counterpart else {
        return match verb {
            AttachedBlockVerb::Blocks => Ok(json!({"kind": "attachedPermanentDeclaredBlocker"})),
            AttachedBlockVerb::BecomesBlocked => {
                Err(cursor.fail("`becomes blocked by` with the blocking creature"))
            }
        };
    };
    if counterpart.controller.is_some()
        || counterpart.exclude_source
        || counterpart.predicate.contains_numeric_comparison()
        || !domain_filter_is_representable(&counterpart.predicate)
    {
        return Err(engine_gap(
            cursor,
            "an engine event matcher for an attached block counterpart without controller or numeric characteristics",
        ));
    }
    let filter = lower_permanent_object_predicate(&counterpart.predicate);
    if filter.is_null() {
        return Err(engine_gap(cursor, "a lowered block counterpart predicate"));
    }
    let kind = match verb {
        AttachedBlockVerb::Blocks => "attachedCreatureBlocks",
        AttachedBlockVerb::BecomesBlocked => "attachedCreatureBecameBlocked",
    };
    Ok(json!({"kind": kind, "attachment": self_ref(), "where": filter}))
}

/// Keyword actions whose canonical producer emits the completed named-action
/// signal (`emitAbilitySignal`) that the runtime observes. Another catalog
/// action is recognized but has no inspected producer and fails explicitly.
///
/// The four bending actions are published by the paid waterbend cost (CR
/// 701.67c), the earthbend and airbend programs (CR 701.66b, 701.65b) and a
/// resolving firebending ability (CR 702.189b).
const SIGNALLED_NAMED_ACTIONS: [&str; 7] = [
    "scry",
    "surveil",
    "amass",
    "waterbend",
    "earthbend",
    "firebending",
    "airbend",
];

pub(in crate::oracle::canonical) fn event_actor_player(actor: EventActorScope) -> Value {
    match actor {
        EventActorScope::Controller => controller(),
        EventActorScope::Opponent => json!({"kind": "opponentsOf", "player": controller()}),
        EventActorScope::AnyPlayer => json!({"kind": "eachPlayer"}),
    }
}

/// Maps player-event verbs and one actor to the runtime events that already
/// implement them. A union lowers to `oneOf` in written order. Combinations
/// without an inspected runtime matcher fail explicitly instead of widening.
fn lower_player_event(
    cursor: &mut OracleTokenCursor<'_>,
    actor: EventActorScope,
    actions: &[PlayerEventAction],
    one_or_more: bool,
    card: Option<&PlayerEventCardObject>,
    permanent: Option<&PlayerEventCardObject>,
) -> MachineResult<Value> {
    cursor.enter("trigger.program.player-event-support");
    if let Some(lowered) =
        lower_player_card_selection_event(cursor, actor, actions, one_or_more, card)
    {
        return lowered;
    }
    if let [action] = actions
        && let Some(lowered) =
            lower_player_outcome_event(cursor, actor, *action, one_or_more, permanent)
    {
        return lowered;
    }
    if let [action] = actions
        && let Some(lowered) = lower_player_lexicon_event(cursor, actor, *action, one_or_more, card)
    {
        return lowered;
    }
    let player = event_actor_player(actor);
    match actions {
        [] => Err(cursor.fail("at least one player-event verb")),
        [PlayerEventAction::TapForMana] => {
            lower_tap_for_mana_event(cursor, actor, one_or_more, permanent)
        }
        [PlayerEventAction::ActivateAbility(kind)] => {
            lower_ability_activation_event(cursor, actor, *kind, one_or_more, permanent)
        }
        [action]
            if !action.takes_card_object()
                && !matches!(action, PlayerEventAction::NamedAction(_)) =>
        {
            lower_fixed_player_event(cursor, actor, player, *action, one_or_more)
        }
        _ => lower_player_action_union(cursor, &player, actions, one_or_more, card),
    }
}

/// `ACTOR tap(s) PERMANENT for mana` (CR 106.11a, 605.1a): the mana-ability
/// observer of the tapped permanent, with the shared permanent predicate.
/// The observer records the permanent's controller as the acting player.
fn lower_tap_for_mana_event(
    cursor: &mut OracleTokenCursor<'_>,
    actor: EventActorScope,
    one_or_more: bool,
    permanent: Option<&PlayerEventCardObject>,
) -> MachineResult<Value> {
    cursor.enter("trigger.player-event.tap-for-mana-support");
    let permanent = permanent.ok_or_else(|| cursor.fail("the permanent tapped for mana"))?;
    // `you tap this land for mana`: a mana ability of the source activated
    // by its controller, the source's own mana-ability observer.
    if permanent.is_source_card() {
        cursor.enter("trigger.player-event.tap-source-for-mana");
        cursor.require(
            actor == EventActorScope::Controller && !one_or_more,
            "the source's controller tapping it (`you tap this land for mana`)",
        )?;
        return Ok(json!({"kind": "manaAbilityActivated", "object": self_ref()}));
    }
    cursor.require(
        !one_or_more && !permanent.exclude_source,
        "one tapped permanent without a source exclusion",
    )?;
    let predicate = &permanent.query.predicate;
    cursor.require(
        !predicate.contains_numeric_comparison() && domain_filter_is_representable(predicate),
        "a representable tapped-permanent predicate without numeric characteristics",
    )?;
    let filter = lower_permanent_object_predicate(predicate);
    cursor.require(!filter.is_null(), "a lowered tapped-permanent predicate")?;
    match actor {
        EventActorScope::Controller => Ok(json!({
            "kind": "controlledPermanentManaAbilityActivated",
            "player": controller(),
            "where": filter,
        })),
        EventActorScope::AnyPlayer => Ok(json!({
            "kind": "controlledPermanentManaAbilityActivated",
            "anyPlayer": true,
            "where": filter,
        })),
        // The observer matches the tapped permanent's controller with the
        // written relation (`tapped_for_mana_observed`).
        EventActorScope::Opponent => Ok(json!({
            "kind": "controlledPermanentManaAbilityActivated",
            "player": event_actor_player(actor),
            "where": filter,
        })),
    }
}

/// Discard, cycling and named keyword actions: one event per action
/// occurrence and acting player (CR 701.9, 702.29, 701.22d).
fn lower_player_action_union(
    cursor: &mut OracleTokenCursor<'_>,
    player: &Value,
    actions: &[PlayerEventAction],
    one_or_more: bool,
    card: Option<&PlayerEventCardObject>,
) -> MachineResult<Value> {
    cursor.require(
        !one_or_more,
        "a per-player action event (no one-or-more player batch for this action)",
    )?;
    // CR 702.29a: cycling's cost discards the card, so every cycled card is
    // also discarded. `cycle or discard` is therefore the discard event alone;
    // keeping both branches would trigger twice for one cycled card.
    let normalized: Vec<PlayerEventAction> = if actions.contains(&PlayerEventAction::DiscardCard)
        && actions.contains(&PlayerEventAction::CycleCard)
    {
        actions
            .iter()
            .copied()
            .filter(|action| *action != PlayerEventAction::CycleCard)
            .collect()
    } else {
        actions.to_vec()
    };
    let card_filter = match card {
        Some(card) => {
            cursor.enter("trigger.player-event.card-filter-support");
            cursor.require(
                !card.query.predicate.contains_numeric_comparison()
                    && domain_filter_is_representable(&card.query.predicate),
                "a representable card predicate without numeric characteristics",
            )?;
            // `a card` is the unfiltered card domain: no filter at all.
            let filter = if card.query.predicate == ObjectPredicate::ObjectKind(ObjectKind::Card) {
                None
            } else {
                let filter = lower_card_object_predicate(&card.query.predicate);
                cursor.require(!filter.is_null(), "a lowered card predicate")?;
                Some(filter)
            };
            Some((filter, card.exclude_source))
        }
        None => None,
    };
    cursor.enter("trigger.player-event.action-support");
    let mut events = Vec::with_capacity(normalized.len());
    for action in &normalized {
        let mut lowered = match action {
            PlayerEventAction::DiscardCard => json!({"kind": "playerDiscardedCard"}),
            PlayerEventAction::CycleCard => json!({"kind": "cardCycled"}),
            // `gain or lose life` (CR 119.3, 119.10): each life-total change
            // of the player is its own occurrence.
            PlayerEventAction::GainLife => json!({"kind": "lifeGained"}),
            PlayerEventAction::LoseLife => json!({"kind": "lifeLost"}),
            PlayerEventAction::NamedAction(id) => {
                cursor.require(
                    SIGNALLED_NAMED_ACTIONS.contains(id),
                    "a named action whose canonical producer emits its completion signal",
                )?;
                json!({"kind": "abilityPerformed", "abilityId": id})
            }
            _ => return Err(cursor.fail("an action verb without a fixed complement")),
        };
        lowered["player"] = player.clone();
        if action.takes_card_object() {
            let (filter, exclude_source) = card_filter
                .clone()
                .ok_or_else(|| cursor.fail("the shared card object"))?;
            if let Some(filter) = filter {
                lowered["where"] = filter;
            }
            if exclude_source {
                lowered["excludeSource"] = json!(true);
            }
        }
        events.push(lowered);
    }
    Ok(if events.len() == 1 {
        events.into_iter().next().expect("one player action")
    } else {
        json!({"kind": "oneOf", "events": events})
    })
}

fn lower_fixed_player_event(
    cursor: &mut OracleTokenCursor<'_>,
    actor: EventActorScope,
    player: Value,
    action: PlayerEventAction,
    one_or_more: bool,
) -> MachineResult<Value> {
    if let PlayerEventAction::BeDealtDamage(damage) = action {
        let mut lowered = lower_player_received_damage(cursor, actor, player, one_or_more)?;
        apply_damage_event_kind(cursor, &mut lowered, damage)?;
        return Ok(lowered);
    }
    cursor.require(
        !one_or_more,
        "a per-player event (a one-or-more actor is proved only for received damage)",
    )?;
    match (action, actor) {
        (PlayerEventAction::GainLife, _) => Ok(json!({"kind": "lifeGained", "player": player})),
        (PlayerEventAction::LoseLife, _) => Ok(json!({"kind": "lifeLost", "player": player})),
        // CR 119.4: a payment of life is the life loss a cost made.
        (PlayerEventAction::PayLife, _) => Ok(json!({
            "kind": "lifeLost", "player": player, "paidOnly": true,
        })),
        (PlayerEventAction::DrawCard, EventActorScope::Controller) => {
            Ok(json!({"kind": "cardDrawn", "player": player}))
        }
        (PlayerEventAction::DrawCard, EventActorScope::Opponent) => {
            Ok(json!({"kind": "cardDrawn", "opponentOfSourceController": true}))
        }
        (PlayerEventAction::DrawCard, EventActorScope::AnyPlayer) => {
            Ok(json!({"kind": "cardDrawn", "anyPlayer": true}))
        }
        (PlayerEventAction::Attack, EventActorScope::Controller) => {
            Ok(json!({"kind": "controlledCreaturesAttacked", "player": player}))
        }
        (PlayerEventAction::FaceDilemma, EventActorScope::Controller) => {
            Ok(json!({"kind": "dilemmaFaced", "player": player}))
        }
        // CR 305.1: the land-play special action of the related player; the
        // runtime records the playing player as the triggering player.
        (PlayerEventAction::PlayLand, _) => Ok(json!({"kind": "landPlayed", "player": player})),
        // CR 709.5: the Room face's own door; the pipeline places the rule
        // on its door (`roomDoorIndex`).
        (PlayerEventAction::UnlockSourceDoor, EventActorScope::Controller) => {
            Ok(json!({"kind": "doorUnlocked", "object": self_ref()}))
        }
        (PlayerEventAction::FullyUnlockRoom, _) => {
            Ok(json!({"kind": "roomFullyUnlocked", "player": player}))
        }
        // CR 701.58: the caster's total mana spent on spells this turn
        // reaches the threshold.
        (PlayerEventAction::Expend(threshold), _) => Ok(json!({
            "kind": "manaExpended",
            "player": player,
            "threshold": threshold,
        })),
        (
            PlayerEventAction::Attack
            | PlayerEventAction::FaceDilemma
            | PlayerEventAction::UnlockSourceDoor,
            _,
        ) => Err(cursor.fail(
            "a controller actor for this player event (the runtime matches only the source controller)",
        )),
        (
            PlayerEventAction::BeDealtDamage(_)
            | PlayerEventAction::DiscardCard
            | PlayerEventAction::CycleCard
            | PlayerEventAction::NamedAction(_)
            | PlayerEventAction::ActivateAbility(_)
            | PlayerEventAction::TapForMana
            | PlayerEventAction::CommitCrime
            | PlayerEventAction::RollDie(_)
            | PlayerEventAction::FlipCoin { .. }
            | PlayerEventAction::Clash { .. }
            | PlayerEventAction::Proliferate
            | PlayerEventAction::Exert
            | PlayerEventAction::CompleteDungeon
            | PlayerEventAction::CounterSpell
            | PlayerEventAction::DestroyPermanent
            | PlayerEventAction::BecomeMonarch
            | PlayerEventAction::SearchLibrary
            | PlayerEventAction::CopySpell
            | PlayerEventAction::GetEnergy
            | PlayerEventAction::RingTempted
            | PlayerEventAction::MillCard
            | PlayerEventAction::LoseGame
            | PlayerEventAction::ShuffleLibrary
            | PlayerEventAction::OpenAttraction
            | PlayerEventAction::RollToVisitAttractions
            | PlayerEventAction::VisitAttraction
            | PlayerEventAction::ClaimAttractionPrize
            | PlayerEventAction::CrankContraption
            | PlayerEventAction::AssembleContraption,
            _,
        ) => unreachable!(
            "lowered by the received-damage, action-union, action-frame or outcome branches"
        ),
    }
}

#[cfg(test)]
#[path = "dealt_damage_event_tests.rs"]
mod dealt_damage_event_tests;

#[cfg(test)]
#[path = "trigger_condition_language_tests.rs"]
mod trigger_condition_language_tests;
