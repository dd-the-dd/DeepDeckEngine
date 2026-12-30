//! Port of `net_stack.py`: the stack as the net plays it. What is worth passing, or acting, while objects wait on it.

use crate::agent::pending_stack::told;
use crate::agent::planner::{meet, names};
use crate::search::step::Step;
use crate::search::turn_tree::{Objet, Ordre, Tirage, TurnTree};
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Ir, Map, Marking, Set, Sym, Transition, constant, sym};
use std::rc::Rc;
use std::sync::Arc;

type Move = Arc<Transition>;

/// What an answer must add, as everywhere in the playouts (`TurnTree::parole`).
pub const LEAST_GAIN: f64 = 0.01;
/// Where the source of an ability on the stack was, or went, as its cost was paid.
const SOURCE_ZONES: [&str; 9] = [
    "bf",
    "tapped",
    "new",
    "gy",
    "exile",
    "perms",
    "lands",
    "creatures",
    "artifacts",
];

/// An object of the stack: what is left to do when it resolves (`TurnTree::resout`).
#[derive(Clone)]
pub struct Pending {
    pub side: Sym,
    pub name: Sym,
    /// Shared by like objects.
    pub obj: Rc<Objet>,
    pub read: bool,
}

/// Something I may do with the stack as it is: a move of the net, `times` in a row, or a counterspell.
#[derive(Clone, Debug)]
pub struct Act {
    pub key: Sym,
    pub name: Sym,
    pub steps: Vec<Step>,
    pub counter: Option<Sym>,
    pub times: i64,
}

/// What passing and acting are worth on a few deals, the other player answering when it is worth it.
#[derive(Clone, Debug)]
pub struct Weighed {
    pub passing: f64,
    /// What passing leaves me to do later, and once how many objects have resolved.
    pub after: Option<(Act, usize)>,
    pub acts: Vec<(f64, Act)>,
    /// The stack wins as it is, on each deal.
    pub wins: bool,
}

fn me() -> Sym {
    Sym::new("me")
}

fn opponent() -> Sym {
    Sym::new("opponent")
}

/// `str(value or "")`
fn text(value: &Ir) -> Sym {
    crate::agent::decision::text(value)
}

/// The ways on the target the object has, when the net tells them apart.
fn aimed(ways: &[Move], item: &Ir, cards: &Map<Sym, Sym>) -> Vec<Move> {
    let at: Set<Sym> = item
        .get("targets")
        .entries()
        .iter()
        .map(|(_, t)| t.get("instanceId"))
        .filter(|id| id.truthy())
        .filter_map(|id| cards.get(&Sym::from(id.py_str())).copied())
        .flat_map(|card| names(Some(card)))
        .collect();
    let hit: Vec<Move> = ways
        .iter()
        .filter(|t| {
            let target = text(t.told("target"));
            meet(&at, &names(target.as_str().split('+').next().map(Sym::new)))
        })
        .cloned()
        .collect();
    if hit.is_empty() { ways.to_vec() } else { hit }
}

/// An activated ability once its cost is paid: only what it does is left.
fn paid(tree: &TurnTree, way: &Move, rule: &Ir) -> Move {
    let effect = tree.coupe(way).1.clone();
    let (side, card) = (
        crate::agent::planner::said(way.side),
        crate::agent::planner::said(way.card),
    );
    let mine: Set<Sym> = SOURCE_ZONES
        .iter()
        .flat_map(|z| [sym!("{z}:{side}"), sym!("{z}:{side}:{card}")])
        .collect();
    let life: Vec<Option<f64>> = rule
        .get("costs")
        .items()
        .iter()
        .filter(|c| c.kind() == "payLife")
        .map(|c| c.get("amount").get("value").num())
        .collect();
    let lost = sym!("lifeLost:{side}");
    let source = effect.inputs.iter().any(|(p, _)| mine.contains(p));
    let outputs = effect
        .outputs
        .iter()
        .filter(|(p, w)| {
            !(source && mine.contains(p)) && !(*p == lost && life.contains(&w.constant()))
        })
        .copied()
        .collect();
    let inputs = effect
        .inputs
        .iter()
        .filter(|(p, _)| !mine.contains(p))
        .copied()
        .collect();
    Arc::new(Transition {
        inputs,
        outputs,
        ..(*effect).clone()
    })
}

