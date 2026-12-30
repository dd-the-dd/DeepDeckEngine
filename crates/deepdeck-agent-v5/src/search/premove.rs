//! Port of `premove.py`: a chosen line as a plan, what I do at each of my decisions and the position each expects.

use crate::search::comparator::{Divergence, View, compare, favourable, view};
use crate::search::scenarios::{Line, PLAYS};
use crate::search::step::Step;
use crate::search::win_share::{ATTACK, ATTACKS, BLOCKED, DECLARED, Event, MAIN, WinShare};
use deepdeck_net::zones::STEPS;
use deepdeck_net::{Live, Marking, Set, Sym, sym};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

pub const PLAY: &str = "play";
pub const PASS: &str = "pass";
pub const ATTACKING: &str = "attack";
pub const BLOCKING: &str = "block";
pub const END: &str = "end";
/// `STEPS.index("declareBlockers")`, `STEPS.index("main2")`
const BLOCKS: &str = "declareBlockers";
const SECOND_MAIN: &str = "main2";
pub const MAX_POINTS: usize = 6 * STEPS.len();

/// `DECISIONS`: the points each kind of Engine decision may be at.
pub fn decisions(kind: &str) -> &'static [&'static str] {
    match kind {
        "priority" => &[PLAY, PASS, END],
        "attackers" => &[ATTACKING],
        "blockers" => &[BLOCKING],
        _ => &[],
    }
}

/// `premove.py:37`: one of my decisions on the plan, the position it expects and the steps I answer with.
#[derive(Clone, Debug)]
pub struct Point {
    pub kind: &'static str,
    pub marking: Marking,
    pub steps: Vec<Step>,
}

/// The steps left once the one at `at` is done one time.
pub fn once_less(steps: &[Step], at: usize) -> Vec<Step> {
    let mut left = steps.to_vec();
    left[at].times -= 1;
    if left[at].times < 1 {
        left.remove(at);
    }
    left
}

/// `premove.py:46`: a line to play without searching.
pub struct Plan {
    pub net: Rc<Live>,
    /// The stable position its values count from.
    pub origin: Marking,
    pub label: Sym,
    pub value: f64,
    pub points: RefCell<Vec<Rc<Point>>>,
    /// The net's and the Engine's view of the position it starts from.
    pub baseline: (View, View),
    /// The first point not played yet.
    pub index: Cell<usize>,
    /// The policy's moves this plan was already preferred to, in the position it is in now.
    pub refused: RefCell<Set<Sym>>,
}

impl Plan {
    /// The next point of the plan that is this decision, None when the position is not one the plan expects.
    pub fn find(&self, kind: &str, observed: &View, skip: &[Sym]) -> Option<Rc<Point>> {
        let points = self.points.borrow();
        for (i, point) in points.iter().enumerate().skip(self.index.get()) {
            if decisions(kind).contains(&point.kind) && self.off(point, observed, skip).is_empty() {
                self.index.set(i);
                return Some(point.clone());
            }
        }
        None
    }

    /// The point found last is done, or only the mana move `floated` its steps begin with: the rest of them is then still to do,
    /// with that mana there.
    pub fn played(&self, floated: Option<Sym>) {
        let held = self.points.borrow().get(self.index.get()).cloned();
        if let Some(point) = held.filter(|p| p.kind == PLAY) {
            self.refused.borrow_mut().clear();
            let at = floated.and_then(|made| point.steps.iter().position(|s| s.transition == made));
            if let Some(at) = at {
                let made = self.net.transitions.need(point.steps[at].transition);
                if self.net.enabled(&point.marking, &made) {
                    let marking = self.net.settle(&self.net.fire(&point.marking, &made));
                    self.points.borrow_mut()[self.index.get()] = Rc::new(Point {
                        kind: PLAY,
                        marking,
                        steps: once_less(&point.steps, at),
                    });
                    return;
                }
            }
        }
        self.index.set(self.index.get() + 1);
    }

    /// What differs from the point; more mana left than planned (another land tapped) does not.
    pub fn off(&self, point: &Point, observed: &View, skip: &[Sym]) -> Vec<Divergence> {
        compare(
            &view(&self.net, &point.marking),
            observed,
            Some((&self.baseline.0, &self.baseline.1)),
            skip,
        )
        .into_iter()
        .filter(|d| !(d.quantity.starts_with("manaLeft:me") && favourable(d, "me")))
        .collect()
    }

