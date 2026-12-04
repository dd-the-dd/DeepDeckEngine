//! Attractions (CR 718): the supplementary Attraction deck, opening an
//! Attraction (CR 701.51), rolling to visit (CR 701.52, 505.5), visit
//! abilities (CR 702.159a) and claiming the prize (CR 702.159b).
//!
//! Deck construction assumptions (CR 718.2): every card of a player's deck
//! list with the Artifact type and the Attraction subtype belongs to that
//! player's Attraction deck, never to the library, and the deck is shuffled
//! before the game begins. The deck-size and English-name constraints of
//! CR 718.2a-b are deck-validation rules, not enforced here. Lit numbers
//! (CR 718.1) are a printing attribute: the deck builder attaches them as an
//! `attractionLights` rule of the card definition (`attach_attraction_lights`);
//! an Attraction without one has no lit number and is never visited. The
//! card catalog does not import lights yet. The junkyard replacement of CR 718.6 is
//! not modeled: an Attraction leaving the battlefield follows the ordinary
//! zone rules (a known gap, reported by the migration).
//!
//! IR read here:
//!
//! ```text
//! rule   {"kind":"attractionLights","lights":[1..6, ...]}
//! rule   {"kind":"attractionPrize","source":self,"effects":[...]}
//! effect {"kind":"openAttractions","player":P,"count":N}
//! effect {"kind":"rollToVisitAttractions","player":P}
//! effect {"kind":"claimAttractionPrize","attraction":self}
//! event  {"kind":"attractionVisited","attraction":self}   (visit ability)
//! event  {"kind":"attractionVisited","player":P}          (`you visit an Attraction`)
//! event  {"kind":"attractionOpened","player":P}
//! event  {"kind":"attractionsVisitRolled","player":P}
//! event  {"kind":"attractionPrizeClaimed","player":P}
//! ```

use super::*;
use deepdeck_engine_state::VariantDeck;

/// The printing's lit numbers of an Attraction card (CR 718.1).
pub(in crate::engine) const ATTRACTION_LIGHTS_RULE: &str = "attractionLights";
/// The `Prize —` paragraph of an Attraction (CR 702.159b).
pub(in crate::engine) const ATTRACTION_PRIZE_RULE: &str = "attractionPrize";

/// The faces of the die rolled to visit (CR 701.52a).
const VISIT_DIE_SIDES: i32 = 6;

/// Player-event kinds published only by this module.
const ATTRACTION_PLAYER_EVENT_KINDS: [&str; 4] = [
    "attractionOpened",
    "attractionsVisitRolled",
    "attractionVisited",
    "attractionPrizeClaimed",
];

/// CR 718.1: an Artifact card with the Attraction subtype.
pub(in crate::engine) fn is_attraction_card(definition: &CardDefinition) -> bool {
    has_card_type(definition, "Artifact") && has_card_subtype(definition, "Attraction")
}

/// The lit numbers of one Attraction definition, in printed order; `None`
/// when the definition carries no valid `attractionLights` rule.
pub(in crate::engine) fn attraction_lights(definition: &CardDefinition) -> Option<Vec<i64>> {
    let rule = definition
        .rules
        .iter()
        .find(|rule| value_kind(rule) == Some(ATTRACTION_LIGHTS_RULE))?;
    lights_rule_supported(rule).then(|| {
        rule["lights"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_i64)
            .collect()
    })
}

/// `attractionLights`: one to six distinct numbers from 1 to 6 (the column
/// of circled numbers, CR 718.1).
pub(in crate::engine) fn lights_rule_supported(rule: &Value) -> bool {
    let Some(lights) = rule["lights"].as_array() else {
        return false;
    };
    let numbers = lights.iter().filter_map(Value::as_i64).collect::<Vec<_>>();
    rule.as_object().is_some_and(|object| object.len() == 2)
        && !numbers.is_empty()
        && numbers.len() == lights.len()
        && numbers.iter().all(|light| (1..=6).contains(light))
        && numbers
            .iter()
            .enumerate()
            .all(|(index, light)| !numbers[..index].contains(light))
}

