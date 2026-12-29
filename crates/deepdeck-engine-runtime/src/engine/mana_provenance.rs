//! The permanent that produced each spent mana, for the subtypes Oracle text
//! asks about (`if mana from a Treasure was spent to cast it`, CR 106.3,
//! 601.2h).
//!
//! A unit of mana carries its producer's recorded subtypes from the moment it
//! is added, as the producer was before the costs of its mana ability (a
//! Treasure sacrifices itself). Paying publishes how many units of each
//! subtype were spent on the paid object; the cast record reads that.

use super::*;

/// The subtypes recorded, as the parser's `RECORDED_MANA_SOURCES`.
pub(super) const RECORDED_SUBTYPES: [&str; 2] = ["Treasure", "Cave"];

/// The unit attribute of mana a permanent of recorded subtypes produced. It
/// restricts no use of the mana.
pub(super) const PRODUCED_BY_SUBTYPES: &str = "producedBySubtypes";

const SPENT_EVENT: &str = "manaFromSubtypesSpent";

/// The cast decision holding the spent mana of one recorded subtype.
fn decision_key(subtype: &str) -> String {
    format!("manaSpentFromSubtype:{subtype}")
}

/// The record key of `producedBySubtype`, next to the mana symbols and
/// `total` (`mana_payment.rs`).
pub(super) fn record_key(subtype: &str) -> Option<&'static str> {
    match subtype {
        "Treasure" => Some("from:Treasure"),
        "Cave" => Some("from:Cave"),
        _ => None,
    }
}

/// The spent mana a cast record holds for one `from:SUBTYPE` key; `None` for
/// any other key.
pub(super) fn counted_from_decisions(
    decisions: &BTreeMap<String, Value>,
    key: &str,
) -> Option<i32> {
    let subtype = key.strip_prefix("from:")?;
    Some(
        decisions
            .get(&decision_key(subtype))
            .and_then(integer_value)
            .unwrap_or(0),
    )
}

/// The recorded subtypes `producer` has now.
pub(super) fn recorded_subtypes(producer: &CardInstance) -> Vec<&'static str> {
    RECORDED_SUBTYPES
        .into_iter()
        .filter(|subtype| {
            matches_card_filter(
                object_predicate::DefinitionView::for_permanent(producer),
                &json!({ "kind": "subtypeContains", "value": subtype }),
            )
        })
        .collect()
}

/// Marks the unit attributes of mana `producer` adds.
pub(super) fn mark_unit_attributes(attributes: &mut Option<Value>, producer: &CardInstance) {
    let subtypes = recorded_subtypes(producer);
    if subtypes.is_empty() {
        return;
    }
    let attributes = attributes.get_or_insert_with(|| json!({}));
    if let Some(attributes) = attributes.as_object_mut() {
        attributes.insert(PRODUCED_BY_SUBTYPES.to_string(), json!(subtypes));
    }
}

/// The recorded subtypes of one unit in a mana pool.
fn unit_subtypes(mana: &FloatingMana) -> Vec<&'static str> {
    let recorded = mana
        .spend_restriction
        .as_ref()
        .and_then(|attributes| attributes[PRODUCED_BY_SUBTYPES].as_array());
    RECORDED_SUBTYPES
        .into_iter()
        .filter(|subtype| {
            recorded.is_some_and(|recorded| recorded.iter().any(|value| value == subtype))
        })
        .collect()
}

impl GameEngine {
    /// Publishes the recorded subtypes of the pool units `indices` a payment
    /// for `action` is about to remove.
    pub(super) fn publish_pool_mana_provenance(
        &mut self,
        player_index: usize,
        action: &LegalAction,
        indices: &[usize],
    ) {
        let subtypes = indices
            .iter()
            .filter_map(|index| self.state.players[player_index].mana_pool.get(*index))
            .flat_map(unit_subtypes)
            .collect::<Vec<_>>();
        self.publish_spent_subtypes(action, &subtypes);
    }

    /// Publishes the recorded subtypes of `amount` mana `producer` adds and
    /// the payment for `action` spends at once.
    pub(super) fn publish_produced_mana_provenance(
        &mut self,
        action: &LegalAction,
        producer: &CardInstance,
        amount: usize,
    ) {
        let subtypes = recorded_subtypes(producer)
            .into_iter()
            .flat_map(|subtype| std::iter::repeat_n(subtype, amount))
            .collect::<Vec<_>>();
        self.publish_spent_subtypes(action, &subtypes);
    }

    fn publish_spent_subtypes(&mut self, action: &LegalAction, subtypes: &[&str]) {
        if subtypes.is_empty() {
            return;
        }
        self.record_event(
            SPENT_EVENT,
            Some(action.player_id.clone()),
            action.card_instance_id.clone(),
            json!({ "subtypes": subtypes }),
        );
    }

    /// Writes into a cast's decisions what its payment published since
    /// `first_event`. A mana ability paid for during that payment names its
    /// own source, not the spell.
    pub(super) fn record_cast_mana_provenance(
        &self,
        first_event: usize,
        action: &LegalAction,
        decisions: &mut BTreeMap<String, Value>,
    ) {
        for subtype in RECORDED_SUBTYPES {
            let spent = self
                .state
                .events
                .iter()
                .skip(first_event)
                .filter(|event| {
                    event.kind == SPENT_EVENT && event.card_instance_id == action.card_instance_id
                })
                .flat_map(|event| event.detail["subtypes"].as_array().into_iter().flatten())
                .filter(|value| *value == subtype)
                .count();
            if spent > 0 {
                decisions.insert(decision_key(subtype), Value::from(spent));
            }
        }
    }
}