    /// Why no point fits, from the closest one left.
    pub fn surprise(&self, kind: &str, observed: &View, skip: &[Sym]) -> &'static str {
        let mut off: Option<Vec<Divergence>> = None;
        for point in self
            .points
            .borrow()
            .iter()
            .skip(self.index.get())
            .filter(|p| decisions(kind).contains(&p.kind))
        {
            let found = self.off(point, observed, skip);
            if off.as_ref().is_none_or(|o| found.len() < o.len()) {
                off = Some(found);
            }
        }
        let Some(off) = off else { return "ended" };
        let names: Vec<Vec<&str>> = off
            .iter()
            .map(|d| d.quantity.as_str().split(':').collect())
            .collect();
        if names
            .iter()
            .any(|n| n[0] == "hand" && n.get(1) == Some(&"me"))
        {
            "cards"
        } else if names.iter().any(|n| n.get(1) == Some(&"opponent")) {
            "opponent"
        } else {
            "result"
        }
    }
}

/// `marking` once `steps` are made and have resolved; None (Python's `ValueError`) when the net does not allow one.
pub fn fire(net: &Live, marking: &Marking, steps: &[Step]) -> Option<Marking> {
    let mut current = marking.clone();
    for step in steps {
        let t = net.transitions.need(step.transition);
        for _ in 0..step.times {
            current = net.try_fire(&current, &t)?;
        }
    }
    let current = net.settle(&current);
    Some(if net.waiting(&current).is_empty() {
        current
    } else {
        net.resolve_held(&current)
    })
}

/// `line` (weighed from `root`) as a plan. `cap`: the plays a line may make; a line that made them all in my main phase is
/// planned up to the last one only. `observed`: the Engine's view of `root` (None: the net's).
pub fn make_plan(
    e: &WinShare,
    line: &Line,
    root: &Marking,
    origin: Option<&Marking>,
    cap: Option<i64>,
    observed: Option<&View>,
) -> Plan {
    let marking = e.net.settle(root);
    let seen = view(&e.net, &marking);
    let mut points = vec![];
    // a step the net does not allow in this order: the plan stops before it
    let _ = walk(e, line, &marking, &mut points, cap);
    Plan {
        net: e.net.clone(),
        origin: origin.unwrap_or(&marking).clone(),
        label: line.label,
        value: line.value,
        points: RefCell::new(points),
        baseline: (seen.clone(), observed.cloned().unwrap_or(seen)),
        index: Cell::new(0),
        refused: RefCell::default(),
    }
}

fn point(kind: &'static str, marking: &Marking, steps: &[Step]) -> Rc<Point> {
    Rc::new(Point {
        kind,
        marking: marking.clone(),
        steps: steps.to_vec(),
    })
}

/// None: a step was not allowed (the points before it stand).
fn walk(
    e: &WinShare,
    line: &Line,
    marking: &Marking,
    points: &mut Vec<Rc<Point>>,
    cap: Option<i64>,
) -> Option<()> {
    let (net, me) = (&*e.net, e.player);
    let mut current = marking.clone();
    let mut left = if cap.is_some_and(|cap| line.plays >= cap) && e.where_(marking).0 == Some(me) {
        line.plays
    } else {
        -1
    };
    let mut made: Vec<Step> = vec![];
    let mut declaring: Vec<Step> = vec![];
    let mut events: VecDeque<Event> = line
        .base()
        .map(|b| b.events.clone())
        .unwrap_or_default()
        .into();
    for step in &line.steps {
        let t = net.transitions.need(step.transition);
        if t.is("draw") {
            return Some(());
        }
        if t.is("attack") {
            declaring.push(*step);
            continue;
        }
        if t.is("pass") {
            if t.id == sym!("pass:{me}:declareAttackers") {
                points.push(point(ATTACKING, &current, &declaring));
                current = fire(net, &current, &declaring)?;
                // what I do before the step ends and they block
                if let Some(answer) = take(&mut events, "answer", me, Some(DECLARED)) {
                    points.push(point(PLAY, &current, &answer.steps));
                    current = fire(net, &current, &answer.steps)?;
                }
            }
            points.push(point(PASS, &current, &[*step]));
            current = fire(net, &current, &[*step])?;
            continue;
        }
        made.push(*step);
        if PLAYS.iter().any(|k| t.is(k)) {
            points.push(point(PLAY, &current, &made));
            current = fire(net, &current, &made)?;
            made.clear();
            left -= 1;
            if left == 0 {
                points.push(point(END, &current, &[]));
                return Some(());
            }
        }
    }
    let attack = |s: &Step| net.transitions.need(s.transition).is("attack");
    if line.steps.last().is_some_and(attack) {
        // (its triggers still wait: `Seat::declared_attack`)
        points.push(point(ATTACKING, &current, &declaring));
        current = fire(net, &current, &declaring)?;
    }
    follow(e, events, current, points)
}

