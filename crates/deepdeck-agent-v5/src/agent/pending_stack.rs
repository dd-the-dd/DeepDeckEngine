//! Port of `pending_stack.py`: what the objects on the stack do as they resolve, read from their Engine rules alone.

use crate::agent::decision::{Action, Decision};
use deepdeck_net::{Ir, Map, Sym};
use std::collections::VecDeque;

/// Effects that change no life and put nothing in play.
pub const QUIET: [&str; 8] = [
    "scry",
    "surveil",
    "lookAtTopCards",
    "revealCards",
    "shuffleLibrary",
    "bind",
    "putCards",
    "moveBoundCards",
];

/// `AMOUNTS`: the field that says how much.
fn amount_of(kind: &str) -> Option<&'static str> {
    match kind {
        "loseLife" | "gainLife" | "dealDamage" => Some("amount"),
        "drawCards" => Some("count"),
        _ => None,
    }
}

/// `pending_stack.py:24`: per (what, player), how much; `whole` when each of its effects was read.
#[derive(Clone, Debug)]
pub struct Told {
    pub does: Map<(Sym, Sym), i64>,
    pub whole: bool,
}

/// The rules a stack object follows as it resolves; None for a permanent spell, or when nothing says so.
pub fn rules_of(item: &Ir) -> Option<Vec<Ir>> {
    let rule = item.get("abilityRule");
    if rule.is_map() {
        return Some(vec![rule.clone()]);
    }
    let definition = item.get("card").get("definition");
    let line = definition.get("typeLine").text();
    if item.get("abilityKind").truthy()
        || !definition.is_map()
        || !["Instant", "Sorcery"].iter().any(|k| line.contains(k))
    {
        return None;
    }
    Some(
        definition
            .get("rules")
            .items()
            .iter()
            .filter(|r| r.kind() == "spellAbility")
            .cloned()
            .collect(),
    )
}

fn own_controller(who: &Ir) -> bool {
    who.kind() == "controllerOf" && who.get("object").kind() == "self"
}

/// The players an effect is for; `each`: the one of "each player ..." it is done for now.
pub fn players(effect: &Ir, item: &Ir, seats: &[Sym], each: Option<Sym>) -> Option<Vec<Sym>> {
    let who = ["player", "players", "recipient"]
        .iter()
        .map(|key| effect.get(key))
        .find(|who| who.is_map())?;
    let controller = Sym::from(item.get("controller").py_str());
    if own_controller(who) {
        return Some(vec![controller]);
    }
    match who.kind() {
        "opponentsOf" => {
            let inner = who.get("player");
            (!inner.is_map() || own_controller(inner))
                .then(|| seats.iter().copied().filter(|s| *s != controller).collect())
        }
        "boundValue" if *who.get("id") == "quantifiedPlayer" => each.map(|player| vec![player]),
        "chosenTarget" => {
            let aimed = item.get("targets").get(&who.get("id").py_str());
            let id = Sym::from(aimed.get("playerId").py_str());
            (aimed.kind() == "player" && seats.contains(&id)).then(|| vec![id])
        }
        _ => None,
    }
}

/// What the object does to the players' lives and hands.
pub fn told(item: &Ir, seats: &[Sym]) -> Told {
    let mut out = Told {
        does: Map::default(),
        whole: true,
    };
    let rules = rules_of(item).filter(|rules| rules.iter().all(|r| r.get("effects").is_list()));
    let Some(rules) = rules else {
        return Told {
            whole: false,
            ..out
        };
    };
    let mut left: VecDeque<(&Ir, Option<Sym>)> = rules
        .iter()
        .flat_map(|r| r.get("effects").items())
        .map(|e| (e, None))
        .collect();
    while let Some((effect, each)) = left.pop_front() {
        let kind = effect.kind();
        if QUIET.contains(&kind) {
            continue;
        }
        if kind == "forEachPlayer" && each.is_none() && effect.get("effects").is_list() {
            if let Some(among) = players(effect, item, seats, None) {
                left.extend(among.into_iter().flat_map(|p| {
                    effect
                        .get("effects")
                        .items()
                        .iter()
                        .map(move |e| (e, Some(p)))
                }));
                continue;
            }
        }
        let Some(field) = amount_of(kind) else {
            out.whole = false;
            continue;
        };
        let amount = effect.get(field);
        let value = match amount.get("value") {
            Ir::Int(n) if amount.kind() == "integer" => Some(*n),
            _ => None,
        };
        let (Some(value), Some(players)) = (value, players(effect, item, seats, each)) else {
            out.whole = false;
            continue;
        };
        let what = Sym::new(if kind == "dealDamage" {
            "loseLife"
        } else {
            kind
        });
        for player in players {
            *out.does.entry((what, player)).or_insert(0) += value;
        }
    }
    out
}

/// The pass that lets the whole stack resolve: the Engine's own option for it, else the plain pass.
pub fn until_resolved(decision: &Decision) -> Option<Action> {
    decision
        .actions()
        .into_iter()
        .find(|a| a.is("passPriority") && a.decisions().get("passUntilStackResolves").truthy())
        .or_else(|| decision.first("passPriority"))
}

// Not used by v5, not ported: wins_by_itself, _objects
