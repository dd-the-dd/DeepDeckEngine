//! One subject-lowering boundary for ordinary permanent actions.
use super::super::*;

/// The runtime binding of the one object a resolution cost paid with: the
/// optional-cost program records it when the cost is paid (`bindPaidObject`,
/// `crates/deepdeck-engine-runtime/src/engine/resolution_cost_paid_object.rs`), with its last known
/// information (CR 608.2h).
pub(in crate::oracle::canonical) const RESOLUTION_COST_PAID_OBJECT: &str =
    "resolutionCostPaidObject";

/// Names, in the lowered outcome of an optional resolution cost, every
/// reader of the object the payment moved (`with_resolution_cost_result`,
/// CR 603.12, 608.2c) by the binding the paid cost records. Returns whether
/// any reader was found: only then does the program ask the runtime to
/// record the paid object.
pub(in crate::oracle::canonical) fn bind_resolution_cost_readers(values: &mut [Value]) -> bool {
    fn rebind(value: &mut Value, pending: &str) -> bool {
        match value {
            Value::Object(map) => {
                let mut found = false;
                if map.get("kind").and_then(Value::as_str) == Some("singleBoundObject")
                    && map.get("binding").and_then(Value::as_str) == Some(pending)
                {
                    map.insert("binding".to_owned(), json!(RESOLUTION_COST_PAID_OBJECT));
                    found = true;
                }
                map.values_mut()
                    .fold(found, |found, child| rebind(child, pending) | found)
            }
            Value::Array(items) => items
                .iter_mut()
                .fold(false, |found, child| rebind(child, pending) | found),
            _ => false,
        }
    }
    let pending = action_result_binding(PRIOR_STEP_RESULT_OFFSET + RESOLUTION_COST_PRODUCER);
    values
        .iter_mut()
        .fold(false, |found, value| rebind(value, &pending) | found)
}

/// Whether a lowered action creates tokens anywhere in its tree.
pub(in crate::oracle::canonical) fn creates_tokens(value: &Value) -> bool {
    match value {
        Value::Array(values) => values.iter().any(creates_tokens),
        Value::Object(object) => {
            object.get("kind").and_then(Value::as_str) == Some("createTokens")
                || object.values().any(creates_tokens)
        }
        _ => false,
    }
}

/// Binds, in a lowered program, the creation every reader of the created
/// tokens names when no action of the reader's own instruction created them
/// (`You may pay {2}. If you do, create a token. That token gains haste.`,
/// `Populate. The token created this way gains flying.`, CR 111.1, 608.2c):
/// the nearest earlier instruction that creates tokens must contain exactly
/// one creation, which then records its tokens under the reader's binding.
/// An instruction that already binds the created tokens is their producer
/// as written. A nested creation that may not happen never takes over a
/// binding an earlier creation of the program already defined, so a reader
/// never names stale tokens.
pub(in crate::oracle::canonical) fn bind_created_token_readers(
    effects: &mut [Value],
) -> Result<(), &'static str> {
    fn reads(value: &Value, key: Option<&str>) -> bool {
        match value {
            Value::String(name) => key != Some("bind") && name == CREATED_TOKENS_BINDING,
            Value::Array(items) => items.iter().any(|item| reads(item, key)),
            Value::Object(map) => map
                .iter()
                .any(|(key, child)| reads(child, Some(key.as_str()))),
            _ => false,
        }
    }
    fn defines(value: &Value) -> bool {
        match value {
            Value::Array(items) => items.iter().any(defines),
            Value::Object(map) => {
                map.get("bind").and_then(Value::as_str) == Some(CREATED_TOKENS_BINDING)
                    || map.values().any(defines)
            }
            _ => false,
        }
    }
    fn creations(value: &Value) -> usize {
        match value {
            Value::Array(items) => items.iter().map(creations).sum(),
            Value::Object(map) => {
                usize::from(map.get("kind").and_then(Value::as_str) == Some("createTokens"))
                    + map.values().map(creations).sum::<usize>()
            }
            _ => 0,
        }
    }
    fn bind(value: &mut Value) -> Result<(), &'static str> {
        match value {
            Value::Array(items) => items.iter_mut().try_for_each(bind),
            Value::Object(map) => {
                if map.get("kind").and_then(Value::as_str) == Some("createTokens") {
                    if map.get("bind").is_some() {
                        return Err("the created tokens under the one binding their reader names");
                    }
                    map.insert("bind".to_owned(), json!(CREATED_TOKENS_BINDING));
                }
                map.values_mut().try_for_each(bind)
            }
            _ => Ok(()),
        }
    }
    for reader in 0..effects.len() {
        if defines(&effects[reader]) || !reads(&effects[reader], None) {
            continue;
        }
        let Some(producer) = (0..reader)
            .rev()
            .find(|index| defines(&effects[*index]) || creations(&effects[*index]) > 0)
        else {
            continue;
        };
        if defines(&effects[producer]) {
            continue;
        }
        if creations(&effects[producer]) != 1 {
            return Err("one token creation as the antecedent of the created tokens named later");
        }
        let nested = effects[producer].get("kind").and_then(Value::as_str) != Some("createTokens");
        if nested && effects[..producer].iter().any(defines) {
            return Err(
                "a created-token binding that no earlier creation of the program already defines",
            );
        }
        bind(&mut effects[producer])?;
    }
    Ok(())
}

