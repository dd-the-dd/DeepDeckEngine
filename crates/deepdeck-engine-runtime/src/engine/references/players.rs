//! Resolving target and player references.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn resolve_target(
        &self,
        reference: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Option<TargetRef> {
        match value_kind(reference) {
            Some("attackedRecipientOf") => {
                self.resolve_attacked_recipient(reference, stack_object, bindings)
            }
            Some("boundObject" | "singleBoundObject") => reference["binding"]
                .as_str()
                .and_then(|id| match bindings.get(id) {
                    Some(RuntimeBinding::Objects(objects)) => objects.first().cloned(),
                    Some(_) => None,
                    // A delayed trigger finds the object it captured when it
                    // was created, only while it is that object (CR 603.7c,
                    // 400.7); no other resolution reads its decisions.
                    None => self.captured_bound_object(stack_object, id),
                })
                .map(|instance_id| {
                    if self.permanent_position(&instance_id).is_some() {
                        TargetRef::Permanent {
                            instance_id: instance_id.clone(),
                        }
                    } else {
                        TargetRef::Card {
                            instance_id: instance_id.clone(),
                        }
                    }
                }),
            Some("chosenTarget" | "chosenObject") => reference["id"]
                .as_str()
                .and_then(|id| stack_object.targets.get(id))
                .cloned(),
            Some("boundValue") => reference["id"]
                .as_str()
                .and_then(|id| bindings.get(id))
                .and_then(|binding| match binding {
                    RuntimeBinding::Target(target) => Some(target.clone()),
                    RuntimeBinding::Player(player_id) => Some(TargetRef::Player {
                        player_id: player_id.clone(),
                    }),
                    RuntimeBinding::Integer(_) | RuntimeBinding::Objects(_) => None,
                }),
            // The record's permanent, while it is the incarnation the event
            // saw (CR 400.7).
            Some("triggeringPermanent") => self.event_object_target(stack_object),
            Some("blockingPermanent") => stack_object
                .decisions
                .get("blockingPermanentId")
                .and_then(Value::as_str)
                .map(|instance_id| TargetRef::Permanent {
                    instance_id: instance_id.to_string(),
                }),
            // The other combatant of the triggering block record, while it is
            // still the same object (CR 400.7).
            Some("combatCounterpart") => self.combat_counterpart_target(stack_object),
            // The entering permanent, while it is the incarnation the entry
            // event observed (CR 400.7).
            Some("observedEventObject") => self
                .resolve_observed_event_permanent(reference, stack_object)
                .ok()
                .flatten()
                .map(|instance_id| TargetRef::Permanent { instance_id }),
            // The permanent that granted this ability, while it is the same
            // object on the battlefield (CR 113.2c, 400.7).
            Some(crate::engine::granting_source::GRANTING_SOURCE) => {
                self.granting_source_target(stack_object)
            }
            Some("triggeringStackObject") => stack_object
                .decisions
                .get("triggeringStackId")
                .and_then(Value::as_str)
                .map(|stack_id| TargetRef::StackObject {
                    stack_id: stack_id.to_string(),
                }),
            Some("attachedPermanent") if value_kind(&reference["attachment"]) == Some("self") => {
                stack_object
                    .card
                    .attached_to
                    .as_ref()
                    .map(|instance_id| TargetRef::Permanent {
                        instance_id: instance_id.clone(),
                    })
            }
            // The permanent an ability of this source linked to it (CR 607.2a).
            Some("linkedObject") if value_kind(&reference["source"]) == Some("self") => {
                self.linked_object_target(&stack_object.card.instance_id)
            }
            Some("cardExiledWithSource") => self
                .state
                .rule_modifiers
                .iter()
                .find(|modifier| {
                    value_kind(modifier) == Some("exiledWithSource")
                        && modifier["sourceCardInstanceId"].as_str()
                            == Some(stack_object.card.instance_id.as_str())
                })
                .and_then(|modifier| modifier["cardInstanceId"].as_str())
                .map(|instance_id| TargetRef::Card {
                    instance_id: instance_id.to_string(),
                }),
            _ => None,
        }
    }

    pub(in crate::engine) fn event_player_reference_matches(
        &self,
        reference: &Value,
        source: &CardInstance,
        player_id: &str,
    ) -> bool {
        match value_kind(reference) {
            Some("abilityController") => source.controller == player_id,
            Some("controllerOf")
                if matches!(
                    value_kind(&reference["object"]),
                    Some("self" | "abilitySource")
                ) =>
            {
                source.controller == player_id
            }
            Some("opponentsOf") => {
                !self.event_player_reference_matches(&reference["player"], source, player_id)
            }
            Some("eachPlayer") => true,
            // CR 614.12: the stored player; an unbound reference is no one.
            Some("storedPlayer") => reference["playerId"].as_str() == Some(player_id),
            Some("enchantedPlayer") => source.attached_to.as_deref() == Some(player_id),
            Some("controllerOfAttachedPermanent") => source
                .attached_to
                .as_deref()
                .and_then(|instance_id| self.permanent_position(instance_id))
                .is_some_and(|(player_index, card_index)| {
                    self.state.players[player_index].battlefield[card_index].controller == player_id
                }),
            _ => false,
        }
    }

    pub(in crate::engine) fn resolve_player(
        &self,
        reference: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Option<String> {
        match value_kind(reference) {
            Some("storedPlayer") => reference["playerId"].as_str().map(str::to_string),
            // CR 303.4: the player the source Aura is attached to, or was
            // as it last existed on the battlefield (CR 113.7a).
            Some("enchantedPlayer") => stack_object
                .card
                .attached_to
                .clone()
                .filter(|host| self.player_index(host).is_ok()),
            Some("controllerOfObject") => {
                self.resolved_object_controller(&reference["object"], stack_object, bindings)
            }
            Some("abilityController") => Some(stack_object.controller.clone()),
            Some("controllerOf") => {
                if matches!(
                    value_kind(&reference["object"]),
                    Some("self" | "abilitySource")
                ) {
                    return Some(stack_object.controller.clone());
                }
                // The one controller of a declared target set
                // (`controlled by the same player`, CR 108.4).
                if value_kind(&reference["object"]) == Some("chosenTargets") {
                    return self.declared_set_controller(
                        reference["object"]["id"].as_str()?,
                        stack_object,
                    );
                }
                if matches!(
                    value_kind(&reference["object"]),
                    Some("triggeringPermanent" | "observedEventObject")
                ) {
                    return self.event_object_player(
                        object_relation_lki::ObjectPlayerRelation::Controller,
                        &reference["object"],
                        stack_object,
                    );
                }
                // The spell the cast record binds: its controller while it is
                // on the stack, else its caster (CR 110.2).
                if value_kind(&reference["object"]) == Some("triggeringStackObject")
                    && self
                        .resolve_target(&reference["object"], stack_object, bindings)
                        .is_some_and(|target| match target {
                            TargetRef::StackObject { stack_id } => {
                                !self.state.stack.iter().any(|object| object.id == stack_id)
                            }
                            _ => false,
                        })
                {
                    return stack_object
                        .decisions
                        .get("triggeringPlayerId")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
                let departed = || {
                    self.departed_target_player(
                        object_relation_lki::ObjectPlayerRelation::Controller,
                        &reference["object"],
                        stack_object,
                    )
                };
                match self.resolve_target(&reference["object"], stack_object, bindings)? {
                    TargetRef::Player { player_id } => Some(player_id),
                    TargetRef::Permanent { instance_id } => departed()
                        .or_else(|| {
                            let (player_index, card_index) =
                                self.permanent_position(&instance_id)?;
                            Some(
                                self.state.players[player_index].battlefield[card_index]
                                    .controller
                                    .clone(),
                            )
                        })
                        .or_else(|| {
                            self.departed_permanent_player(
                                object_relation_lki::ObjectPlayerRelation::Controller,
                                &instance_id,
                            )
                        }),
                    TargetRef::Card { instance_id } => self
                        .card_outside_battlefield(&instance_id)
                        .map(|card| card.owner.clone()),
                    TargetRef::StackObject { stack_id } => self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| object.controller.clone())
                        .or_else(departed),
                }
            }
            Some("ownerOf") => {
                if matches!(
                    value_kind(&reference["object"]),
                    Some("self" | "abilitySource")
                ) {
                    return Some(stack_object.card.owner.clone());
                }
                if matches!(
                    value_kind(&reference["object"]),
                    Some("triggeringPermanent" | "observedEventObject")
                ) {
                    return self.event_object_player(
                        object_relation_lki::ObjectPlayerRelation::Owner,
                        &reference["object"],
                        stack_object,
                    );
                }
                let departed = || {
                    self.departed_target_player(
                        object_relation_lki::ObjectPlayerRelation::Owner,
                        &reference["object"],
                        stack_object,
                    )
                };
                match self.resolve_target(&reference["object"], stack_object, bindings)? {
                    TargetRef::Player { player_id } => Some(player_id),
                    TargetRef::Permanent { instance_id } => departed()
                        .or_else(|| {
                            let (player_index, card_index) =
                                self.permanent_position(&instance_id)?;
                            Some(
                                self.state.players[player_index].battlefield[card_index]
                                    .owner
                                    .clone(),
                            )
                        })
                        .or_else(|| {
                            self.departed_permanent_player(
                                object_relation_lki::ObjectPlayerRelation::Owner,
                                &instance_id,
                            )
                        }),
                    TargetRef::Card { instance_id } => self
                        .card_outside_battlefield(&instance_id)
                        .map(|card| card.owner.clone()),
                    TargetRef::StackObject { stack_id } => self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| object.card.owner.clone())
                        .or_else(departed),
                }
            }
            Some("chosenTarget" | "chosenObject") => {
                match self.resolve_target(reference, stack_object, bindings)? {
                    TargetRef::Player { player_id } => Some(player_id),
                    TargetRef::Permanent { instance_id } => {
                        let (player_index, card_index) = self.permanent_position(&instance_id)?;
                        Some(
                            self.state.players[player_index].battlefield[card_index]
                                .controller
                                .clone(),
                        )
                    }
                    TargetRef::Card { instance_id } => self
                        .card_outside_battlefield(&instance_id)
                        .map(|card| card.owner.clone()),
                    TargetRef::StackObject { stack_id } => self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| object.controller.clone()),
                }
            }
            Some("boundValue") => reference["id"].as_str().and_then(|id| {
                bindings
                    .get(id)
                    .and_then(|binding| match binding {
                        RuntimeBinding::Player(player_id) => Some(player_id.clone()),
                        RuntimeBinding::Target(TargetRef::Player { player_id }) => {
                            Some(player_id.clone())
                        }
                        RuntimeBinding::Target(TargetRef::Permanent { instance_id }) => {
                            let (player_index, card_index) =
                                self.permanent_position(instance_id)?;
                            Some(
                                self.state.players[player_index].battlefield[card_index]
                                    .controller
                                    .clone(),
                            )
                        }
                        RuntimeBinding::Target(TargetRef::Card { instance_id }) => self
                            .card_outside_battlefield(instance_id)
                            .map(|card| card.owner.clone()),
                        RuntimeBinding::Target(TargetRef::StackObject { stack_id }) => self
                            .state
                            .stack
                            .iter()
                            .find(|object| object.id == *stack_id)
                            .map(|object| object.controller.clone()),
                        RuntimeBinding::Integer(_) | RuntimeBinding::Objects(_) => None,
                    })
                    .or_else(|| {
                        stack_object
                            .decisions
                            .get(id)
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned)
                    })
            }),
            Some("triggeringPlayer") => stack_object
                .decisions
                .get("triggeringPlayerId")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
            // `that source's controller` (CR 120.1, 608.2h): the controller
            // the damage record kept for its source as it dealt the damage.
            Some("damageSourceController") => stack_object
                .decisions
                .get(super::super::damage_events::DAMAGE_SOURCE_CONTROLLER)
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
            // The player whose turn it is (CR 102.1); in combat, the
            // attacking player (CR 506.2).
            Some("activePlayer") => self
                .state
                .players
                .get(self.state.active_player)
                .map(|player| player.id.clone()),
            Some("seatNeighbor") => self.seat_neighbor(reference, stack_object, bindings),
            Some("controllerOfAttachedPermanent") => stack_object
                .card
                .attached_to
                .as_deref()
                .and_then(|instance_id| self.permanent_position(instance_id))
                .map(|(player_index, card_index)| {
                    self.state.players[player_index].battlefield[card_index]
                        .controller
                        .clone()
                }),
            _ => None,
        }
    }

    pub(in crate::engine) fn materialize_attack_defender_predicate(
        &self,
        predicate: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Option<Value> {
        match value_kind(predicate) {
            Some("player") => Some(json!({
                "kind": "player",
                "playerId": self.resolve_player(&predicate["player"], stack_object, bindings)?,
            })),
            Some("permanent") => Some(json!({
                "kind": "permanent",
                "controllerId": self.resolve_player(
                    &predicate["controller"],
                    stack_object,
                    bindings,
                )?,
                "where": predicate["where"].clone(),
            })),
            Some("union") => Some(json!({
                "kind": "union",
                "operands": predicate["operands"]
                    .as_array()?
                    .iter()
                    .map(|operand| {
                        self.materialize_attack_defender_predicate(
                            operand,
                            stack_object,
                            bindings,
                        )
                    })
                    .collect::<Option<Vec<_>>>()?,
            })),
            _ => None,
        }
    }

    pub(in crate::engine) fn resolve_players(
        &self,
        reference: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Vec<String> {
        match value_kind(reference) {
            Some("eachPlayer" | "randomPlayer") => self
                .state
                .players
                .iter()
                .filter(|player| !player.has_lost)
                .map(|player| player.id.clone())
                .collect(),
            // `players except X` is the same complement as `opponents of X`
            // in the shared population grammar (player_query).
            Some("opponentsOf" | "playersExcept" | "randomOpponentOf") => {
                let Some(reference_player) =
                    self.resolve_player(&reference["player"], stack_object, bindings)
                else {
                    return Vec::new();
                };
                self.state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost && player.id != reference_player)
                    .map(|player| player.id.clone())
                    .collect()
            }
            Some("filterPlayers") => self.filtered_players(reference, stack_object, bindings),
            _ => self
                .resolve_player(reference, stack_object, bindings)
                .into_iter()
                .collect(),
        }
    }

    pub(in crate::engine) fn source_cast_x_value(
        &self,
        source_instance_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<i32> {
        decisions
            .get("xValue")
            .and_then(Value::as_i64)
            .and_then(|value| i32::try_from(value).ok())
            .or_else(|| {
                self.state
                    .rule_modifiers
                    .iter()
                    .find(|modifier| {
                        value_kind(modifier) == Some("permanentCastXValue")
                            && modifier["cardInstanceId"].as_str() == Some(source_instance_id)
                    })
                    .and_then(|modifier| modifier["value"].as_i64())
                    .and_then(|value| i32::try_from(value).ok())
            })
            .map(|value| value.max(0))
    }
}
