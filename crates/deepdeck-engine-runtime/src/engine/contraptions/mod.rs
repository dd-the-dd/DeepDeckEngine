//! Contraptions (Unstable): the supplementary Contraption deck, the three
//! sprockets of each player, the CRANK! counter moved at the beginning of
//! the precombat main phase, cranking (`whenever you crank this
//! Contraption`) and assembling. CR 701.45a names `assemble` and leaves the
//! sub-game to the Unstable release notes; the rules modelled here are the
//! ones the printed cards restate:
//!
//! - every card of a player's deck list with the Artifact type and the
//!   Contraption subtype (CR 205.3g) belongs to that player's Contraption
//!   deck, never to the library, shuffled before the game begins (the same
//!   supplementary-deck profile as an Attraction deck, CR 718.2);
//! - to assemble a Contraption, the player puts the top card of their
//!   Contraption deck face up onto one of their sprockets (the reminder of
//!   every assembling card): it enters the battlefield under their control,
//!   assigned to the sprocket they choose; an empty deck assembles nothing;
//!   a permanent that assembles does so for its controller;
//! - each player has three sprockets; at the beginning of their precombat
//!   main phase the active player moves their CRANK! counter to the next
//!   sprocket (none -> 1 -> 2 -> 3 -> 1) and cranks any number of that
//!   sprocket's Contraptions (the procedure Clock of DOOOOOOOOOOOOM! restates
//!   as an effect); each cranked Contraption's `Whenever you crank this
//!   Contraption` abilities trigger.
//!
//! Deck-size and singleton constraints are deck-validation rules, not
//! enforced here. Reassembling (moving a Contraption to another sprocket or
//! gaining control of it onto one) and the fate of a Contraption leaving the
//! battlefield are not modelled: a departed Contraption follows the ordinary
//! zone rules and loses its sprocket (a known gap the migration reports).
//!
//! IR read here:
//!
//! ```text
//! effect {"kind":"assembleContraptions","player":P,"count":N[,"assembler":self]}
//! event  {"kind":"contraptionCranked","contraption":self}     (this Contraption)
//! event  {"kind":"contraptionCranked","player":P[,"where":F]} (a Contraption)
//! event  {"kind":"contraptionAssembled","player":P}
//! ```

use super::*;
use deepdeck_engine_state::VariantDeck;

/// The sprockets of each player, numbered from 1.
pub(in crate::engine) const SPROCKETS: u8 = 3;

/// Player-event kinds published only by this module.
const CONTRAPTION_PLAYER_EVENT_KINDS: [&str; 2] = ["contraptionCranked", "contraptionAssembled"];

/// The most crank selections offered in one decision (every subset of the
/// sprocket's Contraptions, largest first, up to this bound).
const MAX_CRANK_SELECTIONS: usize = 128;

/// An Artifact card with the Contraption subtype (CR 205.3g).
pub(in crate::engine) fn is_contraption_card(definition: &CardDefinition) -> bool {
    has_card_type(definition, "Artifact") && has_card_subtype(definition, "Contraption")
}

fn is_self(reference: &Value) -> bool {
    value_kind(reference) == Some("self")
}

fn has_only_fields(value: &Value, fields: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|object| object.keys().all(|key| fields.contains(&key.as_str())))
}

/// The sprocket after `current` (none -> 1, 3 -> 1).
pub(in crate::engine) fn next_sprocket(current: Option<u8>) -> u8 {
    match current {
        Some(sprocket) if (1..SPROCKETS).contains(&sprocket) => sprocket + 1,
        _ => 1,
    }
}

/// The Contraption effect primitives; `None` for any other kind. The
/// assembling permanent, when written, is the ability's own source, whose
/// controller is the assembling player.
pub(in crate::engine) fn supports_effect(effect: &Value) -> Option<bool> {
    if value_kind(effect)? != "assembleContraptions" {
        return None;
    }
    let assembler_supported = match effect.get("assembler") {
        None => true,
        Some(assembler) => {
            is_self(assembler)
                && effect["player"] == json!({ "kind": "controllerOf", "object": assembler })
        }
    };
    Some(
        has_only_fields(effect, &["kind", "player", "count", "assembler"])
            && player_reference_supported(&effect["player"])
            && numeric_expression_supported(&effect["count"])
            && assembler_supported,
    )
}

