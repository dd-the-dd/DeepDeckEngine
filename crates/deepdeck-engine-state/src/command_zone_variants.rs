//! State of the command-zone variants (CR 901 Planechase, CR 904
//! Archenemy, CR 902 Vanguard, CR 905 Conspiracy Draft): the planar and
//! scheme decks, the face-up planar cards and schemes, and the vanguards and
//! conspiracies their owners keep in the command zone for the game. These cards are no player's library, hand or command-zone
//! object a player can cast (CR 901.3, 904.3); they keep their own typed
//! state instead of joining `EnginePlayer::command_zone`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::CardInstance;

/// One player's planar or scheme deck, top card first (CR 901.3, 904.3).
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VariantDeck {
    pub owner_id: String,
    #[serde(default)]
    pub cards: Vec<CardInstance>,
}

/// The planar die rolls of the current turn (CR 901.9: each roll after the
/// first costs one more generic mana).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanarDieRolls {
    pub turn_number: u32,
    pub count: u32,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandZoneVariants {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub planar_decks: Vec<VariantDeck>,
    /// Face-up planes and phenomena (CR 901.5, 312.5); `controller` is the
    /// planar controller (CR 311.5, 901.6).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub face_up_planar_cards: Vec<CardInstance>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scheme_decks: Vec<VariantDeck>,
    /// Face-up schemes, set in motion and not yet turned face down or
    /// abandoned (CR 314.6, 701.33); `controller` is the owner (CR 314.5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub face_up_schemes: Vec<CardInstance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planar_die_rolls: Option<PlanarDieRolls>,
    /// Vanguards and face-up conspiracies (CR 902.5, 905.4): each stays in
    /// its owner's command zone for the whole game, face up, and its
    /// abilities are controlled by its owner (CR 902.6). They are no card a
    /// player may cast from the command zone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub owned_command_cards: Vec<CardInstance>,
    /// Each player's supplementary Attraction deck, top card first (CR
    /// 718.2); opened Attractions leave it face up (CR 701.51b).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attraction_decks: Vec<VariantDeck>,
    /// Each player's supplementary Contraption deck, top card first
    /// (Unstable Contraptions); assembled Contraptions leave it face up.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contraption_decks: Vec<VariantDeck>,
    /// The sprocket (1 to 3) each Contraption on the battlefield is assigned
    /// to, by instance id; a sprocket belongs to the Contraption's
    /// controller.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub contraption_sprockets: BTreeMap<String, u8>,
    /// The sprocket each player's CRANK! counter is on, by player id; a
    /// player absent from the map has not cranked yet.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub crank_counters: BTreeMap<String, u8>,
}

impl CommandZoneVariants {
    /// No planar or scheme card in the game.
    pub fn is_empty(&self) -> bool {
        self.planar_decks.is_empty()
            && self.face_up_planar_cards.is_empty()
            && self.scheme_decks.is_empty()
            && self.face_up_schemes.is_empty()
            && self.planar_die_rolls.is_none()
            && self.owned_command_cards.is_empty()
            && self.attraction_decks.is_empty()
            && self.contraption_decks.is_empty()
            && self.contraption_sprockets.is_empty()
            && self.crank_counters.is_empty()
    }

    /// The planar die rolls made this turn (CR 901.9).
    pub fn planar_die_rolls_this_turn(&self, turn_number: u32) -> u32 {
        self.planar_die_rolls
            .as_ref()
            .filter(|rolls| rolls.turn_number == turn_number)
            .map_or(0, |rolls| rolls.count)
    }

    /// Face-up planar cards, schemes, vanguards and conspiracies, the
    /// objects whose abilities function from the command zone (CR 311.4,
    /// 314.4, 902.6).
    pub fn face_up_cards(&self) -> impl Iterator<Item = &CardInstance> {
        self.face_up_planar_cards
            .iter()
            .chain(self.face_up_schemes.iter())
            .chain(self.owned_command_cards.iter())
    }
}
