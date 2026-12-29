//! Port of `land_play.py`: what a card does for a burst of lands (`card_behaviour`).
//!
//! The play-out itself (`LandPlay`, `LandEngine`) is not ported: only `LineSearch.finish`, which v5 never calls, asks for it.

use deepdeck_net::{Ir, Map, Sym, sym};

/// The actions of `card_behaviour` that `line_combos` reads.
#[derive(Clone, Debug, Default)]
pub struct Behaviour {
    pub draw: bool,
    /// It puts every land of the hand into play.
    pub dump: bool,
    /// It digs: how many stops, and what stops it.
    pub reveal: Option<(i64, Ir)>,
}

pub fn card_behaviour(graph: &Ir, nodes: &Map<Sym, Ir>, side: Sym, name: Sym) -> Behaviour {
    let (hand, lands) = (sym!("res:{side}:hand"), sym!("res:{side}:lands"));
    let node = |id: &Ir| {
        id.sym()
            .and_then(|id| nodes.get(&id))
            .unwrap_or(&deepdeck_net::ir::NULL)
    };
    let mine = |e: &&Ir| {
        e.get("side").sym() == Some(side) && e.get("provenance").get("card").sym() == Some(name)
    };
    let mut found = Behaviour::default();
    for edge in graph.get("edges").items().iter().filter(mine) {
        let (kind, to, quantity) = (
            edge.get("type").text(),
            edge.get("to").sym(),
            edge.get("quantity"),
        );
        let via = node(edge.get("via"));
        if kind == "moves"
            && edge.get("from").sym() == Some(hand)
            && to == Some(lands)
            && via.get("abilityType").text() == "triggeredAbility"
        {
            found.dump = true;
        }
        if kind != "produces" || to != Some(hand) {
            continue;
        }
        let source = node(edge.get("from"))
            .get("abilityType")
            .or(via.get("abilityType"));
        if matches!(source.text(), "triggeredAbility" | "activatedAbility") {
            continue; // a creature's trigger or activation is not a spell to cast
        }
        if quantity.kind() == "revealUntil" && !quantity.has("track") {
            let amount = quantity
                .find("count")
                .map_or(1, |n| n.num().unwrap_or(0.0) as i64);
            found
                .reveal
                .get_or_insert_with(|| (amount, quantity.get("stop").clone()));
        } else if quantity.kind() == "integer"
            && !edge.has("filter")
            && !edge.get("impulse").truthy()
        {
            found.draw = true;
        }
    }
    if found.reveal.is_some()
        && graph.get("edges").items().iter().filter(mine).any(|e| {
            e.get("type").text() == "produces"
                && e.get("to").sym() != Some(hand)
                && e.get("quantity").kind() == "revealUntil"
        })
    {
        // the other revealed cards are exiled or binned: a tutor, not a dig for lands
        found.reveal = None;
    }
    found
}
