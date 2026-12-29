//! Lowering of the declared slots of a `choose target ...` instruction that
//! are neither all battlefield permanents nor one player (CR 115.1,
//! 601.2c): a spell or another stack object (`choose target spell`, `choose
//! target spell or ability that targets ...`), `any target`, or several
//! players (`choose two target players`, `choose any number of target
//! opponents`).
//!
//! Each slot is one `chooseTargets` declaration whose candidates come from
//! the slot's own selector: the shared stack-object filter, the shared spell
//! candidates, or the shared target candidates of a player, `any target` or
//! permanent branch. The count is the slot's typed count when it has one
//! (`any number of target players`). The declaration is recorded under the
//! action's slot key, so a later reference to that slot reads its id; the
//! instruction adds no resolution step.
use super::super::*;

/// The declaration id of one slot of the `choose target` instruction at
/// `effect_index`. Every instruction and slot has its own id.
fn declared_choice_target_id(effect_index: usize, slot_index: usize) -> String {
    format!("effect{effect_index}:chosenTarget{slot_index}")
}

/// The candidates of one declared selector, `None` for a selector this
/// lowering cannot represent. A spell selector (`target spell`, `target
/// creature spell an opponent controls`) is a spell on the stack, never a
/// permanent of the same characteristics.
fn declared_selector_candidates(selector: &TargetSelector) -> Option<Value> {
    match selector {
        TargetSelector::StackItem(predicate) => Some(json!({
            "kind": "stackItems",
            "where": lower_stack_item_filter(predicate)?,
        })),
        // `target spell or permanent`: both domains, never one of them.
        selector if selector_names_spells_and_permanents(selector) => {
            lower_projected_return_selector(selector).map(|(_, candidates)| candidates)
        }
        TargetSelector::Object(predicate)
            if predicate.is_declarable_target_in(ObjectKind::Spell) =>
        {
            Some(lower_spell_target_candidates(predicate, None))
        }
        TargetSelector::ControlledObject {
            predicate,
            controller,
        } if predicate.is_declarable_target_in(ObjectKind::Spell) => {
            Some(lower_spell_target_candidates(predicate, Some(*controller)))
        }
        TargetSelector::Union(branches) if !branches.is_empty() => {
            let sets = branches
                .iter()
                .map(declared_selector_candidates)
                .collect::<Option<Vec<_>>>()?;
            Some(json!({ "kind": "union", "sets": sets }))
        }
        other => lower_target_selector_candidates(other).map(|(_, candidates)| candidates),
    }
}

/// One `chooseTargets` declaration per slot of `targets`, each with the
/// slot key a later reference to it names. A source exclusion or a
/// delegated chooser is refused: the choose frame proves neither.
pub(in crate::oracle::canonical) fn lower_declared_choice_targets(
    targets: &TargetListNode,
    effect_index: usize,
) -> Result<Vec<(TargetBinding, Value)>, &'static str> {
    let mut lowered = Vec::with_capacity(targets.slots.len());
    for (slot_index, slot) in targets.slots.iter().enumerate() {
        if slot.exclude_source {
            return Err("a declared slot without a source exclusion");
        }
        if slot.chooser != TargetChooser::Controller {
            return Err("a slot the ability's controller declares");
        }
        let candidates = declared_selector_candidates(&slot.selector)
            .ok_or("a declared slot whose candidates the target lowering represents")?;
        let id = declared_choice_target_id(effect_index, slot_index);
        let mut decision = target_decision(
            &id,
            candidates,
            i64::from(slot.cardinality.minimum),
            i64::from(slot.cardinality.maximum),
        );
        if let Some(count) = &slot.count {
            apply_target_count_to_decision(&mut decision, count)
                .ok_or("a declared target count the IR represents")?;
        }
        lowered.push((
            TargetBinding {
                effect_index,
                slot_index,
            },
            decision,
        ));
    }
    if lowered.is_empty() {
        return Err("at least one declared slot");
    }
    Ok(lowered)
}

/// Whether every declaration of a `choose target` instruction is read by a
/// later instruction of the program (`chosenTarget` / `chosenTargets` of its
/// id, or a decision read of it). A declared target nothing reads is
/// refused rather than lowered as a declaration without effect.
pub(in crate::oracle::canonical) fn every_declared_choice_target_is_read(
    effects: &[Value],
    ids: &[String],
) -> bool {
    fn reads(value: &Value, id: &str) -> bool {
        match value {
            Value::Object(fields) => {
                let kind = fields.get("kind").and_then(Value::as_str);
                (matches!(kind, Some("chosenTarget" | "chosenTargets"))
                    && fields.get("id").and_then(Value::as_str) == Some(id))
                    || (kind == Some("decisionResult")
                        && fields.get("decisionId").and_then(Value::as_str) == Some(id))
                    || fields.values().any(|child| reads(child, id))
            }
            Value::Array(values) => values.iter().any(|value| reads(value, id)),
            _ => false,
        }
    }
    ids.iter()
        .all(|id| effects.iter().any(|effect| reads(effect, id)))
}

#[cfg(test)]
#[path = "choose_target_domain_tests.rs"]
mod tests;
