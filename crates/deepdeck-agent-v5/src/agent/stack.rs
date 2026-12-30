//! Port of `net_stack.py`: the stack as the net plays it. What is worth passing, or acting, while objects wait on it.

use crate::agent::pending_stack::told;
use crate::agent::planner::{meet, names};
use crate::search::step::Step;
use crate::search::turn_tree::{Objet, Ordre, Tirage, TurnTree};
use deepdeck_net::cards::readers::node_at;
use deepdeck_net::net::{arc_difference, guard_difference};
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Ir, Map, Marking, Set, Sym, Transition, constant, sym};
use std::rc::Rc;
use std::sync::Arc;

type Move = Arc<Transition>;

/// What an answer must add, as everywhere in the playouts (`TurnTree::parole`).
pub const LEAST_GAIN: f64 = 0.01;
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

/// A delayed trigger that stands on its own ("at the beginning of your next upkeep, pay ..."): it resolves the way its
/// player chooses then (`TurnTree::pioche`).
fn delayed(mine: &[Move], item: &Ir) -> Vec<(Move, Move)> {
    let rules = item.get("card").get("definition").get("rules");
    let does = item.get("abilityRule").get("effects");
    let mut out: Vec<(Move, Move)> = vec![];
    for t in mine
        .iter()
        .filter(|t| t.is("trigger") && t.told("later").truthy())
    {
        let Some(path) = t.told("path").sym() else {
            continue;
        };
        let waits = t.inputs.iter().map(|(p, _)| *p);
        let Some(fired) = waits
            .into_iter()
            .find(|p| p.starts_with("trig:") && p.contains(":later:"))
        else {
            continue;
        };
        if !does.truthy()
            || node_at(rules, path).get("effects") != does
            || out.iter().any(|(_, e)| e.outputs[0].0 == fired)
        {
            continue;
        }
        let effect = Transition {
            outputs: vec![(fired, constant(1.0))],
            ..Transition::new(sym!("{}~stack", t.id), "trigger", t.side, t.card, t.label)
        };
        out.push((t.clone(), Arc::new(effect)));
    }
    out
}

/// The net's moves that may be an object of the stack, each with what it has left to do.
#[derive(Default)]
pub struct Ways {
    pub moves: Vec<(Move, Move)>,
    /// The card of a trigger that reads its spell's mana value, when that value names none of its places: to be counted
    /// (`value_unread`).
    pub value_unread: Option<Sym>,
}

impl From<Vec<(Move, Move)>> for Ways {
    fn from(moves: Vec<(Move, Move)>) -> Self {
        Self {
            moves,
            value_unread: None,
        }
    }
}

/// The counter of a trigger whose spell's mana value is not read.
pub fn value_unread(card: Sym) -> String {
    format!("stack.triggerValueUnread.{card}")
}

/// The one place of a trigger that reads the mana value of the spell that made it trigger (`trig:side:card:index@v`, or
/// `@v:xN` for a spell cast with X = N, `v` without X; `index:player@v` for a spell of the other player's, when the
/// trigger tells the players apart), and the moves that take it. None when the value is not told, or
/// names no place or several.
fn place_by_value(
    tree: &TurnTree,
    item: &Ir,
    side: Sym,
    places: &Set<Sym>,
    mine: &[Move],
) -> Option<(Sym, Vec<Move>)> {
    let told = item.get("decisions");
    let theirs = format!(":{}", if side == me() { opponent() } else { me() });
    let apart = mine.iter().any(|t| {
        t.is("trigger")
            && t.inputs.iter().any(|(p, _)| {
                places.iter().any(|place| {
                    let rest = p.strip_prefix(place.as_str());
                    let rest = rest.and_then(|rest| rest.strip_prefix(theirs.as_str()));
                    rest.is_some_and(|rest| rest.starts_with('@'))
                })
            })
    });
    let caster = told.get("triggeringPlayerId");
    if apart && !caster.truthy() {
        return None;
    }
    let own = caster.py_str() == item.get("controller").py_str();
    let whose = if apart && !own { theirs.as_str() } else { "" };
    let value = told.get("triggeringSpellManaValue").num()? as i64;
    let x = told.get("triggeringSpellXValue").num().unwrap_or(0.0) as i64;
    let cost = text(told.get("triggeringSpellManaCost"));
    let own = cost.split("//").next().unwrap_or_default();
    let signs = own.matches("{X}").count() as i64;
    let mut names = vec![];
    if signs > 0 {
        names.push(format!("{whose}@{}:x{x}", value - signs * x));
    }
    if signs == 0 || x == 0 {
        names.push(format!("{whose}@{value}")); // (a spell cast without paying its cost names no X)
    }
    let taking = |place: Sym| -> Vec<Move> {
        let takes = |t: &Move| t.is("trigger") && t.takes(place);
        let written: Vec<Move> = mine.iter().filter(|t| takes(t)).cloned().collect();
        if !written.is_empty() {
            return written;
        }
        // an X larger than those written
        let numbers = tree.net.transitions.numbers.iter();
        numbers
            .flat_map(|numbers| numbers.at(place))
            .map(|(_, t)| t)
            .filter(takes)
            .collect()
    };
    names.iter().find_map(|name| {
        let mut found = places
            .iter()
            .map(|place| sym!("{place}{name}"))
            .map(|place| (place, taking(place)))
            .filter(|(_, moves)| !moves.is_empty());
        let one = found.next()?;
        found.next().is_none().then_some(one)
    })
}

