//! Port of `win_share.py`: the win share of a position, one signed scale for every line (`win-share-v1`).
//!
//! The clock and its deadline are the reader's `Clock`, reached through the reader (`e.deadline.set(..)`): the movers and
//! the potential look at it on their own (`tick`).

use crate::deck::deck_lines::{Potential, TURNS};
use crate::race::read::Reader;
use crate::search::debts::Debts;
use crate::search::landmarks::Landmarks;
use crate::search::mover::Mover;
use crate::search::seat::Seat;
use crate::search::step::{MarkingKey, Moved, Step, bits, marking_key};
use crate::search::tolls::Toll;
use deepdeck_net::kinds::{power_of, toughness_left};
use deepdeck_net::pynum::{first_max, first_min, pymax, pymin, round_to};
use deepdeck_net::stop::{Stop, fed, raise};
use deepdeck_net::zones::{STEPS, phase_place, sorcery_window};
use deepdeck_net::{Expr, Live, Map, Marking, Op, Set, Sym, Transition, sym};
use rustc_hash::FxHashMap;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

pub const MODEL: &str = "win-share-v1";
/// `STEPS.index("declareAttackers")`
pub const ATTACKS: i64 = step_index("declareAttackers");
/// `STEPS.index("draw")`
pub const DRAWS: i64 = step_index("draw");
pub const BLOCK_SETS: i64 = 256;
pub const VARIANTS: usize = 6;
pub const WALK: usize = 3 * STEPS.len();
pub const EPS: f64 = 1e-9;
pub const LATER: f64 = 0.001;
pub const OPEN: f64 = 1.0 - 10.0 * LATER;
pub const ATTACK: &str = "attack";
pub const MAIN: &str = "main";
/// The attacker's own: once its attackers are declared, before the blocks.
pub const DECLARED: &str = "declared";
pub const BLOCKED: &str = "blocked";
pub const NATURAL: i64 = 2;
pub const MEMO: usize = 20_000;

/// `NO_LANDMARKS`
pub fn no_landmarks() -> Landmarks {
    Landmarks::default()
}

pub const fn step_index(name: &str) -> i64 {
    let name = name.as_bytes();
    let mut i = 0;
    while i < STEPS.len() {
        let step = STEPS[i].as_bytes();
        let mut same = step.len() == name.len();
        let mut j = 0;
        while same && j < name.len() {
            same = step[j] == name[j];
            j += 1;
        }
        if same {
            return i as i64;
        }
        i += 1;
    }
    panic!("no such step")
}

/// `win_share.py:110`
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Answer {
    pub side: Sym,
    pub window: Sym,
    pub transitions: Vec<Sym>,
    pub label: Sym,
    pub hidden: Option<Sym>,
}

/// `win_share.py:123`
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Event {
    pub side: Sym,
    pub what: Sym,
    pub label: Sym,
    pub steps: Vec<Step>,
    pub answer: Option<Answer>,
}

impl Event {
    pub fn to_dict(&self) -> Map<Sym, Sym> {
        [
            ("side", self.side),
            ("what", self.what),
            ("move", self.label),
        ]
        .into_iter()
        .map(|(k, v)| (Sym::new(k), v))
        .collect()
    }
}

/// `win_share.py:137`
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub value: f64,
    pub events: Vec<Event>,
    pub bounded: bool,
    /// A choice of the opponent of the reader's player was left out (`Unread::theirs`): a win is not proved.
    pub unread: bool,
    pub taken: f64,
}

/// What a value was read without.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unread {
    /// Sets of blocks, or ways to answer, over the cap: a wider reading may say otherwise.
    pub any: bool,
    /// Choices of the opponent of the reader's player: the position may be worth less to its player. What its own player did
    /// not look at only makes it worth more.
    pub theirs: bool,
}

impl Unread {
    /// The opponent chose, `other` was one of its choices: what that one did not read may make it the better choice.
    fn with(self, other: Self) -> Self {
        Self {
            any: self.any || other.any && other.theirs,
            theirs: self.theirs || other.theirs,
        }
    }
}

impl Reading {
    pub fn used(&self, answer: &Answer) -> bool {
        self.events
            .iter()
            .any(|e| e.answer.as_ref() == Some(answer))
    }
    pub fn line(&self) -> Vec<Map<Sym, Sym>> {
        self.events.iter().map(Event::to_dict).collect()
    }
}

/// `_Out`: (the value for the attacker of the combat being read, the line, what it did not read, the share the reader's player took).
pub type Out = (f64, Vec<Event>, Unread, f64);
/// `_root_key`: what a value reads of the root.
pub type RootKey = Vec<u64>;

pub fn put_off(value: f64, turns: i64) -> f64 {
    if value.abs() > OPEN + EPS {
        value * (1.0 - LATER * turns as f64)
    } else {
        value
    }
}

/// What tells a reading to stop.
pub struct Clock {
    /// `time.perf_counter`
    now: Rc<dyn Fn() -> f64>,
    pub deadline: Cell<Option<f64>>,
    pub halted: RefCell<Option<Rc<dyn Fn() -> bool>>>,
    steps: Cell<u64>,
    /// By the clock, or by the steps (`begins`).
    timed: Cell<bool>,
}

