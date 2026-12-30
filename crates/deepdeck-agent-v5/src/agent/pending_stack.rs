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

/// What a target is, as the Engine writes it: `{"permanent": {"instanceId": "..."}}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Player(Sym),
    Permanent(Sym),
    /// A card of another zone than the battlefield.
    Card(Sym),
    /// An object of the stack.
    Stacked(Sym),
}

/// One target of an object of the stack.
pub fn target(given: &Ir) -> Option<Target> {
    let id = |kind: &str, key: &str| {
        let id = given.get(kind).get(key);
        id.truthy().then(|| Sym::from(id.py_str()))
    };
    id("player", "playerId")
        .map(Target::Player)
        .or_else(|| id("permanent", "instanceId").map(Target::Permanent))
        .or_else(|| id("card", "instanceId").map(Target::Card))
        .or_else(|| id("stackObject", "stackId").map(Target::Stacked))
}

/// The targets an object has for one of its decisions: under its name, or `name:0`, `name:1` when it has several.
pub fn targets_of(item: &Ir, decision: &str) -> Vec<Target> {
    let of_it = |key: &str| {
        key.strip_prefix(decision).is_some_and(|rest| {
            rest.is_empty()
                || rest
                    .strip_prefix(':')
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
    };
    let entries = item.get("targets").entries().iter();
    entries
        .filter(|(key, _)| of_it(key.as_str()))
        .filter_map(|(_, given)| target(given))
        .collect()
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
            let aimed = targets_of(item, &who.get("id").py_str());
            let aimed: Option<Vec<Sym>> = aimed
                .into_iter()
                .map(|target| match target {
                    Target::Player(id) => seats.contains(&id).then_some(id),
                    _ => None,
                })
                .collect();
            aimed.filter(|players| !players.is_empty())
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