/// Attaches one printing's lit numbers to an Attraction definition (the
/// deck builder's step, CR 718.1). Refuses a non-Attraction definition or
/// an invalid light set; replaces an earlier lights rule.
pub fn attach_attraction_lights(
    definition: &mut CardDefinition,
    lights: &[i64],
) -> Result<(), EngineError> {
    if !is_attraction_card(definition) {
        return Err(EngineError::new(
            "lit numbers belong to an Attraction card (CR 718.1)",
        ));
    }
    let rule = json!({ "kind": ATTRACTION_LIGHTS_RULE, "lights": lights });
    if !lights_rule_supported(&rule) {
        return Err(EngineError::new(
            "one to six distinct lit numbers from 1 to 6 (CR 718.1)",
        ));
    }
    definition
        .rules
        .retain(|existing| value_kind(existing) != Some(ATTRACTION_LIGHTS_RULE));
    definition.rules.push(rule);
    Ok(())
}

/// The shape of a `Prize —` rule; its effects are certified by the caller
/// with the shared effect support.
pub(in crate::engine) fn prize_rule_shape_supported(rule: &Value) -> bool {
    rule.as_object().is_some_and(|object| object.len() == 3)
        && value_kind(&rule["source"]) == Some("self")
        && rule["effects"]
            .as_array()
            .is_some_and(|effects| !effects.is_empty())
}

fn is_self(reference: &Value) -> bool {
    value_kind(reference) == Some("self")
}

fn has_only_fields(value: &Value, fields: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|object| object.keys().all(|key| fields.contains(&key.as_str())))
}

/// The Attraction effect primitives; `None` for any other kind.
pub(in crate::engine) fn supports_effect(effect: &Value) -> Option<bool> {
    let fields = effect.as_object().map_or(0, serde_json::Map::len);
    Some(match value_kind(effect)? {
        "openAttractions" => {
            fields == 3
                && player_reference_supported(&effect["player"])
                && numeric_expression_supported(&effect["count"])
        }
        "rollToVisitAttractions" => fields == 2 && player_reference_supported(&effect["player"]),
        "claimAttractionPrize" => fields == 2 && is_self(&effect["attraction"]),
        _ => return None,
    })
}

/// The Attraction events; `None` for any other kind. The visit ability's
/// own event names the Attraction itself; the player events name the
/// acting player with the shared player relation.
pub(in crate::engine) fn attraction_event_supported(event: &Value) -> Option<bool> {
    let kind = value_kind(event)?;
    if !ATTRACTION_PLAYER_EVENT_KINDS.contains(&kind) {
        return None;
    }
    Some(
        if kind == "attractionVisited" && event.get("attraction").is_some() {
            has_only_fields(event, &["kind", "attraction"]) && is_self(&event["attraction"])
        } else {
            has_only_fields(event, &["kind", "player"])
                && player_action_events::event_player_reference_supported(&event["player"])
        },
    )
}

/// Whether a triggered rule is a visit ability (CR 702.159a).
fn is_visit_ability(rule: &Value) -> bool {
    triggered_event_variants(&rule["event"])
        .iter()
        .any(|event| {
            value_kind(event) == Some("attractionVisited") && is_self(&event["attraction"])
        })
}

/// The Attraction decks of the players' deck lists, each card an instance of
/// its owner with the index of its definition in the deck list.
fn attraction_decks(players: &[PlayerDeck]) -> Vec<VariantDeck> {
    players
        .iter()
        .map(|player| VariantDeck {
            owner_id: player.id.clone(),
            cards: player
                .cards
                .iter()
                .enumerate()
                .filter(|(_, definition)| {
                    !definition.is_sideboard
                        && !definition.is_token
                        && is_attraction_card(definition)
                })
                .map(|(index, definition)| card_instance(&player.id, definition, index))
                .collect(),
        })
        .filter(|deck| !deck.cards.is_empty())
        .collect()
}

