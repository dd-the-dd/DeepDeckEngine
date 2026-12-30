//! Temporary: was the position of a search among those the last one's playouts went through?
use crate::agent::tree::Games;
use crate::search::turn_tree::TurnTree;
use deepdeck_net::marking::Marking;
use deepdeck_net::{Map, Sym};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

struct Last {
    tree: Rc<TurnTree>,
    root: Marking,
    /// Of each move, the mean first: where its playouts stood, and after which finished turn (0: within the move).
    stood: Vec<(f64, Sym, Vec<(usize, Marking)>)>,
}

thread_local! {
    static LAST: RefCell<HashMap<usize, Last>> = RefCell::default();
    static ASKED: RefCell<Vec<Value>> = const { RefCell::new(vec![]) };
}

/// What the searches of the decision just made said.
pub fn told() -> Vec<Value> {
    ASKED.with(|asked| std::mem::take(&mut *asked.borrow_mut()))
}

/// A new game.
pub fn forget() {
    LAST.with(|last| last.borrow_mut().clear());
    told();
}

/// Without what the player does not see: the opponent's hand, the order of the libraries, and what the net only notes.
fn seen(m: &Marking) -> Marking {
    let mut out = m.clone();
    for (place, _) in m.iter() {
        let hidden = ["hand:opponent:", "lib:", "equipped:", "paid:"];
        if hidden.iter().any(|h| place.starts_with(h)) {
            out.set(place, 0.0);
        }
    }
    out.compact()
}

fn apart(a: &Marking, b: &Marking) -> Vec<(Sym, f64, f64)> {
    let mut out: Vec<(Sym, f64, f64)> = a
        .iter()
        .filter(|(p, n)| (b.at(*p) - *n).abs() > 1e-6)
        .map(|(p, n)| (p, n, b.at(p)))
        .collect();
    out.extend(
        b.iter()
            .filter(|(p, n)| *n != 0.0 && a.at(*p) == 0.0)
            .map(|(p, n)| (p, 0.0, n)),
    );
    out
}

/// What a turn's beginning sets, or only counts what other places hold: no reason to say a position was not foreseen.
fn passing(place: Sym) -> bool {
    let counts = ["hand:me", "hand:opponent", "gy:me", "gy:opponent"];
    let of_a_turn = [
        "phase:",
        "window:",
        "libSize:",
        "libOut:",
        "landDrops:",
        "leftThisTurn:",
        "lostAtTurn:",
        "drew:",
        "storm:",
        "creaturesDied:",
        "lifeLost:",
        "attacked:",
        "once:",
        "mana:",
    ];
    counts.contains(&place.as_str()) || of_a_turn.iter().any(|p| place.starts_with(p))
}

/// Over all that was foreseen, of the best move and of any, by place names (another net may name the same cards): how many
/// playouts stood where the game now is but for the cards I drew, and the nearest one.
fn loosely(last: &Last, now: &Marking) -> Value {
    let mut out = serde_json::Map::new();
    for (whose, best) in [("best", true), ("any", false)] {
        let mut near: Option<(usize, usize, Vec<(Sym, f64, f64)>)> = None;
        let mut hit: BTreeMap<usize, usize> = BTreeMap::new();
        let mut all: BTreeMap<usize, usize> = BTreeMap::new();
        let moves = if best { 1 } else { last.stood.len() };
        for (_, _, stood) in last.stood.iter().take(moves) {
            for (turn, m) in stood {
                let mut away = apart(m, now);
                away.retain(|(p, ..)| !passing(*p));
                let n = away
                    .iter()
                    .filter(|(p, had, has)| !(p.starts_with("hand:me:") && has > had))
                    .count();
                *all.entry(*turn).or_default() += 1;
                if n == 0 {
                    *hit.entry(*turn).or_default() += 1;
                }
                if near.as_ref().is_none_or(|x| n < x.0) {
                    near = Some((n, *turn, away));
                }
            }
        }
        let shown = near.map(|(n, turn, away)| {
            let what: Vec<String> = away
                .iter()
                .take(25)
                .map(|(p, a, b)| format!("{p} {a}>{b}"))
                .collect();
            json!({"away": n, "turn": turn, "what": what})
        });
        out.insert(
            whose.into(),
            json!({"hit": hit.iter().map(|(t, n)| (t.to_string(), json!(n))).collect::<serde_json::Map<_, _>>(),
                "of": all.iter().map(|(t, n)| (t.to_string(), json!(n))).collect::<serde_json::Map<_, _>>(), "near": shown}),
        );
    }
    Value::Object(out)
}