impl Clock {
    pub fn now(&self) -> f64 {
        (self.now)()
    }
    /// The time, or the steps made when the work is counted.
    pub(crate) fn work(&self) -> f64 {
        if self.timed.get() {
            self.now()
        } else {
            self.steps.get() as f64
        }
    }
    pub fn late(&self) -> bool {
        let Some(deadline) = self.deadline.get() else {
            return false;
        };
        if self.now() >= deadline {
            return true;
        }
        let halted = self.halted.borrow().clone();
        halted.is_some_and(|halted| halted())
    }
    /// Ends the reading (`Stop::OutOfTime`) once it is late.
    pub fn check(&self) {
        self.steps.set(self.steps.get() + 1);
        fed();
        if self.late() {
            raise(Stop::OutOfTime);
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct TurnKey {
    attacker: Sym,
    marking: MarkingKey,
    root: RootKey,
    depth: i64,
    script: Vec<Answer>,
    settled: bool,
    /// The block sets it was read with, when they cut something.
    width: Option<i64>,
}

/// The sets of objects found to pay with in a position.
struct TollSets {
    sets: Vec<Vec<Sym>>,
    /// The time cut nothing.
    all: bool,
    work: f64,
}

/// What a search spends on the sets of objects a payment may take, beyond one of them: never more than on all the rest, so that
/// they are looked at as long as it lasts and it goes on.
pub struct Sides {
    clock: Rc<Clock>,
    since: Cell<f64>,
    over: Cell<f64>,
    /// When the one under way began.
    under: Cell<Option<f64>>,
    pub looked: Cell<i64>,
    pub played: Cell<i64>,
}

/// Ends what is `under` way, however it ends.
struct Under<'a>(&'a Sides);

impl Drop for Under<'_> {
    fn drop(&mut self) {
        self.0.over.set(self.0.spent());
        self.0.under.set(None);
    }
}

impl Sides {
    fn new(clock: Rc<Clock>) -> Self {
        Self {
            since: Cell::new(clock.work()),
            clock,
            over: Cell::default(),
            under: Cell::default(),
            looked: Cell::default(),
            played: Cell::default(),
        }
    }
    /// A search begins.
    pub fn begins(&self, timed: bool) {
        self.clock.timed.set(timed);
        self.since.set(self.clock.work());
        self.over.set(0.0);
        self.looked.set(0);
        self.played.set(0);
    }
    /// Another search begins, told by the same clock.
    pub fn again(&self) {
        self.begins(self.clock.timed.get());
    }
    fn spent(&self) -> f64 {
        let under = self.under.get().map_or(0.0, |at| self.clock.work() - at);
        self.over.get() + under
    }
    /// What the rest of the search took more than the sets.
    fn left(&self) -> f64 {
        self.clock.work() - self.since.get() - 2.0 * self.spent()
    }
    /// Whether the sets took less than this part of what the rest did.
    fn room(&self, part: f64) -> bool {
        let spent = self.spent();
        spent < part * (self.clock.work() - self.since.get() - spent)
    }
    fn beside<T>(&self, work: impl FnOnce() -> T) -> T {
        if self.under.get().is_some() {
            return work(); // (one within another is counted once)
        }
        self.under.set(Some(self.clock.work()));
        let _under = Under(self);
        work()
    }
}

/// `win_share.py:164`
pub struct WinShare {
    pub s: Rc<Seat>,
    pub potential: Option<Rc<Potential>>,
    pub net: Rc<Live>,
    pub player: Sym,
    pub opponent: Sym,
    pub divides: Cell<bool>,
    pub routes: Map<Sym, Vec<(Sym, Expr)>>,
    pub drawn: Map<Sym, Set<Sym>>,
    pub shares: Map<Sym, Map<Sym, Vec<Arc<Transition>>>>,
    pub legends: Vec<Arc<Transition>>,
    pub block_sets: Cell<i64>,
    /// Whether a combat was read with declarations left out, since this was last put back.
    pub blocks_left: Cell<bool>,
    pub readings: Cell<i64>,
    pub hits: Cell<i64>,
    clock: Rc<Clock>,
    /// By the step each needs (None: any), with their order.
    pub in_step: Map<Option<Sym>, Vec<(usize, Arc<Transition>)>>,
    /// By place: the sacrifices a player owes and chooses (an edict, annihilator).
    owed: Map<Sym, Vec<Arc<Transition>>>,
    /// The triggers that sacrifice their permanent unless something is paid, by the place where each waits.
    unless: Map<Sym, Vec<Arc<Transition>>>,
    /// The payments of objects that player chooses.
    tolls: Vec<Toll>,
    toll_sets: RefCell<FxHashMap<(MarkingKey, RootKey), Rc<TollSets>>>,
    pub sides: Sides,
    pub(super) debts: Debts,
    pub seats: RefCell<Map<Sym, Rc<Seat>>>,
    turns: RefCell<FxHashMap<TurnKey, Out>>,
    steps: RefCell<FxHashMap<MarkingKey, Option<Rc<(Step, Marking)>>>>,
    leaves: RefCell<FxHashMap<(MarkingKey, RootKey), (f64, f64)>>,
    /// Who is first, in the place of the shares; None: the shares.
    pub race: RefCell<Option<Rc<Reader>>>,
}

impl std::ops::Deref for WinShare {
    type Target = Clock;
    fn deref(&self) -> &Clock {
        &self.clock
    }
}

/// The first answer of `side` at `window`, and the script without it.
fn answer_at(script: &[Answer], side: Sym, window: &str) -> Option<(Answer, Vec<Answer>)> {
    let at = script
        .iter()
        .position(|a| a.side == side && a.window == *window)?;
    let mut rest = script.to_vec();
    let answer = rest.remove(at);
    Some((answer, rest))
}

fn first_event(event: Event, events: Vec<Event>) -> Vec<Event> {
    std::iter::once(event).chain(events).collect()
}

impl WinShare {
    pub fn new(
        search: Rc<Seat>,
        potential: Option<Rc<Potential>>,
        clock: Rc<dyn Fn() -> f64>,
    ) -> Self {
        let net = search.net.clone();
        let listed = || net.transitions.values();
        let players = &net.players;
        let routes = players
            .iter()
            .map(|q| {
                let bounds = listed()
                    .filter(|t| t.is("lose") && t.side == Some(*q))
                    .flat_map(|t| &t.guards)
                    .filter(|g| g.op == Op::Ge)
                    .map(|g| (g.place, g.rhs))
                    .collect();
                (*q, bounds)
            })
            .collect();
        let drawn = players
            .iter()
            .map(|q| {
                (
                    *q,
                    listed()
                        .filter(|t| t.is("draw") && t.side == Some(*q))
                        .flat_map(|t| &t.outputs)
                        .map(|(p, _)| *p)
                        .collect(),
                )
            })
            .collect();
        let mut shares: Map<Sym, Map<Sym, Vec<Arc<Transition>>>> =
            players.iter().map(|q| (*q, Map::default())).collect();
        for t in listed().filter(|t| t.is("assign") && t.told("lethal").truthy()) {
            if let Some(side) = t.side {
                shares
                    .entry(side)
                    .or_default()
                    .entry(Sym::from(t.told("attacker").py_str()))
                    .or_default()
                    .push(t.clone());
            }
        }
        let legends = listed()
            .filter(|t| t.told("legend").truthy() && !t.urgent)
            .cloned()
            .collect();
        let mut in_step: Map<Option<Sym>, Vec<(usize, Arc<Transition>)>> = Map::default();
        let mut order = 0;
        for kind in ["look", "draw", "pass"] {
            for t in listed()
                .filter(|t| t.is(kind) && !t.urgent && (kind != "look" || t.told("keeps").truthy()))
            {
                let step = t
                    .inputs
                    .iter()
                    .chain(&t.reads)
                    .find(|(p, w)| p.starts_with("phase:") && w.constant().unwrap_or(0.0) > 0.0)
                    .map(|(p, _)| *p);
                in_step.entry(step).or_default().push((order, t.clone()));
                order += 1;
            }
        }
        let mut owed: Map<Sym, Vec<Arc<Transition>>> = Map::default();
        for t in net.transitions.values() {
            if !t.urgent
                && t.told("edict").truthy()
                && !t.told("toll").truthy()
                && let Some(place) = t.told("owes").sym()
            {
                owed.entry(place).or_default().push(t.clone());
            }
        }
        let mut unless: Map<Sym, Vec<Arc<Transition>>> = Map::default();
        for t in listed().filter(|t| !t.urgent) {
            if let Some(place) = t.told("unless").sym() {
                unless.entry(place).or_default().push(t.clone());
            }
        }
        let clock = Rc::new(Clock {
            now: clock,
            deadline: Cell::new(None),
            halted: RefCell::default(),
            steps: Cell::default(),
            timed: Cell::default(),
        });
        Self {
            owed,
            unless,
            tolls: Toll::all(&net),
            toll_sets: RefCell::default(),
            sides: Sides::new(clock.clone()),
            debts: Debts::of(&net),
            potential,
            player: search.player,
            opponent: search.opponent,
            divides: Cell::new(false),
            routes,
            drawn,
            shares,
            legends,
            block_sets: Cell::new(BLOCK_SETS),
            blocks_left: Cell::new(false),
            readings: Cell::new(0),
            hits: Cell::new(0),
            clock,
            in_step,
            seats: RefCell::new(Map::from_iter([(search.player, search.clone())])),
            turns: RefCell::default(),
            steps: RefCell::default(),
            leaves: RefCell::default(),
            race: RefCell::default(),
            s: search,
            net,
        }
    }

    /// `self.check`, as a value.
    pub fn tick(&self) -> Rc<dyn Fn()> {
        let clock = self.clock.clone();
        Rc::new(move || clock.check())
    }

    /// `TreeAgent::turned`
    pub fn turned(&self) {
        crate::later::drops(self.turns.take());
        crate::later::drops(self.steps.take());
        crate::later::drops(self.leaves.take());
        crate::later::drops(self.toll_sets.take());
        self.debts.turned();
        if let Some(potential) = &self.potential {
            potential.turned();
        }
        if let Some(race) = &*self.race.borrow() {
            race.turned();
        }
        self.seats.borrow().values().for_each(|seat| seat.turned());
    }

    // -- the two seats

    pub fn seat(&self, player: Sym) -> Rc<Seat> {
        if let Some(found) = self.seats.borrow().get(&player) {
            return found.clone();
        }
        let made = Rc::new(Seat::new(
            self.net.clone(),
            player,
            self.s.them.clone(),
            self.s.me.clone(),
            Some(self.s.classes.clone()),
        ));
        self.seats.borrow_mut().insert(player, made.clone());
        made
    }

