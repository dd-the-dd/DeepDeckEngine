//! Canonical populations shared by action parents after their own scope checks.
use super::super::*;

pub(in crate::oracle::canonical) fn lower_player_set_reference(
    players: PlayerSetReferenceNode,
) -> Value {
    match players {
        PlayerSetReferenceNode::EachPlayer => json!({"kind":"eachPlayer"}),
        PlayerSetReferenceNode::OpponentsOfAbilityController => {
            json!({"kind":"opponentsOf", "player":controller()})
        }
        // CR 102.3: the controller's opponents but the triggering player.
        PlayerSetReferenceNode::OpponentsOtherThanEventPlayer => json!({
            "kind": "filterPlayers",
            "players": {"kind":"opponentsOf", "player":controller()},
            "except": {"kind": "triggeringPlayer"},
        }),
        // CR 102.3: the opponents of the player the triggering event records.
        PlayerSetReferenceNode::OpponentsOfEventPlayer => json!({
            "kind": "opponentsOf",
            "player": {"kind": "triggeringPlayer"},
        }),
        // CR 102.1: every player but the one the triggering event records.
        PlayerSetReferenceNode::PlayersOtherThanEventPlayer => json!({
            "kind": "playersExcept",
            "player": {"kind": "triggeringPlayer"},
        }),
    }
}

/// One member restriction of a player population or of a player target
/// candidate (CR 102.1-102.3, 115.1): the fields the runtime evaluates for
/// each member, written with the `quantifiedPlayer` reference. `where` is a
/// condition about the member alone; `comparedWithController` compares one
/// measure of the member with the same measure of the ability's controller
/// (`member OPERATOR controller + margin`). Only predicates about the member
/// are lowered here; a superlative or a recorded performance belongs to its
/// own consumer.
pub(in crate::oracle::canonical) fn lower_player_member_restriction(
    predicate: &PlayerRelativePredicate,
) -> Result<serde_json::Map<String, Value>, &'static str> {
    let mut fields = serde_json::Map::new();
    match predicate {
        PlayerRelativePredicate::State {
            proposition,
            negated,
        } => {
            let (operator, value) = threshold_comparison(proposition.threshold);
            let fact = compare(
                operator.ir_operator(),
                lower_player_measure(&proposition.measure, population_member()),
                integer(value),
            );
            fields.insert("where".to_string(), if *negated { not(fact) } else { fact });
        }
        // CR 119.3, 120.3, 508.1: an event of this turn whose player is the member.
        PlayerRelativePredicate::History(history) => {
            let events = match history {
                MemberHistory::LostLife => {
                    json!({"kind": "lifeLostThisTurn", "player": population_member()})
                }
                MemberHistory::DealtDamage {
                    combat_only,
                    by_source,
                } => {
                    let mut events = json!({
                        "kind": "countEventsThisTurn",
                        "event": "damageDealt",
                        "player": population_member(),
                    });
                    if *combat_only {
                        events["detail"] = json!({ "combat": true });
                    }
                    if *by_source {
                        events["damageSource"] = self_ref();
                    }
                    events
                }
                // CR 508.1: the active player declares each attacker; the
                // record's player is the attacking player.
                MemberHistory::Attacked => json!({
                    "kind": "countEventsThisTurn",
                    "event": "attackerDeclared",
                    "player": population_member(),
                }),
            };
            fields.insert("where".to_string(), compare(">=", events, integer(1)));
        }
        // CR 102.1: the member's measure against the controller's.
        PlayerRelativePredicate::ComparedWithController(comparison) => {
            fields.insert(
                "comparedWithController".to_string(),
                json!({
                    "operator": comparison.operator.ir_operator(),
                    "value": lower_player_measure(&comparison.measure, population_member()),
                    "margin": comparison.margin,
                }),
            );
        }
        // CR 506.2, 508.1b: the member is the reference player of the
        // restriction's evaluation, so the shared combat fact reads whether
        // a creature attacks the member in the current combat.
        PlayerRelativePredicate::BeingAttacked => {
            fields.insert(
                "where".to_string(),
                json!({ "kind": "controllerIsBeingAttacked" }),
            );
        }
        PlayerRelativePredicate::Performance { .. }
        | PlayerRelativePredicate::ActionResult(_)
        | PlayerRelativePredicate::Superlative { .. } => {
            return Err("a predicate about the member alone");
        }
    }
    Ok(fields)
}

