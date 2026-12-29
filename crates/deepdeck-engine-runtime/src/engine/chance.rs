//! Imposed chance outcomes.
//!
//! A decision provider can ask the engine to impose hidden random outcomes
//! instead of drawing them from the engine's random generator. The engine
//! then publishes a `DecisionKind::Chance` request whose options list every
//! distinguishable outcome with its weight (how many equally likely
//! elementary outcomes it groups, such as copies of one card in a library).
//! The engine stays the rules authority: it offers only the outcomes the rules
//! allow and applies the selected one. Weighting the outcomes is the client's
//! job. Ordinary games never impose chance, so their random generator is
//! consumed exactly as before.

use super::*;

/// Rule modifier listing library cards whose identity and position an imposed
/// outcome fixed. Draws keep it; a shuffle of that library clears it.
const IMPOSED_LIBRARY_CARDS: &str = "imposedLibraryCards";

/// One distinguishable outcome of a random event.
pub(in crate::engine) struct ChanceOutcome {
    pub(in crate::engine) key: String,
    pub(in crate::engine) label: String,
    pub(in crate::engine) weight: usize,
}

/// How a random selection tells its candidates apart.
#[derive(Clone, Copy)]
pub(in crate::engine) enum ChanceIdentity {
    /// Cards with one name are interchangeable outcomes.
    CardName,
    /// Each candidate (a player, a name) is its own outcome.
    Value,
}

