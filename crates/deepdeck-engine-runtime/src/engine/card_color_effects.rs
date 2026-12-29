//! Colour effects over cards outside the battlefield and spells (CR 105.2c,
//! 105.3, 613.1e): a static ability of a permanent that sets or adds colours
//! of objects in every zone.
//!
//! ```text
//! { kind: setCardColors | addCardColors, cards: POPULATION, colors: COLORS }
//! POPULATION := cardsOutsideBattlefield { owner? } | spellsOnStack
//!             | cardsInZone { zone } | union { sets }
//! COLORS     := [W|U|B|R|G ...] | storedColor { decisionId }
//! ```
//!
//! Every colour read of a card off the battlefield goes through its
//! definition (`card_color_symbols`), so the effect is materialized there:
//! each state-based-action pass strips the markers it recorded and records
//! the active effects again, in the order of their sources, before the
//! object's own colour markers. A resolved colour effect recorded later on
//! the object therefore stays later in timestamp order (CR 613.7). On the
//! battlefield the same effect is the `setColor` / `addColor` static of the
//! permanents, read by `permanent_color_symbols`.

use super::*;

pub(super) const SET_CARD_COLORS: &str = "setCardColors";
pub(super) const ADD_CARD_COLORS: &str = "addCardColors";
/// The key recording which source materialized a colour marker.
const COLOR_EFFECT_SOURCE: &str = "colorEffectFrom";

/// The colours a static colour effect states: colour symbols (none for
/// colorless), or the colour its source stored as it entered.
pub(super) fn static_colors_supported(colors: &Value) -> bool {
    match colors {
        Value::Array(colors) => colors
            .iter()
            .all(|color| matches!(color.as_str(), Some("W" | "U" | "B" | "R" | "G"))),
        _ => value_kind(colors) == Some("storedColor") && colors["decisionId"].is_string(),
    }
}

/// `setCardColors` / `addCardColors`.
pub(super) fn card_color_effect_supported(modifier: &Value) -> bool {
    effective_rules::colored_card_population_supported(&modifier["cards"])
        && static_colors_supported(&modifier["colors"])
}

/// The colour symbols of a supported `colors` value; `None` when the stored
/// colour is missing (the source has not chosen one).
pub(super) fn static_color_symbols(source: &CardInstance, colors: &Value) -> Option<Vec<String>> {
    match colors {
        Value::Array(colors) => Some(
            colors
                .iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect(),
        ),
        _ => {
            let stored = stored_decision_value(&source.definition, colors["decisionId"].as_str()?)?;
            let upper = stored.to_ascii_uppercase();
            if matches!(upper.as_str(), "W" | "U" | "B" | "R" | "G") {
                Some(vec![upper])
            } else {
                color_name_to_symbol(stored).map(|symbol| vec![symbol.to_string()])
            }
        }
    }
}

fn materialized(card: &CardInstance) -> bool {
    card.definition
        .rules
        .iter()
        .any(|rule| rule.get(COLOR_EFFECT_SOURCE).is_some())
}

impl GameEngine {
    /// Recompute the colour markers the active card colour effects give to
    /// cards outside the battlefield and to spells.
    pub(super) fn refresh_card_color_effects(&mut self) {
        let printed = self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .flat_map(|source| source.definition.rules.iter())
            .filter_map(|rule| rule["modifiers"].as_array())
            .flatten()
            .any(|modifier| {
                matches!(
                    value_kind(modifier),
                    Some(SET_CARD_COLORS | ADD_CARD_COLORS)
                )
            });
        let any_marked = self
            .state
            .stack
            .iter()
            .any(|object| materialized(&object.card))
            || self.state.players.iter().any(|player| {
                [
                    &player.hand,
                    &player.graveyard,
                    &player.library,
                    &player.exile,
                    &player.battlefield,
                    &player.command_zone,
                ]
                .into_iter()
                .flatten()
                .any(materialized)
            });
        if !printed && !any_marked {
            return;
        }
        let modifiers = if printed {
            self.battlefield_static_modifiers()
                .into_iter()
                .filter(|(_, modifier)| {
                    matches!(
                        value_kind(modifier),
                        Some(SET_CARD_COLORS | ADD_CARD_COLORS)
                    )
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let markers = |card: &CardInstance, zone: &str, holder: &str| -> Vec<Value> {
            modifiers
                .iter()
                .filter(|(source, modifier)| {
                    self.card_population_contains(source, &modifier["cards"], card, zone, holder)
                })
                .filter_map(|(source, modifier)| {
                    let colors = static_color_symbols(source, &modifier["colors"])?;
                    let kind = if value_kind(modifier) == Some(SET_CARD_COLORS) {
                        effect_domains::COLOR_SET_MARKER
                    } else {
                        effect_domains::COLOR_ADD_MARKER
                    };
                    Some(json!({
                        "kind": kind,
                        "colors": colors,
                        COLOR_EFFECT_SOURCE: source.instance_id,
                    }))
                })
                .collect()
        };
        let stack_markers = self
            .state
            .stack
            .iter()
            .map(|object| {
                if stack_object_is_spell(object) {
                    markers(&object.card, "stack", &object.controller)
                } else {
                    Vec::new()
                }
            })
            .collect::<Vec<_>>();
        let zone_markers = self
            .state
            .players
            .iter()
            .map(|player| {
                [
                    ("hand", &player.hand),
                    ("graveyard", &player.graveyard),
                    ("library", &player.library),
                    ("exile", &player.exile),
                    ("command", &player.command_zone),
                ]
                .map(|(zone, cards)| {
                    cards
                        .iter()
                        .map(|card| markers(card, zone, &player.id))
                        .collect::<Vec<_>>()
                })
            })
            .collect::<Vec<_>>();
        let replace = |card: &mut CardInstance, recorded: Vec<Value>| {
            if recorded.is_empty() && !materialized(card) {
                return;
            }
            card.definition
                .rules
                .retain(|rule| rule.get(COLOR_EFFECT_SOURCE).is_none());
            let mut rules = recorded;
            rules.append(&mut card.definition.rules);
            card.definition.rules = rules;
        };
        for (object, recorded) in self.state.stack.iter_mut().zip(stack_markers) {
            replace(&mut object.card, recorded);
        }
        for (player, zones) in self.state.players.iter_mut().zip(zone_markers) {
            // Permanents read their colours through the battlefield statics.
            for permanent in &mut player.battlefield {
                replace(permanent, Vec::new());
            }
            let [hand, graveyard, library, exile, command] = zones;
            for (cards, recorded) in [
                (&mut player.hand, hand),
                (&mut player.graveyard, graveyard),
                (&mut player.library, library),
                (&mut player.exile, exile),
                (&mut player.command_zone, command),
            ] {
                for (card, markers) in cards.iter_mut().zip(recorded) {
                    replace(card, markers);
                }
            }
        }
    }
}