/// The member of a filtered population inside its predicate: the shared
/// `quantifiedPlayer` reference the runtime binds to each member in turn
/// (as in `playerQuantifier`, CR 102.1-102.3).
fn population_member() -> Value {
    json!({"kind": "quantifiedPlayer"})
}

/// `filterPlayers`: the members of a population that are not the excluded
/// player and satisfy the relative predicate, read when the action begins.
/// `except` is the lowered excluded player, resolved by the caller from
/// its own bindings.
pub(in crate::oracle::canonical) fn lower_player_population_query(
    query: &PlayerPopulationQueryNode,
    except: Option<Value>,
) -> Result<Value, &'static str> {
    if query.except.is_some() != except.is_some() {
        return Err("the lowered player excluded from the population");
    }
    // CR 102.3: `each other player` is every player but the controller.
    let players = if query.excluding_controller {
        json!({"kind": "playersExcept", "player": controller()})
    } else {
        lower_player_set_reference(query.players)
    };
    let mut lowered = json!({"kind": "filterPlayers", "players": players});
    if let Some(except) = except {
        lowered["except"] = except;
    }
    match &query.predicate {
        None => {}
        // A predicate about the member alone: the shared member restriction.
        Some(
            predicate @ (PlayerRelativePredicate::State { .. }
            | PlayerRelativePredicate::History(_)
            | PlayerRelativePredicate::ComparedWithController(_)
            | PlayerRelativePredicate::BeingAttacked),
        ) => {
            for (field, value) in lower_player_member_restriction(predicate)? {
                lowered[field.as_str()] = value;
            }
        }
        // The members' performance of an earlier action is recorded by that
        // action's own player loop; only the performer lowering that marks
        // the loop (`lower_performance_population`) reads it.
        Some(
            PlayerRelativePredicate::Performance { .. } | PlayerRelativePredicate::ActionResult(_),
        ) => {
            return Err(
                "the recorded performance of the preceding population action, read by the performer lowering",
            );
        }
        Some(PlayerRelativePredicate::Superlative { measure, extremum }) => {
            if query.players != PlayerSetReferenceNode::EachPlayer
                || query.excluding_controller
                || query.except.is_some()
            {
                return Err("a superlative over every player of the game");
            }
            lowered["superlative"] = json!({
                "extremum": match extremum {
                    PlayerExtremum::Greatest => "greatest",
                    PlayerExtremum::Least => "least",
                },
                "value": lower_player_measure(measure, population_member()),
            });
            // `the player with the most life`: only a sole holder.
            if query.unique {
                lowered["superlative"]["unique"] = json!(true);
            }
        }
    }
    if query.unique && lowered.get("superlative").is_none() {
        return Err("a superlative that singles out one player");
    }
    Ok(lowered)
}

/// The player the ability's source stored as it entered (CR 614.12). The
/// decision id is symbolic until card composition binds it to the entry
/// choice of the same face (`entry_choice_binding.rs`).
pub(in crate::oracle::canonical) fn stored_player() -> Value {
    json!({
        "kind": "storedPlayer",
        "decisionId": crate::oracle::contextual_binding::ENTRY_PLAYER_REFERENCE,
    })
}

/// `enchanted player` / `enchanted opponent` (CR 303.4): the player the
/// source Aura is attached to.
pub(in crate::oracle::canonical) fn enchanted_player() -> Value {
    json!({ "kind": "enchantedPlayer", "attachment": self_ref() })
}

/// The runtime player an object relation names, for the lowered `object`:
/// its controller, its owner (CR 108.3, 109.4), or the player the ability's
/// source stored as it entered.
pub(in crate::oracle::canonical) fn object_player_value(
    relation: ObjectPlayerRelation,
    object: Value,
) -> Value {
    match relation {
        ObjectPlayerRelation::Controller => json!({ "kind": "controllerOf", "object": object }),
        ObjectPlayerRelation::Owner => json!({ "kind": "ownerOf", "object": object }),
        ObjectPlayerRelation::StoredChoice => stored_player(),
    }
}

