//! Port of `scenarios.py`: my candidate lines, each weighed over the opponent's scenarios, probability x
//! win share. The Python module's docstring says what a line, a scenario and the order of the work are.

use crate::search::mover::move_id;
use crate::search::seat::Seat;
use crate::search::step::{Step, joined};
use crate::search::win_share::{
    ATTACK, ATTACKS, Answer, BLOCKED, DECLARED, EPS, Event, MAIN, MODEL, NATURAL, OPEN, Reading,
    WinShare,
};
use deepdeck_net::holdings::Holdings;
use deepdeck_net::kinds::toughness_of;
use deepdeck_net::pynum::{first_max, pymax, round_to};
use deepdeck_net::stop::{Stop, catching, raise};
use deepdeck_net::zones::sorcery_window;
use deepdeck_net::{Ir, Map, Marking, MarkingKey, Set, Sym, ir, marking_key, sym};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// My moves a line may start with (the Engine's priority actions).
pub const PLAYS: [&str; 3] = ["cast", "land", "activate"];
/// Moves that may answer a line.
pub const ANSWERS: [&str; 2] = ["cast", "activate"];
/// When the opponent may answer a line of my turn.
pub const THEIRS: [&str; 2] = [ATTACK, MAIN];
/// When I may: to its attack, and in my own combat before the blocks and once they are declared.
pub const OWN: [&str; 3] = [ATTACK, DECLARED, BLOCKED];
/// The caps more time may raise (`ScenarioSearch::widen`), as `Choice::limits` names them.
pub const CAPS: [&str; 3] = ["answers", "lines", "attacks"];
/// The share of the time that listing the lines may take: the rest is for reading them.
pub const LISTING: f64 = 0.35;
/// Block declarations played out per combat in each pass before the full one (`WinShare::block_sets`).
pub const WIDTHS: [i64; 3] = [NATURAL, 8, 32];
/// A wider pass is begun when this many times the last one's time is left.
pub const WIDER: f64 = 3.0;
pub const HORIZON: &str = "my turn, then the opponent's next combat";

/// A move: its steps, the position after it.
pub type Move = (Vec<Step>, Marking);
/// A test on a line (`prefer`).
pub type Wanted<'a> = Option<&'a dyn Fn(&Line) -> bool>;

/// `try: work() except OutOfTime`: None when the time ran out; any other stop goes on.
pub fn in_time<T>(work: impl FnOnce() -> T) -> Option<T> {
    match catching(work) {
        Ok(out) => Some(out),
        Err(Stop::OutOfTime) => None,
        Err(other) => raise(other),
    }
}

fn or(label: Sym, other: &str) -> Sym {
    if label.is_empty() {
        other.into()
    } else {
        label
    }
}

/// One scenario of a line: `holds` is the probability that the opponent can make the answer, `probability`
/// the weight it got in the line's value.
#[derive(Clone, Debug)]
pub struct Scenario {
    pub order: i64,
    pub answer: Option<Sym>,
    pub holds: f64,
    pub value: f64,
    pub reading: Reading,
    pub probability: f64,
}

impl Scenario {
    pub fn new(order: i64, answer: Option<Sym>, holds: f64, value: f64, reading: Reading) -> Self {
        Self {
            order,
            answer,
            holds,
            value,
            reading,
            probability: 0.0,
        }
    }
    /// The one with no intervention, alone.
    pub fn alone(value: f64, reading: Reading) -> Self {
        Self {
            probability: 1.0,
            ..Self::new(1, None, 1.0, value, reading)
        }
    }
    pub fn to_dict(&self) -> Ir {
        let name = match self.order {
            1 => "no intervention",
            2 => "instant-speed answer",
            _ => "answer on their turn",
        };
        ir!({"scenario": self.order, "name": name, "answer": self.answer, "holds": round_to(self.holds, 4),
             "probability": round_to(self.probability, 4), "value": round_to(self.value, 4),
             "line": Ir::list(self.reading.line().into_iter().map(Ir::map))})
    }
}

/// A line of mine: its steps on the net, the position they reach, its expected value.
#[derive(Clone, Debug)]
pub struct Line {
    pub steps: Vec<Step>,
    pub position: Marking,
    pub label: Sym,
    pub value: f64,
    /// Won this turn, against every block and every answer known: proved, not only read so far.
    pub sure: bool,
    pub bounded: bool,
    /// Something the opponent may do was left out of its readings: a win they say is an estimate.
    pub unread: bool,
    /// The line stays in the step it started in, and that step's declaration was made already.
    pub settled: bool,
    /// My plays (casts, lands, activations) before the attack.
    pub plays: i64,
    /// Read under every scenario; off: `value` is the one with no intervention, an upper bound.
    pub weighed: bool,
    /// Read among the first: holding back and the widest attack of each position.
    pub early: bool,
    /// The share of the win I took by the end of it, with no intervention: what orders equal values.
    pub taken: f64,
    /// My creatures its plays cast that died at once with no toughness.
    pub spent: i64,
    /// The position its shares count from, when its own plays moved it or a card was drawn on the way.
    pub start: Option<Marking>,
    /// The draws made between its plays and its attack: (the position before, the step and the one after).
    pub walked: Vec<(Marking, (Step, Marking))>,
    pub scenarios: Vec<Scenario>,
}

impl Line {
    pub fn new(steps: Vec<Step>, position: Marking, label: Sym) -> Self {
        Self {
            steps,
            position,
            label,
            value: 0.0,
            sure: false,
            bounded: false,
            unread: false,
            settled: false,
            plays: 0,
            weighed: false,
            early: true,
            taken: 0.0,
            spent: 0,
            start: None,
            walked: vec![],
            scenarios: vec![],
        }
    }
    /// Read as a win this turn, but not proved to be one.
    pub fn unproved(&self) -> bool {
        self.weighed && !self.sure && self.value >= 1.0 - EPS
    }
    /// The line's reading with no intervention.
    pub fn base(&self) -> Option<&Reading> {
        self.scenarios
            .iter()
            .find(|s| s.order == 1)
            .map(|s| &s.reading)
    }
    pub fn to_dict(&self) -> Ir {
        ir!({"line": self.label, "value": round_to(self.value, 4), "sure": self.sure, "unproved": self.unproved(),
             "scenarios": Ir::list(self.scenarios.iter().map(Scenario::to_dict))})
    }
}