    pub fn replies(&self, side: Sym) -> Rc<Mover> {
        let mover = self.seat(self.other(side)).reply_mover().clone();
        *mover.tick.borrow_mut() = Some(self.tick());
        mover
    }

    pub fn other(&self, player: Sym) -> Sym {
        if player == self.player {
            self.opponent
        } else {
            self.player
        }
    }

    // -- the scale

    pub fn taken(&self, root: &Marking, marking: &Marking, loser: Sym) -> f64 {
        if marking.at(sym!("Lost:{loser}")) >= 1.0 {
            return 1.0;
        }
        let mut best = 0.0;
        for (place, bound) in &self.routes[&loser] {
            let gap = bound.value(root) - root.at(*place);
            if gap <= 0.0 {
                continue;
            }
            let left = bound.value(marking) - marking.at(*place);
            best = pymax(best, pymin(1.0, (gap - left) / gap));
        }
        best
    }

    pub fn result(&self, marking: &Marking, player: Sym) -> Option<f64> {
        let lost = |q: Sym| {
            marking.at(sym!("Lost:{q}")) >= 1.0
                || self
                    .net
                    .players
                    .iter()
                    .any(|o| *o != q && marking.at(sym!("Victory:{o}")) >= 1.0)
        };
        match (lost(player), lost(self.other(player))) {
            (true, true) => Some(0.0),
            (true, false) => Some(-1.0),
            (false, true) => Some(1.0),
            (false, false) => None,
        }
    }

    pub fn signed(&self, root: &Marking, marking: &Marking, player: Sym) -> f64 {
        if let Some(over) = self.result(marking, player) {
            return over;
        }
        if let Some(race) = &*self.race.borrow() {
            let [mine, theirs, _] = race.odds(marking); // (neither: given to nobody)
            let ahead = pymax(-OPEN, pymin(OPEN, mine - theirs));
            return if player == self.player { ahead } else { -ahead };
        }
        let ahead = self.side_share(root, marking, player)
            - self.side_share(root, marking, self.other(player));
        pymax(-OPEN, pymin(OPEN, ahead))
    }

    pub fn legend_kept(&self, root: &Marking, marking: &Marking) -> Marking {
        let mut marking = marking.clone();
        for player in &self.net.players {
            let owed = sym!("owed:legend:{player}");
            while marking.at(owed) >= 1.0 {
                let left = self
                    .legends
                    .iter()
                    .filter(|t| t.side == Some(*player))
                    .filter_map(|t| {
                        let after = self.net.settle(&self.net.try_fire(&marking, t)?);
                        Some((self.signed(root, &after, *player), t.id, after))
                    });
                let Some((_, _, after)) = first_max(left, |x| (x.0, x.1)) else {
                    break;
                };
                marking = after;
            }
        }
        marking
    }

    pub fn side_share(&self, root: &Marking, marking: &Marking, player: Sym) -> f64 {
        let dealt = self.taken(root, marking, self.other(player));
        match &self.potential {
            None => dealt,
            Some(potential) => 1.0 - (1.0 - dealt) * (1.0 - potential.share(marking, root, player)),
        }
    }

    pub fn standing(&self, root: &Marking, player: Option<Sym>) -> f64 {
        self.signed(root, root, player.unwrap_or(self.player))
    }

    /// (the position once the turn is over, nobody acting; the root its shares count from).
    pub fn stable(&self, marking: &Marking, root: &Marking) -> (Marking, Marking) {
        let mut current = self.legend_kept(root, marking);
        let mut root = root.clone();
        let turn = self.where_(&current).0;
        for _ in 0..WALK {
            if self.result(&current, self.player).is_some() || self.where_(&current).0 != turn {
                break;
            }
            let Some(stepped) = self.advanced(&current) else {
                break;
            };
            self.rebase(&mut root, &current, stepped.0, &stepped.1);
            current = stepped.1.clone();
        }
        (current, root)
    }

    pub fn leaf(
        &self,
        root: &Marking,
        marking: &Marking,
        player: Sym,
        events: &[Event],
        unread: Unread,
    ) -> Out {
        let key = (marking_key(marking), self.root_key(root));
        let found = self.leaves.borrow().get(&key).copied();
        if found.is_none()
            && let Some((side, ways)) = self.owed_sacrifice(marking)
        {
            return self.sacrificed(side, player, marking, &ways, &|m| {
                self.leaf(root, m, player, events, unread)
            });
        }
        if found.is_none()
            && let Some(toll) = self.toll_waiting(marking)
        {
            return self.tolled(root, marking, toll, player, &|m| {
                self.leaf(root, m, player, events, unread)
            });
        }
        if found.is_none()
            && let Some((side, ends)) = self.unless_waiting(marking)
        {
            return self.chosen(side, player, &ends, &|m| {
                self.leaf(root, m, player, events, unread)
            });
        }
        let (value, taken) = found.unwrap_or_else(|| {
            let (end, start) = self.stable(marking, root);
            // (Python clears a full table before it values the end; nothing in between reads the table)
            let found = (
                self.with_debt(
                    self.signed(&start, &end, self.player),
                    &end,
                    self.player,
                    self.doomed(&end),
                ),
                self.taken(&start, &end, self.opponent),
            );
            let mut leaves = self.leaves.borrow_mut();
            if leaves.len() >= MEMO {
                leaves.clear();
            }
            leaves.insert(key, found);
            found
        });
        (
            if player == self.player { value } else { -value },
            events.to_vec(),
            unread,
            taken,
        )
    }

    pub fn over(&self, root: &Marking, marking: &Marking, player: Sym) -> Option<Out> {
        let value = self.result(marking, player)?;
        Some((
            value,
            vec![],
            Unread::default(),
            self.taken(root, marking, self.opponent),
        ))
    }

    pub fn root_key(&self, root: &Marking) -> RootKey {
        let mut out = Vec::new();
        for q in &self.net.players {
            let library = sym!("lib:{q}");
            for (place, bound) in &self.routes[q] {
                out.extend([
                    bits(bound.value(root)),
                    bits(root.at(*place)),
                    bits(root.at(library)),
                ]);
            }
        }
        out
    }

    // -- the evaluator

    pub fn value(&self, marking: &Marking, root: Option<&Marking>) -> f64 {
        self.read(marking, root, &[], false).value
    }

    pub fn win_probability(&self, marking: &Marking, root: &Marking) -> f64 {
        (1.0 + self.value(marking, Some(root))) / 2.0
    }

    pub fn read(
        &self,
        marking: &Marking,
        root: Option<&Marking>,
        script: &[Answer],
        settled: bool,
    ) -> Reading {
        self.readings.set(self.readings.get() + 1);
        // (an unseen card that counters a trigger is there before the trigger resolves: held, it makes it wait)
        let mut held = marking.clone();
        let shown: Vec<Answer> = script
            .iter()
            .map(|answer| {
                let hidden = answer.hidden.filter(|_| {
                    self.counters_trigger(answer)
                        && self
                            .where_(marking)
                            .0
                            .is_some_and(|q| self.seat(q).attack_goes_on(marking))
                });
                if let Some(hidden) = hidden {
                    held.add(hidden, 1.0);
                }
                Answer {
                    hidden: answer.hidden.filter(|_| hidden.is_none()),
                    ..answer.clone()
                }
            })
            .collect();
        let current = self.net.settle(&held);
        let current = self.legend_kept(root.unwrap_or(&current), &current);
        let start = root.unwrap_or(&current);
        if let Some(over) = self.result(&current, self.player) {
            return Reading {
                value: over,
                events: vec![],
                bounded: false,
                unread: false,
                taken: self.taken(start, &current, self.opponent),
            };
        }
        let attacker = self.where_(&current).0.unwrap_or(self.player);
        let (value, mut events, unread, taken) =
            self.turn(attacker, &current, start, 2, &shown, settled);
        for used in events.iter_mut().filter_map(|e| e.answer.as_mut()) {
            if let Some(i) = shown.iter().position(|a| a == used) {
                *used = script[i].clone();
            }
        }
        Reading {
            value: if attacker == self.player {
                value
            } else {
                -value
            } + 0.0,
            events,
            bounded: unread.any,
            unread: unread.theirs,
            taken,
        }
    }

