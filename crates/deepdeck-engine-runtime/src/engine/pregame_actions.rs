//! Pregame actions with cards of the opening hand (CR 103.6).
//!
//! After every player has kept an opening hand, each player in turn order,
//! starting with the starting player, may take the pregame actions their
//! opening-hand cards allow (CR 103.6): begin the game with the card on the
//! battlefield (`openingHandBattlefield`, CR 103.6a), or reveal / exile it /
//! begin with it on the battlefield and then run its `If you do` program
//! (`openingHandAction`, CR 103.6b). A `condition` on the starting player
//! decides whether the action is offered at all (CR 103.1), and `counters`
//! are put on the permanent as it enters (CR 122.6). The program is an ordinary effect
//! program, executed for the card's owner before the first turn; its delayed
//! triggers wait for the steps and events they name.

use super::*;

/// The pregame actions this runtime performs with an opening-hand card.
const PREGAME_ACTIONS: &[&str] = &["reveal", "exile", "beginOnBattlefield"];

/// Whether an `openingHandAction` keyword names a supported pregame action
/// and an executable `If you do` program. Only beginning the game with the
/// card on the battlefield is complete without a program (CR 103.6a), and
/// only it gives the permanent counters.
pub(in crate::engine) fn opening_hand_action_supported(ability: &Value) -> bool {
    let begins = ability["action"].as_str() == Some("beginOnBattlefield");
    value_kind(ability) == Some("openingHandAction")
        && ability["action"]
            .as_str()
            .is_some_and(|action| PREGAME_ACTIONS.contains(&action))
        && ability["effects"].as_array().is_some_and(|effects| {
            (begins || !effects.is_empty()) && effects.iter().all(effect_supported)
        })
        && pregame_condition_supported(&ability["condition"])
        && (ability["counters"].is_null()
            || begins && pregame_counters(&ability["counters"]).is_some())
}

/// `null`, or `playerWasStartingPlayer` / its negation for the card's
/// owner: the only state known before the game begins (CR 103.1).
fn pregame_condition_supported(condition: &Value) -> bool {
    match value_kind(condition) {
        Some("not") => {
            value_kind(&condition["operand"]) == Some("playerWasStartingPlayer")
                && condition["operand"]["player"] == controller_of_self()
        }
        Some("playerWasStartingPlayer") => condition["player"] == controller_of_self(),
        _ => condition.is_null(),
    }
}

fn controller_of_self() -> Value {
    json!({ "kind": "controllerOf", "object": { "kind": "self" } })
}

/// The written counters of the permanent, one positive count per kind.
fn pregame_counters(counters: &Value) -> Option<Vec<(String, i32)>> {
    let counters = counters
        .as_array()
        .filter(|counters| !counters.is_empty())?;
    counters
        .iter()
        .map(|entry| {
            let count = integer_value(&entry["count"]).filter(|count| *count > 0)?;
            Some((entry["counter"].as_str()?.to_string(), count))
        })
        .collect()
}

/// One pregame ability of an opening-hand card.
enum PregameAbility {
    /// `begin the game with it on the battlefield` (CR 103.6a).
    BeginOnBattlefield,
    /// A pregame action followed by its `If you do` program (CR 103.6b).
    Action {
        action: String,
        condition: Value,
        counters: Vec<(String, i32)>,
        effects: Value,
    },
}

fn pregame_abilities(card: &CardInstance) -> Vec<PregameAbility> {
    card.definition
        .printed_rules()
        .iter()
        .filter(|rule| value_kind(rule) == Some("keywordAbility"))
        .filter_map(|rule| match value_kind(&rule["ability"]) {
            Some("openingHandBattlefield") => Some(PregameAbility::BeginOnBattlefield),
            Some("openingHandAction") if opening_hand_action_supported(&rule["ability"]) => {
                Some(PregameAbility::Action {
                    action: rule["ability"]["action"].as_str()?.to_string(),
                    condition: rule["ability"]["condition"].clone(),
                    counters: pregame_counters(&rule["ability"]["counters"]).unwrap_or_default(),
                    effects: rule["ability"]["effects"].clone(),
                })
            }
            _ => None,
        })
        .collect()
}

fn pregame_option(
    id: String,
    player_id: &str,
    label: String,
    instance_id: &str,
    decision: &str,
    accepted: bool,
) -> LegalAction {
    LegalAction {
        id,
        kind: ActionKind::ChooseResolution,
        player_id: player_id.to_string(),
        label,
        card_instance_id: Some(instance_id.to_string()),
        payment_sources: Vec::new(),
        decisions: BTreeMap::from([(decision.to_string(), Value::Bool(accepted))]),
        targets: BTreeMap::new(),
        target_order: Vec::new(),
        attacker_id: None,
        blocker_id: None,
    }
}

