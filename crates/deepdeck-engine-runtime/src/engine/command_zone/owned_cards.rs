//! Vanguards (CR 902) and conspiracies (CR 905): cards their owner keeps in
//! the command zone, face up, for the whole game. They are no deck card
//! (CR 902.3, 905.4), no planar or scheme deck card, and no card a player
//! may cast from the command zone. Their abilities are controlled by their
//! owner (CR 902.6) and function from the command zone (CR 113.6): a
//! triggered rule declares `triggerZone: command` and a static rule
//! `activeWhile: inZone(self, command)`, read by the shared card-zone trigger
//! publication and static collector (`zone_of_function`).

use super::*;

/// Whether a definition is a vanguard or a conspiracy: exactly one of those
/// card types before the type line's dash (CR 205.2a), with no other card
/// type beside it.
pub(in crate::engine) fn is_owned_command_card(definition: &CardDefinition) -> bool {
    let types = split_type_line(&definition.type_line)
        .map_or(definition.type_line.as_str(), |(types, _)| types);
    let mut words = types.split_whitespace();
    matches!(
        (words.next(), words.next()),
        (Some("Vanguard" | "Conspiracy"), None)
    )
}

impl GameEngine {
    /// Puts each player's vanguards and conspiracies into their command
    /// zone face up at the start of the game (CR 902.5, 905.4), each owned
    /// and controlled by that player.
    pub(super) fn setup_owned_command_cards(&mut self, players: &[PlayerDeck]) {
        self.state.command_zone_variants.owned_command_cards = players
            .iter()
            .flat_map(|player| {
                player
                    .cards
                    .iter()
                    .enumerate()
                    .filter(|(_, definition)| is_owned_command_card(definition))
                    .map(|(index, definition)| card_instance(&player.id, definition, index))
                    .collect::<Vec<_>>()
            })
            .collect();
    }

    /// The vanguards and conspiracies of players still in the game, each
    /// with its owner as the controller of its abilities (CR 902.6). A
    /// player who left the game takes their cards with them (CR 800.4a).
    pub(in crate::engine) fn owned_command_cards_in_game(&self) -> Vec<CardInstance> {
        self.state
            .command_zone_variants
            .owned_command_cards
            .iter()
            .filter(|card| {
                self.state
                    .players
                    .iter()
                    .any(|player| player.id == card.owner && !player.has_lost)
            })
            .map(|card| {
                let mut source = card.clone();
                source.controller = source.owner.clone();
                source
            })
            .collect()
    }

    /// The vanguards and conspiracies `player_id` owns and controls in the
    /// command zone, whose activated abilities that player may activate
    /// there (CR 902.6).
    pub(in crate::engine) fn owned_command_cards_of(&self, player_id: &str) -> Vec<CardInstance> {
        self.owned_command_cards_in_game()
            .into_iter()
            .filter(|card| card.owner == player_id)
            .collect()
    }

    /// Every card in the command zone whose activated abilities `player_id`
    /// may activate there: the vanguards and conspiracies above, and the
    /// commanders and other cards that player owns in the zone. An ability
    /// functions there only when its rule states it (`activationZone`).
    pub(in crate::engine) fn command_zone_activation_sources(
        &self,
        player_id: &str,
    ) -> Vec<CardInstance> {
        let mut sources = self.owned_command_cards_of(player_id);
        for card in self
            .state
            .players
            .iter()
            .filter(|player| player.id == player_id && !player.has_lost)
            .flat_map(|player| player.command_zone.iter())
        {
            if sources
                .iter()
                .all(|source| source.instance_id != card.instance_id)
            {
                // CR 108.4a: outside the battlefield and the stack, "you"
                // is the owner.
                let mut source = card.clone();
                source.controller = source.owner.clone();
                sources.push(source);
            }
        }
        sources
    }
}