fn rule_index(item: &Ir) -> Option<usize> {
    let rule = item.get("abilityRule");
    if !rule.is_map() {
        return None;
    }
    item.get("card")
        .get("definition")
        .get("rules")
        .items()
        .iter()
        .position(|r| r == rule)
}

/// The net's moves that may be this object, each with what it has left to do.
fn ways(tree: &TurnTree, marking: &Marking, item: &Ir, side: Sym) -> Vec<(Move, Move)> {
    let own = names(Some(text(item.get("card").get("definition").get("name"))));
    let mine: Vec<Move> = tree
        .net
        .transitions
        .values()
        .filter(|t| t.side == Some(side) && meet(&own, &names(t.card)))
        .cloned()
        .collect();
    let kind = item.get("abilityKind");
    if !kind.truthy() {
        let mut casts: Vec<Move> = mine.into_iter().filter(|t| t.is("cast")).collect();
        for ((player, card), t) in &tree.lance {
            if *player == side
                && meet(&own, &names(Some(*card)))
                && !casts.iter().any(|c| c.id == t.id)
            {
                casts.push(t.clone());
            }
        }
        return casts
            .into_iter()
            .map(|t| {
                let effect = tree.coupe(&t).1.clone();
                (t, effect)
            })
            .collect();
    }
    let Some(index) = rule_index(item) else {
        return vec![];
    };
    if *kind == "activatedAbility" {
        return mine
            .into_iter()
            .filter(|t| t.is("activate") && *t.told("ability") == Ir::Int(index as i64))
            .map(|t| {
                let effect = paid(tree, &t, item.get("abilityRule"));
                (t, effect)
            })
            .collect();
    }
    let places: Set<Sym> = mine
        .iter()
        .map(|t| {
            sym!(
                "trig:{side}:{}:{index}",
                crate::agent::planner::said(t.card)
            )
        })
        .collect();
    let mut out = vec![];
    for t in mine.iter().filter(|t| t.is("trigger")) {
        let Some(waits) = t
            .inputs
            .iter()
            .map(|(p, _)| *p)
            .find(|p| places.contains(p))
        else {
            continue;
        };
        if tree
            .net
            .enabled(&marking.with(waits, marking.at(waits) + 1.0), t)
        {
            let inputs = t
                .inputs
                .iter()
                .filter(|(p, _)| *p != waits)
                .copied()
                .collect();
            out.push((
                t.clone(),
                Arc::new(Transition {
                    id: sym!("{}~stack", t.id),
                    inputs,
                    urgent: false,
                    ..(**t).clone()
                }),
            ));
        }
    }
    out
}

/// The objects of the stack, the next to resolve first; None when one of the opponent's says nothing that is read.
pub fn read_stack(
    tree: &TurnTree,
    marking: &Rc<Marking>,
    raw: &Ir,
    player: Sym,
) -> Option<Vec<Pending>> {
    let players = || raw.get("players").items().iter().filter(|p| p.is_map());
    let seats: Vec<Sym> = players().map(|p| Sym::from(p.get("id").py_str())).collect();
    let mut cards: Map<Sym, Sym> = Map::default();
    for p in players() {
        for zone in ["battlefield", "graveyard", "exile", "hand"] {
            for c in p.get(zone).items().iter().filter(|c| c.is_map()) {
                cards.insert(
                    Sym::from(c.get("instanceId").py_str()),
                    text(c.get("definition").get("name")),
                );
            }
        }
    }
    *tree.root.borrow_mut() = marking.clone();
    let mut known: Vec<([&Ir; 3], Sym, Sym, Option<Pending>)> = vec![];
    let mut out = vec![];
    for item in raw.get("stack").items().iter().rev() {
        let side = if item.get("controller").py_str() == player.as_str() {
            me()
        } else {
            opponent()
        };
        let name = text(item.get("card").get("definition").get("name"));
        let name = if name.is_empty() { Sym::new("?") } else { name };
        let key = ["abilityKind", "abilityRule", "targets"].map(|k| item.get(k));
        let found = match known
            .iter()
            .find(|(k, s, n, _)| *k == key && *s == side && *n == name)
        {
            Some((.., found)) => found.clone(),
            None => {
                let found = read(tree, marking, item, side, name, &seats, player, &cards);
                known.push((key, side, name, found.clone()));
                found
            }
        };
        out.push(found?);
    }
    Some(out)
}