/// One answer of a side, at each window it may be made at.
#[derive(Clone, Debug)]
pub struct Group {
    pub label: Sym,
    pub holds: f64,
    pub answers: Vec<Answer>,
    pub hand: Option<Sym>,
    /// By move paid with cards of the hidden hand: the chance that they hold it and the cards that pay for it.
    pays: Map<Sym, f64>,
}

impl Group {
    /// What the group does at worst (`worst`, over the answers given), and how often. What is paid with hidden cards is there
    /// as often as they hold the card and those that pay for it; the rest of the time, the worst of the other ways is.
    pub fn at_worst<W>(
        &self,
        mut worst: impl FnMut(&[Answer]) -> Option<(Reading, W)>,
    ) -> Vec<(f64, Reading, W)> {
        let Some((reading, with)) = worst(&self.answers) else {
            return vec![];
        };
        let own = |e: &&Event| e.answer.as_ref().is_some_and(|a| a.label == self.label);
        let steps = reading.events.iter().filter(own).flat_map(|e| &e.steps);
        let paid = steps.filter_map(|s| self.pays.get(&s.transition)).next();
        let Some(paid) = paid.copied().filter(|paid| *paid < self.holds) else {
            return vec![(self.holds, reading, with)];
        };
        let mut found = vec![];
        if paid > 0.0 {
            found.push((paid, reading, with));
        }
        let mut others = self.answers.clone();
        for answer in &mut others {
            answer.transitions.retain(|t| !self.pays.contains_key(t));
        }
        others.retain(|answer| !answer.transitions.is_empty());
        if let Some((reading, with)) = worst(&others) {
            // (`expected` weighs it over the times the first one is not there)
            found.push(((self.holds - paid) / (1.0 - paid), reading, with));
        }
        found
    }
}

/// The last complete pass of a `choose` (or what a first one, cut, had read).
#[derive(Clone, Debug, Default)]
pub struct Done {
    pub reach: Map<Sym, i64>,
    pub read: Vec<Line>,
    pub passes: i64,
    pub deeper: bool,
}

/// A card in hand, or a permanent's ability, that a side may answer with: its moves' ids.
#[derive(Clone, Debug)]
pub struct Source {
    pub label: Sym,
    /// The place of the card in hand; None for an ability.
    pub hand: Option<Sym>,
    pub any: Vec<Sym>,
    /// The ones that do not need the sorcery window.
    pub instant: Vec<Sym>,
}

/// The lines weighed at one position, the best one first in `best`.
#[derive(Clone, Debug)]
pub struct Choice {
    pub player: Sym,
    pub lines: Vec<Line>,
    /// A copy of one of `lines`.
    pub best: Option<Line>,
    pub seconds: f64,
    pub readings: i64,
    /// The value of the position the shares count from, before anything is done.
    pub standing: f64,
    /// The settled position the lines start from.
    pub root: Marking,
    /// The block declarations per combat the lines were read against.
    pub width: i64,
    /// The clock left something out that more time would read (a wider pass included).
    pub cut: bool,
    /// What left something out: "clock", or a cap: "lines", "attacks", "answers", "blocks".
    pub limits: Set<&'static str>,
    pub passes: i64,
    /// What the pass that gave the lines was allowed: `width`, `moves`, `answers`, `lines`, `attacks`.
    pub reach: Map<Sym, i64>,
    /// A line made all the plays it may: with one play more there may be others.
    pub deeper: bool,
}

impl Choice {
    /// The clock left something out.
    pub fn out_of_time(&self) -> bool {
        self.limits.contains("clock")
    }
    /// A cap left something out.
    pub fn at_cap(&self) -> bool {
        self.limits.iter().any(|l| *l != "clock")
    }
    pub fn truncated(&self) -> bool {
        !self.limits.is_empty()
    }
    /// More time would read more: what the clock cut, or what `widen` adds.
    pub fn open(&self) -> bool {
        self.cut || self.deeper || CAPS.iter().any(|c| self.limits.contains(c))
    }
    pub fn rank(line: &Line) -> (f64, f64) {
        (round_to(line.value, 9), round_to(line.taken, 9))
    }
    /// The best line among the wanted ones; one whose value is only a bound counts when no wanted line was
    /// weighed.
    pub fn best_of(&self, wanted: &dyn Fn(&Line) -> bool) -> Option<Line> {
        let own: Vec<&Line> = self.lines.iter().filter(|l| wanted(l)).collect();
        let weighed: Vec<&Line> = own.iter().copied().filter(|l| l.weighed).collect();
        first_max(if weighed.is_empty() { own } else { weighed }, |l| {
            Self::rank(l)
        })
        .cloned()
    }
    /// What was weighed, as plain data.
    pub fn explain(&self, top: usize) -> Ir {
        let mut ranked: Vec<&Line> = self.lines.iter().collect();
        ranked.sort_by(|a, b| b.value.partial_cmp(&a.value).expect("a value"));
        let mut out = ir!({
            "model": MODEL, "horizon": HORIZON, "truncated": self.truncated(), "outOfTime": self.out_of_time(),
            "atCap": self.at_cap(), "passes": self.passes, "reach": Ir::map(self.reach.clone()),
            "ms": round_to(1000.0 * self.seconds, 2), "readings": self.readings, "width": self.width,
            "unproved": self.lines.iter().filter(|l| l.unproved()).count() as i64,
            "lines": Ir::list(ranked.iter().take(top).map(|l| {
                ir!({"line": l.label, "value": round_to(l.value, 4), "sure": l.sure, "unproved": l.unproved()})
            }))
        });
        if let Some(best) = &self.best {
            let events = best.base().map(|b| b.events.as_slice()).unwrap_or_default();
            let mine = std::iter::once(best.label).chain(
                events
                    .iter()
                    .filter(|e| e.side == self.player)
                    .map(|e| e.label),
            );
            let theirs = events
                .iter()
                .filter(|e| e.side != self.player)
                .map(|e| e.label);
            out = out.merged(&ir!({
                "move": best.label, "value": round_to(best.value, 4), "sure": best.sure, "unproved": best.unproved(),
                "gain": round_to(best.value - self.standing, 4), "bounded": best.bounded,
                "scenarios": Ir::list(best.scenarios.iter().map(Scenario::to_dict)),
                "myLine": Ir::list(mine), "theirLine": Ir::list(theirs)
            }));
        }
        out
    }
}

/// The caps and what was left out so far.
type Listed = (Vec<Line>, Vec<Group>, Vec<Group>);