/// The Contraption events; `None` for any other kind. The crank of the
/// source names the Contraption itself; the player events name the acting
/// player with the shared player relation.
pub(in crate::engine) fn contraption_event_supported(event: &Value) -> Option<bool> {
    let kind = value_kind(event)?;
    if !CONTRAPTION_PLAYER_EVENT_KINDS.contains(&kind) {
        return None;
    }
    let player = || player_action_events::event_player_reference_supported(&event["player"]);
    Some(match kind {
        "contraptionCranked" if event.get("contraption").is_some() => {
            has_only_fields(event, &["kind", "contraption"]) && is_self(&event["contraption"])
        }
        "contraptionCranked" => {
            has_only_fields(event, &["kind", "player", "where"])
                && player()
                && event.get("where").is_none_or(card_filter_supported)
        }
        _ => has_only_fields(event, &["kind", "player"]) && player(),
    })
}

/// Whether a triggered rule is a crank ability of its own Contraption.
fn is_own_crank_ability(rule: &Value) -> bool {
    triggered_event_variants(&rule["event"])
        .iter()
        .any(|event| {
            value_kind(event) == Some("contraptionCranked") && is_self(&event["contraption"])
        })
}

/// The Contraption decks of the players' deck lists, each card an instance
/// of its owner with the index of its definition in the deck list.
fn contraption_decks(players: &[PlayerDeck]) -> Vec<VariantDeck> {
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
                        && is_contraption_card(definition)
                })
                .map(|(index, definition)| card_instance(&player.id, definition, index))
                .collect(),
        })
        .filter(|deck| !deck.cards.is_empty())
        .collect()
}

impl GameEngine {
    /// Builds and shuffles each player's Contraption deck.
    pub(in crate::engine) fn setup_contraption_decks(&mut self, players: &[PlayerDeck]) {
        let mut decks = contraption_decks(players);
        for deck in &mut decks {
            deck.cards.shuffle(&mut self.rng);
        }
        self.state.command_zone_variants.contraption_decks = decks;
    }

    /// The cards left in `player_id`'s Contraption deck, top first.
    #[cfg(test)]
    pub(in crate::engine) fn contraption_deck(&self, player_id: &str) -> &[CardInstance] {
        self.state
            .command_zone_variants
            .contraption_decks
            .iter()
            .find(|deck| deck.owner_id == player_id)
            .map(|deck| deck.cards.as_slice())
            .unwrap_or_default()
    }

    /// The sprocket a Contraption on the battlefield is assigned to.
    pub(in crate::engine) fn contraption_sprocket(&self, instance_id: &str) -> Option<u8> {
        self.permanent_position(instance_id)?;
        self.state
            .command_zone_variants
            .contraption_sprockets
            .get(instance_id)
            .copied()
    }

    /// The sprocket `player_id`'s CRANK! counter is on, if it has moved.
    pub(in crate::engine) fn crank_counter(&self, player_id: &str) -> Option<u8> {
        self.state
            .command_zone_variants
            .crank_counters
            .get(player_id)
            .copied()
    }

    /// Whether `player_id` takes part in the Contraption sub-game: they own
    /// a Contraption deck (even an emptied one) or control a Contraption.
    fn plays_contraptions(&self, player_id: &str) -> bool {
        self.state
            .command_zone_variants
            .contraption_decks
            .iter()
            .any(|deck| deck.owner_id == player_id)
            || !self.controlled_contraptions(player_id).is_empty()
    }

