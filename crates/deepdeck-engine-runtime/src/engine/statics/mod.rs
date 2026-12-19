//! Static abilities: selectors and layered characteristics.

mod layers;
mod selectors;

pub(in crate::engine) use selectors::StaticModifierFrame;
#[cfg(test)]
pub(in crate::engine) use selectors::{
    printed_board_fact_collections, static_modifier_collections,
};
