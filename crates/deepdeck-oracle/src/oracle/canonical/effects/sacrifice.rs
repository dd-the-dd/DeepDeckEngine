use super::super::*;

pub(in crate::oracle::canonical) fn lower_sacrifice_effect(
    effect: &SacrificeEffectNode,
    declarations: TargetlessDeclarationSupport,
) -> Result<Value, TargetlessLoweringError> {
    match effect {
        SacrificeEffectNode::Source(effect) => Ok(json!({
            "kind":"sacrificePermanent",
            "permanent": match effect.source { LocalObjectReference::SourceSelf => self_ref() },
        })),
        SacrificeEffectNode::Selected { object, count } => {
            if !domain_filter_is_representable(&object.predicate) {
                return Err(TargetlessLoweringError::UnsupportedCollectionPredicate);
            }
            validate_object_predicate_numeric_expressions(&object.predicate, declarations)?;
            let mut sacrifice = json!({
                "kind":"sacrificePermanents", "player":controller(),
                "where":lower_permanent_object_predicate(&object.predicate),
            });
            match count {
                SelectionCount::Exactly(count) => {
                    sacrifice["count"] = lower_targetless_numeric_expression(count, declarations)?;
                }
                // A range the sacrificing player picks from (CR 608.2d):
                // `minimum` and an optional `maximum`; without one only the
                // matching permanents bound the choice.
                SelectionCount::Range(range) => {
                    sacrifice["minimum"] = integer(range.minimum());
                    if let Some(maximum) = range.maximum() {
                        sacrifice["maximum"] =
                            lower_targetless_numeric_expression(maximum, declarations)?;
                    }
                }
            }
            if object.exclude_source {
                sacrifice["excludeSource"] = json!(true);
            }
            Ok(sacrifice)
        }
        // `sacrifice all|each [other] QUERY` (CR 701.21a): every matching
        // permanent the controller controls, one simultaneous batch with no
        // choice. The shared collection is evaluated on resolution.
        SacrificeEffectNode::Every { object } => {
            Ok(lower_every_sacrifice(controller(), object, declarations)?)
        }
        // A bound object needs the program's bindings (`effect_sequence`).
        SacrificeEffectNode::Bound(_) => Err(TargetlessLoweringError::RequiresTarget),
    }
}

/// `PLAYER sacrifices all|each QUERY`: every permanent of the query that
/// `player` (one player or a population) controls, sacrificed at once by
/// its controller (CR 701.21a). The query's own controller relation was
/// already proved to be the sacrificing player's.
pub(in crate::oracle::canonical) fn lower_every_sacrifice(
    player: Value,
    object: &ObjectQueryNode,
    declarations: TargetlessDeclarationSupport,
) -> Result<Value, TargetlessLoweringError> {
    if !domain_filter_is_representable(&object.predicate) {
        return Err(TargetlessLoweringError::UnsupportedCollectionPredicate);
    }
    validate_object_predicate_numeric_expressions(&object.predicate, declarations)?;
    let mut objects = json!({
        "kind":"eachPermanent", "player":player.clone(),
        "where":lower_permanent_object_predicate(&object.predicate),
    });
    if object.exclude_source {
        objects["excludeSource"] = json!(true);
    }
    Ok(json!({"kind":"sacrificePermanents", "player":player, "objects":objects}))
}

/// `sacrifice them|those creatures|that token` (CR 608.2c, 701.21a): the
/// lowered bound reference. A collection (created tokens, a declared target
/// set) is one simultaneous batch; one object is the single-permanent
/// sacrifice. Either way only the controller's permanents are sacrificed.
pub(in crate::oracle::canonical) fn lower_bound_sacrifice(objects: Value) -> Value {
    match objects.get("kind").and_then(Value::as_str) {
        Some("boundObjects" | "chosenTargets") => json!({
            "kind":"sacrificePermanents", "player":controller(), "objects":objects,
        }),
        _ => json!({"kind":"sacrificePermanent", "permanent":objects}),
    }
}
