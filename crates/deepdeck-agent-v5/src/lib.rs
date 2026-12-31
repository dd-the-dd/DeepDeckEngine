//! The v5 agent's search on the Petri net, ported from DeepDeckLearner (commit `72f6521a`).
//!
//! A decision comes in as data and an answer goes out: no I/O, clock, thread or environment inside, but for `native`,
//! which a native caller may use. The
//! caller's `deepdeck_net::stop::Breath` ends a reading that has no time left (`Stop::OutOfTime`), and every
//! `pyrandom::Random` starts from a seed the caller gives. The parity rules are `deepdeck_net`'s.
//!
//! A reader shared by others (`Seat`, `WinShare`, `Mover`) is held in an `Rc`, answers through `&self` and
//! keeps its tables in `RefCell`s, never borrowed across a call to another reader. One thread owns one set
//! of readers; threads share the net and its kernel only (`Live::fork`).
#![allow(unused, clippy::all)] // while files are still to port: the last coder removes this line

pub mod agent;
pub mod deck;
pub mod later;
pub mod native;
pub mod outside;
pub mod race;
pub mod search;