    // -- the walk through a turn

    /// `where`: (the active player, the index of its step); (None, -1) with no phase token.
    pub fn where_(&self, marking: &Marking) -> (Option<Sym>, i64) {
        for player in &self.net.players {
            for (index, step) in STEPS.iter().enumerate() {
                if marking.at(phase_place(player, step)) >= 1.0 {
                    return (Some(*player), index as i64);
                }
            }
        }
        (None, -1)
    }

    pub fn advance(&self, marking: &Marking) -> Option<(Step, Marking)> {
        self.advanced(marking).map(|stepped| (*stepped).clone())
    }

    /// `advance`, shared with the table.
    pub fn advanced(&self, marking: &Marking) -> Option<Rc<(Step, Marking)>> {
        self.check();
        let key = marking_key(marking);
        if let Some(found) = self.steps.borrow().get(&key) {
            return found.clone();
        }
        // (a delayed trigger resolves before the step goes on)
        let resolved = self.resolved(marking).map(Rc::new);
        let mut ready: Vec<&(usize, Arc<Transition>)> =
            self.in_step.get(&None).into_iter().flatten().collect();
        ready.extend(
            marking
                .iter()
                .filter(|(_, v)| *v > 0.0)
                .filter_map(|(p, _)| self.in_step.get(&Some(p)))
                .flatten(),
        );
        ready.sort_by_key(|(order, _)| *order);
        let found = resolved.or_else(|| {
            ready.into_iter().find_map(|(_, step)| {
                let after = self.net.settle(&self.net.try_fire(marking, step)?);
                let after = self.hand_kept(marking, step, after);
                Some(Rc::new((
                    Step::new(step.id),
                    Self::unnamed(marking, step, after),
                )))
            })
        });
        let mut steps = self.steps.borrow_mut();
        if steps.len() >= MEMO {
            steps.clear();
        }
        steps.insert(key, found.clone());
        found
    }

    /// `after` the end of a turn. The net only counts the cards over the hand limit: their player chooses them, so each one
    /// is the card it does best without, one the net does not name included.
    pub fn hand_kept(&self, before: &Marking, step: &Transition, after: Marking) -> Marking {
        let Some(side) = step.side.filter(|_| step.is("pass")) else {
            return after;
        };
        let hand = sym!("hand:{side}");
        let over = (before.at(hand) - after.at(hand)) as i64;
        if over <= 0 {
            return after;
        }
        let named = format!("{hand}:");
        let mut kept = after;
        for left in (0..over).rev() {
            let mut cards: Vec<(Sym, f64)> = kept
                .iter()
                .filter(|(p, n)| *n >= 1.0 && p.starts_with(&named))
                .collect();
            cards.sort_unstable_by_key(|(p, _)| *p);
            let held = cards.iter().fold(0.0, |sum, (_, n)| sum + n);
            // (the count is already without the cards still to choose, this one included)
            let unnamed = kept.at(hand) + left as f64 + 1.0 - held;
            let without = cards.iter().map(|(place, _)| {
                let mut out = kept.clone();
                out.add(*place, -1.0);
                let yard = sym!("gy:{side}:{}", &place.as_str()[named.len()..]);
                if self.net.has(yard) {
                    out.add(yard, 1.0);
                }
                out.compact()
            });
            let ways = (unnamed >= 1.0).then(|| kept.clone()).into_iter();
            let mut best: Option<(f64, Marking)> = None;
            for way in ways.chain(without) {
                let worth = self.signed(&way, &way, side);
                if best.as_ref().is_none_or(|(most, _)| worth > *most + EPS) {
                    best = Some((worth, way));
                }
            }
            let Some((_, way)) = best else {
                break;
            };
            kept = way;
        }
        kept
    }

    fn unnamed(before: &Marking, step: &Transition, after: Marking) -> Marking {
        let Some(card) = step.card.filter(|_| step.is("draw")) else {
            return after;
        };
        let side = step.side.map_or("None", Sym::as_str);
        let mut out = after;
        let (hand, library) = (sym!("hand:{side}:{card}"), sym!("lib:{side}:{card}"));
        if out.at(hand) > before.at(hand) {
            out.add(hand, -1.0);
            if before.at(library) > out.at(library) {
                out.add(library, 1.0);
            }
        } else if step.told("exiles").truthy() {
            for zone in ["playable", "playableNext"] {
                let place = sym!("{zone}:{side}:{card}");
                if out.at(place) > before.at(place) {
                    out.add(place, -1.0);
                    out.add(sym!("{zone}:{side}"), 1.0);
                }
            }
            out.add(library, 1.0);
        }
        out.compact()
    }

    /// (the position once combat is over, the root its shares count from).
    pub fn fight(&self, attacker: Sym, marking: &Marking, root: &Marking) -> (Marking, Marking) {
        let mut marking = marking.clone();
        if self.divides.get() {
            for kind in self.shares[&attacker].keys() {
                let mut ways = self.divisions(attacker, *kind, &marking);
                if ways.len() == 1 {
                    marking = ways.remove(0);
                } else if !ways.is_empty() {
                    let ends: Vec<(f64, Marking)> = ways
                        .into_iter()
                        .map(|way| {
                            let (end, start) = self.fought(attacker, &way, root);
                            (self.signed(&start, &end, attacker), way)
                        })
                        .collect();
                    if let Some((_, best)) = first_max(ends, |x| x.0) {
                        marking = best;
                    }
                }
            }
        }
        self.fought(attacker, &marking, root)
    }

    fn divisions(&self, attacker: Sym, kind: Sym, marking: &Marking) -> Vec<Marking> {
        let net = &self.net;
        if marking.at(sym!("helped:{attacker}:{kind}")) < 1.0
            || marking.at(sym!("split:{attacker}:{kind}")) > 0.0
        {
            return vec![];
        }
        let shares: Vec<&Arc<Transition>> = self.shares[&attacker][&kind]
            .iter()
            .filter(|t| net.enabled(marking, t))
            .collect();
        let info = &net.kinds[&(attacker, kind)];
        let q = self.other(attacker);
        let blocked = sym!("blockedKind:{attacker}:{kind}");
        let copies = if marking.has(blocked) {
            marking.at(blocked)
        } else {
            1.0
        };
        let power = power_of(attacker, kind, info).value(marking) * pymax(1.0, copies);
        let needs: Vec<f64> = shares
            .iter()
            .map(|t| {
                let blocker = Sym::from(t.told("blocker").py_str());
                let left = if info.keywords.has("deathtouch") {
                    1.0
                } else {
                    toughness_left(q, blocker, &net.kinds[&(q, blocker)]).value(marking)
                };
                pymax(1.0, left)
            })
            .collect();
        let mut out = Vec::new();
        self.give(&shares, &needs, marking, 0, power, false, &mut out);
        out
    }

    fn give(
        &self,
        shares: &[&Arc<Transition>],
        needs: &[f64],
        current: &Marking,
        first: usize,
        left: f64,
        given: bool,
        out: &mut Vec<Marking>,
    ) {
        self.check();
        for i in first..shares.len() {
            if needs[i] <= left {
                if let Some(after) = self.net.try_fire(current, shares[i]) {
                    self.give(shares, needs, &after, i, left - needs[i], true, out);
                }
            }
        }
        if given
            && !shares
                .iter()
                .zip(needs)
                .any(|(t, need)| *need <= left && self.net.enabled(current, t))
        {
            out.push(self.net.settle(current));
        }
    }