/// The holder a related zone holder names (`that player's hand`, `their
/// graveyard`, `its controller's hand`, `target opponent's hand`), written
/// as the query lowerings write a related player: the controller or owner
/// of a declared target is a symbolic declared-target anchor the program
/// lowering resolves (`resolve_relation_target_anchors`), and every other
/// player is the shared related-player value (`lower_related_player`: a
/// bound-player anchor, an embedded declared player target, the acting
/// player's placeholder, or a context-free reference). A placeholder no
/// enclosing pass resolves stays in the rule, which the engine refuses.
pub(in crate::oracle::canonical) fn lower_zone_holder_player(player: RelatedPlayer) -> Value {
    match player {
        RelatedPlayer::Bound(BoundPlayerReference::ObjectRelation {
            relation,
            object: PermanentEffectReference::Target(binding),
        }) => object_player_value(
            relation,
            json!({
                "kind": DECLARED_TARGET_ANCHOR,
                "effectIndex": binding.effect_index,
                "slotIndex": binding.slot_index,
            }),
        ),
        other => lower_related_player(other),
    }
}

/// `the player to your left|right` of the ability's controller (CR 101.4).
pub(in crate::oracle::canonical) fn lower_seat_neighbor(direction: SeatDirection) -> Value {
    json!({
        "kind": "seatNeighbor",
        "player": controller(),
        "direction": match direction {
            SeatDirection::Left => "left",
            SeatDirection::Right => "right",
        },
    })
}

/// The binding a population's member takes when an operand of an action on
/// each member names that member (`actingPlayer`).
const ACTING_PLAYER_BINDING: &str = "actingPlayer";

/// The player slot of a primitive whose operands may name its acting player:
/// the player who gains, loses or sets life, draws, mills, discards or gets
/// counters, and the recipient a damage primitive is dealt to.
fn acting_player_slot(kind: &str) -> Option<&'static str> {
    match kind {
        "gainLife" | "loseLife" | "setLifeTotal" | "drawCards" | "mill" | "discardCards"
        | "addPlayerCounters" => Some("player"),
        // The player choosing what it sacrifices (`that player sacrifices
        // half the creatures they control`): the count reads its own
        // permanents.
        "chooseCards" => Some("player"),
        "dealDamage" => Some("recipient"),
        _ => None,
    }
}

fn contains_pending_acting_player(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.get("kind").and_then(Value::as_str) == Some(ACTING_PLAYER)
                || map.values().any(contains_pending_acting_player)
        }
        Value::Array(items) => items.iter().any(contains_pending_acting_player),
        _ => false,
    }
}

/// A player reference that names several players: the action is performed
/// for each of them in turn.
fn names_player_population(reference: &Value) -> bool {
    matches!(
        reference.get("kind").and_then(Value::as_str),
        Some("eachPlayer" | "opponentsOf" | "playersExcept" | "filterPlayers")
    )
}

/// Substitutes the acting player of every primitive whose operands name it
/// (`BoundPlayerReference::ActingPlayer`, the distributive `they` / `that
/// player`): the primitive's own player slot when it names one player, and,
/// when it names a population, the member of a player loop that performs
/// the primitive once per member in turn order (CR 101.4, 608.2c), so each
/// member's operand reads that member (`each player loses 1 life for each
/// creature they control`, `deals damage to each player equal to the number
/// of lands they control`). Nested primitives bind first; a placeholder no
/// enclosing primitive binds stays in the rule and the runtime refuses it.
///
/// A wrapped primitive that records a result (`bind`) records it in each
/// member's own scope, which the loop drops (CR 608.2c). A later integer
/// reader outside the loop (`You gain life equal to the life lost this
/// way`) reads the total over all members: the loop records each member's
/// value (`recordMemberValues`) and the reader becomes their sum
/// (`totalRecordedMemberValue`). Any other outside reader of that result
/// has no member total, so the primitive is left unwrapped: its pending
/// acting player stays explicit and the runtime refuses the rule.
pub(in crate::oracle::canonical) fn bind_pending_acting_players(value: &mut Value) {
    let mut wrapped = Vec::new();
    wrap_pending_acting_players(value, &mut wrapped);
    for (binding, original) in wrapped {
        hoist_member_result(value, &binding, original);
    }
}

/// The member total a reader outside the loop reads in place of `binding`.
fn member_total_record(binding: &str) -> String {
    format!("{binding}:memberTotal")
}

/// The loop that wraps the primitive recording `binding`.
fn is_member_loop_of(value: &Value, binding: &str) -> bool {
    value.get("kind").and_then(Value::as_str) == Some("forEachPlayer")
        && value.get("bind").and_then(Value::as_str) == Some(ACTING_PLAYER_BINDING)
        && value["effects"].as_array().is_some_and(|effects| {
            effects.len() == 1 && effects[0].get("bind").and_then(Value::as_str) == Some(binding)
        })
}