pub(in crate::oracle::canonical) fn lower_bound_permanent_reference(
    cursor: &OracleTokenCursor<'_>,
    reference: PermanentEffectReference,
    bindings: &[(TargetBinding, String)],
) -> MachineResult<Value> {
    bound_permanent_reference_value(reference, bindings).ok_or_else(|| {
        cursor.fail("the previously declared permanent target slot in this lexical scope")
    })
}

/// The IR of an object the binding environment named. A target reference
/// needs the slot the program declared; without it there is no value.
pub(in crate::oracle::canonical) fn bound_permanent_reference_value(
    reference: PermanentEffectReference,
    bindings: &[(TargetBinding, String)],
) -> Option<Value> {
    match reference {
        PermanentEffectReference::Source(LocalObjectReference::SourceSelf) => Some(self_ref()),
        PermanentEffectReference::Observed(TypedObservedEventObject::EnteringPermanent) => {
            Some(json!({"kind":"observedEventObject","event":"permanentEntered"}))
        }
        PermanentEffectReference::Observed(TypedObservedEventObject::CreatedTokens) => {
            Some(json!({"kind":"boundObjects","binding":CREATED_TOKENS_BINDING}))
        }
        PermanentEffectReference::Observed(TypedObservedEventObject::MovedOntoBattlefield) => {
            Some(json!({"kind":"singleBoundObject","binding":MOVED_ONTO_BATTLEFIELD_BINDING}))
        }
        PermanentEffectReference::Observed(TypedObservedEventObject::CombatCounterpart) => {
            Some(json!({"kind":"combatCounterpart"}))
        }
        PermanentEffectReference::Observed(TypedObservedEventObject::EventPermanent) => {
            Some(json!({"kind":"triggeringPermanent"}))
        }
        PermanentEffectReference::Observed(TypedObservedEventObject::SourceLinkedPermanent) => {
            Some(json!({"kind":"linkedObject","source":self_ref()}))
        }
        PermanentEffectReference::Attached(_) => {
            Some(json!({"kind":"attachedPermanent","attachment":self_ref()}))
        }
        // The members of a collection an earlier action acted on (`Gain
        // control of all creatures target opponent controls ... Untap those
        // creatures`): the sequence records them as that action begins
        // (`record_affected_collections_when_read`, CR 608.2c).
        PermanentEffectReference::ActionResult(_)
            if affected_collection_producer(reference).is_some() =>
        {
            affected_collection_producer(reference).map(|producer| {
                json!({"kind":"boundObjects","binding":affected_collection_binding(producer)})
            })
        }
        // The member of the enclosing collection iteration (`For each
        // creature you control, ... that creature`): the loop rebinds it to
        // each permanent in turn (`forEachObject.bind`).
        PermanentEffectReference::ActionResult(result)
            if result.effect_index >= ITERATION_MEMBER_OFFSET =>
        {
            Some(json!({
                "kind": "boundValue",
                "id": iteration_member_binding(result.effect_index - ITERATION_MEMBER_OFFSET),
            }))
        }
        // Every permanent the preceding move of several cards put onto the
        // battlefield: the move's own binding holds them all (`moveCards.bind`).
        PermanentEffectReference::ActionResult(result)
            if result.effect_index == MOVED_ONTO_BATTLEFIELD_SET =>
        {
            Some(json!({"kind":"boundObjects","binding":MOVED_ONTO_BATTLEFIELD_BINDING}))
        }
        // The object a static modifier is applied to (`Each creature you
        // control gets +1/+1 for each +1/+1 counter on it`, CR 611.3a): the
        // engine evaluates the amount once for each affected object.
        PermanentEffectReference::ActionResult(result)
            if result.effect_index == AFFECTED_OBJECT_MEMBER =>
        {
            Some(json!({"kind":"affectedObject"}))
        }
        // Every object the triggering batch event matched (`Whenever one or
        // more creatures attack, ... those creatures`): the trigger records
        // them when it triggers (`event_object_set`, CR 603.2c).
        PermanentEffectReference::ActionResult(result)
            if result.effect_index == EVENT_OBJECT_SET =>
        {
            Some(json!({"kind":"decisionResult","decisionId":EVENT_OBJECT_SET_DECISION}))
        }
        // The one object an earlier action of the program selected or moved;
        // the program lowering binds that action's result under this id
        // (`resolve_action_result_objects`).
        PermanentEffectReference::ActionResult(result) => Some(json!({
            "kind": "singleBoundObject",
            "binding": action_result_binding(result.effect_index),
        })),
        // The one permanent target the producing instruction of an outcome
        // declared (`with_prior_step_target`) is named by the outcome
        // lowering (`resolve_prior_step_target_readers`).
        PermanentEffectReference::Target(target)
            if target.effect_index >= PRIOR_STEP_RESULT_OFFSET =>
        {
            Some(chosen_target(PRIOR_STEP_TARGET_PLACEHOLDER))
        }
        PermanentEffectReference::Target(target) => bindings
            .iter()
            .find_map(|(binding, id)| (*binding == target).then(|| chosen_target(id))),
        // `those creatures`: every object the plural slot declared.
        // A slot declared once per member of a player frame keeps its
        // singular key; after the frame it holds every member's permanent
        // (`selector_declared_per_member`), the same declaration's set.
        PermanentEffectReference::TargetSet(target) => {
            let key = target_set_binding_key(target);
            bindings
                .iter()
                .find_map(|(binding, id)| (*binding == key).then_some(id))
                .or_else(|| {
                    bindings
                        .iter()
                        .find_map(|(binding, id)| (*binding == target).then_some(id))
                })
                .map(|id| json!({"kind":"chosenTargets","id":id}))
        }
    }
}

