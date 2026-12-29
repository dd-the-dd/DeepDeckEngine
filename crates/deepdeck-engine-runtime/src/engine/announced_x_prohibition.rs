//! Cast prohibitions that read the mana value of a spell with {X} in its
//! cost. On the stack that mana value includes the announced X (CR 202.3e),
//! so the prohibition is checked for each announced value; the spell may be
//! begun as long as one value makes it legal (CR 601.3e).
use super::*;

/// The announced values tried before a spell is held to be prohibited
/// whatever X is.
const LAST_TRIED_X: i64 = 20;

pub(super) fn cost_has_x(card: &CardDefinition) -> bool {
    card.mana_cost.contains("{X}")
}

fn reads_mana_value(filter: &Value) -> bool {
    match filter {
        Value::Object(fields) => {
            matches!(
                value_kind(filter),
                Some("manaValueOf" | object_predicate::MANA_VALUE_PARITY)
            ) || fields.values().any(reads_mana_value)
        }
        Value::Array(values) => values.iter().any(reads_mana_value),
        _ => false,
    }
}

impl GameEngine {
    fn announced_x_prohibited(&self, player_id: &str, card: &CardDefinition, x: i64) -> bool {
        let mut announced = card.clone();
        announced.mana_cost = card.mana_cost.replace("{X}", &format!("{{{x}}}"));
        self.shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                modifier.get("where").is_some_and(|filter| {
                    // Another characteristic (`with {X} in its mana cost`)
                    // is read from the printed cost.
                    let read = if reads_mana_value(filter) {
                        &announced
                    } else {
                        card
                    };
                    self.static_cast_prohibition_applies(source, modifier, player_id, Some(read))
                })
            })
    }

    pub(super) fn every_announced_x_prohibited(
        &self,
        player_id: &str,
        card: &CardDefinition,
    ) -> bool {
        (0..=LAST_TRIED_X).all(|x| self.announced_x_prohibited(player_id, card, x))
    }

    /// Whether the X already announced in `decisions` makes the cast illegal.
    pub(super) fn announced_cast_prohibited(
        &self,
        player_id: &str,
        card: &CardDefinition,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        cost_has_x(card)
            && self.announced_x_prohibited(
                player_id,
                card,
                decisions.get("xValue").and_then(Value::as_i64).unwrap_or(0),
            )
    }

    /// The casting declarations whose announced X no static prohibits.
    pub(super) fn retain_castable_announcements(
        &self,
        player_id: &str,
        card: &CardDefinition,
        mut declarations: Vec<CastingDeclaration>,
    ) -> Vec<CastingDeclaration> {
        if cost_has_x(card) {
            declarations.retain(|declaration| {
                !self.announced_cast_prohibited(player_id, card, &declaration.decisions)
            });
        }
        declarations
    }
}
