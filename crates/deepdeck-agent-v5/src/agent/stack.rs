//! Port of `net_stack.py`: the stack as the net plays it. What is worth passing, or acting, while objects wait on it.

use crate::agent::pending_stack::{rules_of, told};
use crate::agent::planner::{meet, names};
use crate::search::step::Step;
use crate::search::turn_tree::{AMOUNT, Objet, Ordre, Tirage, TurnTree};
use deepdeck_net::cards::game_pieces::number_as_read;
use deepdeck_net::cards::readers::{EVENT_AMOUNTS, node_at};
use deepdeck_net::net::{arc_difference, bind_arcs, bind_guards, guard_difference};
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
pub fn aimed(ways: &[Move], item: &Ir, cards: &Map<Sym, Sym>) -> Vec<Move> {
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
    number_as_read(item.get("card").get("definition"), rule)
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
    /// What is to be counted when the object does not say what the net tells its moves apart by.
    pub unread: Option<String>,
}

impl From<Vec<(Move, Move)>> for Ways {
    fn from(moves: Vec<(Move, Move)>) -> Self {
        Self {
            moves,
            unread: None,
        }
    }
}

/// The counter of a trigger that does not say which player set it off.
pub fn player_unread(card: Sym) -> String {
    format!("stack.triggerPlayerUnread.{card}")
}

/// The places of a trigger for the player who set it off (CR 603.2): the net may keep one of its own for the other player
/// (`trig:side:card:index:player`), where "that player" is known. None when it does and the object does not name the
/// player, or no place is that player's: the controller's is never taken for it.
fn set_off(tree: &TurnTree, item: &Ir, side: Sym, places: Set<Sym>) -> Option<Set<Sym>> {
    let other = if side == me() { opponent() } else { me() };
    let theirs = |place: &Sym| Some(sym!("{place}:{other}")).filter(|p| tree.net.has(*p));
    if !places.iter().any(|place| theirs(place).is_some()) {
        return Some(places);
    }
    let player = item.get("decisions").get("triggeringPlayerId");
    if !player.truthy() {
        return None;
    }
    if player.py_str() == item.get("controller").py_str() {
        return Some(places);
    }
    let those: Set<Sym> = places.iter().filter_map(theirs).collect();
    (!those.is_empty()).then_some(those)
}

/// The counter of a trigger that does not say the amount its event told.
pub fn amount_unread(card: Sym) -> String {
    format!("stack.triggerAmountUnread.{card}")
}

/// The amounts an object may tell of its event ("that much", CR 608.2h), by the names the Engine gives them.
fn amounts_of(item: &Ir) -> [&Ir; EVENT_AMOUNTS.len()] {
    EVENT_AMOUNTS.map(|(_, told)| item.get("decisions").get(told))
}

/// This trigger, waiting in `waits`, as an object of the stack: the place that holds its event's amount (`{waits}:amount`) read
/// as the amount the object tells. The one reading of an amount: whoever asks for the ways has it. None when the net asks for
/// one and the object does not tell it.
struct Waiting {
    waits: Sym,
    amount: Option<(Sym, f64)>,
}

impl Waiting {
    fn read(tree: &TurnTree, item: &Ir, waits: Sym) -> Option<Self> {
        let place = sym!("{waits}:amount");
        let amount = if tree.net.has(place) {
            let told = amounts_of(item).into_iter().find_map(Ir::num)?;
            Some((place, told))
        } else {
            None
        };
        Some(Self { waits, amount })
    }

    /// The position with the trigger waiting.
    fn there(&self, marking: &Marking) -> Marking {
        let there = marking.with(self.waits, marking.at(self.waits) + 1.0);
        match self.amount {
            Some((place, n)) => there.with(place, n),
            None => there,
        }
    }

    /// (the way, what it has left to do): the trigger has left its place, and its amount is a number.
    fn way(&self, t: &Move) -> (Move, Move) {
        let mut effect = (**t).clone();
        effect.id = sym!("{}~stack", t.id);
        effect.urgent = false;
        effect.inputs.retain(|(p, _)| *p != self.waits);
        let Some((place, n)) = self.amount else {
            return (t.clone(), Arc::new(effect));
        };
        let stats = Map::from_iter([(place, constant(n))]);
        effect.inputs.retain(|(p, _)| *p != place);
        effect.inputs = bind_arcs(&effect.inputs, &stats);
        effect.reads = bind_arcs(&effect.reads, &stats);
        effect.outputs = bind_arcs(&effect.outputs, &stats);
        effect.guards = bind_guards(&effect.guards, &stats);
        effect.generic = effect.generic.map(|(q, w)| (q, w.bound_to(&stats)));
        let mut way = (**t).clone();
        way.tell(AMOUNT, n);
        (Arc::new(way), Arc::new(effect))
    }
}