impl GameEngine {
    /// Builds and shuffles each player's Attraction deck (CR 718.2).
    pub(in crate::engine) fn setup_attraction_decks(&mut self, players: &[PlayerDeck]) {
        let mut decks = attraction_decks(players);
        for deck in &mut decks {
            deck.cards.shuffle(&mut self.rng);
        }
        self.state.command_zone_variants.attraction_decks = decks;
    }

    /// The cards left in `player_id`'s Attraction deck, top first.
    #[cfg(test)]
    pub(in crate::engine) fn attraction_deck(&self, player_id: &str) -> &[CardInstance] {
        self.state
            .command_zone_variants
            .attraction_decks
            .iter()
            .find(|deck| deck.owner_id == player_id)
            .map(|deck| deck.cards.as_slice())
            .unwrap_or_default()
    }

    /// The Attractions `player_id` controls on the battlefield.
    fn controlled_attractions(&self, player_id: &str) -> Vec<CardInstance> {
        self.state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|permanent| {
                permanent.controller == player_id && is_attraction_card(&permanent.definition)
            })
            .cloned()
            .collect()
    }

    /// CR 701.51b: `count` times, the top card of the player's Attraction
    /// deck leaves the deck face up and enters the battlefield under their
    /// control. A player with no Attraction deck, or an empty one, opens
    /// nothing (CR 701.51a). Each entered Attraction is one `attractionOpened`
    /// event of that player (CR 701.51c).
    pub(in crate::engine) fn open_attractions(
        &mut self,
        player_id: &str,
        count: usize,
    ) -> Result<(), EngineError> {
        let player_index = self.player_index(player_id)?;
        for _ in 0..count {
            let Some(deck) = self
                .state
                .command_zone_variants
                .attraction_decks
                .iter_mut()
                .find(|deck| deck.owner_id == player_id && !deck.cards.is_empty())
            else {
                return Ok(());
            };
            let mut card = deck.cards.remove(0);
            card.controller = player_id.to_string();
            card.tapped = false;
            let card_id = card.instance_id.clone();
            self.commit_prepared_battlefield_entries(vec![(player_index, card)]);
            self.record_event(
                "attractionOpened",
                Some(player_id.to_string()),
                Some(card_id.clone()),
                json!({}),
            );
            self.publish_player_outcome_event(
                "attractionOpened",
                player_id,
                Some(card_id.as_str()),
                |_| true,
            );
            self.check_quantity_failure()?;
        }
        Ok(())
    }

    /// CR 701.52a: roll a six-sided die; each Attraction the player
    /// controls with that number lit up is visited and its visit abilities
    /// trigger. The roll is a die roll of that player (CR 706), observed by
    /// die-roll triggers. Returns the result.
    pub(in crate::engine) fn roll_to_visit_attractions(
        &mut self,
        player_id: &str,
        cause_card_id: Option<String>,
    ) -> Result<i32, EngineError> {
        let result = self.roll_one_die(VISIT_DIE_SIDES);
        self.record_event(
            "dieRolled",
            Some(player_id.to_string()),
            cause_card_id,
            json!({
                "sides": VISIT_DIE_SIDES,
                "natural": result,
                "result": result,
                "rollToVisit": true,
            }),
        );
        self.publish_die_rolled(player_id, result);
        self.check_quantity_failure()?;
        self.publish_dice_rolled_batch(player_id);
        self.check_quantity_failure()?;
        self.record_event(
            "attractionsVisitRolled",
            Some(player_id.to_string()),
            None,
            json!({ "result": result }),
        );
        self.publish_player_outcome_event("attractionsVisitRolled", player_id, None, |_| true);
        self.check_quantity_failure()?;
        for attraction in self.controlled_attractions(player_id) {
            let lit = attraction_lights(&attraction.definition)
                .is_some_and(|lights| lights.contains(&i64::from(result)));
            if !lit {
                continue;
            }
            self.record_event(
                "attractionVisited",
                Some(player_id.to_string()),
                Some(attraction.instance_id.clone()),
                json!({ "result": result }),
            );
            let visits = self
                .effective_rules(&attraction)
                .iter()
                .filter(|rule| {
                    triggered_rule_supported(rule)
                        && self.rule_active_for_source(&attraction, rule)
                        && is_visit_ability(rule)
                })
                .cloned()
                .collect::<Vec<_>>();
            for rule in visits {
                self.put_triggered_ability_on_stack_with_decisions(
                    &attraction,
                    rule,
                    BTreeMap::from([(
                        "triggeringPlayerId".to_string(),
                        Value::String(player_id.to_string()),
                    )]),
                );
                self.check_quantity_failure()?;
            }
            // `Whenever you visit an Attraction`: the visited Attraction is
            // the event's permanent.
            self.publish_player_outcome_event(
                "attractionVisited",
                player_id,
                Some(attraction.instance_id.as_str()),
                |event| event.get("attraction").is_none(),
            );
            self.check_quantity_failure()?;
        }
        Ok(result)
    }

    /// CR 505.5, 718.4: the turn-based roll to visit at the beginning of the
    /// active player's precombat main phase, when they control an
    /// Attraction.
    pub(in crate::engine) fn roll_to_visit_turn_based_action(&mut self) -> Result<(), EngineError> {
        let active_player_id = self.state.players[self.state.active_player].id.clone();
        if self.controlled_attractions(&active_player_id).is_empty() {
            return Ok(());
        }
        self.roll_to_visit_attractions(&active_player_id, None)
            .map(|_| ())
    }

    /// CR 702.159b: perform the actions of the source Attraction's `Prize —`
    /// paragraph, as part of the resolving visit ability.
    fn claim_attraction_prize(
        &mut self,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let prize = stack_object
            .card
            .definition
            .rules
            .iter()
            .find(|rule| value_kind(rule) == Some(ATTRACTION_PRIZE_RULE))
            .cloned()
            .ok_or_else(|| {
                EngineError::new("claim the prize of an Attraction without a Prize paragraph")
            })?;
        self.execute_effects(
            &prize["effects"],
            stack_object,
            bindings,
            decisions,
            provider,
        )?;
        self.record_event(
            "attractionPrizeClaimed",
            Some(stack_object.controller.clone()),
            Some(stack_object.card.instance_id.clone()),
            json!({ "stackId": stack_object.id }),
        );
        self.publish_player_outcome_event(
            "attractionPrizeClaimed",
            &stack_object.controller,
            Some(stack_object.card.instance_id.as_str()),
            |_| true,
        );
        self.check_quantity_failure()
    }

    /// Executes one Attraction effect primitive (see [`supports_effect`]).
    pub(in crate::engine) fn execute_attraction_effect(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        match value_kind(effect) {
            Some("openAttractions") => {
                let count = self.checked_runtime_numeric_expression(
                    &effect["count"],
                    stack_object,
                    bindings,
                    decisions,
                    "opened Attraction count",
                )?;
                // A player who left the game opens nothing (CR 800.4a).
                if let Some(player_id) =
                    self.resolve_player(&effect["player"], stack_object, bindings)
                {
                    self.open_attractions(&player_id, usize::try_from(count).unwrap_or(0))?;
                }
                Ok(true)
            }
            Some("rollToVisitAttractions") => {
                if let Some(player_id) =
                    self.resolve_player(&effect["player"], stack_object, bindings)
                {
                    self.roll_to_visit_attractions(
                        &player_id,
                        Some(stack_object.card.instance_id.clone()),
                    )?;
                }
                Ok(true)
            }
            Some("claimAttractionPrize") => {
                self.claim_attraction_prize(stack_object, bindings, decisions, provider)?;
                Ok(true)
            }
            other => Err(EngineError::new(format!(
                "unsupported Attraction effect reached execution: {}",
                other.unwrap_or("missingKind")
            ))),
        }
    }
}

#[cfg(test)]
#[path = "attractions_runtime_tests.rs"]
mod tests;