/// A lowered object reference that names exactly one object, in the form an
/// object consumer (a damage source, an attachment or its recipient, a card
/// action's operand) reads: the source, a declared singular target, the
/// permanent the source is attached to, the event's object, the combat
/// counterpart, or one object an earlier action bound. The created tokens
/// of one creation are read as that one object; a plural declaration or any
/// player reference is not one object and yields `None`.
pub(super) fn single_object_reference(value: Value) -> Option<Value> {
    match value["kind"].as_str()? {
        "boundObjects" => Some(json!({
            "kind": "singleBoundObject",
            "binding": value["binding"].clone(),
        })),
        "self"
        | "chosenTarget"
        // The member of a collection iteration (`iteration_member_binding`).
        | "boundValue"
        | "attachedPermanent"
        | "triggeringPermanent"
        | "observedEventObject"
        | "singleBoundObject"
        | "boundObject"
        | "combatCounterpart" => Some(value),
        _ => None,
    }
}

/// The one-object collection a collection consumer reads for a single
/// object reference (`referencedObject`): empty once the reference names
/// nothing, such as an object that became a new object (CR 400.7).
pub(super) fn referenced_object_collection(object: Value) -> Value {
    json!({"kind": "referencedObject", "object": object})
}

/// The exclusion of one object from a collection (`each other creature`
/// relative to the object dealing the damage): a declared target by its
/// declaration, any other single object as a one-object collection.
pub(super) fn exclusion_of_single_object(object: &Value) -> Value {
    match object["kind"].as_str() {
        Some("chosenTarget") => json!({"kind": "chosenTargets", "id": object["id"]}),
        _ => referenced_object_collection(object.clone()),
    }
}

/// The key a plural slot's binding is recorded under. Plural slots live in a
/// key space disjoint from singular slot keys, so a singular reference
/// (`it`, `its power`) never resolves to a set of targets.
pub(super) fn target_set_binding_key(slot: TargetBinding) -> TargetBinding {
    const TARGET_SET_SLOT_OFFSET: usize = 1 << 16;
    TargetBinding {
        effect_index: slot.effect_index,
        slot_index: slot.slot_index + TARGET_SET_SLOT_OFFSET,
    }
}

