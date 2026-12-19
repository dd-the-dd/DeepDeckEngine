//! Which legal payment automatic payment prefers: the one that leaves the
//! untapped sources best able to cast the rest of the payer's hand.
//!
//! The rest of the hand asks for colors (the colored symbols of its nonland
//! cards' mana costs). A source's preference cost is what spending it takes
//! away from that demand: for each color it can produce, the hand's demand
//! for that color divided by the number of sources that produce it. Sources
//! whose colors the hand does not need cost nothing and are spent first; the
//! last source of a needed color is spent last. This only orders the
//! sources the payment searches try; it never adds or removes a candidate,
//! so the set of legal payments is unchanged.
use super::*;

/// White, blue, black, red and green, in that order.
const COLORS: [&str; 5] = ["W", "U", "B", "R", "G"];

/// The rest of the hand's colored symbols per color (see `COLORS`).
pub(super) type HandColorDemand = [u32; 5];

/// Per-color preference weights: the demand of a color over its supply.
pub(super) type ColorWeights = [u32; 5];

fn color_index(symbol: &str) -> Option<usize> {
    COLORS.iter().position(|color| *color == symbol)
}

/// Adds every colored symbol of a canonical mana cost to `demand`. A hybrid
/// symbol (`{W/U}`, `{2/W}`, `{W/P}`) asks for each of its colors.
pub(super) fn add_mana_cost_demand(mana_cost: &str, demand: &mut HandColorDemand) {
    let mut inside = false;
    let mut seen = [false; 5];
    for character in mana_cost.chars() {
        match character {
            '{' => {
                inside = true;
                seen = [false; 5];
            }
            '}' => inside = false,
            _ if inside => {
                let index = match character.to_ascii_uppercase() {
                    'W' => Some(0),
                    'U' => Some(1),
                    'B' => Some(2),
                    'R' => Some(3),
                    'G' => Some(4),
                    _ => None,
                };
                if let Some(index) = index
                    && !seen[index]
                {
                    seen[index] = true;
                    demand[index] += 1;
                }
            }
            _ => {}
        }
    }
}

/// The weights of `demand` against `supply`, the number of sources that
/// can produce each color. A demanded color nobody produces weighs nothing:
/// no payment choice can keep it.
pub(super) fn color_weights(demand: &HandColorDemand, supply: &[u32; 5]) -> ColorWeights {
    let mut weights = [0; 5];
    for index in 0..COLORS.len() {
        if demand[index] > 0 && supply[index] > 0 {
            weights[index] = demand[index].saturating_mul(1_000) / supply[index];
        }
    }
    weights
}

/// The colors (as `COLORS` flags) among `symbols`.
pub(super) fn produced_colors<'a>(symbols: impl IntoIterator<Item = &'a String>) -> [bool; 5] {
    let mut colors = [false; 5];
    for symbol in symbols {
        if let Some(index) = color_index(symbol) {
            colors[index] = true;
        }
    }
    colors
}

/// Adds one source's colors to the per-color source count.
pub(super) fn add_supply(supply: &mut [u32; 5], colors: &[bool; 5]) {
    for (count, produced) in supply.iter_mut().zip(colors) {
        if *produced {
            *count += 1;
        }
    }
}

/// What spending a source that produces `colors` takes from the hand.
pub(super) fn preference_cost(weights: &ColorWeights, colors: &[bool; 5]) -> u32 {
    weights
        .iter()
        .zip(colors)
        .filter(|(_, produced)| **produced)
        .map(|(weight, _)| *weight)
        .fold(0_u32, u32::saturating_add)
}

impl GameEngine {
    /// The colored symbols of the nonland cards in `player_index`'s hand,
    /// leaving out one copy of the card the mana is spent on (it is still in
    /// hand while its casting is offered).
    pub(super) fn hand_color_demand(
        &self,
        player_index: usize,
        spending_card: Option<&CardDefinition>,
    ) -> HandColorDemand {
        let mut demand = [0; 5];
        let Some(player) = self.state.players.get(player_index) else {
            return demand;
        };
        let mut spending_card_skipped = spending_card.is_none();
        for card in &player.hand {
            if !spending_card_skipped
                && spending_card.is_some_and(|spending| {
                    spending.id == card.definition.id && spending.name == card.definition.name
                })
            {
                spending_card_skipped = true;
                continue;
            }
            if is_land(&card.definition) {
                continue;
            }
            add_mana_cost_demand(&card.definition.mana_cost, &mut demand);
        }
        demand
    }
}