    pub fn fought(&self, attacker: Sym, marking: &Marking, root: &Marking) -> (Marking, Marking) {
        let end = phase_place(&attacker, "endCombat");
        let (mut current, mut root) = (marking.clone(), root.clone());
        for _ in 0..STEPS.len() {
            if self.result(&current, attacker).is_some()
                || self.where_(&current).0 != Some(attacker)
            {
                break;
            }
            let ending = current.at(end) >= 1.0;
            let Some(stepped) = self.advanced(&current) else {
                break;
            };
            self.rebase(&mut root, &current, stepped.0, &stepped.1);
            current = stepped.1.clone();
            if ending {
                break;
            }
        }
        (current, root)
    }

    /// `rebased`, in place: a card the turn draws is no damage.
    fn rebase(&self, root: &mut Marking, before: &Marking, step: Step, after: &Marking) {
        let t = self.net.transitions.need(step.transition);
        let Some(side) = t.side.filter(|_| t.is("draw")) else {
            return;
        };
        let own = self.where_(before) == (Some(side), DRAWS);
        for (place, bound) in self.routes.get(&side).into_iter().flatten() {
            let grown = after.at(*place) - before.at(*place);
            if grown > 0.0
                && self.drawn[&side].contains(place)
                && (own || Self::outlasts(after, *place, *bound))
            {
                root.add(*place, grown);
            }
        }
    }

    pub fn rebased(&self, root: &Marking, before: &Marking, stepped: (&Step, &Marking)) -> Marking {
        let mut root = root.clone();
        self.rebase(&mut root, before, *stepped.0, stepped.1);
        root
    }

    pub fn outlasts(marking: &Marking, place: Sym, bound: Expr) -> bool {
        bound.value(marking) - marking.at(place) >= TURNS as f64
    }

    pub fn invested(&self, start: &Marking, before: &Marking, after: &Marking) -> Marking {
        let mut moved = start.clone();
        for (place, bound) in self.routes.get(&self.player).into_iter().flatten() {
            let held = pymin(start.at(*place), before.at(*place));
            let forgiven =
                !self.drawn[&self.player].contains(place) || Self::outlasts(after, *place, *bound);
            moved.set(
                *place,
                held + if forgiven {
                    pymax(0.0, after.at(*place) - before.at(*place))
                } else {
                    0.0
                },
            );
        }
        moved
    }

    pub fn label(&self, steps: &[Step]) -> Sym {
        let shown: Vec<Step> = steps
            .iter()
            .filter(|s| !self.net.transitions.need(s.transition).is("pass"))
            .copied()
            .collect();
        self.s.label(&shown)
    }

    /// `self.label(steps) or other`.
    fn named(&self, steps: &[Step], other: &str) -> Sym {
        let label = self.label(steps);
        if label.is_empty() {
            Sym::new(other)
        } else {
            label
        }
    }

    pub fn warm(&self) {
        for player in [self.player, self.opponent] {
            self.replies(player);
        }
    }

    pub fn turn(
        &self,
        attacker: Sym,
        marking: &Marking,
        root: &Marking,
        depth: i64,
        script: &[Answer],
        settled: bool,
    ) -> Out {
        let mut script = script.to_vec();
        if depth == 1 {
            script.retain(|a| (a.window != *ATTACK) == (a.side == attacker));
        }
        let mut key = TurnKey {
            attacker,
            marking: marking_key(marking),
            root: self.root_key(root),
            depth,
            script,
            settled,
            width: None,
        };
        // what no cap cut is the value at any width
        for width in [None, Some(self.block_sets.get())] {
            key.width = width;
            if let Some(out) = self.turns.borrow().get(&key) {
                self.hits.set(self.hits.get() + 1);
                return out.clone();
            }
        }
        let out = self.played(attacker, marking, root, depth, &key.script, settled);
        let mut turns = self.turns.borrow_mut();
        if turns.len() >= MEMO {
            turns.clear();
        }
        key.width = (out.2.any || out.2.theirs).then(|| self.block_sets.get());
        turns.insert(key, out.clone());
        out
    }

    pub fn played(
        &self,
        attacker: Sym,
        marking: &Marking,
        root: &Marking,
        depth: i64,
        script: &[Answer],
        settled: bool,
    ) -> Out {
        let seat = self.seat(attacker);
        let (mut current, mut root, mut settled) = (marking.clone(), root.clone(), settled);
        for _ in 0..WALK {
            if self.result(&current, attacker).is_some() {
                break;
            }
            if let Some((side, ways)) = self.owed_sacrifice(&current) {
                return self.sacrificed(side, attacker, &current, &ways, &|m| {
                    self.played(attacker, m, &root, depth, script, settled)
                });
            }
            if let Some(toll) = self.toll_waiting(&current) {
                return self.tolled(&root, &current, toll, attacker, &|m| {
                    self.played(attacker, m, &root, depth, script, settled)
                });
            }
            if let Some((side, ends)) = self.unless_waiting(&current) {
                return self.chosen(side, attacker, &ends, &|m| {
                    self.played(attacker, m, &root, depth, script, settled)
                });
            }
            let (owner, index) = self.where_(&current);
            if owner.is_none() || owner == Some(attacker) && index >= ATTACKS {
                break;
            }
            if owner == Some(attacker) && current.at(sorcery_window(&attacker)) >= 1.0 {
                if let Some((answer, rest)) = answer_at(script, attacker, MAIN) {
                    return self.answered(&answer, &current, true, &|m| {
                        self.turn(attacker, m, &root, depth, &rest, false)
                    });
                }
            }
            let Some(stepped) = self.advanced(&current) else {
                break;
            };
            self.rebase(&mut root, &current, stepped.0, &stepped.1);
            current = stepped.1.clone();
            settled = false;
        }
        if let Some(over) = self.over(&root, &current, attacker) {
            return over;
        }
        let (owner, index) = self.where_(&current);
        if owner != Some(attacker) {
            let cut = Unread {
                any: true,
                theirs: true,
            };
            return self.leaf(&root, &current, attacker, &[], cut);
        }
        if index == ATTACKS && seat.attack_goes_on(&current) {
            return self.resolving(attacker, &current, &root, depth, script);
        }
        let mut options: Vec<Moved> = Vec::new();
        let mut unread = Unread::default();
        if index == ATTACKS {
            let passing = self
                .net
                .transitions
                .get(sym!("pass:{attacker}:declareAttackers"));
            if let Some(after) = passing.and_then(|passing| self.net.try_fire(&current, &passing)) {
                options.push((vec![], self.net.settle(&after)));
            }
            if let Some(everything) = if settled {
                None
            } else {
                seat.all_out_attack(&current)
            } {
                // (it attacks with nothing or with everything here: with some of them is not read)
                let attackers = everything.0.iter().filter(|step| {
                    let t = self.net.transitions.need(step.transition);
                    t.is("attack")
                });
                unread.theirs = depth == 2
                    && attacker == self.opponent
                    && attackers.map(|step| step.times).sum::<i64>() > 1;
                let key = marking_key(&everything.1);
                if options.iter().all(|(_, m)| marking_key(m) != key) {
                    options.push(everything);
                }
            }
        }
        if options.is_empty() {
            options.push((vec![], current));
        }
        let mut best: Option<Out> = None;
        for (steps, declared) in options {
            let (value, mut events, left, taken) = self.declared(
                attacker,
                &declared,
                &root,
                depth,
                script,
                settled && index > ATTACKS,
            );
            if index == ATTACKS {
                let label = self.named(&steps, "no attack");
                events = first_event(
                    Event {
                        side: attacker,
                        what: "attack".into(),
                        label,
                        steps,
                        answer: None,
                    },
                    events,
                );
            }
            unread = unread.with(left);
            if best.as_ref().is_none_or(|best| value > best.0 + EPS) {
                best = Some((value, events, left, taken));
            }
        }
        self.weighing(attacker, best.expect("one option at least"), unread)
    }