/// My lines at a position, each weighed over the opponent's scenarios (`choose`).
pub struct ScenarioSearch {
    /// The windows my own answers are read at (`OWN`: my combat's too).
    pub own: RefCell<Vec<&'static str>>,
    /// The opponent's answers over the cap, the likeliest first.
    left_out: RefCell<Vec<Group>>,
    /// The opponent may answer a play as it is made (a line's plays resolve, whatever it holds).
    may_answer: Cell<bool>,
    pub e: Rc<WinShare>,
    /// Plays of mine a line may make before its attack.
    pub moves: Cell<i64>,
    pub max_lines: Cell<i64>,
    /// Attack declarations listed per position (holding back and attacking with everything always among them).
    pub max_attacks: Cell<i64>,
    /// Answers weighed per side, the likeliest first.
    pub max_answers: Cell<i64>,
    /// What my own plays cost me is not counted as damage the opponent dealt (`WinShare::invested`).
    pub investment: Cell<bool>,
    /// The position each listed line's plays reach, before its attack.
    played: RefCell<Vec<Marking>>,
    /// The moves of the positions one `choose` lists its lines from.
    moved: RefCell<Map<MarkingKey, Rc<Vec<Move>>>>,
    answer_sources: RefCell<Map<Sym, Rc<Vec<Source>>>>,
    /// When `choose` must be over.
    pub end: Cell<Option<f64>>,
    pub truncated: Cell<bool>,
    limits: RefCell<Set<&'static str>>,
    /// The clock stopped something (`Choice::cut`).
    cut: Cell<bool>,
}

impl ScenarioSearch {
    /// Python's defaults: `moves` 2, `max_lines` 64, `max_attacks` 32, `max_answers` 6, `investment` off.
    pub fn new(
        evaluator: Rc<WinShare>,
        moves: i64,
        max_lines: i64,
        max_attacks: i64,
        max_answers: i64,
        investment: bool,
    ) -> Self {
        Self {
            own: RefCell::new(OWN.to_vec()),
            left_out: RefCell::default(),
            may_answer: Cell::new(false),
            e: evaluator,
            moves: Cell::new(moves),
            max_lines: Cell::new(max_lines),
            max_attacks: Cell::new(max_attacks),
            max_answers: Cell::new(max_answers),
            investment: Cell::new(investment),
            played: RefCell::default(),
            moved: RefCell::default(),
            answer_sources: RefCell::default(),
            end: Cell::new(None),
            truncated: Cell::new(false),
            limits: RefCell::default(),
            cut: Cell::new(false),
        }
    }

    fn cap(&self, name: &str) -> &Cell<i64> {
        match name {
            "answers" => &self.max_answers,
            "lines" => &self.max_lines,
            _ => &self.max_attacks,
        }
    }

    fn stop_here(&self) {
        self.truncated.set(true);
        self.cut.set(true);
    }

    fn limit(&self, name: &'static str) {
        self.truncated.set(true);
        self.limits.borrow_mut().insert(name);
    }

    /// The best line at `marking` (the Python docstring says what each argument is). Python's defaults:
    /// no holdings, `settled` off, `moves` None, `replies` on, 1 second, no origin, no `prefer`, `lone` on,
    /// `early` off, `widen` off.
    #[expect(clippy::too_many_arguments)]
    pub fn choose(
        &self,
        marking: &Marking,
        holdings: Option<&Holdings>,
        settled: bool,
        moves: Option<i64>,
        replies: bool,
        max_seconds: f64,
        origin: Option<&Marking>,
        prefer: Wanted,
        lone: bool,
        early: bool,
        widen: bool,
    ) -> Choice {
        let e = &*self.e;
        let started = e.now();
        let before = e.readings.get();
        let deadline = started + max_seconds;
        self.end.set(Some(deadline));
        if let Some(potential) = &e.potential {
            *potential.tick.borrow_mut() = Some(e.tick());
        }
        e.deadline.set(Some(started + LISTING * max_seconds));
        self.truncated.set(false);
        let mut lines: Vec<Line> = vec![];
        let mut first: Vec<Line> = vec![];
        self.cut.set(false);
        self.limits.borrow_mut().clear();
        self.moved.borrow_mut().clear();
        let full = e.block_sets.get();
        let most = moves.unwrap_or(self.moves.get());
        let mut done = Done {
            reach: self.reach(most, full),
            ..Done::default()
        };
        let mut standing = 0.0;
        let mut root = marking.clone();
        let mut lonely = None;
        let out = catching(|| {
            root = e.net.settle(marking);
            let start = origin.unwrap_or(&root).clone();
            standing = e.standing(&start, None);
            if early && most > 0 && e.where_(&root).0 == Some(e.player) {
                e.deadline.set(Some(deadline));
                first = self.early(&root, settled, &start, prefer);
                let now = e.now();
                e.deadline.set(Some(now + LISTING * (deadline - now)));
            }
            let (found, theirs, mine) =
                self.listed(&root, &start, settled, most, replies, holdings);
            lines = found;
            e.deadline.set(Some(deadline));
            if lines.len() == 1 && !lone {
                lonely = Some(self.limited(&lines));
                return;
            }
            let listed = !self.cut.get();
            let mut took = 0.0;
            for wide in WIDTHS.into_iter().filter(|w| *w < full).chain([full]) {
                e.block_sets.set(wide);
                let began = e.now();
                let (out, finished) = self.pass(&lines, prefer, &start, &theirs, &mine);
                let bounded = out.iter().any(|l| l.bounded);
                let deeper = finished && self.is_deeper(&root, &out, most);
                if finished || done.read.is_empty() {
                    done.read = out;
                    done.reach = self.reach(most, wide);
                }
                if !finished {
                    self.cut.set(true);
                    break;
                }
                done.passes += i64::from(listed);
                done.deeper = deeper;
                let now = e.now();
                took = now - began;
                if !bounded {
                    break; // (nothing was left out)
                }
                if WIDER * took > deadline - now {
                    self.cut.set(wide < full);
                    break; // (a wider pass would not end in time)
                }
            }
            if widen && !self.cut.get() {
                e.block_sets.set(full);
                self.widen(&mut done, &root, most, took, prefer, &start, &|plays| {
                    self.listed(&root, &start, settled, plays, replies, holdings)
                });
            }
        });
        e.deadline.set(None);
        e.block_sets.set(full);
        match out {
            Ok(()) => {}
            Err(Stop::OutOfTime) => self.stop_here(),
            Err(other) => raise(other),
        }
        if let Some(limits) = lonely {
            let best = Some(lines[0].clone());
            return Choice {
                player: e.player,
                lines,
                best,
                seconds: e.now() - started,
                readings: 0,
                standing,
                root,
                width: 0,
                cut: self.cut.get(),
                limits,
                passes: 0,
                reach: done.reach,
                deeper: false,
            };
        }
        if done.read.len() < first.len() {
            // the clock stopped the pass before it was back where `early` was
            done.read = first;
            done.reach = self.reach(1, WIDTHS[0]);
        }
        let limits = self.limited(&done.read);
        let mut choice = Choice {
            player: e.player,
            lines: done.read,
            best: None,
            seconds: e.now() - started,
            readings: e.readings.get() - before,
            standing,
            root,
            width: done.reach[&Sym::new("width")],
            cut: self.cut.get(),
            limits,
            passes: done.passes,
            reach: done.reach,
            deeper: done.deeper,
        };
        if choice.lines.len() != 1 || lines.len() == 1 {
            choice.best = choice.best_of(&|_| true);
        }
        choice
    }