/// Whether a reader outside the member loop names `binding`: `(integer
/// readers, other readers)`.
fn outside_readers(value: &Value, binding: &str) -> (usize, usize) {
    match value {
        _ if is_member_loop_of(value, binding) => (0, 0),
        Value::Object(map) => {
            if map.get("kind").and_then(Value::as_str) == Some("boundValue")
                && map.get("id").and_then(Value::as_str) == Some(binding)
            {
                return (1, 0);
            }
            map.iter().fold((0, 0), |(integers, others), (key, child)| {
                if key != "bind" && child.as_str() == Some(binding) {
                    return (integers, others + 1);
                }
                let (child_integers, child_others) = outside_readers(child, binding);
                (integers + child_integers, others + child_others)
            })
        }
        Value::Array(items) => items.iter().fold((0, 0), |(integers, others), child| {
            let (child_integers, child_others) = outside_readers(child, binding);
            (integers + child_integers, others + child_others)
        }),
        _ => (0, 0),
    }
}

/// Rewrites the outside integer readers of `binding` into the member total,
/// records it on the member loop, or restores the unwrapped `original`.
fn hoist_member_result(value: &mut Value, binding: &str, original: Value) {
    let (integers, others) = outside_readers(value, binding);
    if integers == 0 && others == 0 {
        return;
    }
    let record = member_total_record(binding);
    let total = json!({ "kind": "totalRecordedMemberValue", "record": record });
    fn rewrite(
        value: &mut Value,
        binding: &str,
        record: &str,
        total: &Value,
        original: &mut Option<Value>,
    ) {
        if is_member_loop_of(value, binding) {
            match original.take() {
                Some(original) => *value = original,
                None => {
                    let entry = json!({
                        "as": record,
                        "value": { "kind": "boundValue", "id": binding },
                    });
                    match value
                        .get_mut("recordMemberValues")
                        .and_then(Value::as_array_mut)
                    {
                        Some(records) => records.push(entry),
                        None => value["recordMemberValues"] = json!([entry]),
                    }
                }
            }
            return;
        }
        match value {
            Value::Object(map) => {
                if original.is_none()
                    && map.get("kind").and_then(Value::as_str) == Some("boundValue")
                    && map.get("id").and_then(Value::as_str) == Some(binding)
                {
                    *value = total.clone();
                    return;
                }
                for child in map.values_mut() {
                    rewrite(child, binding, record, total, original);
                }
            }
            Value::Array(items) => {
                for child in items.iter_mut() {
                    rewrite(child, binding, record, total, original);
                }
            }
            _ => {}
        }
    }
    let mut original = (others > 0).then_some(original);
    rewrite(value, binding, &record, &total, &mut original);
}

fn wrap_pending_acting_players(value: &mut Value, wrapped: &mut Vec<(String, Value)>) {
    match value {
        Value::Array(items) => {
            for item in items.iter_mut() {
                wrap_pending_acting_players(item, wrapped);
            }
            return;
        }
        Value::Object(map) => {
            for child in map.values_mut() {
                wrap_pending_acting_players(child, wrapped);
            }
        }
        _ => return,
    }
    let Some(slot) = value
        .get("kind")
        .and_then(Value::as_str)
        .and_then(acting_player_slot)
    else {
        return;
    };
    if !contains_pending_acting_player(value) {
        return;
    }
    let player = value.get(slot).cloned().unwrap_or(Value::Null);
    if player.is_null() || contains_pending_acting_player(&player) {
        return;
    }
    if names_player_population(&player) {
        // A choice is one half of a paired selection: wrapping it alone in
        // a per-player loop would separate it from the action that reads
        // its result, so the pending player stays explicit.
        if value.get("kind").and_then(Value::as_str) == Some("chooseCards") {
            return;
        }
        let member = json!({"kind": "boundValue", "id": ACTING_PLAYER_BINDING});
        if let Some(binding) = value.get("bind").and_then(Value::as_str) {
            wrapped.push((binding.to_owned(), value.clone()));
        }
        let mut body = value.take();
        body[slot] = member.clone();
        bind_acting_player(&mut body, &member);
        *value = json!({
            "kind": "forEachPlayer",
            "players": player,
            "bind": ACTING_PLAYER_BINDING,
            "effects": [body],
        });
    } else {
        bind_acting_player(value, &player);
    }
}