    pub fn declared(
        &self,
        attacker: Sym,
        marking: &Marking,
        root: &Marking,
        depth: i64,
        script: &[Answer],
        blocked: bool,
    ) -> Out {
        if self.where_(marking) == (Some(attacker), ATTACKS)
            && self.seat(attacker).attack_goes_on(marking)
        {
            return self.resolving(attacker, marking, root, depth, script);
        }
        if self.owed_sacrifice(marking).is_some() || self.toll_waiting(marking).is_some() {
            return self.resolving(attacker, marking, root, depth, script);
        }
        let goes_on = match answer_at(script, self.other(attacker), ATTACK) {
            Some((answer, rest)) => self.answered(&answer, marking, false, &|m| {
                self.declared(attacker, m, root, depth, &rest, blocked)
            }),
            None => self.blocks(attacker, marking, root, depth, script, blocked),
        };
        // the attacker may act first, or once the other player has (there: this is read again after its answer)
        let own = answer_at(script, attacker, DECLARED)
            .filter(|_| !blocked && Self::attacks_now(marking, attacker));
        let Some((answer, rest)) = own else {
            return goes_on;
        };
        let acted = self.answered(&answer, marking, true, &|m| {
            self.declared(attacker, m, root, depth, &rest, blocked)
        });
        let unread = Unread::default().with(acted.2).with(goes_on.2);
        let best = if acted.0 > goes_on.0 + EPS {
            acted
        } else {
            goes_on
        };
        self.weighing(attacker, best, unread)
    }

    /// `best`, that `side` chose among readings that left `unread` out: the opponent's choice may be another one of them.
    fn weighing(&self, side: Sym, mut best: Out, unread: Unread) -> Out {
        if side == self.opponent {
            best.2 = best.2.with(unread);
        }
        best
    }

    /// The one of `outs` that `side` chooses (they count for `player`).
    fn preferred(&self, side: Sym, player: Sym, outs: impl Iterator<Item = Out>) -> Out {
        let mut unread = Unread::default();
        let outs = outs.inspect(|out| unread = unread.with(out.2));
        let best = if side == player {
            first_max(outs, |o| o.0)
        } else {
            first_min(outs, |o| o.0)
        };
        self.weighing(side, best.expect("a way at least"), unread)
    }

    /// `marking` as `side` declares its blocks: a creature that entered since the attack may block too (CR 302.6). (The pass
    /// that ends the attack readies those there before.)
    pub fn blockers_ready(&self, side: Sym, marking: &Marking) -> Marking {
        let front = format!("new:{side}:");
        let there = marking
            .iter()
            .filter(|(p, n)| *n > 0.0 && p.starts_with(&front));
        let there: Vec<(Sym, f64)> = there.collect();
        if there.is_empty() {
            return marking.clone();
        }
        let mut ready = marking.clone();
        for (place, count) in there {
            ready.take(place);
            ready.add(sym!("bf:{side}:{}", &place.as_str()[front.len()..]), count);
        }
        self.net.settle(&ready)
    }

    /// Whether a creature of `side` attacks.
    pub(crate) fn attacks_now(marking: &Marking, side: Sym) -> bool {
        let of = format!("atk:{side}:");
        marking
            .iter()
            .any(|(place, count)| count > 0.0 && place.starts_with(&of))
    }

    /// The attackers are declared and the step has not ended: what triggered resolves, each player choosing for its own
    /// (the least for the attacker when it is the defender's), a chance weighed by the library. The defender's answer in
    /// `script` counters one of them when that is the least for the attacker.
    fn resolving(
        &self,
        attacker: Sym,
        marking: &Marking,
        root: &Marking,
        depth: i64,
        script: &[Answer],
    ) -> Out {
        self.check();
        if let Some(over) = self.over(root, marking, attacker) {
            return over;
        }
        if let Some(toll) = self.toll_waiting(marking) {
            return self.tolled(root, marking, toll, attacker, &|m| {
                self.resolving(attacker, m, root, depth, script)
            });
        }
        let owed = self.owed_sacrifice(marking);
        if owed.is_none() && self.where_(marking) != (Some(attacker), ATTACKS) {
            return self.declared(attacker, marking, root, depth, script, false);
        }
        let seat = self.seat(attacker);
        let then = |m: &Marking| self.resolving(attacker, m, root, depth, script);
        let (side, waiting) = match owed {
            Some((side, ways)) => (side, vec![ways]),
            None => seat.waiting_triggers(marking),
        };
        let sooner = |a: &Out, b: &Out| {
            if side == attacker {
                a.0 > b.0 + EPS
            } else {
                a.0 < b.0 - EPS
            }
        };
        let mut best: Option<Out> = None;
        let mut unread = Unread::default();
        for ways in &waiting {
            let ends = ways.iter().map(|t| {
                let after = self.net.fire(marking, t);
                then(&self.net.settle(&after))
            });
            if ways.iter().any(|t| t.told("chance").truthy()) {
                let weights: Vec<f64> = ways.iter().map(|t| Self::chance(marking, t)).collect();
                let out = Self::weighed(&weights, ends.collect());
                unread = unread.with(out.2);
                if best.as_ref().is_none_or(|best| sooner(&out, best)) {
                    best = Some(out);
                }
                continue;
            }
            for out in ends {
                unread = unread.with(out.2);
                if best.as_ref().is_none_or(|best| sooner(&out, best)) {
                    best = Some(out);
                }
            }
        }
        if let Some(best) = best {
            let best = self.weighing(side, best, unread);
            let answer = answer_at(script, seat.opponent, ATTACK).filter(|(answer, _)| {
                self.counters_trigger(answer) && !self.ways(answer, marking).is_empty()
            });
            let Some((answer, rest)) = answer else {
                return best;
            };
            let countered = self.answered(&answer, marking, false, &|m| {
                self.resolving(attacker, m, root, depth, &rest)
            });
            let unread = Unread::default().with(countered.2).with(best.2);
            let least = if countered.0 < best.0 - EPS {
                countered
            } else {
                best
            };
            return self.weighing(seat.opponent, least, unread);
        }
        if let Some(stepped) = self.advanced(marking) {
            let mut root = root.clone();
            self.rebase(&mut root, marking, stepped.0, &stepped.1);
            return self.resolving(attacker, &stepped.1, &root, depth, script);
        }
        match seat.without_idle_triggers(marking) {
            Some(left) => then(&left),
            None => self.blocks(attacker, marking, root, depth, script, false),
        }
    }

    fn counters_trigger(&self, answer: &Answer) -> bool {
        answer.transitions.iter().any(|t| {
            let t = self.net.transitions.get(*t);
            t.is_some_and(|t| t.told("countersTrigger").truthy())
        })
    }

    /// A permanent a player has to sacrifice here, and what it may choose.
    fn owed_sacrifice(&self, marking: &Marking) -> Option<(Sym, Vec<Arc<Transition>>)> {
        self.owed.iter().find_map(|(place, moves)| {
            if marking.at(*place) < 1.0 {
                return None;
            }
            let ways = moves.iter().filter(|t| self.net.enabled(marking, t));
            let ways: Vec<Arc<Transition>> = ways.cloned().collect();
            Some((ways.first()?.side?, ways))
        })
    }

    /// The permanent `side` has to sacrifice, chosen for what `then` is worth to it (`then` counts for `player`).
    fn sacrificed(
        &self,
        side: Sym,
        player: Sym,
        marking: &Marking,
        ways: &[Arc<Transition>],
        then: &dyn Fn(&Marking) -> Out,
    ) -> Out {
        self.check();
        let outs = ways
            .iter()
            .map(|t| then(&self.net.settle(&self.net.fire(marking, t))));
        self.preferred(side, player, outs)
    }