/// The IR of a player the binding environment named: the event's player, a
/// player declared earlier in the program, or a player related to a bound
/// object (CR 108.3, 109.4). Never a new declaration.
pub(in crate::oracle::canonical) fn bound_player_reference_value(
    reference: BoundPlayerReference,
    object_bindings: &[(TargetBinding, String)],
    player_bindings: &[(PlayerTargetBinding, String)],
) -> Option<Value> {
    match reference {
        BoundPlayerReference::EventPlayer => Some(json!({"kind":"triggeringPlayer"})),
        BoundPlayerReference::EventSpellController => Some(json!({
            "kind": "controllerOf",
            "object": {"kind": "triggeringStackObject"},
        })),
        // A player the action being lowered declares through a query
        // possessor (`... target player's hand to that player`) is recorded
        // after that action: its placeholder is resolved by the program's
        // final pass (`resolve_bound_player_anchors`), which refuses a
        // binding the program never declared.
        BoundPlayerReference::Bound(binding) => Some(
            player_bindings
                .iter()
                .find_map(|(key, id)| (key.effect_index == binding.0).then(|| chosen_target(id)))
                .unwrap_or_else(|| super::bound_player_anchor(binding)),
        ),
        BoundPlayerReference::ObjectRelation { relation, object } => {
            let object = bound_permanent_reference_value(object, object_bindings)?;
            Some(json!({
                "kind": match relation {
                    ObjectPlayerRelation::Controller => "controllerOf",
                    ObjectPlayerRelation::Owner => "ownerOf",
                },
                "object": object,
            }))
        }
        // The defending player of a combat check is bound only while a
        // static combat restriction is checked, never in an effect program.
        BoundPlayerReference::DefendingPlayer => None,
        // The player slot of the action the operand belongs to, substituted
        // when the rule is drafted (`bind_pending_acting_players`).
        BoundPlayerReference::ActingPlayer => Some(json!({"kind": ACTING_PLAYER})),
    }
}

pub(in crate::oracle::canonical) fn ordinary_action_targets(
    effect: &LocalEffectNode,
) -> Option<&TargetListNode> {
    let operand = match effect {
        LocalEffectNode::ModifyStats(node) => &node.targets,
        LocalEffectNode::TemporaryKeywordGrant(node) => &node.objects,
        LocalEffectNode::BecomeTypes(node) => &node.objects,
        LocalEffectNode::PutCounters(node) => &node.permanent,
        // The removal is from the ability's own object (runtime boundary);
        // the destination is the action's target operand.
        LocalEffectNode::MoveCounters(node) => &node.destination,
        LocalEffectNode::TapPermanents(node) => &node.targets,
        LocalEffectNode::UntapRestriction(node) => &node.objects,
        LocalEffectNode::RuleChange(node) => node.objects()?,
        LocalEffectNode::PermanentKeywordAction(node) => &node.targets,
        LocalEffectNode::ControlChange(node) => &node.objects,
        LocalEffectNode::TransformPermanent(node) => &node.permanent,
        _ => return None,
    };
    match operand {
        PermanentOperandNode::Targets(targets) => Some(targets),
        _ => None,
    }
}

