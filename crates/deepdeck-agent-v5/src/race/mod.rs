//! Who wins first: the value of a position as a race between the two players. A study: no decision of v5 asks it
//! anything, and it asks nothing of v5's playouts. Nothing here is drawn at random.

pub mod asked;
pub mod belief;
mod bits;
pub mod cells;
pub mod clock;
pub mod duel;
pub mod game;
pub mod grid;
pub mod hands;
pub mod opened;
pub mod plans;
pub mod position;
pub mod probe;
pub mod quick;
pub mod ranked;
pub mod read;
pub mod routes;
pub mod search;
pub mod solve;
#[cfg(test)]
mod tests;
pub mod told;