fn take(
    events: &mut VecDeque<Event>,
    what: &str,
    side: Sym,
    window: Option<&str>,
) -> Option<Event> {
    let event = events.front()?;
    if event.what != *what
        || event.side != side
        || window.is_some_and(|w| event.answer.as_ref().is_none_or(|a| a.window != *w))
    {
        return None;
    }
    events.pop_front()
}

/// The rest of the line's reading, to my next draw: the other side does what the reading has it do.
fn follow(
    e: &WinShare,
    mut events: VecDeque<Event>,
    mut current: Marking,
    points: &mut Vec<Rc<Point>>,
) -> Option<()> {
    let (net, me) = (&*e.net, e.player);
    let index_of = |step: &str| {
        STEPS
            .iter()
            .position(|s| *s == step)
            .map_or(-1, |i| i as i64)
    };
    let (blocks, second_main) = (index_of(BLOCKS), index_of(SECOND_MAIN));
    let mut declared: Option<(Sym, i64)> = None;
    // my answer to an attack they do not make: the Engine then skips that step, so it waits for their second main phase
    let mut late: Option<Event> = None;
    while points.len() < MAX_POINTS {
        let (owner, index) = e.where_(&current);
        let Some(owner) = owner else { return Some(()) };
        if e.result(&current, me).is_some() {
            return Some(());
        }
        let other = e.other(owner);
        if declared != Some((owner, index)) {
            declared = Some((owner, index));
            let attack = if index == ATTACKS {
                take(&mut events, "attack", owner, None)
            } else {
                None
            };
            if let Some(attack) = attack {
                let steps: Vec<Step> = attack
                    .steps
                    .iter()
                    .filter(|s| net.transitions.need(s.transition).is("attack"))
                    .copied()
                    .collect();
                if owner == me {
                    points.push(point(ATTACKING, &current, &steps));
                }
                current = fire(net, &current, &steps)?;
                // what I do once my attackers are declared, unless it waits for the other player's answer
                if owner == me
                    && let Some(answer) = take(&mut events, "answer", me, Some(DECLARED))
                {
                    points.push(point(PLAY, &current, &answer.steps));
                    current = fire(net, &current, &answer.steps)?;
                }
                // my answer to an attack is made while I have priority there, before the blocks
                if owner != me {
                    if let Some(answer) = take(&mut events, "answer", me, Some(ATTACK)) {
                        if steps.is_empty() {
                            late = Some(answer);
                        } else {
                            points.push(point(PLAY, &current, &answer.steps));
                            current = fire(net, &current, &answer.steps)?;
                        }
                    }
                }
            } else if index == blocks {
                if let Some(answer) = take(&mut events, "answer", other, Some(ATTACK)) {
                    current = fire(net, &current, &answer.steps)?;
                }
                if let Some(answer) = take(&mut events, "answer", owner, Some(DECLARED)) {
                    if owner == me {
                        points.push(point(END, &current, &[]));
                        return Some(()); // (it is weighed again once they have answered)
                    }
                    current = fire(net, &current, &answer.steps)?;
                }
                let steps = take(&mut events, "block", other, None)
                    .map(|b| b.steps)
                    .unwrap_or_default();
                if other == me {
                    points.push(point(BLOCKING, &current, &steps));
                }
                current = fire(net, &current, &steps)?;
                if let Some(trick) = take(&mut events, "answer", owner, Some(BLOCKED)) {
                    if owner == me {
                        points.push(point(END, &current, &[]));
                        return Some(()); // (which one, and on what, is weighed again once their blocks are there)
                    }
                    current = fire(net, &current, &trick.steps)?;
                }
            } else {
                let answer = if index < ATTACKS {
                    take(&mut events, "answer", owner, Some(MAIN))
                } else {
                    None
                };
                if let Some(answer) = answer {
                    if owner == me {
                        points.push(point(PLAY, &current, &answer.steps));
                    }
                    current = fire(net, &current, &answer.steps)?;
                } else if index == second_main {
                    if let Some(answer) = late.take() {
                        points.push(point(PLAY, &current, &answer.steps));
                        current = fire(net, &current, &answer.steps)?;
                    }
                }
            }
        }
        let Some((step, after)) = e.advance(&current) else {
            return Some(());
        };
        let t = net.transitions.need(step.transition);
        if t.is("draw") && t.side == Some(me) {
            return Some(()); // a new card: a new plan
        }
        if t.is("pass") {
            points.push(point(PASS, &current, &[step]));
        }
        current = after;
    }
    Some(())
}
