//! What players know about the order of a hidden library (CR 401.2).
//!
//! A `knownLibraryCards` record lists, top first, the cards of one library
//! whose identity and position one viewer knows. It survives the changes
//! that viewer can follow: cards leaving the library (CR 401.2 keeps the
//! remaining order) and an order the viewer chose for cards it already knew.
//! A shuffle, a card put into the library, or a reorder the viewer did not
//! choose makes that viewer forget the library.

use super::super::*;

impl GameEngine {
    /// The knowledge records of `player_id`'s library, for a later
    /// [`Self::reconcile_known_library_cards`].
    pub(in crate::engine) fn known_library_records(&self, player_id: &str) -> Vec<Value> {
        self.state
            .rule_modifiers
            .iter()
            .filter(|modifier| is_record_of(modifier, player_id))
            .cloned()
            .collect()
    }

    /// The player who chose the order an instruction gave the cards it put
    /// into a library: the maker of its recorded order decision, otherwise
    /// the controller of the resolving object (CR 608.2d).
    pub(in crate::engine) fn library_arranger(
        &self,
        effect: &Value,
        stack_object: &StackObject,
    ) -> String {
        effect["order"]["decisionId"]
            .as_str()
            .filter(|_| value_kind(&effect["order"]) == Some("decisionOrder"))
            .and_then(|decision_id| {
                self.state.events.iter().rev().find(|event| {
                    event.kind == "resolutionChoiceMade"
                        && event.detail["decisionId"].as_str() == Some(decision_id)
                        && event.detail["stackId"].as_str() == Some(stack_object.id.as_str())
                })
            })
            .and_then(|event| event.player_id.clone())
            .unwrap_or_else(|| stack_object.controller.clone())
    }

    /// Updates the records of `player_id`'s library after one instruction
    /// changed it from `before` (bottom first). A record the instruction
    /// itself created or already updated (`records_before` no longer holds
    /// it) is current and stays as it is.
    pub(in crate::engine) fn reconcile_known_library_cards(
        &mut self,
        player_id: &str,
        before: &[String],
        records_before: &[Value],
        arranger: &str,
    ) {
        let Ok(player_index) = self.player_index(player_id) else {
            self.forget_known_library_cards(player_id);
            return;
        };
        let after = self.state.players[player_index]
            .library
            .iter()
            .map(|card| card.instance_id.clone())
            .collect::<Vec<_>>();
        let after_ids = after.iter().map(String::as_str).collect::<BTreeSet<_>>();
        let before_ids = before.iter().map(String::as_str).collect::<BTreeSet<_>>();
        let added = after_ids.iter().any(|id| !before_ids.contains(id));
        let remaining_before = before
            .iter()
            .map(String::as_str)
            .filter(|id| after_ids.contains(id))
            .collect::<Vec<_>>();
        let only_removed = !added
            && remaining_before
                .iter()
                .copied()
                .eq(after.iter().map(String::as_str));
        for modifier in &mut self.state.rule_modifiers {
            if !is_record_of(modifier, player_id) || !records_before.contains(modifier) {
                continue;
            }
            let known = modifier["cardInstanceIds"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect::<BTreeSet<_>>();
            // The arranger followed its own order when every card it moved
            // was a card it knew: the cards it did not know kept their order.
            let arranged_known_cards = !added
                && modifier["viewerId"].as_str() == Some(arranger)
                && remaining_before
                    .iter()
                    .copied()
                    .filter(|id| !known.contains(*id))
                    .eq(after
                        .iter()
                        .map(String::as_str)
                        .filter(|id| !known.contains(*id)));
            let still_known = if only_removed || arranged_known_cards {
                after
                    .iter()
                    .rev()
                    .filter(|id| known.contains(id.as_str()))
                    .cloned()
                    .map(Value::String)
                    .collect()
            } else {
                Vec::new()
            };
            modifier["cardInstanceIds"] = Value::Array(still_known);
        }
        self.state.rule_modifiers.retain(|modifier| {
            !is_record_of(modifier, player_id)
                || modifier["cardInstanceIds"]
                    .as_array()
                    .is_some_and(|known| !known.is_empty())
        });
    }

    /// A card left the top of `player_id`'s library where every viewer saw
    /// it go: only that card leaves their knowledge.
    pub(in crate::engine) fn forget_known_library_card(&mut self, player_id: &str, card_id: &str) {
        for modifier in &mut self.state.rule_modifiers {
            if !is_record_of(modifier, player_id) {
                continue;
            }
            if let Some(known) = modifier["cardInstanceIds"].as_array_mut() {
                known.retain(|id| id.as_str() != Some(card_id));
            }
        }
        self.state.rule_modifiers.retain(|modifier| {
            !is_record_of(modifier, player_id)
                || modifier["cardInstanceIds"]
                    .as_array()
                    .is_some_and(|known| !known.is_empty())
        });
    }
}

fn is_record_of(modifier: &Value, player_id: &str) -> bool {
    value_kind(modifier) == Some("knownLibraryCards")
        && modifier["playerId"].as_str() == Some(player_id)
}
