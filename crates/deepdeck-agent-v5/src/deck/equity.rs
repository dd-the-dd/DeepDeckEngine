//! Port of `equity.py`: the equity of a race.

use deepdeck_net::pynum::pymin;

pub const NO_CLOCK: f64 = 12.0;
const RACE_SCALE: f64 = 4.0;

/// Equity of a race, from -1 (we surely lose) to +1 (we surely win).
pub fn race_equity(our_turns: f64, their_turns: f64, our_turn: bool) -> f64 {
    let margin = pymin(their_turns, NO_CLOCK) - pymin(our_turns, NO_CLOCK)
        + if our_turn { 0.5 } else { -0.5 };
    (margin / RACE_SCALE).tanh()
}
