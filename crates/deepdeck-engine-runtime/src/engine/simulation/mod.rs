//! Random-client simulation: seeded random games, decision traces, audit
//! findings and run summaries.

mod client_pool;
mod games;
mod runs;

pub use client_pool::*;
pub use games::*;
pub use runs::*;
