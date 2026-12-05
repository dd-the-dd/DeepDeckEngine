use super::super::*;

/// The placeholder kind an object target declared inside a numeric operand
/// (`the power of target creature you control`) lowers to. The enclosing
/// effect program replaces it with the target it declares
/// (`declare_embedded_object_targets`); the engine refuses any placeholder
/// left in a rule.
pub(in crate::oracle::canonical) const EMBEDDED_OBJECT_TARGET: &str = "embeddedObjectTarget";

/// The field of the placeholder that carries the declared slot's candidates.
const CANDIDATES_FIELD: &str = "candidates";

/// `the PROPERTY of target SLOT`: the characteristic of the object the
/// reading action declares (CR 115.1, 601.2c). Power and toughness are read
/// only from a slot whose objects are creatures; a slot whose candidates
/// have no lowering is refused, never widened.
pub(in crate::oracle::canonical) fn lower_declared_target_property(
    node: &DeclaredTargetPropertyNode,
) -> Option<Value> {
    if node.slot.count.is_some() || node.slot.cardinality != TargetCardinality::EXACTLY_ONE {
        return None;
    }
    let kind = match node.property {
        SelectorNumericProperty::Power => "powerOf",
        SelectorNumericProperty::Toughness => "toughnessOf",
        SelectorNumericProperty::ManaValue => "manaValueOf",
    };
    // The slot is read on the battlefield: a card or stack slot has no
    // permanent characteristics here.
    if !selector_implies_nominal(
        &node.slot.selector,
        &ObjectPredicate::ObjectKind(ObjectKind::Permanent),
    ) {
        return None;
    }
    if node.property != SelectorNumericProperty::ManaValue
        && !selector_reads_creature_power_toughness(&node.slot.selector)
    {
        return None;
    }
    let (_, candidates) = lower_target_slot_candidates(&node.slot)?;
    Some(json!({
        "kind": kind,
        "object": {
            "kind": EMBEDDED_OBJECT_TARGET,
            "binding": node.binding,
            "site": node.site,
            CANDIDATES_FIELD: candidates,
        },
    }))
}

/// `the damage dealt to RECIPIENT this turn` (CR 120.3): the turn's damage
/// records of one player or one permanent, totalled by amount. A recipient
/// whose value the lowering context cannot name is refused.
pub(in crate::oracle::canonical) fn lower_damage_received(
    node: &DamageReceivedNode,
    target_binding: Option<&dyn Fn(TargetBinding) -> Option<Value>>,
) -> Option<Value> {
    let mut count = json!({
        "kind": "countEventsThisTurn",
        "event": "damageDealt",
        "measure": "amount",
        "where": Value::Null,
    });
    match &node.recipient {
        DamageHistoryRecipient::Player(player) => {
            let player = lower_related_player(*player);
            if player["kind"].as_str() == Some("unresolvedRelatedPlayer") {
                return None;
            }
            count["player"] = player;
        }
        DamageHistoryRecipient::Object(reference) => {
            count["object"] = match *reference {
                PermanentEffectReference::Target(binding) => target_binding?(binding)?,
                PermanentEffectReference::TargetSet(_) => return None,
                reference => bound_permanent_reference_value(reference, &[])?,
            };
        }
    }
    if let Some(combat) = node.combat {
        count["detail"] = json!({ "combat": combat });
    }
    Some(count)
}

/// Declares the object targets numeric operands introduced in `effects`, in
/// reading order: one `chooseTargets` decision per operand site (CR 115.1,
/// 601.2c), and each placeholder becomes the chosen target. A placeholder
/// copied with its operand into a later action keeps its site, so it names
/// the decision already declared for that site.
pub(in crate::oracle::canonical) fn declare_embedded_object_targets(
    effects: &mut [Value],
    decisions: &mut Vec<Value>,
) -> Result<(), &'static str> {
    fn collect(value: &Value, found: &mut Vec<(usize, usize, Value)>) {
        if value["kind"].as_str() == Some(EMBEDDED_OBJECT_TARGET) {
            if let (Some(binding), Some(site)) = (value["binding"].as_u64(), value["site"].as_u64())
            {
                let entry = (
                    binding as usize,
                    site as usize,
                    value[CANDIDATES_FIELD].clone(),
                );
                if !found
                    .iter()
                    .any(|(binding, site, _)| (*binding, *site) == (entry.0, entry.1))
                {
                    found.push(entry);
                }
            }
            return;
        }
        match value {
            Value::Array(values) => values.iter().for_each(|value| collect(value, found)),
            Value::Object(values) => values.values().for_each(|value| collect(value, found)),
            _ => {}
        }
    }
    fn replace(value: &mut Value, binding: usize, site: usize, id: &str) {
        if value["kind"].as_str() == Some(EMBEDDED_OBJECT_TARGET)
            && value["binding"].as_u64() == Some(binding as u64)
            && value["site"].as_u64() == Some(site as u64)
        {
            *value = chosen_target(id);
            return;
        }
        match value {
            Value::Array(values) => values
                .iter_mut()
                .for_each(|value| replace(value, binding, site, id)),
            Value::Object(values) => values
                .values_mut()
                .for_each(|value| replace(value, binding, site, id)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    effects
        .iter()
        .for_each(|effect| collect(effect, &mut found));
    for (binding, site, candidates) in found {
        if candidates.is_null() {
            return Err("the candidates of an object target a numeric operand declares");
        }
        let id = format!("operandTarget{binding}at{site}");
        let declared = decisions
            .iter()
            .any(|decision| decision["id"].as_str() == Some(id.as_str()));
        if !declared {
            decisions.push(target_decision(&id, candidates, 1, 1));
        }
        effects
            .iter_mut()
            .for_each(|effect| replace(effect, binding, site, &id));
    }
    Ok(())
}