    /// The lines at `root`, the opponent's answers and mine, under the present caps.
    fn listed(
        &self,
        root: &Marking,
        start: &Marking,
        settled: bool,
        moves: i64,
        replies: bool,
        holdings: Option<&Holdings>,
    ) -> Listed {
        let e = &*self.e;
        let (mut theirs, mut mine) = (vec![], vec![]);
        self.left_out.borrow_mut().clear();
        self.may_answer.set(self.may_answer(root, holdings));
        let mut lines;
        if e.where_(root).0 == Some(e.player) {
            lines = self.my_lines(root, settled, moves);
            theirs = self.answers(e.opponent, root, holdings, &THEIRS);
            let mut own = self.own.borrow().clone();
            // (what I would do in this very step is a line of its own: the one that passes gives it up)
            let index = e.where_(root).1;
            let attacks = index >= ATTACKS && WinShare::attacks_now(root, e.player);
            own.retain(|w| match *w {
                DECLARED => !attacks,
                BLOCKED => index <= ATTACKS,
                _ => true,
            });
            mine = self.answers(e.player, root, None, &own);
        } else {
            lines = if replies {
                self.replies(root, settled)
            } else {
                vec![Line {
                    settled,
                    ..Line::new(vec![], root.clone(), "pass".into())
                }]
            };
            *self.played.borrow_mut() = lines.iter().map(|l| l.position.clone()).collect();
            if e.where_(root).1 <= ATTACKS && !WinShare::attacks_now(root, e.opponent) {
                // a card kept now may still answer their attack
                mine = self.answers(e.player, root, None, &[ATTACK]);
            }
        }
        self.invest(&mut lines, start, root);
        (lines, theirs, mine)
    }

    /// Read all of it again with more allowed, one step at a time while there is time: twice the answers while
    /// some are left out, then twice the lines and the attacks, then one play more a line.
    #[expect(clippy::too_many_arguments)]
    fn widen(
        &self,
        done: &mut Done,
        root: &Marking,
        moves: i64,
        took: f64,
        prefer: Wanted,
        start: &Marking,
        listed: &dyn Fn(i64) -> Listed,
    ) {
        let e = &*self.e;
        let end = self.end.get().expect("a choice that has its end");
        let caps = CAPS.map(|name| self.cap(name).get());
        let (mut plays, mut took) = (moves, took);
        let mut limits = self.limits.borrow().clone();
        let out = catching(|| {
            loop {
                let raised: Vec<&str> = if limits.contains("answers") {
                    vec!["answers"]
                } else {
                    ["lines", "attacks"]
                        .into_iter()
                        .filter(|name| limits.contains(name))
                        .collect()
                };
                if raised.is_empty() && (plays > moves || !done.deeper) {
                    return; // (nothing is left out that this may add)
                }
                let began = e.now();
                if WIDER * took > end - began {
                    self.cut.set(true);
                    return;
                }
                for name in &raised {
                    let cap = self.cap(name);
                    cap.set((2 * cap.get()).max(1));
                }
                if raised.is_empty() {
                    plays += 1;
                }
                self.truncated.set(false);
                self.limits.borrow_mut().clear();
                let (lines, theirs, mine) = listed(plays);
                if self.cut.get() {
                    return;
                }
                let (read, finished) = self.pass(&lines, prefer, start, &theirs, &mine);
                if !finished {
                    self.cut.set(true);
                    return;
                }
                limits = self.limits.borrow().clone();
                took = e.now() - began;
                done.deeper = self.is_deeper(root, &read, plays);
                done.read = read;
                done.reach = self.reach(plays, e.block_sets.get());
                done.passes += 1;
            }
        });
        *self.limits.borrow_mut() = limits;
        for (name, cap) in CAPS.iter().zip(caps) {
            self.cap(name).set(cap);
        }
        match out {
            Ok(()) => {}
            Err(Stop::OutOfTime) => self.cut.set(true),
            Err(other) => raise(other),
        }
    }

    fn reach(&self, moves: i64, width: i64) -> Map<Sym, i64> {
        [("width", width), ("moves", moves)]
            .into_iter()
            .chain(CAPS.map(|name| (name, self.cap(name).get())))
            .map(|(k, v)| (Sym::new(k), v))
            .collect()
    }

    /// Whether a line of my turn made all the plays it may (`_deeper`).
    fn is_deeper(&self, root: &Marking, lines: &[Line], moves: i64) -> bool {
        self.e.where_(root).0 == Some(self.e.player)
            && 0 < moves
            && moves <= lines.iter().map(|l| l.plays).max().unwrap_or(0)
    }

