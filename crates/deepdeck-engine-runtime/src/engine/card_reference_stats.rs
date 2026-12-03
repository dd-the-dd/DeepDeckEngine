//! `powerOf` / `toughnessOf` of a referenced card that is no battlefield
//! permanent (CR 208.1, 400.7, 608.2h).
//!
//! `Return target Elf card from your graveyard to your hand. You gain life
//! equal to that card's power.`: the declared card target keeps its physical
//! identity in the zone the move put it in, and a card outside the
//! battlefield has its printed power and toughness (a card without one reads
//! 0, as `manaValueOf` reads a card's printed mana cost). A card that a move
//! put onto the battlefield is read as the card it was: its printed
//! characteristics, never the permanent's later modifications. A player or a
//! stack object is no such card and has no value.
use super::*;

impl GameEngine {
    pub(in crate::engine) fn card_reference_printed_stat(
        &self,
        expression: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Option<i32> {
        let TargetRef::Card { instance_id } =
            self.resolve_target(&expression["object"], stack_object, bindings)?
        else {
            return None;
        };
        let definition = match self.card_outside_battlefield(&instance_id) {
            Some(card) => &card.definition,
            None => {
                let (player_index, card_index) = self.permanent_position(&instance_id)?;
                let permanent = &self.state.players[player_index].battlefield[card_index];
                permanent
                    .printed_definition
                    .as_ref()
                    .unwrap_or(&permanent.definition)
            }
        };
        Some(if value_kind(expression) == Some("powerOf") {
            parse_stat(&definition.power)
        } else {
            parse_stat(&definition.toughness)
        })
    }
}