fn read(
    tree: &TurnTree,
    marking: &Marking,
    item: &Ir,
    side: Sym,
    name: Sym,
    seats: &[Sym],
    player: Sym,
    cards: &Map<Sym, Sym>,
) -> Option<Pending> {
    let kind = match text(item.get("abilityKind")).as_str() {
        "triggeredAbility" => "trigger",
        "activatedAbility" => "activate",
        _ => "cast",
    };
    let ways = ways(tree, marking, item, side);
    let kept = aimed(
        &ways.iter().map(|(t, _)| t.clone()).collect::<Vec<Move>>(),
        item,
        cards,
    );
    let mut found: Vec<(f64, Sym, Objet)> = vec![];
    for (way, effect) in ways {
        if !kept.iter().any(|t| t.id == way.id) {
            continue;
        }
        let id = way.id;
        let arcs = |arcs: &deepdeck_net::Arcs| {
            arcs.iter()
                .map(|(p, w)| format!("{p}={}", w.value(marking)))
                .collect::<Vec<_>>()
        };
        println!(
            "BRUT|{}|{:?}|{:?}|{:?}",
            way.id,
            arcs(&way.inputs),
            arcs(&way.outputs),
            way.reads.iter().map(|(p, _)| *p).collect::<Vec<_>>()
        );
        let there = |m: &Marking| {
            effect
                .inputs
                .iter()
                .map(|(p, w)| format!("{p} {}/{}", m.at(*p), w.value(m)))
                .collect::<Vec<_>>()
        };
        println!(
            "VOIE|{id}|{:?}|{:?}|told {:?}",
            there(marking),
            effect
                .outputs
                .iter()
                .map(|(p, _)| p.to_string())
                .collect::<Vec<_>>(),
            way.provenance
        );
        let obj = Objet::Effet(way, effect);
        if let Some(after) = tree.resout_si(marking, &obj) {
            found.push((tree.note(marking, &after, side), id, obj));
        }
    }
    println!(
        "CHOIX|{:?}|{:?}",
        found.iter().map(|x| (x.0, x.1)).collect::<Vec<_>>(),
        marking
            .iter()
            .filter(|(p, _)| p.starts_with("lib:"))
            .map(|(p, n)| format!("{p}={n}"))
            .collect::<Vec<_>>()
    );
    if let Some((_, _, obj)) = first_max(found, |x| (x.0, x.1)) {
        return Some(Pending {
            side,
            name,
            obj: Rc::new(obj),
            read: true,
        });
    }
    let says = told(item, seats);
    if !says.whole && side != me() {
        return None;
    }
    let outputs = says
        .does
        .iter()
        .filter(|(_, n)| **n > 0)
        .map(|((what, seat), n)| {
            let place = match what.as_str() {
                "loseLife" => "lifeLost",
                "gainLife" => "lifeGained",
                "drawCards" => "drawReq",
                other => panic!("{other} is not read"),
            };
            (
                sym!(
                    "{place}:{}",
                    if *seat == player { "me" } else { "opponent" }
                ),
                constant(*n as f64),
            )
        })
        .collect();
    let shown = item.get("abilityKind").py_str();
    let id = sym!("stack:{side}:{name}:{shown}");
    let moved = Arc::new(Transition {
        outputs,
        ..Transition::new(id, kind, Some(side), Some(name), name)
    });
    Some(Pending {
        side,
        name,
        obj: Rc::new(Objet::Effet(moved.clone(), moved)),
        read: says.whole,
    })
}