impl GameEngine {
    /// Runs every player's pregame actions after the opening hands are kept
    /// (CR 103.6), in turn order from the starting player.
    pub(in crate::engine) fn run_pregame_actions(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let player_count = self.state.players.len();
        for offset in 0..player_count {
            let player_index = (self.starting_player + offset) % player_count;
            let opening_cards = self.state.players[player_index]
                .hand
                .iter()
                .map(|card| card.instance_id.clone())
                .collect::<Vec<_>>();
            for instance_id in opening_cards {
                // A card an earlier action moved is no longer in the hand.
                let Ok(card_index) = self.hand_position(player_index, &instance_id) else {
                    continue;
                };
                let card = self.state.players[player_index].hand[card_index].clone();
                for ability in pregame_abilities(&card) {
                    if self.hand_position(player_index, &instance_id).is_err() {
                        break;
                    }
                    match ability {
                        PregameAbility::BeginOnBattlefield => {
                            self.offer_opening_hand_battlefield(provider, player_index, &card)?;
                        }
                        PregameAbility::Action {
                            action,
                            condition,
                            counters,
                            effects,
                        } => {
                            let starts = player_index == self.starting_player;
                            let offered = match value_kind(&condition) {
                                Some("not") => !starts,
                                Some(_) => starts,
                                None => true,
                            };
                            if offered {
                                self.offer_opening_hand_action(
                                    provider,
                                    player_index,
                                    &card,
                                    &action,
                                    &counters,
                                    &effects,
                                )?;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// `you may begin the game with it on the battlefield` (CR 103.6a).
    fn offer_opening_hand_battlefield(
        &mut self,
        provider: &mut dyn DecisionProvider,
        player_index: usize,
        card: &CardInstance,
    ) -> Result<(), EngineError> {
        let player_id = self.state.players[player_index].id.clone();
        let instance_id = card.instance_id.clone();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("openingBattlefield:{instance_id}"),
                kind: DecisionKind::ReplacementChoice,
                player_id: player_id.clone(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(instance_id.clone()),
                choice: None,
                options: vec![
                    pregame_option(
                        format!("beginOnBattlefield:{instance_id}"),
                        &player_id,
                        format!("Begin with {} on the battlefield", card.definition.name),
                        &instance_id,
                        "beginOnBattlefield",
                        true,
                    ),
                    pregame_option(
                        format!("keepInHand:{instance_id}"),
                        &player_id,
                        format!("Keep {} in hand", card.definition.name),
                        &instance_id,
                        "beginOnBattlefield",
                        false,
                    ),
                ],
            },
        )?;
        if choice.decisions["beginOnBattlefield"].as_bool() == Some(true) {
            self.begin_game_on_battlefield(provider, player_index, &instance_id, &[])?;
        }
        Ok(())
    }

    fn begin_game_on_battlefield(
        &mut self,
        provider: &mut dyn DecisionProvider,
        player_index: usize,
        instance_id: &str,
        counters: &[(String, i32)],
    ) -> Result<(), EngineError> {
        let player_id = self.state.players[player_index].id.clone();
        let card_index = self.hand_position(player_index, instance_id)?;
        let mut card = self.state.players[player_index].hand.remove(card_index);
        card.summoning_sick = true;
        // The entry pipeline applies every counter replacement to them and
        // publishes them once the permanent has entered (CR 614.16).
        for (counter, count) in counters {
            *card.counters.entry(counter.clone()).or_default() += count;
        }
        self.apply_enter_replacements(&mut card, provider)?;
        self.prepare_battlefield_entry_identity(&mut card);
        let trigger_source = card.clone();
        self.state.players[player_index].battlefield.push(card);
        self.enqueue_enter_battlefield_triggers(&trigger_source);
        self.record_event(
            "openingHandPermanentEntered",
            Some(player_id),
            Some(instance_id.to_string()),
            json!({}),
        );
        Ok(())
    }

    /// `You may ACTION this card from your opening hand. If you do, PROGRAM`
    /// (CR 103.6b). Declining performs nothing; the program runs only after
    /// the action is taken (CR 608.2c).
    fn offer_opening_hand_action(
        &mut self,
        provider: &mut dyn DecisionProvider,
        player_index: usize,
        card: &CardInstance,
        action: &str,
        counters: &[(String, i32)],
        effects: &Value,
    ) -> Result<(), EngineError> {
        let player_id = self.state.players[player_index].id.clone();
        let instance_id = card.instance_id.clone();
        let verb = match action {
            "reveal" => "Reveal",
            "exile" => "Exile",
            _ => "Begin the game with",
        };
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("openingHandAction:{instance_id}"),
                kind: DecisionKind::ReplacementChoice,
                player_id: player_id.clone(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(instance_id.clone()),
                choice: None,
                options: vec![
                    pregame_option(
                        format!("performOpeningHandAction:{instance_id}"),
                        &player_id,
                        format!("{verb} {} from your opening hand", card.definition.name),
                        &instance_id,
                        "performOpeningHandAction",
                        true,
                    ),
                    pregame_option(
                        format!("declineOpeningHandAction:{instance_id}"),
                        &player_id,
                        format!("Keep {} in hand", card.definition.name),
                        &instance_id,
                        "performOpeningHandAction",
                        false,
                    ),
                ],
            },
        )?;
        if choice.decisions["performOpeningHandAction"].as_bool() != Some(true) {
            return Ok(());
        }
        match action {
            "reveal" => {
                // A revealed card stays in its owner's hand (CR 701.16a).
                self.record_event(
                    "openingHandCardRevealed",
                    Some(player_id.clone()),
                    Some(instance_id.clone()),
                    json!({ "cardName": card.definition.name }),
                );
            }
            "exile" => {
                if !self.move_card_to_exile(&instance_id, "hand", &player_id, "pregameAction")? {
                    return Ok(());
                }
            }
            "beginOnBattlefield" => {
                self.begin_game_on_battlefield(provider, player_index, &instance_id, counters)?;
            }
            _ => {
                return Err(EngineError::new(format!(
                    "unsupported pregame action reached execution: {action}"
                )));
            }
        }
        // The `If you do` program is the card's own, controlled by the
        // player who took the action (CR 103.6b, 109.5).
        let mut source = card.clone();
        source.controller = player_id.clone();
        let stack_object = StackObject {
            id: format!("pregame:{instance_id}"),
            controller: player_id,
            card: source,
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("pregameAction".to_string()),
            ability_rule: None,
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
        };
        let mut bindings = BTreeMap::new();
        let mut decisions = BTreeMap::new();
        self.execute_effects(
            effects,
            &stack_object,
            &mut bindings,
            &mut decisions,
            provider,
        )
    }
}
