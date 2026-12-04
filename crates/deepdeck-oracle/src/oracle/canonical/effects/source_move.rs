use super::super::*;

/// Lowers one independently recognized source move. The ability envelope owns
/// cross-effect bindings, so the same primitive remains useful outside of
/// transform sequences.
pub(in crate::oracle::canonical) fn lower_source_move_effect(
    effect: &MoveSourceEffectNode,
    cards: Value,
    bind: Option<&str>,
) -> Value {
    // The origin is emitted only when the node proves one; the battlefield and
    // exile moves keep their established origin-free shape.
    let origin = match (effect.from, effect.to) {
        (SourceZone::Graveyard, _) => Some(json!({ "kind": "graveyard", "player": controller() })),
        (SourceZone::Hand, _) => Some(json!({ "kind": "hand", "player": controller() })),
        (
            SourceZone::Battlefield
            | SourceZone::Exile
            | SourceZone::Library
            | SourceZone::PositionedLibrary(_),
            _,
        ) => None,
    };
    let mut primitive = match effect.to {
        // A permanent leaves the battlefield through the permanent-movement
        // primitive, which owns its zone-specific lifecycle (CR 400.7).
        SourceZone::Hand if effect.controller == SourceMoveController::Owner => json!({
            "kind": "returnToOwnersHand",
            "object": cards,
        }),
        SourceZone::Hand => json!({
            "kind": "moveCards",
            "cards": cards,
            "to": { "kind": "hand", "player": controller() },
        }),
        SourceZone::Graveyard => json!({
            "kind": "moveCards",
            "cards": cards,
            "to": { "kind": "graveyard", "player": { "kind": "ownerOf", "object": self_ref() } },
        }),
        // Its owner's library (CR 400.3); the caller composes the shuffle of
        // that library (CR 701.24b), so the placement order is irrelevant.
        SourceZone::Library => json!({
            "kind": "moveCards",
            "cards": cards,
            "to": {
                "kind": "library",
                "player": { "kind": "ownerOf", "object": self_ref() },
                "position": "bottom",
            },
        }),
        // The controller's library at the stated position (CR 401.4): the
        // origin `from your graveyard` proves the card is the controller's.
        SourceZone::PositionedLibrary(position) => {
            let (word, above) = position.engine_position();
            let mut destination = json!({
                "kind": "library",
                "player": controller(),
                "position": word,
            });
            // `ORDINAL from the top`: the cards that stay above the placed
            // card (CR 401.2).
            if let Some(above) = above {
                destination["cardsAbove"] = lower_numeric_atom(above);
            }
            json!({
                "kind": "moveCards",
                "cards": cards,
                "to": destination,
            })
        }
        SourceZone::Exile => {
            let mut destination = json!({
                "kind": "exile",
                "player": { "kind": "ownerOf", "object": self_ref() },
                "faceDown": false,
            });
            // CR 702.62a: `with N KIND counters on it`, placed as the source
            // is exiled; an unrepresented amount stays `null`, never zero.
            if let Some(counters) = &effect.entering_counters {
                destination["enterWithCounters"] = json!([{
                    "counter": counters.counter.as_str(),
                    "count": lower_numeric_expression(&counters.count).unwrap_or(Value::Null),
                }]);
            }
            json!({
                "kind": "moveCards",
                "cards": cards,
                "to": destination,
            })
        }
        SourceZone::Battlefield => {
            let mut destination = json!({
                "kind": "battlefield",
                "player": match effect.controller {
                    SourceMoveController::Owner => {
                        json!({ "kind": "ownerOf", "object": self_ref() })
                    }
                    SourceMoveController::Preserve => controller(),
                },
                "tapped": effect.tapped,
            });
            if effect.face_change == SourceFaceChange::Transform {
                destination["faceChange"] = json!({ "kind": "transformFace" });
            }
            // CR 508.4: `tapped and attacking`; a defender the event does not
            // record stays an explicit unsupported policy (`null`).
            if let Some(attack) = &effect.attacking {
                destination["attacking"] =
                    lower_entering_attack_policy(attack).unwrap_or(Value::Null);
            }
            // CR 122.6: the counters are placed as the source enters. An
            // amount the shared numeric lowering cannot represent stays an
            // explicit unsupported operand (`null`), never zero.
            if let Some(counters) = &effect.entering_counters {
                destination["enterWithCounters"] = json!([{
                    "counter": counters.counter.as_str(),
                    "count": lower_numeric_expression(&counters.count).unwrap_or(Value::Null),
                }]);
            }
            json!({
                "kind": "moveCards",
                "cards": cards,
                "to": destination,
            })
        }
    };
    if let Some(origin) = origin {
        primitive["from"] = origin;
    }
    // `return this card to your hand` writes no origin: the zone is a
    // presupposition the enclosing ability must prove (a cost, an
    // intervening `if`, a trigger on the source being put there). The
    // parent that proves it strips this transient mark; an unproved mark is
    // refused at card composition.
    if effect.origin_presupposed {
        primitive[ORIGIN_PRESUPPOSED_FIELD] = json!(true);
    }
    if let Some(binding) = bind {
        primitive["bind"] = json!(binding);
    }
    primitive
}

/// The transient mark of a source move whose origin zone is presupposed,
/// not written (see `lower_source_move_effect`). Never part of final IR.
pub(in crate::oracle::canonical) const ORIGIN_PRESUPPOSED_FIELD: &str = "originPresupposed";

/// Whether a lowered value holds a source move with a presupposed origin.
pub(in crate::oracle::canonical) fn holds_presupposed_source_origin(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.get(ORIGIN_PRESUPPOSED_FIELD).and_then(Value::as_bool) == Some(true)
                || map.values().any(holds_presupposed_source_origin)
        }
        Value::Array(items) => items.iter().any(holds_presupposed_source_origin),
        _ => false,
    }
}

/// Removes the presupposed-origin mark once its parent proved the zone.
pub(in crate::oracle::canonical) fn strip_presupposed_source_origin(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove(ORIGIN_PRESUPPOSED_FIELD);
            map.values_mut().for_each(strip_presupposed_source_origin);
        }
        Value::Array(items) => items.iter_mut().for_each(strip_presupposed_source_origin),
        _ => {}
    }
}
