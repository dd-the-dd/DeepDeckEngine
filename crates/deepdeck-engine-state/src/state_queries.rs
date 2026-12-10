//! Pure queries of a game state. The engine's methods of the same names
//! delegate here.

use crate::{CardInstance, EngineError, GameState};

impl GameState {
    /// The index of the player with this id.
    pub fn player_index(&self, player_id: &str) -> Result<usize, EngineError> {
        self.players
            .iter()
            .position(|player| player.id == player_id)
            .ok_or_else(|| EngineError::new(format!("unknown player: {player_id}")))
    }

    /// The number of players who have not lost the game.
    pub fn live_player_count(&self) -> usize {
        self.players
            .iter()
            .filter(|player| !player.has_lost)
            .count()
    }

    /// The next player in turn order after `player_index` who has not lost,
    /// or `player_index` itself when every other player has.
    pub fn next_live_player_index(&self, player_index: usize) -> usize {
        let player_count = self.players.len();
        for offset in 1..=player_count {
            let candidate = (player_index + offset) % player_count;
            if !self.players[candidate].has_lost {
                return candidate;
            }
        }
        player_index
    }

    /// The position of a card in a player's hand.
    pub fn hand_position(
        &self,
        player_index: usize,
        instance_id: &str,
    ) -> Result<usize, EngineError> {
        self.players[player_index]
            .hand
            .iter()
            .position(|card| card.instance_id == instance_id)
            .ok_or_else(|| EngineError::new(format!("card is not in hand: {instance_id}")))
    }

    /// A card in any zone other than the battlefield and the stack.
    pub fn card_outside_battlefield(&self, instance_id: &str) -> Option<&CardInstance> {
        self.players.iter().find_map(|player| {
            player
                .library
                .iter()
                .chain(&player.hand)
                .chain(&player.graveyard)
                .chain(&player.exile)
                .chain(&player.sideboard)
                .chain(&player.command_zone)
                .find(|card| card.instance_id == instance_id)
        })
    }

    /// Whether `viewer` may see the front face of a card in exile (CR
    /// 406.3): a face-up exiled card is public; a face-down one only
    /// through a visibility grant (`knownHiddenCard`) of that viewer for
    /// that card in exile, still in force this turn. A card no longer in
    /// exile is a new object the grant does not follow (CR 400.7).
    pub fn exiled_card_visible_to(&self, viewer: &str, card: &CardInstance) -> bool {
        if card.flags.get("faceDown") != Some(&true) {
            return true;
        }
        let in_exile = self.players.iter().any(|player| {
            player
                .exile
                .iter()
                .any(|exiled| exiled.instance_id == card.instance_id)
        });
        in_exile
            && self.rule_modifiers.iter().any(|modifier| {
                modifier["kind"].as_str() == Some("knownHiddenCard")
                    && modifier["viewerId"].as_str() == Some(viewer)
                    && modifier["cardInstanceId"].as_str() == Some(card.instance_id.as_str())
                    && modifier["zone"].as_str() == Some("exile")
                    && modifier["expiresAfterTurn"]
                        .as_u64()
                        .is_none_or(|turn| turn >= u64::from(self.turn_number))
            })
    }
}
