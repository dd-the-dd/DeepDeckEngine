//! Port of `cast_report.py`: what a card does to the clock, read from its edges of the effect graph.

use deepdeck_net::pynum::pymin;
use deepdeck_net::{Ir, Map, Set, Sym, ir, sym};

/// Cards put into the graveyard while a shrunken creature waits, with the deck's own ways to bin them.
pub const GROWTH_EVENTS: f64 = 2.0;

fn number(value: &Ir) -> Option<f64> {
    match value {
        Ir::Bool(_) | Ir::Int(_) | Ir::Float(_) => value.num(),
        Ir::Map(_) if value.kind() == "integer" => {
            Some(value.find("value").and_then(Ir::num).unwrap_or(0.0))
        }
        Ir::Str(s) if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) => value.num(),
        _ => None,
    }
}

/// `card_effect`'s mapping, without `total`, which nobody reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct CardEffect {
    pub power: f64,
    pub damage: f64,
    pub cards: f64,
    pub answers: f64,
    pub rider_power: f64,
    pub growth: f64,
    pub poison: f64,
    pub mill: f64,
}

fn by<'a>(edge: &'a Ir) -> &'a Ir {
    edge.get("provenance").get("card")
}

fn node<'a>(nodes: &'a Map<Sym, Ir>, id: &Ir) -> &'a Ir {
    id.sym()
        .and_then(|id| nodes.get(&id))
        .unwrap_or(&deepdeck_net::ir::NULL)
}

pub fn card_effect(graph: &Ir, nodes: &Map<Sym, Ir>, side: Sym, name: Sym) -> CardEffect {
    let mut out = CardEffect::default();
    let expected = |edge: &Ir| edge.get("expected").num().unwrap_or(0.0);
    for edge in graph.get("edges").items() {
        if by(edge).sym() != Some(name) || edge.get("side").sym() != Some(side) {
            continue;
        }
        let target = node(nodes, edge.get("to"));
        let (kind, resource) = (edge.get("type").text(), target.get("resource").text());
        let theirs = !target.get("side").is_null() && target.get("side").sym() != Some(side);
        if kind == "produces"
            && resource == "counters"
            && theirs
            && edge.get("counter").text() == "poison"
        {
            out.poison += expected(edge);
        } else if kind == "moves"
            && theirs
            && resource == "graveyard"
            && node(nodes, edge.get("from")).get("resource").text() == "library"
        {
            out.mill += expected(edge);
        } else if kind == "produces" && resource == "creatures" {
            let made = if edge.get("token").truthy() {
                number(edge.get("expected"))
                    .filter(|n| *n != 0.0)
                    .unwrap_or(1.0)
            } else {
                1.0
            };
            out.power += number(edge.get("power")).unwrap_or(0.0) * made;
        } else if kind == "produces" && resource == "hand" {
            out.cards += if edge.has("filter") {
                0.0
            } else {
                expected(edge)
            };
        } else if kind == "targets" && resource == "life" && target.get("side").sym() != Some(side)
        {
            out.damage += expected(edge);
        } else if kind == "targets"
            && !matches!(edge.get("effect").text(), "setColors" | "addColors")
        {
            // (a creature that changes colour is still there)
            out.answers = 1.0;
        }
    }
    out.growth = card_growth(graph, nodes, side, name);
    out.power += out.growth;
    if card_rider(nodes, side, name).is_some() {
        // sacrificed or exiled as it enters (or each upkeep): no clock by itself
        out.rider_power = out.power;
        out.power = 0.0;
    }
    out
}

fn fills_graveyard(graph: &Ir, side: Sym) -> bool {
    let graveyard = sym!("res:{side}:graveyard");
    let own = [sym!("res:{side}:creatures"), sym!("res:{side}:permanents")];
    graph
        .get("edges")
        .items()
        .iter()
        .filter(|e| e.get("side").sym() == Some(side))
        .any(|edge| {
            let kind = edge.get("type").text();
            kind == "moves"
                && edge.get("to").sym() == Some(graveyard)
                && edge.get("via").text().starts_with("ability:")
                || kind == "consumes"
                    && edge
                        .get("from")
                        .sym()
                        .is_some_and(|from| own.contains(&from))
        })
}

pub fn card_growth(graph: &Ir, nodes: &Map<Sym, Ir>, side: Sym, name: Sym) -> f64 {
    let edges = graph.get("edges").items();
    let mine = |e: &&Ir| e.get("side").sym() == Some(side);
    let entered = edges
        .iter()
        .filter(mine)
        .filter(|e| by(e).sym() == Some(name) && e.get("enters").truthy())
        .map(|e| {
            e.get("enters")
                .get("counters")
                .get("-1/-1")
                .num()
                .unwrap_or(0.0)
                .trunc()
        })
        .last()
        .unwrap_or(0.0);
    if entered == 0.0 {
        return 0.0;
    }
    let graveyard = sym!("res:{side}:graveyard");
    let readers: Set<Sym> = edges
        .iter()
        .filter(mine)
        .filter(|e| e.get("type").text() == "reads" && e.get("from").sym() == Some(graveyard))
        .filter_map(|e| e.get("to").sym())
        .collect();
    let removes = edges.iter().filter(mine).any(|e| {
        e.get("type").text() == "consumes"
            && e.get("to").sym().is_some_and(|to| readers.contains(&to))
            && e.get("selfTarget").truthy()
            && e.get("counter").text() == "-1/-1"
            && node(nodes, e.get("to")).get("card").sym() == Some(name)
    });
    if !removes {
        return 0.0;
    }
    pymin(
        entered,
        if fills_graveyard(graph, side) {
            GROWTH_EVENTS
        } else {
            1.0
        },
    )
}

/// The card's self-loss drawback (`walker.rider`), if any.
pub fn card_rider(nodes: &Map<Sym, Ir>, side: Sym, name: Sym) -> Option<Ir> {
    nodes
        .values()
        .find(|n| {
            n.get("type").text() == "ability"
                && n.get("side").sym() == Some(side)
                && n.get("card").sym() == Some(name)
                && n.get("rider").truthy()
        })
        .map(|n| n.get("rider").clone())
}

/// `card_condition`'s mapping.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Condition {
    /// Field of the Dead: at least so many lands of different names.
    DistinctLandNames(i64),
    /// Dark Depths: online once its own counters are gone.
    CounterGate,
}

pub fn card_condition(graph: &Ir, side: Sym, name: Sym) -> Option<Condition> {
    graph
        .get("nodes")
        .items()
        .iter()
        .filter(|n| {
            n.get("type").text() == "condition"
                && n.get("side").sym() == Some(side)
                && n.get("card").sym() == Some(name)
        })
        .find_map(|n| {
            let expr = n.get("expression");
            let (left, right) = (expr.get("left"), expr.get("right"));
            if left.kind() == "countDistinctPermanentNames" && right.kind() == "integer" {
                return Some(Condition::DistinctLandNames(
                    right.get("value").num().unwrap_or(0.0) as i64,
                ));
            }
            (left.kind() == "countCounters"
                && left.get("object").kind() == "self"
                && expr.get("operator").text() == "=="
                && right.get("value").num() == Some(0.0))
            .then_some(Condition::CounterGate)
        })
}