    fn limited(&self, lines: &[Line]) -> Set<&'static str> {
        let mut out = self.limits.borrow().clone();
        if self.cut.get() {
            out.insert("clock");
        }
        if lines.iter().any(|l| l.bounded) {
            out.insert("blocks");
        }
        out
    }

    /// Set the position each line's shares count from: `start`, moved by what its plays cost me and by the cards
    /// drawn before its attack.
    fn invest(&self, lines: &mut [Line], start: &Marking, root: &Marking) {
        let played = self.played.borrow().clone();
        assert_eq!(
            lines.len(),
            played.len(),
            "each line has the position its plays reach"
        );
        for (line, played) in lines.iter_mut().zip(&played) {
            if self.investment.get() {
                line.start = Some(self.e.invested(start, root, played));
            }
            for (before, stepped) in &line.walked {
                line.start = Some(self.e.rebased(
                    line.start.as_ref().unwrap_or(start),
                    before,
                    (&stepped.0, &stepped.1),
                ));
            }
        }
    }

    /// The lines that say most, read with no intervention at the narrowest width before the others are listed.
    fn early(&self, root: &Marking, settled: bool, start: &Marking, prefer: Wanted) -> Vec<Line> {
        let e = &*self.e;
        let (full, truncated, cut) = (e.block_sets.get(), self.truncated.get(), self.cut.get());
        let mut read: Vec<Line> = vec![];
        e.block_sets.set(full.min(WIDTHS[0]));
        let out = catching(|| {
            let mut lines = self.my_lines(root, settled, 1);
            self.invest(&mut lines, start, root);
            let simple: Vec<Line> = lines.into_iter().filter(|l| l.early).collect();
            let wanted: Vec<usize> = (0..simple.len())
                .filter(|i| prefer.is_some_and(|p| p(&simple[*i])))
                .take(2)
                .collect();
            // (`line not in wanted` compares the fields in Python: two lines of one list are never alike)
            let rest: Vec<usize> = (0..simple.len())
                .filter(|i| simple[*i].plays == 0 && !wanted.contains(i))
                .collect();
            for i in wanted.into_iter().chain(rest) {
                let mut line = simple[i].clone();
                self.read_alone(&mut line, start, &[]);
                read.push(line);
            }
        });
        e.block_sets.set(full);
        self.truncated.set(truncated);
        self.cut.set(cut);
        match out {
            Ok(()) | Err(Stop::OutOfTime) => read,
            Err(other) => raise(other),
        }
    }

    /// The lines read at the evaluator's present width, in the order they were listed, and whether all of it was
    /// done in time.
    fn pass(
        &self,
        lines: &[Line],
        prefer: Wanted,
        root: &Marking,
        theirs: &[Group],
        mine: &[Group],
    ) -> (Vec<Line>, bool) {
        let mut fresh: Vec<Line> = lines
            .iter()
            .map(|l| Line {
                scenarios: vec![],
                weighed: false,
                bounded: false,
                unread: false,
                ..l.clone()
            })
            .collect();
        let wanted: Vec<bool> = fresh.iter().map(|l| prefer.is_some_and(|p| p(l))).collect();
        let mut read: Set<usize> = Set::default();
        let finished = in_time(|| {
            for i in Self::order(&fresh, &wanted) {
                self.read_alone(&mut fresh[i], root, mine);
                read.insert(i);
            }
            let own: Vec<usize> = (0..fresh.len()).filter(|i| wanted[*i]).collect();
            self.weigh_best(&mut fresh, &own, root, theirs, mine);
            let all: Vec<usize> = (0..fresh.len()).collect();
            self.weigh_best(&mut fresh, &all, root, theirs, mine);
        })
        .is_some();
        if !finished {
            Self::level(&mut fresh, &wanted);
        }
        (
            fresh
                .into_iter()
                .enumerate()
                .filter(|(i, _)| read.contains(i))
                .map(|(_, l)| l)
                .collect(),
            finished,
        )
    }

    /// The places of `lines` in the order to read them.
    fn order(lines: &[Line], wanted: &[bool]) -> Vec<usize> {
        let early: Vec<usize> = (0..lines.len()).filter(|i| lines[*i].early).collect();
        let mut first: Vec<usize> = early
            .iter()
            .copied()
            .filter(|i| wanted[*i] && lines[*i].plays <= 1)
            .take(2)
            .collect();
        let more: Vec<usize> = early
            .into_iter()
            .filter(|i| lines[*i].plays == 0 && !first.contains(i))
            .collect();
        first.extend(more);
        let mut rest: Vec<usize> = (0..lines.len()).filter(|i| !first.contains(i)).collect();
        rest.sort_by_key(|i| (!wanted[*i], !lines[*i].early));
        first.extend(rest);
        first
    }

    /// After the clock stopped the weighing: unless a line and a rival of it were both weighed, every line goes back
    /// to its value with no intervention.
    fn level(lines: &mut [Line], wanted: &[bool]) {
        let done: Vec<bool> = lines
            .iter()
            .zip(wanted)
            .filter(|(l, _)| l.weighed)
            .map(|(_, own)| *own)
            .collect();
        if done.len() > 1 && (done.iter().any(|own| *own != done[0]) || !wanted.contains(&true)) {
            return;
        }
        for line in lines {
            if let Some(base) = line.base().filter(|_| line.weighed).cloned() {
                (line.value, line.sure, line.weighed) = (base.value, false, false);
                line.scenarios = vec![Scenario::alone(base.value, base)];
            }
        }
    }

    /// Read the scenarios of the lines `group`, the highest value with no intervention first, until no line left can
    /// be better than the best one weighed.
    fn weigh_best(
        &self,
        lines: &mut [Line],
        group: &[usize],
        root: &Marking,
        theirs: &[Group],
        mine: &[Group],
    ) {
        let mut best: Option<(f64, f64)> = None;
        for i in group.iter().filter(|i| lines[**i].weighed) {
            let rank = Choice::rank(&lines[*i]);
            if best.is_none_or(|b| rank > b) {
                best = Some(rank);
            }
        }
        let mut left: Vec<usize> = group
            .iter()
            .copied()
            .filter(|i| !lines[*i].weighed)
            .collect();
        left.sort_by(|a, b| {
            Choice::rank(&lines[*b])
                .partial_cmp(&Choice::rank(&lines[*a]))
                .expect("a value")
        });
        for i in left {
            if best.is_some_and(|b| Choice::rank(&lines[i]) <= b) {
                break;
            }
            self.weigh(&mut lines[i], root, theirs, mine);
            let rank = Choice::rank(&lines[i]);
            if best.is_none_or(|b| rank > b) {
                best = Some(rank);
            }
        }
        // won for sure by a line that plays nothing yet: a line that plays now may win as surely, and leaves them less time
        let won = |line: &Line| line.weighed && line.sure || line.unproved();
        if !group.iter().any(|i| won(&lines[*i]))
            || group.iter().any(|i| won(&lines[*i]) && lines[*i].plays > 0)
        {
            return;
        }
        for i in group {
            let line = &lines[*i];
            if line.weighed || line.plays == 0 || line.value < 1.0 - EPS {
                continue;
            }
            if self.e.late() {
                self.stop_here();
                return;
            }
            self.weigh(&mut lines[*i], root, theirs, mine);
            if won(&lines[*i]) {
                return;
            }
        }
    }

    // -- my lines

    fn my_lines(&self, root: &Marking, settled: bool, moves: i64) -> Vec<Line> {
        let e = &*self.e;
        let net = &e.net;
        let mover = &e.s.all_my_moves;
        *mover.tick.borrow_mut() = Some(e.tick());
        // the steps, the position, what they spent, the plays
        let mut positions: Vec<(Vec<Step>, Marking, i64, i64)> = vec![(vec![], root.clone(), 0, 0)];
        let mut seen: Set<MarkingKey> = Set::from_iter([marking_key(root)]);
        let mut frontier = 0..1;
        for depth in 1..=moves {
            let mut reached: Vec<(Vec<Step>, Marking, i64, i64)> = vec![];
            for (steps, marking, spent, _) in &positions[frontier.clone()] {
                if e.result(marking, e.player).is_some() {
                    continue;
                }
                if e.late() {
                    self.stop_here();
                    break;
                }
                let here = marking_key(marking);
                let known = self.moved.borrow().get(&here).cloned();
                let found = match known {
                    Some(found) => found,
                    None => {
                        let Some(found) =
                            in_time(|| mover.moves(marking, None, true, None, true, true))
                        else {
                            self.stop_here();
                            break;
                        };
                        let found = Rc::new(found);
                        self.moved.borrow_mut().insert(here, found.clone());
                        found
                    }
                };
                for (move_, child) in found.iter() {
                    let last = move_id(net, move_);
                    if !PLAYS.contains(&net.transitions.need(last).kind.as_str())
                        || net.aimless.contains(&last)
                    {
                        continue;
                    }
                    // the opponent passes: it resolves
                    let resolved =
                        (!net.waiting(child).is_empty()).then(|| net.resolve_held(child));
                    let child = resolved.as_ref().unwrap_or(child);
                    if seen.insert(marking_key(child)) {
                        let whole = steps.iter().chain(move_).cloned().collect();
                        reached.push((
                            whole,
                            child.clone(),
                            spent + self.spent(marking, move_, child),
                            depth,
                        ));
                    }
                }
            }
            frontier = positions.len()..positions.len() + reached.len();
            positions.extend(reached);
        }
        let mut lines: Vec<Line> = vec![];
        let mut played: Vec<Marking> = vec![];
        self.played.borrow_mut().clear();
        let listing = e.deadline.replace(self.end.get()); // (the root's own lines have all the time there is)
        let whole = in_time(|| {
            for (steps, marking, spent, plays) in &positions {
                if lines.len() as i64 >= self.max_lines.get() {
                    self.limit("lines");
                    break;
                }
                let mut found = self.attack_lines(steps, marking, settled, *plays);
                for line in &mut found {
                    line.spent = *spent;
                }
                lines.extend(found);
                played.resize(lines.len(), marking.clone());
                e.deadline.set(listing);
            }
        });
        if whole.is_none() {
            self.stop_here();
        }
        *self.played.borrow_mut() = played;
        lines
    }

    /// The creatures of mine `move_` cast that are not in play `after` it because they had no toughness there.
    fn spent(&self, before: &Marking, move_: &[Step], after: &Marking) -> i64 {
        let e = &*self.e;
        let Some(potential) = e.potential.as_ref().filter(|p| !(p.card_lost() <= 0.0)) else {
            return 0;
        };
        let mut out = 0;
        for step in move_ {
            let t = e.net.transitions.need(step.transition);
            let Some(card) = t.card.filter(|_| t.is("cast") && t.side == Some(e.player)) else {
                continue;
            };
            let Some(info) = e.net.kinds.get(&(e.player, card)) else {
                continue;
            };
            let [was, now] = [before, after].map(|m| {
                potential
                    .in_play(m, e.player)
                    .iter()
                    .filter(|(kind, _)| potential.card(e.player, **kind) == card)
                    .map(|(_, n)| *n)
                    .sum::<i64>()
            });
            let mut grown = 0.0;
            if let Some(toughness) = toughness_of(e.player, card, info).as_lin() {
                for term in &toughness.terms {
                    grown += term.coef * after.at(term.place);
                }
            }
            out += i64::from(now <= was && info.toughness + grown <= 0.0);
        }
        out
    }

    /// The lines that go on from one position of my turn: one per attack declaration while that step is ahead, else
    /// the position as it is.
    fn attack_lines(
        &self,
        steps: &[Step],
        marking: &Marking,
        settled: bool,
        plays: i64,
    ) -> Vec<Line> {
        let e = &*self.e;
        let net = &e.net;
        let me = Some(e.player);
        let (mut owner, mut index) = e.where_(marking);
        let mut passes: Vec<Step> = vec![];
        let mut walked = vec![];
        let mut current = marking.clone();
        while owner == me && index < ATTACKS && e.result(&current, e.player).is_none() {
            let Some(stepped) = e.advance(&current) else {
                break;
            };
            passes.push(stepped.0.clone());
            if net.transitions.need(stepped.0.transition).is("draw") {
                walked.push((current, stepped.clone()));
            }
            current = stepped.1;
            (owner, index) = e.where_(&current);
        }
        if owner == me && index == ATTACKS && (!passes.is_empty() || !settled) {
            let attacks = self.attacks(&current);
            let widest = attacks
                .iter()
                .map(|(attack, _)| attack.len())
                .max()
                .unwrap_or(0);
            return attacks
                .into_iter()
                .enumerate()
                .map(|(i, (attack, declared))| {
                    let early = i == 0 || attack.len() == widest;
                    let whole: Vec<Step> =
                        steps.iter().chain(&passes).cloned().chain(attack).collect();
                    let label = or(e.label(&whole), "no attack");
                    Line {
                        plays,
                        early,
                        walked: walked.clone(),
                        ..Line::new(whole, declared, label)
                    }
                })
                .collect();
        }
        if owner == me && index == ATTACKS {
            // the attack is declared already: the line goes on from it
            if let Some(passing) = net
                .transitions
                .get(sym!("pass:{}:declareAttackers", e.player))
                && let Some(after) = net.try_fire(&current, &passing)
            {
                passes.push(Step::new(passing.id));
                current = net.settle(&after);
            }
        }
        let settled = settled && passes.is_empty();
        let whole: Vec<Step> = steps.iter().cloned().chain(passes).collect();
        let label = or(e.label(&whole), "pass");
        vec![Line {
            settled,
            plays,
            walked,
            ..Line::new(whole, current, label)
        }]
    }

    /// Every attack declaration the net allows at my declare-attackers step, each followed by the pass that ends the
    /// declaration; holding back first.
    fn attacks(&self, marking: &Marking) -> Vec<Move> {
        let e = &*self.e;
        let seat = e.seat(e.player);
        let attacks = seat.attack_moves();
        let mut out: Vec<Move> = vec![];
        let mut seen: Set<MarkingKey> = Set::default();
        struct Walk<'a> {
            s: &'a ScenarioSearch,
            seat: &'a Seat,
            attacks: Vec<std::sync::Arc<deepdeck_net::Transition>>,
            out: &'a mut Vec<Move>,
            seen: &'a mut Set<MarkingKey>,
        }
        impl Walk<'_> {
            fn offer(&mut self, steps: &[Step], current: &Marking) {
                self.s.e.check();
                // (none: an attack requirement unmet, not a legal declaration)
                let Some((more, declared)) = self.seat.declared_attack(current) else {
                    return;
                };
                if self.seen.insert(marking_key(&declared)) {
                    self.out.push((joined(steps, &more), declared));
                }
            }
            fn walk(&mut self, current: &Marking, first: usize, steps: &[Step]) {
                if self.out.len() as i64 >= self.s.max_attacks.get() {
                    self.s.limit("attacks");
                    return;
                }
                self.offer(steps, current);
                for j in first..self.attacks.len() {
                    let t = self.attacks[j].clone();
                    if let Some(after) = self.s.e.net.try_fire(current, &t) {
                        let more: Vec<Step> =
                            steps.iter().cloned().chain([Step::new(t.id)]).collect();
                        self.walk(&after, j, &more);
                    }
                }
            }
        }
        Walk {
            s: self,
            seat: &seat,
            attacks: attacks.to_vec(),
            out: &mut out,
            seen: &mut seen,
        }
        .walk(marking, 0, &[]);
        if self.truncated.get()
            && let Some(everything) = e.seat(e.player).all_out_attack(marking)
            && !seen.contains(&marking_key(&everything.1))
        {
            out.push(everything);
        }
        out
    }

    /// On the opponent's turn: the pass, and each move of mine the net allows here.
    fn replies(&self, root: &Marking, settled: bool) -> Vec<Line> {
        let e = &*self.e;
        let mut lines = vec![Line {
            settled,
            ..Line::new(vec![], root.clone(), "pass".into())
        }];
        let mut seen: Set<MarkingKey> = Set::from_iter([marking_key(root)]);
        let mover = e.replies(e.player);
        let choices: Vec<_> = mover
            .choices
            .iter()
            .filter(|t| ANSWERS.contains(&t.kind.as_str()) && !e.net.aimless.contains(&t.id))
            .cloned()
            .collect();
        for (move_, child) in mover.moves(root, Some(&choices), false, None, false, true) {
            let child = if e.net.waiting(&child).is_empty() {
                child
            } else {
                e.net.resolve_held(&child)
            };
            let key = marking_key(&child);
            if seen.contains(&key) {
                continue;
            }
            if lines.len() as i64 >= self.max_lines.get() {
                self.limit("lines");
                break;
            }
            seen.insert(key);
            let (label, spent) = (
                or(e.label(&move_), "pass"),
                self.spent(root, &move_, &child),
            );
            lines.push(Line {
                settled,
                plays: 1,
                spent,
                ..Line::new(move_, child, label)
            });
        }
        lines
    }

    // -- the answers a side may make

    /// Whether the opponent has, or may hold, something to answer a play with.
    fn may_answer(&self, root: &Marking, holdings: Option<&Holdings>) -> bool {
        let e = &*self.e;
        let sources = self.sources(e.opponent);
        let ready = || sources.iter().filter(|source| !source.instant.is_empty());
        let held = |source: &Source| {
            source.hand.is_some_and(|hand| {
                root.at(hand) >= 1.0 || holdings.is_some_and(|h| h.p_holds(source.label) > 0.0)
            })
        };
        let able = |source: &Source| {
            source.hand.is_none() && {
                let answer = Answer {
                    side: e.opponent,
                    window: ATTACK.into(),
                    transitions: source.instant.clone(),
                    label: source.label,
                    hidden: None,
                };
                !e.ways(&answer, root).is_empty()
            }
        };
        ready().any(held) || ready().any(able)
    }

    /// `side`'s answers, one per card (or per ability's source), at the windows given.
    pub fn answers(
        &self,
        side: Sym,
        root: &Marking,
        holdings: Option<&Holdings>,
        windows: &[&'static str],
    ) -> Vec<Group> {
        let mut groups: Vec<Group> = vec![];
        for source in self.sources(side).iter() {
            let (mut holds, mut hidden) = (1.0, None);
            if let Some(hand) = source.hand.filter(|hand| root.at(*hand) < 1.0) {
                // not shown in hand: a card it may hold
                let Some(holdings) = holdings.filter(|_| side == self.e.opponent) else {
                    continue;
                };
                (holds, hidden) = (holdings.p_holds(source.label), Some(hand));
                if holds <= 0.0 {
                    continue;
                }
            }
            let mut pays = Map::default();
            if let Some(holdings) = holdings.filter(|_| side == self.e.opponent) {
                for id in &source.any {
                    let t = self.e.net.transitions.need(*id);
                    let Some(n) = t.told("unseen").num() else {
                        continue;
                    };
                    let fits = t.told("fits").items().iter();
                    let fits: Vec<Sym> = fits.filter_map(Ir::sym).collect();
                    let card = hidden.map(|_| source.label);
                    pays.insert(*id, holdings.p_pays(card, &fits, n as i64));
                }
            }
            let mut answers = vec![];
            for window in windows {
                // a move of a permanent is weighed at the first window only
                let ids: &[Sym] = if *window != MAIN {
                    &source.instant
                } else if source.hand.is_some() {
                    &source.any
                } else {
                    &[]
                };
                if !ids.is_empty() {
                    answers.push(Answer {
                        side,
                        window: Sym::new(window),
                        transitions: ids.to_vec(),
                        label: source.label,
                        hidden,
                    });
                }
            }
            if !answers.is_empty() {
                groups.push(Group {
                    label: source.label,
                    holds,
                    answers,
                    hand: source.hand,
                    pays,
                });
            }
        }
        groups.sort_by(|a, b| {
            b.holds
                .partial_cmp(&a.holds)
                .expect("a chance")
                .then(a.label.cmp(&b.label))
        });
        let most = self.max_answers.get();
        if groups.len() as i64 > most {
            self.limit("answers");
        }
        let more = groups.split_off(groups.len().min(most as usize));
        if side == self.e.opponent {
            *self.left_out.borrow_mut() = more;
        }
        groups
    }

    /// What `side` may answer with, whatever the position: the net's moves gone through once.
    pub fn sources(&self, side: Sym) -> Rc<Vec<Source>> {
        if let Some(known) = self.answer_sources.borrow().get(&side) {
            return known.clone();
        }
        let e = &*self.e;
        let sorcery = sorcery_window(&side);
        let mut found: Map<(Sym, bool), Source> = Map::default();
        for t in &e.replies(side).choices {
            if !ANSWERS.contains(&t.kind.as_str()) || e.net.aimless.contains(&t.id) {
                continue;
            }
            let card = t.card.filter(|c| !c.is_empty());
            let hand = card.map(|c| sym!("hand:{side}:{c}"));
            let from_hand = hand.is_some_and(|hand| t.takes(hand));
            let source = found
                .entry((card.unwrap_or(t.id), from_hand))
                .or_insert_with(|| Source {
                    label: card.unwrap_or(if t.label.is_empty() { t.id } else { t.label }),
                    hand: hand.filter(|_| from_hand),
                    any: vec![],
                    instant: vec![],
                });
            source.any.push(t.id);
            if !t
                .inputs
                .iter()
                .chain(&t.reads)
                .any(|(place, _)| *place == sorcery)
            {
                source.instant.push(t.id);
            }
        }
        let found: Rc<Vec<Source>> = Rc::new(found.into_values().collect());
        self.answer_sources.borrow_mut().insert(side, found.clone());
        found
    }

    // -- probability x value

    /// The line under `script`, with my best known answer to their attack (or none).
    fn read(&self, line: &mut Line, root: &Marking, script: &[Answer], mine: &[Group]) -> Reading {
        let e = &*self.e;
        let root = line.start.as_ref().unwrap_or(root);
        let mut reading = e.read(&line.position, Some(root), script, line.settled);
        for group in mine {
            if group.hand.is_some_and(|hand| line.position.at(hand) < 1.0) {
                continue; // the line spent the card
            }
            for answer in &group.answers {
                let whole: Vec<Answer> = script.iter().chain([answer]).cloned().collect();
                let tried = e.read(&line.position, Some(root), &whole, line.settled);
                // (not used against an attack: they attack no more because of it, and gain no more by attacking)
                let counts = tried.used(answer) || answer.window == *ATTACK;
                if counts && tried.value > reading.value + EPS {
                    reading = tried;
                }
            }
        }
        line.bounded = line.bounded || reading.bounded;
        line.unread = line.unread || reading.unread;
        if line.spent != 0
            && let Some(potential) = &e.potential
            && reading.value.abs() <= OPEN + EPS
        {
            // (a game that is over is worth the same whatever was spent)
            reading.value = pymax(
                -1.0,
                reading.value - line.spent as f64 * potential.card_lost(),
            );
        }
        reading
    }

    /// The line with no intervention: an upper bound of its value.
    pub fn read_alone(&self, line: &mut Line, root: &Marking, mine: &[Group]) {
        let base = self.read(line, root, &[], mine);
        line.value = base.value;
        line.taken = base.taken;
        line.sure = false;
        line.scenarios = vec![Scenario::alone(base.value, base)];
    }

    pub fn weigh(&self, line: &mut Line, root: &Marking, theirs: &[Group], mine: &[Group]) {
        let base = line.base().expect("read alone first").clone();
        line.unread |= line.plays > 0 && self.may_answer.get();
        let mut scenarios = vec![Scenario::new(1, None, 1.0, base.value, base)];
        self.against(line, &mut scenarios, root, theirs, mine);
        Self::expected(line, scenarios.clone());
        let more = self.left_out.borrow().clone();
        if line.sure && !more.is_empty() {
            // won against the answers a line is weighed over: sure once the others are read too (should the clock stop
            // this, an estimate)
            line.sure = false;
            self.against(line, &mut scenarios, root, &more, mine);
            Self::expected(line, scenarios);
        }
    }

    /// Whether the opponent has answers over the cap.
    pub fn answers_left_out(&self) -> bool {
        !self.left_out.borrow().is_empty()
    }

    /// The line's scenarios against each answer of `theirs`.
    fn against(
        &self,
        line: &mut Line,
        scenarios: &mut Vec<Scenario>,
        root: &Marking,
        theirs: &[Group],
        mine: &[Group],
    ) {
        let e = &*self.e;
        for group in theirs {
            let found = group.at_worst(|answers| {
                let mut worst: Option<(Reading, i64)> = None;
                for answer in answers {
                    if answer.window == ATTACK && e.ways(answer, &line.position).is_empty() {
                        continue; // not legal at that window, or its mana does not pay for it
                    }
                    let reading = self.read(line, root, std::slice::from_ref(answer), mine);
                    if reading.used(answer)
                        && worst
                            .as_ref()
                            .is_none_or(|(held, _)| reading.value < held.value - EPS)
                    {
                        worst = Some((reading, if answer.window == ATTACK { 2 } else { 3 }));
                    }
                }
                worst
            });
            for (holds, reading, order) in found {
                let label = Some(group.label);
                scenarios.push(Scenario::new(order, label, holds, reading.value, reading));
            }
        }
    }

    /// The line's value over `scenarios`, the one with no intervention among them: worst for me first, each answer
    /// weighs P(they hold it and none of the worse ones); what they surely have ends the sum.
    pub fn expected(line: &mut Line, mut scenarios: Vec<Scenario>) {
        let (mut left, mut total) = (1.0, 0.0);
        let mut order: Vec<usize> = (0..scenarios.len()).collect();
        order.sort_by(|a, b| {
            scenarios[*a]
                .value
                .partial_cmp(&scenarios[*b].value)
                .expect("a value")
        });
        for i in order {
            let scenario = &mut scenarios[i];
            scenario.probability = left * scenario.holds;
            total += scenario.probability * scenario.value;
            left *= 1.0 - scenario.holds;
        }
        line.value = total + 0.0;
        // (a win that comes later is not proved: the turn between is read in part)
        line.sure = !line.unread && scenarios.iter().all(|s| s.value >= 1.0 - EPS);
        line.weighed = true;
        scenarios.sort_by_key(|s| s.order);
        line.scenarios = scenarios;
    }
}