    /// A trigger that sacrifices its permanent unless something is paid, waiting here, and each end of it: a permanent that
    /// is to go is not read as one that stays.
    fn unless_waiting(&self, marking: &Marking) -> Option<(Sym, Vec<Marking>)> {
        self.unless.iter().find_map(|(place, moves)| {
            if marking.at(*place) < 1.0 {
                return None;
            }
            let side = moves.first()?.side?;
            let seat = self.seat(side);
            let ends = moves.iter().filter_map(|t| {
                let mut m = marking.clone();
                for step in seat.all_my_moves.with_mana(marking, t)? {
                    let mana = self.net.transitions.need(step.transition);
                    for _ in 0..step.times {
                        m = self.net.fire(&m, &mana);
                    }
                }
                Some(self.net.settle(&self.net.fire(&m, t)))
            });
            let ends: Vec<Marking> = ends.collect();
            (!ends.is_empty()).then_some((side, ends))
        })
    }

    pub(crate) fn is_toll(&self, place: Sym) -> bool {
        self.tolls.iter().any(|toll| toll.place == place)
    }

    fn toll_waiting(&self, marking: &Marking) -> Option<&Toll> {
        self.tolls.iter().find(|toll| toll.waits(marking))
    }

    /// The sets of objects that pay, the one that leaves the most to its player first; as many as there is `room` to look at.
    fn toll_sets(&self, root: &Marking, marking: &Marking, toll: &Toll) -> Rc<TollSets> {
        let key = (marking_key(marking), self.root_key(root));
        if let Some(known) = self.toll_sets.borrow().get(&key) {
            // (cut short: looked for again once there is room for twice the work)
            if known.all || self.sides.left() <= 2.0 * known.work {
                return known.clone();
            }
        }
        let (began, cut) = (self.sides.spent(), Cell::new(false));
        let sets = toll.among(marking).map_or_else(Vec::new, |among| {
            self.sides.beside(|| {
                let mut worth = |set: &[Sym]| {
                    self.check();
                    self.sides.looked.set(self.sides.looked.get() + 1);
                    let after = self.given_up(root, &toll.given(&self.net, marking, set));
                    self.signed(root, &after, toll.side)
                };
                let go = |part: f64, _: usize| {
                    let room = self.sides.room(part);
                    cut.set(cut.get() || !room);
                    room
                };
                among.looked(&mut worth, &go)
            })
        });
        let found = Rc::new(TollSets {
            sets: sets.into_iter().map(|(set, _)| set).collect(),
            all: !cut.get(),
            work: self.sides.spent() - began,
        });
        let mut known = self.toll_sets.borrow_mut();
        if known.values().map(|found| found.sets.len()).sum::<usize>() >= MEMO {
            known.clear();
        }
        known.insert(key, found.clone());
        found
    }

    /// A payment of objects, as `toll.side` does better for what `then` is worth to it (`then` counts for `player`): refusing it
    /// and the best set are played on, then the next best ones as long as there is `room`.
    fn tolled(
        &self,
        root: &Marking,
        marking: &Marking,
        toll: &Toll,
        player: Sym,
        then: &dyn Fn(&Marking) -> Out,
    ) -> Out {
        let mut best = then(&toll.refused(&self.net, marking));
        let found = self.toll_sets(root, marking, toll);
        let mut unread = Unread {
            any: false,
            theirs: !found.all,
        };
        unread = unread.with(best.2);
        for (at, set) in found.sets.iter().enumerate() {
            let end = || then(&toll.given(&self.net, marking, set));
            let out = if at == 0 {
                end()
            } else if self.sides.room(1.0) {
                self.sides.beside(end)
            } else {
                unread.theirs = true;
                break;
            };
            unread = unread.with(out.2);
            self.sides.played.set(self.sides.played.get() + 1);
            let better = if toll.side == player {
                out.0 > best.0
            } else {
                out.0 < best.0
            };
            if better {
                best = out;
            }
        }
        self.weighing(toll.side, best, unread)
    }

    /// The end `side` chooses, for what `then` is worth to it (`then` counts for `player`).
    fn chosen(
        &self,
        side: Sym,
        player: Sym,
        ends: &[Marking],
        then: &dyn Fn(&Marking) -> Out,
    ) -> Out {
        self.preferred(side, player, ends.iter().map(then))
    }

    /// `marking` once each player has sacrificed what it owes, each choosing what is worth the most to it there.
    pub fn given_up(&self, root: &Marking, marking: &Marking) -> Marking {
        let owed = self.owed_sacrifice(marking).map(|(side, ways)| {
            let ends = ways.iter();
            let ends = ends.map(|t| self.net.settle(&self.net.fire(marking, t)));
            (side, ends.collect())
        });
        let tolled = || {
            // (the sets come in the order of what is compared here: the first is the best)
            let toll = self.toll_waiting(marking)?;
            let found = self.toll_sets(root, marking, toll);
            let mut ends = vec![toll.refused(&self.net, marking)];
            let best = found.sets.first();
            ends.extend(best.map(|set| toll.given(&self.net, marking, set)));
            Some((toll.side, ends))
        };
        let ends = owed.or_else(tolled);
        let Some((side, ends)) = ends.or_else(|| self.unless_waiting(marking)) else {
            return marking.clone();
        };
        self.check();
        let ends = ends.iter().map(|after| {
            let after = self.given_up(root, after);
            (self.signed(root, &after, side), after)
        });
        first_max(ends, |x| x.0).expect("a way at least").1
    }

    /// How many cards of the library make the chance `t` happen.
    pub(crate) fn chance(marking: &Marking, t: &Transition) -> f64 {
        let taken = |named: bool| {
            let mut places = t.inputs.iter().chain(&t.reads).map(|(p, _)| *p);
            places.find(|p| p.starts_with("lib:") && (p.matches(':').count() == 2) == named)
        };
        if let Some(place) = taken(true) {
            let mut parts = place.splitn(3, ':').skip(1);
            let (owner, name) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
            let first = format!("top:{owner}:1:");
            let known = marking
                .iter()
                .find(|(p, n)| *n > 0.0 && p.starts_with(&first));
            return match known {
                Some((p, _)) => f64::from(u8::from(p[first.len()..] == *name)),
                None => marking.at(place),
            };
        }
        let Some(library) = taken(false) else {
            return 0.0;
        };
        let (named, first) = (format!("{library}:"), library.replacen("lib:", "top:", 1));
        let first = format!("{first}:1:");
        if marking
            .iter()
            .any(|(p, n)| n > 0.0 && p.starts_with(&first))
        {
            return 0.0;
        }
        let listed: f64 = marking
            .iter()
            .filter(|(p, _)| p.starts_with(&named))
            .map(|(_, n)| n)
            .sum();
        pymax(0.0, marking.at(library) - listed)
    }

    /// The mean of `outs` by `weights`, with the likeliest one's events; the least when no weight is known.
    fn weighed(weights: &[f64], outs: Vec<Out>) -> Out {
        let total: f64 = weights.iter().sum();
        if total <= 0.0 {
            return first_min(outs, |o| o.0).expect("one way at least");
        }
        let mean = |f: &dyn Fn(&Out) -> f64| -> f64 {
            let parts = weights.iter().zip(&outs).filter(|(w, _)| **w > 0.0);
            parts.map(|(w, o)| w / total * f(o)).sum()
        };
        let (value, taken) = (mean(&|o| o.0), mean(&|o| o.3));
        let unread = Unread {
            any: outs.iter().any(|o| o.2.any),
            theirs: outs.iter().any(|o| o.2.theirs),
        };
        let likeliest = first_max(0..outs.len(), |i| weights[*i]).expect("one way at least");
        let events = outs.into_iter().nth(likeliest).expect("a way").1;
        (value, events, unread, taken)
    }