impl GameEngine {
    /// Returns the selected outcome key, or `None` when the provider does not
    /// impose chance (the caller then uses its ordinary random procedure).
    /// A single possible outcome is returned without a decision.
    pub(in crate::engine) fn impose_chance_outcome(
        &self,
        provider: &mut dyn DecisionProvider,
        player_id: &str,
        event: &str,
        outcomes: Vec<ChanceOutcome>,
    ) -> Result<Option<String>, EngineError> {
        if !provider.imposes_chance() || outcomes.is_empty() {
            return Ok(None);
        }
        if outcomes.len() == 1 {
            return Ok(outcomes.into_iter().next().map(|outcome| outcome.key));
        }
        let total = outcomes.iter().map(|outcome| outcome.weight).sum::<usize>();
        let request = EngineDecisionRequest {
            decided_by_player_id: None,
            id: format!(
                "chance:{event}:{}:{player_id}:{}",
                self.state.turn_number,
                self.state.events.len()
            ),
            kind: DecisionKind::Chance,
            player_id: player_id.to_string(),
            source_card: None,
            source_card_instance_id: None,
            choice: None,
            options: outcomes
                .iter()
                .enumerate()
                .map(|(index, outcome)| LegalAction {
                    id: format!("chance:{index}"),
                    kind: ActionKind::ChooseResolution,
                    player_id: player_id.to_string(),
                    label: format!("{} ({}/{total})", outcome.label, outcome.weight),
                    card_instance_id: None,
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::from([
                        ("chanceEvent".to_string(), Value::String(event.to_string())),
                        (
                            "chanceOutcome".to_string(),
                            Value::String(outcome.key.clone()),
                        ),
                        ("chanceWeight".to_string(), json!(outcome.weight)),
                        ("chanceTotal".to_string(), json!(total)),
                    ]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                })
                .collect(),
        };
        let index = provider.choose(&self.state, &request)?;
        outcomes
            .into_iter()
            .nth(index)
            .map(|outcome| Some(outcome.key))
            .ok_or_else(|| {
                EngineError::new(format!(
                    "decision provider selected invalid chance outcome {index} for {}",
                    request.id
                ))
            })
    }

    fn chance_key(&self, candidate: &str, identity: ChanceIdentity) -> String {
        match identity {
            ChanceIdentity::CardName => self.card_name_for_instance(candidate),
            ChanceIdentity::Value => candidate.to_string(),
        }
    }

    fn chance_outcomes(
        &self,
        candidates: &[String],
        identity: ChanceIdentity,
    ) -> Vec<ChanceOutcome> {
        let mut counts = BTreeMap::<String, usize>::new();
        for candidate in candidates {
            *counts
                .entry(self.chance_key(candidate, identity))
                .or_default() += 1;
        }
        counts
            .into_iter()
            .map(|(key, weight)| ChanceOutcome {
                label: key.clone(),
                key,
                weight,
            })
            .collect()
    }

    /// Selects `count` distinct candidates uniformly at random, one imposed
    /// pick at a time. Returns `None` when the provider does not impose chance.
    pub(in crate::engine) fn impose_random_selection(
        &self,
        provider: &mut dyn DecisionProvider,
        player_id: &str,
        event: &str,
        candidates: &[String],
        count: usize,
        identity: ChanceIdentity,
    ) -> Result<Option<Vec<String>>, EngineError> {
        if !provider.imposes_chance() {
            return Ok(None);
        }
        let mut remaining = candidates.to_vec();
        let mut selected = Vec::new();
        while selected.len() < count && !remaining.is_empty() {
            let outcomes = self.chance_outcomes(&remaining, identity);
            let Some(key) = self.impose_chance_outcome(provider, player_id, event, outcomes)?
            else {
                return Ok(None);
            };
            let position = remaining
                .iter()
                .position(|candidate| self.chance_key(candidate, identity) == key)
                .ok_or_else(|| EngineError::new("imposed chance outcome has no candidate"))?;
            selected.push(remaining.remove(position));
        }
        Ok(Some(selected))
    }

    fn library_card_identity_is_fixed(&self, player_id: &str, instance_id: &str) -> bool {
        self.state.rule_modifiers.iter().any(|modifier| {
            matches!(
                value_kind(modifier),
                Some(IMPOSED_LIBRARY_CARDS | "knownLibraryCards")
            ) && modifier["playerId"].as_str() == Some(player_id)
                && modifier["cardInstanceIds"]
                    .as_array()
                    .is_some_and(|ids| ids.iter().any(|value| value.as_str() == Some(instance_id)))
        })
    }

    /// A shuffle makes every card of that library unknown again.
    pub(in crate::engine) fn forget_imposed_library_cards(&mut self, player_id: &str) {
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some(IMPOSED_LIBRARY_CARDS)
                || modifier["playerId"].as_str() != Some(player_id)
        });
    }

    fn remember_imposed_library_card(&mut self, player_id: &str, instance_id: &str) {
        if let Some(ids) = self
            .state
            .rule_modifiers
            .iter_mut()
            .find(|modifier| {
                value_kind(modifier) == Some(IMPOSED_LIBRARY_CARDS)
                    && modifier["playerId"].as_str() == Some(player_id)
            })
            .and_then(|modifier| modifier["cardInstanceIds"].as_array_mut())
        {
            ids.push(Value::String(instance_id.to_string()));
            return;
        }
        self.state.rule_modifiers.push(json!({
            "kind": IMPOSED_LIBRARY_CARDS,
            "playerId": player_id,
            "cardInstanceIds": [instance_id],
        }));
    }

    /// Fixes the identity of the top `count` cards of a library, top card
    /// first. A position whose card is already known keeps it; any other is a
    /// chance decision over the library's unknown cards, grouped by name.
    pub(in crate::engine) fn impose_library_top(
        &mut self,
        provider: &mut dyn DecisionProvider,
        player_id: &str,
        event: &str,
        count: usize,
    ) -> Result<(), EngineError> {
        if !provider.imposes_chance() {
            return Ok(());
        }
        let player_index = self.player_index(player_id)?;
        for depth in 0..count {
            let library = &self.state.players[player_index].library;
            let Some(position) = library.len().checked_sub(depth + 1) else {
                break;
            };
            if self.library_card_identity_is_fixed(player_id, &library[position].instance_id) {
                continue;
            }
            let unknown = library[..=position]
                .iter()
                .filter(|card| !self.library_card_identity_is_fixed(player_id, &card.instance_id))
                .map(|card| card.instance_id.clone())
                .collect::<Vec<_>>();
            let outcomes = self.chance_outcomes(&unknown, ChanceIdentity::CardName);
            let Some(name) = self.impose_chance_outcome(provider, player_id, event, outcomes)?
            else {
                return Ok(());
            };
            let library = &mut self.state.players[player_index].library;
            // The topmost unknown card with the chosen name takes the position.
            let chosen = (0..=position)
                .rev()
                .find(|index| {
                    unknown.contains(&library[*index].instance_id)
                        && library[*index].definition.name == name
                })
                .ok_or_else(|| EngineError::new("imposed library outcome has no card"))?;
            let card = library.remove(chosen);
            let instance_id = card.instance_id.clone();
            library.insert(position, card);
            self.remember_imposed_library_card(player_id, &instance_id);
        }
        Ok(())
    }

    /// Imposes the card the next draw takes, unless the draw cannot happen or
    /// the top card is already known.
    pub(in crate::engine) fn impose_next_draw(
        &mut self,
        provider: &mut dyn DecisionProvider,
        player_id: &str,
    ) -> Result<(), EngineError> {
        if !provider.imposes_chance() || self.card_draw_is_prevented(player_id) {
            return Ok(());
        }
        self.impose_library_top(provider, player_id, "draw", 1)
    }
}