/// My move announced and paid from this position: the position, and what it has left to do. None: not possible.
fn again(tree: &TurnTree, m: &Marking, act: &Act) -> Option<(Marking, Objet)> {
    let last = act.steps.last().expect("a move").transition;
    let moves = tree.coups_rapides(me(), m);
    let (steps, _) = moves
        .iter()
        .find(|(steps, _)| steps.last().is_some_and(|s| s.transition == last))?;
    tree.paye(m, steps)
}

/// The position and the libraries' order once the stack is empty: `later` objects resolve, I act, the rest resolves. None
/// when the act is not possible by then.
pub fn play_out(
    tree: &TurnTree,
    root: &Rc<Marking>,
    deal: &Tirage,
    objects: &[Pending],
    act: Option<&Act>,
    later: usize,
) -> Option<(Marking, Ordre)> {
    let (mut m, mut order) = tree.melange(root, deal);
    println!(
        "DONNE|{:?}",
        m.iter()
            .filter(|(p, _)| p.starts_with("lib:"))
            .map(|(p, n)| format!("{p}={n}"))
            .collect::<Vec<_>>()
    );
    let turn = tree.e.where_(root).0;
    *tree.root.borrow_mut() = root.clone();
    let (mut rest, mut first) = (objects, 0);
    if objects
        .first()
        .is_some_and(|o| (act.is_none() || later > 0) && o.side != me())
    {
        // passing is letting this one resolve: I may still answer the next ones
        m = tree.pioche(tree.resout(&m, &objects[0].obj), &mut order);
        (rest, first) = (&objects[1..], 1);
    }
    let (done, left) = rest.split_at(later.saturating_sub(first).min(rest.len()));
    m = tree.pile(m, done.iter().map(|p| &*p.obj), root, &mut order);
    let mut rest = left;
    let mut mine: Vec<Objet> = vec![];
    if let Some(act) = act.filter(|_| tree.e.result(&m, me()).is_none()) {
        if let Some(card) = act.counter {
            m = countered(tree, root, &m, card, &rest.first()?.obj, turn)?;
            rest = &rest[1..];
        } else {
            for _ in 0..act.times {
                match again(tree, &m, act) {
                    Some((after, obj)) => {
                        m = after;
                        mine.push(obj);
                    }
                    None if mine.is_empty() => return None,
                    None => break,
                }
            }
        }
    }
    let m = tree.pile(
        m,
        mine.iter().rev().chain(rest.iter().map(|p| &*p.obj)),
        root,
        &mut order,
    );
    Some((m, order))
}

fn countered(
    tree: &TurnTree,
    root: &Marking,
    m: &Marking,
    card: Sym,
    obj: &Objet,
    turn: Option<Sym>,
) -> Option<Marking> {
    let (paid, tax, _) = tree.contrer(m, me(), card, turn);
    let paid = paid.filter(|_| tree.vise(me(), card, obj.coup()))?;
    if let Some(payer) = tax.and_then(|k| tree.taxe(&paid, opponent(), k)) {
        return Some(tree.resout(&payer, obj));
    }
    Some(tree.parole_contre(opponent(), &paid, &tree.lance[&(me(), card)], obj, root, 1))
}

/// How many times in a row the move must be made for the stack to win, nobody answering; 1 when no number does.
fn enough(tree: &TurnTree, root: &Marking, objects: &[Pending], act: &Act) -> i64 {
    let mut m = root.clone();
    let mut mine: Vec<Objet> = vec![];
    let mut alone = tree.loin(root, &m, me());
    loop {
        tree.e.check();
        let Some((after, obj)) = again(tree, &m, act) else {
            return 1;
        };
        m = after;
        mine.push(obj); // (the last one is the first to resolve)
        let own = mine
            .iter()
            .rev()
            .fold(m.clone(), |m, obj| tree.resout(&m, obj));
        let end = objects
            .iter()
            .fold(own.clone(), |m, p| tree.resout(&m, &p.obj));
        if tree.e.result(&end, me()).unwrap_or(0.0) > 0.0 {
            return mine.len() as i64;
        }
        let value = tree.loin(root, &own, me());
        if value <= alone + 1e-6 {
            return 1;
        }
        alone = value;
    }
}