    pub fn answered(
        &self,
        answer: &Answer,
        marking: &Marking,
        maximise: bool,
        then: &dyn Fn(&Marking) -> Out,
    ) -> Out {
        let ways = self.ways(answer, marking);
        if ways.is_empty() {
            return then(marking);
        }
        let cut = ways.len() >= VARIANTS;
        let mut best: Option<Out> = None;
        let mut unread = Unread {
            any: cut,
            theirs: cut,
        };
        for (steps, child) in ways {
            let (value, events, left, taken) = then(&child);
            unread = unread.with(left);
            let better = best.as_ref().is_none_or(|best| {
                if maximise {
                    value > best.0 + EPS
                } else {
                    value < best.0 - EPS
                }
            });
            if better {
                let label = self.named(&steps, &answer.label);
                let made = Event {
                    side: answer.side,
                    what: "answer".into(),
                    label,
                    steps,
                    answer: Some(answer.clone()),
                };
                best = Some((value, first_event(made, events), left, taken));
            }
        }
        let mut best = best.expect("one way at least");
        best.2.any |= cut;
        self.weighing(answer.side, best, unread)
    }

    pub fn ways(&self, answer: &Answer, marking: &Marking) -> Vec<Moved> {
        self.check();
        let mover = self.replies(answer.side);
        let mut tried = marking.clone();
        if let Some(hidden) = answer.hidden {
            tried.add(hidden, 1.0);
        }
        let choices: Vec<Arc<Transition>> = answer
            .transitions
            .iter()
            .filter_map(|t| self.net.transitions.get(*t))
            .collect();
        let mut seen: rustc_hash::FxHashSet<MarkingKey> =
            rustc_hash::FxHashSet::from_iter([marking_key(&tried)]);
        let mut out: Vec<Moved> = Vec::new();
        for (steps, mut child) in mover.moves(&tried, Some(&choices), false, None, false, true) {
            if !self.net.waiting(&child).is_empty() {
                child = self.net.resolve_held(&child);
            }
            if !seen.insert(marking_key(&child)) {
                continue;
            }
            out.push((steps, child));
            if out.len() >= VARIANTS {
                break;
            }
        }
        out
    }

    pub fn blocks(
        &self,
        attacker: Sym,
        marking: &Marking,
        root: &Marking,
        depth: i64,
        script: &[Answer],
        blocked: bool,
    ) -> Out {
        if let Some(over) = self.over(root, marking, attacker) {
            return over;
        }
        let seat = self.seat(attacker);
        let defender = seat.opponent;
        let marking = &if blocked {
            marking.clone()
        } else {
            self.blockers_ready(defender, marking)
        };
        let width = self.block_sets.get();
        let sets = if blocked {
            Some(vec![])
        } else {
            seat.every_block_set(marking, &seat.blocks, Some(width))
        };
        let bounded = sets.is_none();
        self.blocks_left.set(self.blocks_left.get() || bounded);
        let sets = sets.unwrap_or_else(|| {
            // too many to play out: the ones a defender thinks of, then the best-first order's first ones (it orders, the
            // net values)
            let mut sets = seat.natural_block_sets(marking, &no_landmarks(), &seat.blocks);
            if width <= NATURAL {
                return sets;
            }
            let known: Vec<MarkingKey> = sets.iter().map(|(_, m)| marking_key(m)).collect();
            let mut walk = seat.best_walk(marking);
            while (sets.len() as i64) < width {
                let Some(found) = seat.next_best_block_set(&mut walk) else {
                    break;
                };
                self.check();
                if !known.contains(&marking_key(&found.1)) {
                    sets.push(found);
                }
            }
            sets
        });
        let blocks = !sets.is_empty();
        let mut candidates: Vec<Moved> = vec![(vec![], marking.clone())];
        candidates.extend(sets);
        if !seat.must_block.is_empty() {
            // a declaration that leaves a block requirement unmet is not legal (CR 509.1c)
            let legal = |c: &Moved| seat.must_block.iter().all(|g| g.holds(&c.1));
            if candidates.iter().any(legal) {
                candidates.retain(legal);
            }
        }
        // what the attacker does once they are declared: the defender does not know of it when it blocks
        let trick = answer_at(script, attacker, BLOCKED);
        let script = trick.as_ref().map_or(script, |(_, rest)| rest);
        type Key = (f64, f64, (f64, f64, f64, f64));
        let mut best: Option<(Out, Key)> = None;
        let mut unread = Unread {
            any: bounded,
            theirs: bounded,
        };
        let mut chosen: (Vec<Event>, Marking) = (vec![], marking.clone());
        let others: Vec<Marking> = trick
            .iter()
            .flat_map(|_| &candidates)
            .map(|c| c.1.clone())
            .collect();
        for (steps, child) in candidates {
            let (end, start) = self.fight(attacker, &child, root);
            let (value, events, cut, taken) = self.after(attacker, &end, &start, depth, script);
            unread = unread.with(cut);
            // the least for the attacker; among equals, what the defender has left and has coming, then the most material
            let least = round_to(value, 9);
            if best.as_ref().is_some_and(|(_, key)| least > key.0) {
                continue;
            }
            let worth = seat.block_value(marking, &end);
            let key: Key = (
                least,
                -round_to(self.signed(&start, &end, defender), 9),
                (-worth.0, -worth.1, -worth.2, -worth.3),
            );
            if best.as_ref().is_none_or(|(_, held)| key < *held) {
                let block: Vec<Event> = if blocks {
                    let label = self.named(&steps, "no block");
                    vec![Event {
                        side: defender,
                        what: "block".into(),
                        label,
                        steps,
                        answer: None,
                    }]
                } else {
                    vec![]
                };
                let line = block.iter().cloned().chain(events).collect();
                best = Some(((value, line, cut, taken), key));
                chosen = (block, child);
            }
        }
        let (best, _) = best.expect("no block is a declaration");
        let mut best = self.weighing(defender, best, unread);
        if let Some((trick, _)) = &trick {
            let ways = self.ways(trick, &chosen.1);
            let mut unread = Unread {
                any: ways.len() >= VARIANTS,
                theirs: ways.len() >= VARIANTS,
            };
            let blocks_left = best.2;
            for (steps, child) in ways {
                let (end, start) = self.fight(attacker, &child, root);
                let (value, events, cut, taken) = self.after(attacker, &end, &start, depth, script);
                unread = unread.with(cut);
                if value > best.0 + EPS {
                    let label = self.named(&steps, &trick.label);
                    let made = Event {
                        side: attacker,
                        what: "answer".into(),
                        label,
                        steps,
                        answer: Some(trick.clone()),
                    };
                    best = (
                        value,
                        chosen
                            .0
                            .iter()
                            .cloned()
                            .chain([made])
                            .chain(events)
                            .collect(),
                        cut,
                        taken,
                    );
                }
            }
            best = self.weighing(attacker, best, unread);
            best = self.weighing(defender, best, blocks_left);
        }
        if let Some((trick, _)) = trick.as_ref().filter(|_| best.0 > OPEN + EPS) {
            // the defender blocks without knowing of it, but it may block otherwise: it is won for sure against every block
            let doubt = Cell::new(Unread::default());
            let wins = |m: &Marking| {
                let (end, start) = self.fight(attacker, m, root);
                let out = self.after(attacker, &end, &start, depth, script);
                let won = out.0 > OPEN + EPS;
                if won {
                    doubt.set(doubt.get().with(out.2));
                }
                won
            };
            let sure = |m: &Marking| wins(m) || self.ways(trick, m).iter().any(|(_, m)| wins(m));
            if !others.iter().all(sure) {
                best.0 = OPEN;
            }
            best = self.weighing(defender, best, doubt.get());
        }
        best.2.any |= bounded;
        best
    }

    pub fn after(
        &self,
        attacker: Sym,
        marking: &Marking,
        root: &Marking,
        depth: i64,
        script: &[Answer],
    ) -> Out {
        if let Some(over) = self.over(root, marking, attacker) {
            return over;
        }
        if depth > 1 {
            let (value, events, unread, taken) = self.turn(
                self.other(attacker),
                marking,
                root,
                depth - 1,
                script,
                false,
            );
            return (put_off(-value, 1), events, unread, taken);
        }
        self.leaf(root, marking, attacker, &[], Unread::default())
    }
}