/// The moves that may be this object. A trigger is read for the player who set it off (`set_off`).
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
    // (what waits for "enters untapped" or "enters from a graveyard" has its place among the enter triggers)
    let places: Set<Sym> = mine
        .iter()
        .map(|t| crate::agent::planner::said(t.card))
        .flat_map(|card| {
            ["", "enterready", "entergy"].map(|when| sym!("trig:{side}:{card}:{when}{index}"))
        })
        .collect();
    let Some(places) = set_off(tree, item, side, places) else {
        let card = text(item.get("card").get("definition").get("name"));
        return Ways {
            moves: vec![],
            unread: Some(player_unread(card)),
        };
    };
    let mut out = vec![];
    let numbers = tree.net.transitions.numbers.clone();
    for t in mine.iter().filter(|t| t.is("trigger")) {
        let Some(waits) = t
            .inputs
            .iter()
            .map(|(p, _)| *p)
            .find(|p| places.contains(p))
        else {
            continue;
        };
        let Some(trigger) = Waiting::read(tree, item, waits) else {
            let card = text(item.get("card").get("definition").get("name"));
            return Ways {
                moves: vec![],
                unread: Some(amount_unread(card)),
            };
        };
        let there = trigger.there(marking);
        let able = |t: &Move| tree.net.enabled(&there, t);
        // a number with no maximum goes on past those written, as far as what pays for it
        let larger = numbers
            .iter()
            .flat_map(|numbers| numbers.larger(t))
            .take_while(&able);
        for t in std::iter::once(t.clone()).filter(&able).chain(larger) {
            out.push(trigger.way(&t));
        }
    }
    if out.is_empty() {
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
    if !rules.get(index).is_some_and(aims) || rules.iter().filter(|rule| aims(rule)).count() != 1 {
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

/// The names of the cards both players see, by instance.
pub fn seen(raw: &Ir) -> Map<Sym, Sym> {
    let mut cards: Map<Sym, Sym> = Map::default();
    for p in raw.get("players").items().iter().filter(|p| p.is_map()) {
        for zone in ["battlefield", "graveyard", "exile", "hand"] {
            for c in p.get(zone).items().iter().filter(|c| c.is_map()) {
                cards.insert(
                    Sym::from(c.get("instanceId").py_str()),
                    text(c.get("definition").get("name")),
                );
            }
        }
    }
    cards
}

/// What two like objects of the stack have in common.
type Asked<'a> = ([&'a Ir; 4], [&'a Ir; EVENT_AMOUNTS.len()]);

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
    let cards = seen(raw);
    *tree.root.borrow_mut() = marking.clone();
    let mut known: Vec<(Asked, Sym, Sym, Option<Pending>)> = vec![];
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
        let set_off_by = item.get("decisions").get("triggeringPlayerId");
        let key = ([kind, rule, targets, set_off_by], amounts_of(item));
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
    stops_read(tree, raw, &out).then_some(out)
}

/// The identities of the stack a value names, at any depth.
fn aimed_at(value: &Ir, out: &mut Set<String>) {
    if value.is_map() {
        for (key, inner) in value.entries() {
            if key.as_str() == "stackId" {
                out.insert(inner.py_str());
            } else {
                aimed_at(inner, out);
            }
        }
    } else if value.is_list() {
        value.items().iter().for_each(|inner| aimed_at(inner, out));
    }
}

/// Whether each object that counters another is a counterspell the tree reads, on the object the tree takes it to be on
/// (`TurnTree::cibles`). An ability that counters is not read.
fn stops_read(tree: &TurnTree, raw: &Ir, objects: &[Pending]) -> bool {
    let items: Vec<&Ir> = raw.get("stack").items().iter().rev().collect();
    let on = tree.cibles(&objects.iter().map(|p| &*p.obj).collect::<Vec<&Objet>>());
    items.iter().zip(objects).enumerate().all(|(i, (item, p))| {
        let says = rules_of(item).is_some_and(|rules| {
            rules.iter().any(|rule| {
                let rule = rule.repr();
                ["counterSpell", "counterStackObject"]
                    .iter()
                    .any(|kind| rule.contains(kind))
            })
        });
        if !says {
            return on[i].is_none();
        }
        let mut aims: Set<String> = Set::default();
        aimed_at(item.get("targets"), &mut aims);
        match on[i] {
            Some(j) => aims.len() == 1 && aims.contains(&items[j].get("id").py_str()),
            // (what it was on is gone, or its mode counters nothing)
            None => {
                tree.est_contresort(&p.obj)
                    && !items.iter().any(|o| aims.contains(&o.get("id").py_str()))
            }
        }
    })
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
        unread,
    } = ways(tree, marking, item, side);
    if let Some(what) = unread {
        count(&what);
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
    let (mut rest, mut first): (Vec<&Pending>, usize) = (objects.iter().collect(), 0);
    if objects
        .first()
        .is_some_and(|o| (act.is_none() || later > 0) && o.side != me())
    {
        // passing is letting this one resolve: I may still answer the next ones
        let all: Vec<&Objet> = objects.iter().map(|p| &*p.obj).collect();
        let (after, gone) = tree.premier(&m, &all);
        m = tree.pioche(after, &mut order);
        if let Some(gone) = gone {
            rest.remove(gone);
        }
        rest.remove(0);
        first = 1;
    }
    let mut before = later.saturating_sub(first).min(rest.len());
    // (a counterspell and the object it is on are read together)
    let on = tree.cibles(&rest.iter().map(|p| &*p.obj).collect::<Vec<&Objet>>());
    while let Some(i) = (0..before).find(|i| on[*i].is_some_and(|j| j >= before)) {
        before = i;
    }
    let mut left = rest.split_off(before);
    m = tree.pile(m, rest.iter().map(|p| &*p.obj), root, &mut order);
    let mut mine: Vec<Objet> = vec![];
    if let Some(act) = act.filter(|_| tree.e.result(&m, me()).is_none()) {
        if let Some(card) = act.counter {
            m = countered(tree, root, &m, card, &left.first()?.obj, turn)?;
            left.remove(0);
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
        mine.iter().rev().chain(left.iter().map(|p| &*p.obj)),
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
    let paid = paid.filter(|_| tree.vise(m, me(), card, obj.coup()))?;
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
        let all: Vec<&Objet> = objects.iter().map(|p| &*p.obj).collect();
        let end = tree.tous(&own, &all);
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
        wins: wins && objects.iter().all(|p| p.read), // (what is not read may stop it)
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
