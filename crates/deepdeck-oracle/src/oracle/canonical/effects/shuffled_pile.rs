//! Lowers the shuffled pile of `automata/shuffled_pile.rs`: `gatherPile`
//! binds the whole pile or nothing, then two ordinary card moves exile it
//! face down and put it back on top of the library in a random order.
use super::super::*;

const PILE: &str = "gatheredPile";
const EXILED_PILE: &str = "exiledPile";

pub(in crate::oracle::canonical) fn lower_shuffled_pile(count: i64, player: Value) -> Vec<Value> {
    vec![
        json!({
            "kind": "gatherPile",
            "object": self_ref(),
            "zone": library(player.clone()),
            "count": count,
            "bind": PILE,
        }),
        json!({
            "kind": "moveCards",
            "cards": bound_objects(PILE),
            "to": { "kind": "exile", "player": player.clone(), "faceDown": true },
            "bind": EXILED_PILE,
        }),
        json!({
            "kind": "moveCards",
            "cards": bound_objects(EXILED_PILE),
            "to": { "kind": "library", "player": player, "position": "top" },
            "order": { "kind": "random" },
        }),
    ]
}