pub(in crate::oracle::canonical) fn lower_ordinary_permanent_subject(
    cursor: &mut OracleTokenCursor<'_>,
    operand: &PermanentOperandNode,
    effect_index: usize,
    exclude_first_source: bool,
    target_base_ids: &[&str],
    used_base_ids: &mut Vec<&'static str>,
    decisions: &mut Vec<Value>,
    bindings: &mut Vec<(TargetBinding, String)>,
) -> MachineResult<Vec<Value>> {
    let PermanentOperandNode::Targets(targets) = operand else {
        return Ok(vec![match operand {
            PermanentOperandNode::BoundReference(reference) => {
                lower_bound_permanent_reference(cursor, *reference, bindings)?
            }
            // The program lowering emitted the choice before this action and
            // bound its result under the action's own key
            // (`chosen_operand::lower_action_chosen_operand`).
            PermanentOperandNode::Chosen(choice) => lower_bound_permanent_reference(
                cursor,
                chosen_operand_reference(choice, effect_index),
                bindings,
            )?,
            // `a copy of target creature card in your graveyard` (CR 707.2):
            // one declared card, copied by its copiable values where it is.
            PermanentOperandNode::CopiedCardTarget(target) => {
                cursor.enter("lower.permanent-subject.copied-card-target");
                cursor.require(
                    target.cardinality == ExpressedTargetCardinality::EXACTLY_ONE
                        && !target.unbounded,
                    "exactly one copied target card",
                )?;
                let id = format!("copiedCardTarget{effect_index}");
                decisions.push(super::card_action::card_target_declaration(
                    cursor, target, &id,
                )?);
                json!({"kind":"chosenTarget","id":id})
            }
            _ => lower_nontargeted_permanent_operand(operand)
                .map_err(|error| cursor.fail(error.expectation()))?,
        }]);
    };
    // `another target X` after an earlier target slot carries the typed
    // `otherThanEarlierTargets` relation from the target-list child; the card
    // composition resolves it against the declaration (`distinctFrom`).
    let mut objects = Vec::new();
    for (slot_index, slot) in targets.slots.iter().enumerate() {
        cursor.enter("lower.permanent-subject.target-slot");
        cursor.require(
            selector_guarantees_permanent(&slot.selector),
            "target slots guaranteed to denote battlefield permanents",
        )?;
        // The cardinality `N` / `up to N` is the shared numeric atom read by
        // the target-list child; its bound only selects the reference arity.
        // A typed count (`X target`, `any number of target`) is plural and
        // replaces the literal envelope below.
        let plural = slot
            .count
            .as_ref()
            .map_or(slot.cardinality.maximum > 1, TargetCount::is_plural);
        let (base, mut candidates) = lower_target_slot_candidates(slot)
            .ok_or_else(|| cursor.fail("a supported permanent target candidate query"))?;
        if slot_index == 0 && exclude_first_source {
            crate::oracle::canonical::automata::mark_other_target_slot(&mut candidates);
        }
        let ordinal = used_base_ids
            .iter()
            .filter(|candidate| **candidate == base)
            .count();
        let total = target_base_ids
            .iter()
            .filter(|candidate| **candidate == base)
            .count();
        let id = super::effect_sequence::target_id_for_ordinal(base, ordinal, total);
        used_base_ids.push(base);
        let mut decision = target_decision(
            &id,
            candidates,
            i64::from(slot.cardinality.minimum),
            i64::from(slot.cardinality.maximum),
        );
        if let Some(count) = &slot.count {
            cursor.enter("lower.permanent-subject.target-count");
            cursor.require(
                apply_target_count_to_decision(&mut decision, count).is_some(),
                "a declared target count the target decision can bound",
            )?;
        }
        decisions.push(decision);
        if plural {
            // A target collection has no singular anaphor binding (the
            // parser never names a plural slot with `it` / `that creature`);
            // its binding serves only a `TargetSet` reference (`those
            // creatures`), which lowers to the same collection.
            bindings.push((
                target_set_binding_key(TargetBinding {
                    effect_index,
                    slot_index,
                }),
                id.clone(),
            ));
            objects.push(json!({"kind":"chosenTargets","id":id}));
            continue;
        }
        bindings.push((
            TargetBinding {
                effect_index,
                slot_index,
            },
            id.clone(),
        ));
        objects.push(chosen_target(&id));
    }
    Ok(objects)
}

/// How a counter removal of an effect behaves when the object has fewer
/// counters than the stated number: it removes as many as it can (CR 609.3).
/// A removal without this field removes all or none (a cost, CR 118.3).
pub(in crate::oracle::canonical) const REMOVE_AVAILABLE_COUNTERS: &str = "removeAvailable";

/// The lowered object kinds a counter removal of an effect may name: the
/// ability's own object, one declared or bound object, or each member of a
/// permanent query (each member counted on its own, CR 122.1).
fn counter_removal_object_supported(object: &Value) -> bool {
    matches!(
        object["kind"].as_str(),
        Some(
            "self"
                | "abilitySource"
                | "chosenTarget"
                | "chosenObject"
                | "boundObject"
                | "singleBoundObject"
                | "triggeringPermanent"
                | "attachedPermanent"
                | "observedEventObject"
                | "eachPermanent"
        )
    )
}

/// `remove N COUNTER counters from OBJECT` as an effect on any object (CR
/// 122.1): a literal or a lowered `amount` (`twice X`, `for each card in
/// ...`) removed from the source, a declared or bound object, or each member
/// of a permanent query. The removal records `shortfall`: an object with
/// fewer counters loses all it has (CR 609.3). `None` when the count is
/// neither a positive literal nor a lowered amount, or the object is none of
/// these.
pub(in crate::oracle::canonical) fn lower_effect_counter_removal(
    object: Value,
    effect: &PutCountersOnObjectEffectNode,
    amount: Option<&Value>,
) -> Option<Value> {
    let count = match (&effect.count, amount) {
        (NumericExpression::Atom(NumericAtom::Integer(count)), _) => {
            (*count > 0).then(|| json!(count))?
        }
        (NumericExpression::CountersOnRecipient { .. }, _) => return None,
        (_, Some(amount)) => amount.clone(),
        (_, None) => return None,
    };
    counter_removal_object_supported(&object).then(|| {
        json!({
            "kind": "removeCounters",
            "permanent": object,
            "counter": effect.counter.as_str(),
            "count": count,
            "shortfall": REMOVE_AVAILABLE_COUNTERS,
        })
    })
}

#[cfg(test)]
#[path = "resolution_cost_reader_tests.rs"]
mod resolution_cost_reader_tests;