pub fn asked(agent: usize, tree: &Rc<TurnTree>, root: &Marking, kept: usize) {
    let now = seen(root);
    let place = tree.e.where_(root);
    let found = LAST.with(|last| {
        let last = last.borrow();
        let Some(last) = last.get(&agent) else {
            return json!({"first": true});
        };
        let same = apart(&seen(&last.root), &now).is_empty();
        if !Rc::ptr_eq(&last.tree, tree) {
            return json!({"otherNet": true, "same": same, "loose": loosely(last, &now)});
        }
        let mut near: Option<(usize, usize, Vec<(Sym, f64, f64)>)> = None;
        let mut by: BTreeMap<String, usize> = BTreeMap::new();
        let mut distinct: BTreeMap<usize, HashMap<_, usize>> = BTreeMap::new();
        for (rank, (_, _, stood)) in last.stood.iter().enumerate() {
            for (turn, m) in stood {
                if rank == 0 {
                    *distinct.entry(*turn).or_default().entry(m.key()).or_default() += 1;
                }
                let away = apart(m, &now);
                let drawn = |p: &Sym| p.starts_with("hand:me:");
                let what = if away.is_empty() {
                    "exact"
                } else if away.iter().all(|(p, ..)| drawn(p)) {
                    "but my draw"
                } else {
                    ""
                };
                if !what.is_empty() {
                    let whose = if rank == 0 { "best" } else { "other" };
                    *by.entry(format!("{whose} {turn} {what}")).or_default() += 1;
                }
                let n = away.iter().filter(|(p, ..)| !drawn(p)).count();
                if near.as_ref().is_none_or(|x| n < x.0) {
                    near = Some((n, *turn, away));
                }
            }
        }
        let stood: BTreeMap<String, Vec<usize>> = distinct
            .iter()
            .map(|(turn, all)| {
                let mut n: Vec<usize> = all.values().copied().collect();
                n.sort_unstable_by(|a, b| b.cmp(a));
                let sum = n.iter().sum();
                n.truncate(5);
                n.insert(0, all.len());
                n.insert(0, sum);
                (turn.to_string(), n)
            })
            .collect();
        json!({"loose": loosely(last, &now), "same": same, "by": by, "stood": stood, "near": near.map(|(n, turn, away)| json!({
            "away": n, "turn": turn,
            "what": away.iter().take(12).map(|(p, a, b)| format!("{p} {a}>{b}")).collect::<Vec<_>>()}))})
    });
    ASKED.with(|asked| {
        asked.borrow_mut().push(json!({
            "whose": place.0.map(|q| q.to_string()), "step": place.1, "kept": kept, "found": found}));
    });
}

#[expect(clippy::too_many_arguments)]
pub fn searched(
    agent: usize,
    tree: &Rc<TurnTree>,
    root: &Marking,
    games: &Map<Sym, Games>,
    got: &Map<Sym, Vec<f64>>,
    count: usize,
    played: i64,
    ms: f64,
) {
    let mut stood: Vec<(f64, Sym, Vec<(usize, Marking)>)> = games
        .iter()
        .map(|(key, held)| {
            let got = &got[key];
            let mean = if got.is_empty() {
                f64::MIN
            } else {
                got.iter().fold(0.0, |s, x| s + x) / got.len() as f64
            };
            let mut all = vec![];
            for (_, game) in held.values() {
                all.extend(game.etapes.borrow().iter().map(|m| (0, seen(m))));
                let ends = game.bouts.borrow();
                all.extend(
                    ends.iter()
                        .take(3)
                        .enumerate()
                        .map(|(i, m)| (i + 1, seen(m))),
                );
            }
            (mean, *key, all)
        })
        .collect();
    stood.sort_by(|a, b| b.0.total_cmp(&a.0));
    LAST.with(|last| {
        last.borrow_mut().insert(
            agent,
            Last {
                tree: tree.clone(),
                root: root.clone(),
                stood,
            },
        )
    });
    ASKED.with(|asked| {
        if let Some(Value::Object(one)) = asked.borrow_mut().last_mut() {
            one.insert("playouts".into(), json!(count));
            one.insert("turnsPlayed".into(), json!(played));
            one.insert("ms".into(), json!(ms.round()));
        }
    });
}