pub fn ways(tree: &TurnTree, marking: &Marking, item: &Ir, side: Sym) -> Ways {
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
            .collect::<Vec<_>>()
            .into();
    }
    let Some(index) = rule_index(item) else {
        return delayed(&mine, item).into();
    };
    if *kind == "activatedAbility" {
        return mine
            .into_iter()
            .filter(|t| t.is("activate") && *t.told("ability") == Ir::Int(index as i64))
            .map(|t| {
                let effect = tree.coupe(&t).1.clone(); // (its cost is paid already)
                (t, effect)
            })
            .collect::<Vec<_>>()
            .into();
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
    let numbers = tree.net.transitions.numbers.clone();
    // (the `@` right after the index: rule 1 is not rule 10)
    let valued = |p: &Sym| {
        places.iter().any(|place| {
            p.strip_prefix(place.as_str()).is_some_and(|rest| {
                let players = [":me@", ":opponent@"];
                rest.starts_with('@') || players.iter().any(|q| rest.starts_with(q))
            })
        })
    };
    let mut takes = |t: &Move| t.is("trigger") && t.inputs.iter().any(|(p, _)| valued(p));
    let by_value = mine.iter().any(&mut takes);
    let resolved: Vec<(Move, Sym)> = if by_value {
        let Some((place, moves)) = place_by_value(tree, item, side, &places, &mine) else {
            return Ways {
                moves: vec![],
                value_unread: Some(text(item.get("card").get("definition").get("name"))),
            };
        };
        moves.into_iter().map(|t| (t, place)).collect()
    } else {
        mine.iter()
            .filter(|t| t.is("trigger"))
            .filter_map(|t| {
                let mut waits = t.inputs.iter().map(|(p, _)| *p);
                Some((t.clone(), waits.find(|p| places.contains(p))?))
            })
            .collect()
    };
    for (t, waits) in &resolved {
        let waits = *waits;
        let there = marking.with(waits, marking.at(waits) + 1.0);
        let able = |t: &Move| tree.net.enabled(&there, t);
        // a number with no maximum goes on past those written, as far as what pays for it
        let larger = numbers
            .iter()
            .flat_map(|numbers| numbers.larger(t))
            .take_while(&able);
        for t in std::iter::once(t.clone()).filter(&able).chain(larger) {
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
                    ..(*t).clone()
                }),
            ));
        }
    }
    if out.is_empty() && !by_value {
        out = entered(tree, marking, &mine, item, index);
    }
    out.into()
}