/// After how many objects acting may be worth something else: where a run of like objects ends.
pub fn boundaries(objects: &[Pending]) -> Vec<usize> {
    (1..=objects.len())
        .filter(|i| *i == objects.len() || !Rc::ptr_eq(&objects[*i].obj, &objects[i - 1].obj))
        .collect()
}

/// Passing and each act, on these deals. An act counts when it beats passing, whatever I may do later included.
pub fn weigh(
    tree: &TurnTree,
    root: &Rc<Marking>,
    objects: &[Pending],
    acts: &[Act],
    deals: &[Rc<Tirage>],
) -> Weighed {
    let worth = |act: Option<&Act>, later: usize| -> Option<(f64, bool)> {
        let (mut total, mut won) = (0.0, true);
        for deal in deals {
            let (end, _) = play_out(tree, root, deal, objects, act, later)?;
            let shown: Vec<String> = end
                .iter()
                .filter(|(p, n)| {
                    *n > 0.0
                        && [
                            "bf:",
                            "tapped:",
                            "hand:",
                            "gy:",
                            "lands:",
                            "lifeLost:",
                            "stack",
                        ]
                        .iter()
                        .any(|z| p.starts_with(z))
                })
                .map(|(p, n)| format!("{p}={n}"))
                .collect();
            let p = tree.e.potential.as_ref();
            let of = |q: &str| p.map(|p| p.worths(&end, root, q.into()));
            println!(
                "PILE|{}|{later}|{:.4}|{:?}|{:?}|{shown:?}",
                act.map_or("pass".into(), |a| a.name),
                tree.loin(root, &end, me()),
                of("me"),
                of("opponent")
            );
            total += tree.loin(root, &end, me());
            won = won && tree.e.result(&end, me()).unwrap_or(0.0) > 0.0;
        }
        Some((total / deals.len() as f64, won))
    };
    let (passing, wins) = worth(None, 0).expect("passing is always possible");
    let mut out = Weighed {
        passing,
        after: None,
        acts: vec![],
        wins,
    };
    if out.wins {
        return out;
    }
    for act in acts {
        let mut act = act.clone();
        if act.counter.is_none() {
            let times = enough(tree, root, objects, &act);
            if times > 1 {
                act.times = times;
            }
        }
        let Some((now, _)) = worth(Some(&act), 0) else {
            continue;
        };
        out.acts.push((now, act.clone()));
        if act.counter.is_none() && now > out.passing + LEAST_GAIN {
            for later in boundaries(objects) {
                if let Some((then, _)) =
                    worth(Some(&act), later).filter(|then| then.0 > out.passing)
                {
                    out.passing = then;
                    out.after = Some((act.clone(), later));
                }
            }
        }
    }
    let passing = out.passing;
    out.acts.retain(|a| a.0 > passing + LEAST_GAIN);
    out.acts
        .sort_by(|a, b| b.0.partial_cmp(&a.0).expect("a value"));
    out
}

/// Whether the stack brings nothing to choose from that is not known yet: each object is read, none draws or finds a card.
pub fn nothing_new(objects: &[Pending]) -> bool {
    objects.iter().all(|p| match &*p.obj {
        Objet::Effet(_, effect) => {
            p.read
                && !effect
                    .outputs
                    .iter()
                    .any(|(place, _)| place.contains("Req:"))
        }
        Objet::Attend(_) => true,
    })
}

/// The stack in words: "x19 Name, Other".
pub fn seen_on(objects: &[Pending]) -> Sym {
    let mut counts: Map<Sym, i64> = Map::default();
    objects
        .iter()
        .for_each(|p| *counts.entry(p.name).or_insert(0) += 1);
    let shown: Vec<String> = counts
        .iter()
        .map(|(name, n)| {
            if *n > 1 {
                format!("{name} x{n}")
            } else {
                name.to_string()
            }
        })
        .collect();
    Sym::from(shown.join(", "))
}
