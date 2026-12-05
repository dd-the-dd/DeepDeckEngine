//! Lowering of one copy-on-the-stack instruction (CR 707.10) once its copied
//! object is known: a declared target, the spell a cast record binds, or the
//! resolving spell itself.
use super::super::*;

/// The copied object of `copy that spell [or ability]` over a bound stack
/// object (CR 707.10). A declared target is copied whatever its kind; the
/// targeting event's object is copied only under `that spell or ability`,
/// since the event's own selector, which alone would prove `that spell`, is
/// not published to the program.
pub(in crate::oracle::canonical) fn lower_bound_copy_object(
    bound: &BoundStackObjectNode,
    target_bindings: &[(TargetBinding, String)],
) -> Result<Value, &'static str> {
    if matches!(
        bound,
        BoundStackObjectNode::TargetingStackObject { spell_only: true }
    ) {
        return Err(
            "`copy that spell or ability` after a targeting event (a spell-only nominal is not proved)",
        );
    }
    bound_stack_object_value(bound, target_bindings).map(|(object, _)| object)
}

/// The copy actions of one instruction. A literal count is that many
/// ordinary copies; a variable count (`X times`, `for each COUNTABLE`) is
/// one action whose `times` the runtime evaluates as it resolves.
pub(in crate::oracle::canonical) fn lower_stack_copy_actions(
    copy: &CopyStackObjectEffectNode,
    object: Value,
    controller: Value,
    except: Option<&Value>,
) -> Result<Vec<Value>, &'static str> {
    let mut action = if copy.resolving_spell {
        // CR 707.10: a copy of the spell that is resolving, put onto the
        // stack under the copying player's control.
        json!({
            "kind": "copyResolvingStackObject",
            "controller": controller,
            "mayChooseNewTargets": copy.may_choose_new_targets,
        })
    } else {
        json!({
            "kind": "copyStackItem",
            "object": object,
            "controller": controller,
            "mayChooseNewTargets": copy.may_choose_new_targets,
        })
    };
    if let Some(except) = except {
        if copy.resolving_spell {
            return Err("a copy of the resolving spell without copiable-value exceptions");
        }
        action["except"] = except.clone();
    }
    if let Some(per_target) = &copy.per_target {
        // One instruction: the runtime creates one copy for each other
        // legal target of the original's one target (CR 707.10c).
        if !per_target.distributed {
            return Err(
                "`Each copy targets a different one of those ...` distributing the copies over the other objects",
            );
        }
        if copy.resolving_spell || copy.count != 1 || copy.variable_count.is_some() {
            return Err(
                "one copy for each other legal target, without another copy count or the resolving spell",
            );
        }
        action["forEachOtherTarget"] = lower_per_target_objects(&per_target.objects)?;
        return Ok(vec![action]);
    }
    match &copy.variable_count {
        None => {
            let count = usize::try_from(copy.count)
                .ok()
                .filter(|count| *count >= 1)
                .ok_or("a positive literal number of copies")?;
            Ok(vec![action; count])
        }
        Some(count) => {
            action["times"] = lower_numeric_expression(count)
                .ok_or("a number of copies the shared numeric lowering represents")?;
            Ok(vec![action])
        }
    }
}

/// The objects a copy for each other legal target may target (CR 707.10c),
/// in the alternative shape a spell's target pattern uses: the permanents
/// of the shared object query, with their controller relative to the
/// ability controller (`for each other creature you control`). A controller
/// relation naming another player has no runtime reference here and fails.
fn lower_per_target_objects(objects: &ObjectQueryNode) -> Result<Value, &'static str> {
    let predicate = &objects.predicate;
    if !(predicate.supports_domain(ObjectKind::Permanent)
        && !predicate.contains_numeric_comparison()
        && domain_filter_is_representable(predicate))
    {
        return Err("a representable permanent predicate for the objects each copy targets");
    }
    let mut alternative = json!({"kind": "permanents"});
    match objects.controller {
        None => {}
        Some(ObjectControllerScope::AbilityController) => alternative["controller"] = controller(),
        Some(ObjectControllerScope::OpponentOfAbilityController) => {
            alternative["controller"] = json!({"kind": "opponentsOf", "player": controller()});
        }
        Some(_) => {
            return Err(
                "the ability controller or an opponent as the controller of the objects each copy targets",
            );
        }
    }
    if *predicate != ObjectPredicate::ObjectKind(ObjectKind::Permanent) {
        let filter = lower_permanent_object_predicate(predicate);
        if filter.is_null() {
            return Err("a lowered permanent predicate for the objects each copy targets");
        }
        alternative["where"] = filter;
    }
    Ok(json!({"anyOf": [alternative]}))
}