/// The targets of an "as it enters" trigger. The net takes them with the spell that brings the permanent, so the trigger alone is
/// what each way to cast it does beyond the cast without a target. Nothing for a card with two such triggers, or with an X.
fn entered(
    tree: &TurnTree,
    marking: &Marking,
    mine: &[Move],
    item: &Ir,
    index: usize,
) -> Vec<(Move, Move)> {
    let aims = |rule: &Ir| {
        rule.kind() == "triggeredAbility"
            && rule.get("event").kind() == "enterBattlefield"
            && rule.get("event").get("object").kind() == "self"
            && rule.get("declaration").get("decisions").truthy()
    };
    let rules = item.get("card").get("definition").get("rules").items();
    if !aims(&rules[index]) || rules.iter().filter(|rule| aims(rule)).count() != 1 {
        return vec![];
    }
    let mut out: Vec<(Move, Move)> = vec![];
    for t in mine.iter().filter(|t| t.told("x").is_null()) {
        let Some(target) = t.told("target").sym() else {
            continue;
        };
        let alone = if let Some(again) = t.told("retarget").sym().filter(|_| t.is("trigger")) {
            let inputs = t.inputs.iter().filter(|(p, _)| *p != again);
            Transition {
                id: sym!("{}~stack", t.id),
                inputs: inputs.copied().collect(),
                urgent: false,
                ..(**t).clone()
            }
        } else {
            let base = t.id.as_str().find(&format!("@{target}"));
            let base = base.and_then(|at| tree.net.transitions.get(Sym::new(&t.id.as_str()[..at])));
            let Some(base) = base.filter(|_| t.is("cast") && t.told("held").is_null()) else {
                continue;
            };
            Transition {
                inputs: arc_difference(&t.inputs, &base.inputs),
                reads: arc_difference(&t.reads, &base.reads),
                guards: guard_difference(&t.guards, &base.guards),
                outputs: arc_difference(&t.outputs, &base.outputs),
                transfers: t.transfers.clone(),
                resets: t.resets.clone(),
                provenance: t.provenance.clone(),
                ..Transition::new(sym!("{}~entered", t.id), "trigger", t.side, t.card, t.label)
            }
        };
        let same = |(_, known): &(Move, Move)| {
            known.told("target") == alone.told("target")
                && known.inputs == alone.inputs
                && known.outputs == alone.outputs
        };
        if tree.net.enabled(marking, &alone) && !out.iter().any(same) {
            let alone = Arc::new(alone);
            out.push((alone.clone(), alone));
        }
    }
    out
}

/// The objects of the stack, the next to resolve first; None when one of the opponent's says nothing that is read. `count`
/// is told what is to be counted.
pub fn read_stack(
    tree: &TurnTree,
    marking: &Rc<Marking>,
    raw: &Ir,
    player: Sym,
    count: &dyn Fn(&str),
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
    let mut known: Vec<([&Ir; 6], Sym, Sym, Option<Pending>)> = vec![];
    let mut out = vec![];
    for item in raw.get("stack").items().iter().rev() {
        let side = if item.get("controller").py_str() == player.as_str() {
            me()
        } else {
            opponent()
        };
        let name = text(item.get("card").get("definition").get("name"));
        let name = if name.is_empty() { Sym::new("?") } else { name };
        let [kind, rule, targets] = ["abilityKind", "abilityRule", "targets"].map(|k| item.get(k));
        let [value, x, caster] = [
            "triggeringSpellManaValue",
            "triggeringSpellXValue",
            "triggeringPlayerId",
        ]
        .map(|k| item.get("decisions").get(k));
        let key = [kind, rule, targets, value, x, caster];
        let found = match known
            .iter()
            .find(|(k, s, n, _)| *k == key && *s == side && *n == name)
        {
            Some((.., found)) => found.clone(),
            None => {
                let found = read(
                    tree, marking, item, side, name, &seats, player, &cards, count,
                );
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
    count: &dyn Fn(&str),
) -> Option<Pending> {
    let kind = match text(item.get("abilityKind")).as_str() {
        "triggeredAbility" => "trigger",
        "activatedAbility" => "activate",
        _ => "cast",
    };
    let Ways {
        moves: ways,
        value_unread: unread,
    } = ways(tree, marking, item, side);
    if let Some(card) = unread {
        count(&value_unread(card));
    }
    let kept = aimed(
        &ways.iter().map(|(t, _)| t.clone()).collect::<Vec<Move>>(),
        item,
        cards,
    );
    let kept: Vec<(Move, Move)> = ways
        .iter()
        .filter(|(way, _)| kept.iter().any(|t| t.id == way.id))
        .cloned()
        .collect();
    // a card found in a library: which one is chosen as it resolves, and only then is the library known
    let named = |b: &Move| {
        let mut places = b.inputs.iter().map(|(p, _)| p);
        places.any(|p| p.starts_with("lib:") && p.matches(':').count() == 2)
    };
    if kept.iter().any(|(_, effect)| named(effect)) {
        return Some(Pending {
            side,
            name,
            obj: Rc::new(Objet::Choix(kept)),
            read: true,
        });
    }
    let mut found: Vec<(f64, Sym, Objet)> = vec![];
    for (way, effect) in kept {
        let id = way.id;
        let obj = Objet::Effet(way, effect);
        if let Some(after) = tree.resout_si(marking, &obj) {
            found.push((tree.note(marking, &after, side), id, obj));
        }
    }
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
        Objet::Choix(_) => false, // (a library is searched)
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