    /// The Contraptions `player_id` controls on the battlefield, in
    /// battlefield order.
    fn controlled_contraptions(&self, player_id: &str) -> Vec<CardInstance> {
        self.state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|permanent| {
                permanent.controller == player_id && is_contraption_card(&permanent.definition)
            })
            .cloned()
            .collect()
    }

    /// Forgets the sprocket of every object no longer on the battlefield: a
    /// Contraption that leaves it is a new object if it returns (CR 400.7).
    fn prune_contraption_sprockets(&mut self) {
        let on_battlefield = self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .map(|permanent| permanent.instance_id.clone())
            .collect::<BTreeSet<_>>();
        self.state
            .command_zone_variants
            .contraption_sprockets
            .retain(|instance_id, _| on_battlefield.contains(instance_id));
    }

    /// Assembles `count` Contraptions for `player_id`: each time, the top
    /// card of their Contraption deck enters the battlefield face up under
    /// their control, assigned to the sprocket they choose. A player with
    /// no Contraption deck, or an empty one, assembles nothing. Each
    /// assembled Contraption is one `contraptionAssembled` event of that
    /// player.
    pub(in crate::engine) fn assemble_contraptions(
        &mut self,
        player_id: &str,
        count: usize,
        assembler_id: Option<&str>,
        stack_object: &StackObject,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let player_index = self.player_index(player_id)?;
        for _ in 0..count {
            let has_card = self
                .state
                .command_zone_variants
                .contraption_decks
                .iter()
                .any(|deck| deck.owner_id == player_id && !deck.cards.is_empty());
            if !has_card {
                return Ok(());
            }
            let top = self
                .state
                .command_zone_variants
                .contraption_decks
                .iter()
                .find(|deck| deck.owner_id == player_id)
                .and_then(|deck| deck.cards.first())
                .map(|card| card.definition.name.clone())
                .unwrap_or_default();
            let sprocket =
                self.choose_assembly_sprocket(stack_object, provider, player_id, &top)?;
            let Some(deck) = self
                .state
                .command_zone_variants
                .contraption_decks
                .iter_mut()
                .find(|deck| deck.owner_id == player_id && !deck.cards.is_empty())
            else {
                return Ok(());
            };
            let mut card = deck.cards.remove(0);
            card.controller = player_id.to_string();
            card.tapped = false;
            let card_id = card.instance_id.clone();
            self.prune_contraption_sprockets();
            // The sprocket is assigned as the Contraption enters, before
            // any entering observer reads it.
            self.state
                .command_zone_variants
                .contraption_sprockets
                .insert(card_id.clone(), sprocket);
            self.commit_prepared_battlefield_entries(vec![(player_index, card)]);
            self.record_event(
                "contraptionAssembled",
                Some(player_id.to_string()),
                Some(card_id.clone()),
                json!({ "sprocket": sprocket, "assembler": assembler_id }),
            );
            self.publish_player_outcome_event(
                "contraptionAssembled",
                player_id,
                Some(card_id.as_str()),
                |_| true,
            );
            self.check_quantity_failure()?;
        }
        Ok(())
    }

    /// The sprocket the assembling player chooses for the Contraption they
    /// assemble.
    fn choose_assembly_sprocket(
        &mut self,
        stack_object: &StackObject,
        provider: &mut dyn DecisionProvider,
        player_id: &str,
        contraption_name: &str,
    ) -> Result<u8, EngineError> {
        let options = (1..=SPROCKETS)
            .map(|sprocket| sprocket.to_string())
            .collect::<Vec<_>>();
        let chosen = self
            .choose_resolution_option(
                stack_object,
                provider,
                player_id,
                options,
                &format!("Choose the sprocket {contraption_name} is assembled onto"),
            )?
            .ok_or_else(|| EngineError::new("an assembled Contraption needs a sprocket"))?;
        chosen
            .parse::<u8>()
            .ok()
            .filter(|sprocket| (1..=SPROCKETS).contains(sprocket))
            .ok_or_else(|| EngineError::new(format!("invalid sprocket {chosen}")))
    }

    /// Cranks one Contraption `player_id` controls: its own crank abilities
    /// trigger, then the `whenever you crank a Contraption` observers.
    pub(in crate::engine) fn crank_contraption(
        &mut self,
        player_id: &str,
        contraption: &CardInstance,
    ) -> Result<(), EngineError> {
        let sprocket = self.contraption_sprocket(&contraption.instance_id);
        self.record_event(
            "contraptionCranked",
            Some(player_id.to_string()),
            Some(contraption.instance_id.clone()),
            json!({ "sprocket": sprocket }),
        );
        let cranks = self
            .effective_rules(contraption)
            .iter()
            .filter(|rule| {
                triggered_rule_supported(rule)
                    && self.rule_active_for_source(contraption, rule)
                    && is_own_crank_ability(rule)
            })
            .cloned()
            .collect::<Vec<_>>();
        for rule in cranks {
            self.put_triggered_ability_on_stack_with_decisions(
                contraption,
                rule,
                BTreeMap::from([(
                    "triggeringPlayerId".to_string(),
                    Value::String(player_id.to_string()),
                )]),
            );
            self.check_quantity_failure()?;
        }
        let definition = contraption.definition.clone();
        self.publish_player_outcome_event(
            "contraptionCranked",
            player_id,
            Some(contraption.instance_id.as_str()),
            |event| {
                event.get("contraption").is_none()
                    && event
                        .get("where")
                        .is_none_or(|filter| matches_card_filter(&definition, filter))
            },
        );
        self.check_quantity_failure()
    }

    /// The turn-based crank at the beginning of the active player's
    /// precombat main phase: their CRANK! counter moves to the next
    /// sprocket, then they crank any number of the Contraptions they
    /// control assigned to it. A player outside the Contraption sub-game has
    /// no counter to move.
    pub(in crate::engine) fn crank_turn_based_action(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let active_player_id = self.state.players[self.state.active_player].id.clone();
        if !self.plays_contraptions(&active_player_id) {
            return Ok(());
        }
        let sprocket = next_sprocket(self.crank_counter(&active_player_id));
        self.state
            .command_zone_variants
            .crank_counters
            .insert(active_player_id.clone(), sprocket);
        self.record_event(
            "crankCounterMoved",
            Some(active_player_id.clone()),
            None,
            json!({ "sprocket": sprocket }),
        );
        self.prune_contraption_sprockets();
        let candidates = self
            .controlled_contraptions(&active_player_id)
            .into_iter()
            .filter(|contraption| {
                self.contraption_sprocket(&contraption.instance_id) == Some(sprocket)
            })
            .collect::<Vec<_>>();
        if candidates.is_empty() {
            return Ok(());
        }
        let chosen = self.choose_contraptions_to_crank(provider, &active_player_id, &candidates)?;
        for contraption in candidates
            .iter()
            .filter(|contraption| chosen.contains(&contraption.instance_id))
        {
            self.crank_contraption(&active_player_id, contraption)?;
        }
        Ok(())
    }

    /// The Contraptions of the current sprocket the active player cranks:
    /// any number of them, offered largest selection first.
    fn choose_contraptions_to_crank(
        &mut self,
        provider: &mut dyn DecisionProvider,
        player_id: &str,
        candidates: &[CardInstance],
    ) -> Result<Vec<String>, EngineError> {
        self.check_quantity_failure()?;
        let ids = candidates
            .iter()
            .map(|card| card.instance_id.clone())
            .collect::<Vec<_>>();
        let decision_id = format!(
            "crankContraptions:{player_id}:{}:{}",
            self.state.turn_number,
            self.state.events.len()
        );
        let mut selections = Vec::new();
        for count in (0..=ids.len()).rev() {
            let capacity = MAX_CRANK_SELECTIONS.saturating_sub(selections.len());
            if capacity == 0 {
                break;
            }
            selections.extend(Self::resolution_selections(&ids, count, capacity));
        }
        // The empty selection (crank nothing) is always offered.
        if !selections.iter().any(Vec::is_empty) {
            selections.pop();
            selections.push(Vec::new());
        }
        let options = selections
            .iter()
            .enumerate()
            .map(|(index, selection)| {
                let names = selection
                    .iter()
                    .map(|id| self.card_name_for_instance(id))
                    .collect::<Vec<_>>();
                LegalAction {
                    id: format!("crank:{decision_id}:{index}"),
                    kind: ActionKind::ChooseResolution,
                    player_id: player_id.to_string(),
                    label: if names.is_empty() {
                        "Crank no Contraption".to_string()
                    } else {
                        format!("Crank {}", names.join(", "))
                    },
                    card_instance_id: None,
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::from([(
                        decision_id.clone(),
                        Value::Array(selection.iter().cloned().map(Value::String).collect()),
                    )]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                }
            })
            .collect::<Vec<_>>();
        let request = EngineDecisionRequest {
            decided_by_player_id: None,
            id: format!("turn:{decision_id}"),
            kind: DecisionKind::ResolutionChoice,
            player_id: player_id.to_string(),
            source_card: None,
            source_card_instance_id: None,
            choice: Some(DecisionChoice::CardSelection {
                decision_id: decision_id.clone(),
                candidate_card_instance_ids: ids.clone(),
                minimum: 0,
                maximum: ids.len(),
                prompt: "Choose the Contraptions to crank".to_string(),
                set_constraints: Vec::new(),
            }),
            options,
        };
        self.branching_decision_sequence
            .set(self.branching_decision_sequence.get().saturating_add(1));
        let selected = provider
            .choose_card_instance_ids(&self.state, &self.state.addressed_request(&request))?;
        validate_decision_card_instance_ids(&request, &selected)?;
        Ok(selected)
    }

    /// Executes one Contraption effect primitive (see [`supports_effect`]).
    pub(in crate::engine) fn execute_contraption_effect(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        match value_kind(effect) {
            Some("assembleContraptions") => {
                let count = self.checked_runtime_numeric_expression(
                    &effect["count"],
                    stack_object,
                    bindings,
                    decisions,
                    "assembled Contraption count",
                )?;
                let assembler_id = effect
                    .get("assembler")
                    .filter(|assembler| is_self(assembler))
                    .map(|_| stack_object.card.instance_id.clone());
                // A player who left the game assembles nothing (CR 800.4a).
                if let Some(player_id) =
                    self.resolve_player(&effect["player"], stack_object, bindings)
                {
                    self.assemble_contraptions(
                        &player_id,
                        usize::try_from(count).unwrap_or(0),
                        assembler_id.as_deref(),
                        stack_object,
                        provider,
                    )?;
                }
                Ok(true)
            }
            other => Err(EngineError::new(format!(
                "unsupported Contraption effect reached execution: {}",
                other.unwrap_or("missingKind")
            ))),
        }
    }
}

#[cfg(test)]
#[path = "contraptions_runtime_tests.rs"]
mod tests;
