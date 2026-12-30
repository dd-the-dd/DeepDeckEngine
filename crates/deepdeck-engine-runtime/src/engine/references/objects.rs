//! Runtime object bindings and object-reference resolution.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn materialize_runtime_object_bindings(
        &self,
        value: &Value,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Value {
        if value_kind(value) == Some("boundObjects")
            && let Some(binding_id) = value["binding"].as_str()
            && matches!(bindings.get(binding_id), Some(RuntimeBinding::Objects(_)))
        {
            return json!({ "kind": "decisionResult", "decisionId": binding_id });
        }
        match value {
            Value::Array(values) => Value::Array(
                values
                    .iter()
                    .map(|nested| self.materialize_runtime_object_bindings(nested, bindings))
                    .collect(),
            ),
            Value::Object(object) => Value::Object(
                object
                    .iter()
                    .map(|(key, nested)| {
                        (
                            key.clone(),
                            self.materialize_runtime_object_bindings(nested, bindings),
                        )
                    })
                    .collect(),
            ),
            _ => value.clone(),
        }
    }

    pub(in crate::engine) fn materialize_runtime_target_bindings(
        &self,
        value: &Value,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Value {
        if value_kind(value) == Some("boundValue")
            && let Some(binding_id) = value["id"].as_str()
            && matches!(bindings.get(binding_id), Some(RuntimeBinding::Target(_)))
        {
            return json!({ "kind": "chosenTarget", "id": binding_id });
        }
        match value {
            Value::Array(values) => Value::Array(
                values
                    .iter()
                    .map(|nested| self.materialize_runtime_target_bindings(nested, bindings))
                    .collect(),
            ),
            Value::Object(object) => Value::Object(
                object
                    .iter()
                    .map(|(key, nested)| {
                        (
                            key.clone(),
                            self.materialize_runtime_target_bindings(nested, bindings),
                        )
                    })
                    .collect(),
            ),
            _ => value.clone(),
        }
    }

    pub(in crate::engine) fn resolve_object_ids(
        &self,
        expression: &Value,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<Vec<String>> {
        match value_kind(expression) {
            Some("boundObjects") => expression["binding"]
                .as_str()
                .and_then(|id| bindings.get(id))
                .and_then(|binding| match binding {
                    RuntimeBinding::Objects(objects) => Some(objects.clone()),
                    _ => None,
                }),
            Some("decisionResult") => expression["decisionId"]
                .as_str()
                .and_then(|id| decisions.get(id))
                .and_then(Value::as_array)
                .map(|values| {
                    values
                        .iter()
                        .filter_map(Value::as_str)
                        .map(ToOwned::to_owned)
                        .collect()
                }),
            Some("setDifference") => {
                let left = self.resolve_object_ids(&expression["left"], bindings, decisions)?;
                let right = self
                    .resolve_object_ids(&expression["right"], bindings, decisions)?
                    .into_iter()
                    .collect::<BTreeSet<_>>();
                Some(
                    left.into_iter()
                        .filter(|object| !right.contains(object))
                        .collect(),
                )
            }
            Some("filterObjects") => {
                let mut objects =
                    self.resolve_object_ids(&expression["objects"], bindings, decisions)?;
                objects.retain(|instance_id| {
                    self.card_outside_battlefield(instance_id)
                        .or_else(|| {
                            self.permanent_position(instance_id).map(
                                |(player_index, card_index)| {
                                    &self.state.players[player_index].battlefield[card_index]
                                },
                            )
                        })
                        .is_some_and(|card| {
                            matches_card_filter(&card.definition, &expression["where"])
                        })
                });
                Some(objects)
            }
            _ => None,
        }
    }

    pub(in crate::engine) fn runtime_card_filter_matches(
        &self,
        card: &CardDefinition,
        filter: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        self.runtime_object_filter_matches(
            runtime_object_filter::ObjectFilterView::Definition(
                object_predicate::DefinitionView::new(card),
            ),
            filter,
            stack_object,
            bindings,
            decisions,
        )
    }

    /// Historical Option adapter. Checked consumers preserve query errors.
    pub(in crate::engine) fn resolve_runtime_object_ids(
        &self,
        expression: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<Vec<String>> {
        self.resolve_runtime_object_ids_checked(expression, stack_object, bindings, decisions)
            .ok()
    }

    pub(in crate::engine) fn resolve_runtime_object_ids_atom(
        &self,
        expression: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<Vec<String>> {
        match value_kind(expression) {
            Some("opponentsOf") => {
                let player_id =
                    self.resolve_player(&expression["player"], stack_object, bindings)?;
                Some(
                    self.state
                        .players
                        .iter()
                        .filter(|player| !player.has_lost && player.id != player_id)
                        .map(|player| player.id.clone())
                        .collect(),
                )
            }
            Some("self" | "abilitySource") => Some(vec![stack_object.card.instance_id.clone()]),
            // The top N cards of a library or of each library of a player
            // population, top first (CR 401.2): `card_selection`.
            Some("libraryTopCards") => {
                self.library_top_card_ids(expression, stack_object, bindings, decisions)
            }
            Some("graveyardEndCards") => {
                self.graveyard_end_card_ids(expression, stack_object, bindings, decisions)
            }
            // Every card of a library but those at one end (CR 401.2).
            Some("libraryCardsExceptEnd") => {
                self.library_cards_except_end_ids(expression, stack_object, bindings, decisions)
            }
            Some("attachedObject") if value_kind(&expression["attachment"]) == Some("self") => {
                stack_object
                    .card
                    .attached_to
                    .as_ref()
                    .map(|instance_id| vec![instance_id.clone()])
            }
            Some("chosenTargets" | "chosenObjects") => {
                let decision_id = expression["id"].as_str()?;
                Some(
                    stack_object
                        .targets
                        .iter()
                        .filter(|(target_id, _)| {
                            target_id.as_str() == decision_id
                                || target_id.starts_with(&format!("{decision_id}:"))
                        })
                        .filter_map(|(_, target)| match target {
                            TargetRef::Permanent { instance_id }
                            | TargetRef::Card { instance_id } => Some(instance_id.clone()),
                            TargetRef::StackObject { stack_id } => Some(stack_id.clone()),
                            TargetRef::Player { .. } => None,
                        })
                        .collect(),
                )
            }
            Some("cardsDrawnThisTurn") => {
                let player_id =
                    self.resolve_player(&expression["player"], stack_object, bindings)?;
                let zone_player_id =
                    self.resolve_player(&expression["zone"]["player"], stack_object, bindings)?;
                if player_id != zone_player_id || value_kind(&expression["zone"]) != Some("hand") {
                    return None;
                }
                let player_index = self.player_index(&player_id).ok()?;
                let cards_in_hand = self.state.players[player_index]
                    .hand
                    .iter()
                    .map(|card| card.instance_id.as_str())
                    .collect::<BTreeSet<_>>();
                let mut drawn = Vec::new();
                for instance_id in self
                    .state
                    .events
                    .iter()
                    .filter(|event| {
                        event.turn_number == self.state.turn_number
                            && event.kind == "cardDrawn"
                            && event.player_id.as_deref() == Some(player_id.as_str())
                    })
                    .filter_map(|event| event.card_instance_id.as_ref())
                {
                    if cards_in_hand.contains(instance_id.as_str()) && !drawn.contains(instance_id)
                    {
                        drawn.push(instance_id.clone());
                    }
                }
                Some(drawn)
            }
            Some("triggeringCard") => Some(self.event_card_ids(stack_object)),
            Some("referencedObject") => {
                self.referenced_object_ids(expression, stack_object, bindings, decisions)
            }
            Some("cardsExiledWithSource") => Some(
                self.state
                    .rule_modifiers
                    .iter()
                    .filter(|modifier| {
                        value_kind(modifier) == Some("exiledWithSource")
                            && modifier["sourceCardInstanceId"].as_str()
                                == Some(stack_object.card.instance_id.as_str())
                    })
                    .filter_map(|modifier| modifier["cardInstanceId"].as_str())
                    // A card's exile zone is its owner's (CR 400.3).
                    .filter(|instance_id| {
                        self.card_zone_owner_id(instance_id, "exile")
                            .is_some_and(|owner| {
                                expression.get("owner").is_none()
                                    || owner == stack_object.controller
                            })
                    })
                    .map(ToOwned::to_owned)
                    .collect(),
            ),
            _ => None,
        }
    }
}

/// The decision key of the departed event object's name as it last existed
/// on the battlefield (CR 603.10a, 608.2h): the zone-change records that
/// move a permanent off the battlefield write it with the rest of its last
/// known information.
pub(in crate::engine) const EVENT_OBJECT_LAST_KNOWN_NAME: &str = "triggeringPermanentName";

/// The trigger decision that records every object a batch event matched,
/// in event order (`Whenever one or more creatures attack, ... those
/// creatures`, CR 603.2c): the attack batches and the tapped-permanent
/// batch write it, and a lowered `decisionResult` of the same id reads it
/// back as the object set. The parser's registry names it
/// `EVENT_OBJECT_SET_DECISION` too (`binding_environment.rs`).
pub(in crate::engine) const EVENT_OBJECT_SET_DECISION: &str = "triggeringPermanentIds";

impl GameEngine {
    /// The last known value set of one characteristic of the triggering
    /// event's object once it is no longer the incarnation the event saw
    /// (`a card with the same name as that creature` after `a creature
    /// dies`, CR 400.7, 608.2h): read only from what the event's record
    /// captured, never from the card the object became. `None` when the
    /// record holds no value for that characteristic; the caller keeps its
    /// own diagnostic then.
    pub(in crate::engine) fn event_object_last_known_values(
        &self,
        stack_object: &StackObject,
        characteristic: &str,
    ) -> Option<Vec<String>> {
        let decisions = &stack_object.decisions;
        match characteristic {
            // CR 201.2: each name of a split object is one of its names.
            "name" => decisions
                .get(EVENT_OBJECT_LAST_KNOWN_NAME)
                .and_then(Value::as_str)
                .map(|name| {
                    name.split(" // ")
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(ToOwned::to_owned)
                        .collect()
                }),
            "manaValue" => decisions
                .get("triggeringPermanentManaValue")
                .and_then(Value::as_i64)
                .map(|value| vec![value.to_string()]),
            _ => None,
        }
    }
}
