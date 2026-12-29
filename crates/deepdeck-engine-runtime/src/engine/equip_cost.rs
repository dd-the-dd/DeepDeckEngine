//! The reduction an equip ability gives its own cost (`This ability costs {1}
//! less to activate for each color of the creature it targets`, CR 601.2f via
//! 602.2b). The target is already chosen when the cost is determined.

use super::*;

const COLORS: [&str; 5] = ["white", "blue", "black", "red", "green"];

/// The reduction fields of an equip ability.
pub(super) fn equip_reduction_supported(ability: &Value) -> bool {
    ability
        .get("manaCostReduction")
        .is_none_or(numeric_expression_supported)
        && ability
            .get("activationCostModifiers")
            .is_none_or(|modifiers| {
                modifiers.as_array().is_some_and(|modifiers| {
                    !modifiers.is_empty()
                        && modifiers.iter().all(|modifier| {
                            value_kind(modifier) == Some("reduceManaCost")
                                && numeric_expression_supported(&modifier["amount"])
                                && modifier.get("condition").is_some_and(condition_supported)
                                && modifier.get("targetCondition").is_none()
                        })
                })
            })
        && ability.get("targetCostReduction").is_none_or(|reduction| {
            matches!(
                reduction["characteristic"].as_str(),
                Some("colors" | "power")
            ) && integer_value(&reduction["amountPer"]).is_some_and(|amount| amount > 0)
        })
}

impl GameEngine {
    /// The generic mana `ability` of `equipment` costs less when `player_id`
    /// activates it targeting `target_id`.
    pub(super) fn equip_own_cost_reduction(
        &self,
        ability: &Value,
        equipment: &CardInstance,
        player_id: &str,
        target_id: &str,
    ) -> i32 {
        let decisions = BTreeMap::new();
        let amount = |expression: &Value| {
            self.numeric_expression_with_source_and_decisions(
                expression,
                player_id,
                Some(equipment),
                &decisions,
            )
            .unwrap_or(0)
            .max(0)
        };
        let fixed = ability.get("manaCostReduction").map_or(0, &amount);
        let conditional = ability["activationCostModifiers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|modifier| {
                self.condition_value_with_source(
                    &modifier["condition"],
                    player_id,
                    &decisions,
                    Some(equipment),
                )
            })
            .map(|modifier| amount(&modifier["amount"]))
            .fold(0_i32, i32::saturating_add);
        let targeted = ability
            .get("targetCostReduction")
            .and_then(|reduction| {
                let (player, index) = self.permanent_position(target_id)?;
                let creature = &self.state.players[player].battlefield[index];
                let count = match reduction["characteristic"].as_str()? {
                    "power" => self.current_power(creature).max(0),
                    "colors" => {
                        let colors = COLORS
                            .iter()
                            .filter(|color| {
                                self.permanent_matches_effective_filter(
                                    creature,
                                    &json!({ "kind": "colorContains", "value": color }),
                                )
                            })
                            .count();
                        i32::try_from(colors).ok()?
                    }
                    _ => return None,
                };
                Some(count.saturating_mul(integer_value(&reduction["amountPer"])?))
            })
            .unwrap_or(0);
        fixed.saturating_add(conditional).saturating_add(targeted)
    }
}
