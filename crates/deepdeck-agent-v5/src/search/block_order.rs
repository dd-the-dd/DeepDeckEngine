//! Port of `block_order.py`: block declarations best defence first, and an attack with everything.
//!
//! What turns a declaration into a node of the proof tree (`_through`, `_block_reply`, `_credit`, `grouped_block_sets`,
//! `_best_answers`) is not ported: no decision of v5 makes a proof.

use crate::search::block_answers::COMBAT_PASSES;
use crate::search::proof_tree::{BestWalk, Entry};
use crate::search::seat::Seat;
use crate::search::step::{MAX_BATCH, Moved, Step, joined, marking_key};
use deepdeck_net::pynum::pymin;
use deepdeck_net::zones::phase_place;
use deepdeck_net::{Marking, Sym, Transition, sym};
use std::sync::Arc;

pub const WON: i64 = 0;
pub const WON_UNSURE: i64 = 1;
pub const GROUPED: i64 = 2;
pub const PLAIN: i64 = 3;
pub const HELPER_COST: f64 = 0.01;

/// `BlockValue`, compared in order.
pub type BlockValue = (f64, f64, f64, f64);

/// What an attack may leave to do before its step ends: the triggers, and the permanents annihilator takes.
fn resolves_first(place: Sym) -> bool {
    place.starts_with("trig:") || place.starts_with("annihilated:")
}

impl Seat {
    pub fn only_pass(&self, marking: &Marking) -> bool {
        if self.owed_places.iter().any(|p| marking.at(*p) >= 1.0) {
            return false;
        }
        let mover = self.reply_mover();
        let replies = self.reply_choices.get_or_init(|| {
            mover
                .choices
                .iter()
                .filter(|t| !t.is("block") && !t.is("attack"))
                .map(|t| t.id)
                .collect()
        });
        // (those this position may pay for, not every reply of the net: this is asked at each quiet pass of each combat)
        let mut choices = mover.candidates(marking, false);
        choices.retain(|t| replies.contains(&t.id));
        if choices.is_empty() {
            return true;
        }
        let here = marking_key(marking);
        mover
            .moves(marking, Some(&choices), false, None, false, true)
            .iter()
            .all(|(_, child)| marking_key(child) == here)
    }

    pub fn combat_outcome(&self, marking: &Marking) -> (Marking, Vec<Step>, bool) {
        let mut current = marking.clone();
        let mut passes: Vec<Step> = Vec::new();
        let (mut quiet, mut done) = (true, false);
        let end = phase_place(&self.player, "endCombat");
        for _ in 0..COMBAT_PASSES {
            if self.terminal(&current, false).is_some() || !self.my_turn(&current) {
                done = true;
                break;
            }
            let ending = current.at(end) >= 1.0;
            let ready = self.net.enabled_transitions(&current);
            let Some(step) = ready
                .iter()
                .find(|t| t.is("draw"))
                .or_else(|| ready.iter().find(|t| t.is("pass")))
            else {
                break;
            };
            if quiet
                && (!step.is("pass")
                    || step.side != Some(self.player)
                    || !self.net.waiting(&current).is_empty()
                    || !self.only_pass(&current))
            {
                quiet = false;
            }
            current = self.net.settle(&self.net.fire(&current, step));
            passes.push(Step::new(step.id));
            if ending {
                done = true;
                break;
            }
        }
        (current, passes, quiet && done)
    }

    pub fn block_outcome(&self, marking: &Marking) -> (i64, Marking, Vec<Step>) {
        let (end, passes, quiet) = self.combat_outcome(marking);
        let over = self.terminal(&end, false);
        let kind = if over == Some("win") {
            if quiet { WON } else { WON_UNSURE }
        } else if quiet && over.is_none() && !passes.is_empty() && self.my_turn(&end) {
            GROUPED
        } else {
            PLAIN
        };
        (kind, end, passes)
    }

    fn hurt(&self, marking: &Marking) -> f64 {
        marking.at(sym!("lifeLost:{}", self.opponent))
            + marking.at(sym!("poison:{}", self.opponent))
    }

    pub fn block_value(&self, before: &Marking, after: &Marking) -> BlockValue {
        if self.terminal(after, false) == Some("win") {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let (me, them) = (self.player, self.opponent);
        let lost = |place: Sym| before.at(place) - after.at(place);
        let gained = sym!("lifeGained:{them}");
        let gained = after.at(gained) - before.at(gained);
        let hurt = self.hurt(after) - self.hurt(before) - gained;
        let killed = lost(sym!("creatures:{me}"));
        let theirs_lost = lost(sym!("creatures:{them}"));
        let evaluator = self.block_evaluator.borrow().clone();
        let theirs = evaluator.map_or(0.0, |evaluator| 1.0 - evaluator(after, before));
        (1.0, theirs, killed - theirs_lost, -hurt)
    }

    /// Every declaration from `marking`, found one at a time, those that stop the most damage first.
    pub fn open_walk(&self, marking: &Marking) -> BestWalk {
        let order = self.able_blocks(&self.blocks, marking);
        let mut takes: Vec<Vec<(Sym, f64)>> = Vec::new();
        let mut blockers: Vec<Sym> = Vec::new();
        let mut limited = true;
        for t in &order {
            let taken: Vec<(Sym, f64)> = t
                .inputs
                .iter()
                .filter_map(|(p, w)| Some((*p, w.constant().filter(|n| *n > 0.0)?)))
                .collect();
            let theirs = taken
                .iter()
                .filter(|(p, n)| p.starts_with("bf:") && *n >= 1.0)
                .map(|(p, _)| *p);
            let before = blockers.len();
            blockers.extend(theirs);
            limited = limited && blockers.len() > before;
            takes.push(taken);
        }
        blockers.sort_unstable();
        blockers.dedup();
        let gains = order.iter().map(|t| self.block_gain(marking, t)).collect();
        BestWalk::new(marking, order, gains, takes, limited.then_some(blockers))
    }

    /// `_best_walk`, on a position where blocks may be declared.
    pub fn best_walk(&self, marking: &Marking) -> BestWalk {
        let mut walk = self.open_walk(marking);
        let Some(every) =
            self.every_block_set(marking, &self.blocks, Some(self.verify_block_sets.get()))
        else {
            return walk;
        };
        let mut ranked: Vec<((f64, f64, f64, f64, usize, usize), Moved)> = Vec::new();
        for (index, (steps, child)) in every.into_iter().enumerate() {
            let outcome = self.block_outcome(&child);
            let value = self.block_value(marking, &outcome.1);
            walk.outcomes.insert(marking_key(&child), outcome);
            ranked.push((
                (-value.0, -value.1, -value.2, -value.3, steps.len(), index),
                (steps, child),
            ));
        }
        ranked.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        walk.ready = Some(ranked.into_iter().map(|(_, found)| found).collect());
        walk
    }

    pub fn block_gain(&self, marking: &Marking, t: &Transition) -> f64 {
        let trade = 0.5 * (self.block_trade(marking, t) as f64 - 1.0);
        if t.id.contains("#help") {
            return pymin(0.0, trade) - HELPER_COST;
        }
        self.stopped(marking, t) + trade
    }

    fn gain_bound(&self, walk: &BestWalk, current: &Marking, first: usize) -> Option<f64> {
        let mut left = walk.blockers.as_ref().map_or(f64::INFINITY, |places| {
            places.iter().fold(0.0, |s, p| s + current.at(*p))
        });
        let mut options: Vec<(f64, f64)> = Vec::new();
        let mut room = false;
        for j in first..walk.order.len() {
            let fires = walk.takes[j]
                .iter()
                .fold(f64::INFINITY, |fires, (place, amount)| {
                    pymin(fires, (current.at(*place) / amount + 1e-9).floor())
                });
            if fires <= 0.0 {
                continue;
            }
            room = true;
            if walk.gains[j] > 0.0 {
                options.push((walk.gains[j], fires));
            }
        }
        if !room {
            return None;
        }
        options.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
        let mut bound = 0.0;
        for (gain, fires) in options {
            let times = pymin(fires, left);
            if times <= 0.0 {
                break;
            }
            if times == f64::INFINITY {
                return Some(times);
            }
            bound += gain * times;
            left -= times;
        }
        Some(bound)
    }

    fn push_group(
        &self,
        walk: &mut BestWalk,
        current: &Marking,
        first: usize,
        score: f64,
        steps: &[Step],
    ) {
        let Some(bound) = self.gain_bound(walk, current, first) else {
            return;
        };
        walk.serial += 1;
        walk.heap.push(Entry {
            key: -(score + bound),
            serial: walk.serial,
            give: false,
            first,
            score,
            steps: steps.to_vec(),
        });
    }

    pub fn fire_blocks(&self, marking: &Marking, steps: &[Step]) -> Marking {
        let mut current = marking.clone();
        for step in steps {
            let t = self.net.transitions.need(step.transition);
            for _ in 0..step.times {
                current = self.net.fire(&current, &t);
            }
        }
        current
    }

    pub fn next_best_block_set(&self, walk: &mut BestWalk) -> Option<Moved> {
        if let Some(ready) = &mut walk.ready {
            let found = ready.pop_front();
            walk.finished |= found.is_none();
            return found;
        }
        if walk.serial == 0 {
            let marking = walk.marking.clone();
            self.push_group(walk, &marking, 0, 0.0, &[]);
            walk.serial += 1;
        }
        while let Some(Entry {
            give,
            first,
            score,
            steps,
            ..
        }) = walk.heap.pop()
        {
            let current = self.fire_blocks(&walk.marking, &steps);
            if give {
                let settled = self.net.settle(&current);
                if walk.seen.insert(marking_key(&settled)) {
                    return Some((steps, settled));
                }
                continue;
            }
            for j in first..walk.order.len() {
                let t = walk.order[j].clone();
                let Some(child) = self.net.try_fire(&current, &t) else {
                    continue;
                };
                let chosen = joined(&steps, &[Step::new(t.id)]);
                let total = score + walk.gains[j];
                walk.serial += 1;
                walk.heap.push(Entry {
                    key: -total,
                    serial: walk.serial,
                    give: true,
                    first: j,
                    score: total,
                    steps: chosen.clone(),
                });
                self.push_group(walk, &child, j, total, &chosen);
            }
        }
        walk.finished = true;
        None
    }

    pub fn attack_moves(&self) -> &[Arc<Transition>] {
        self.attacks.get_or_init(|| {
            let mut found: Vec<Arc<Transition>> = self
                .net
                .transitions
                .values()
                .filter(|t| t.is("attack") && t.side == Some(self.player))
                .cloned()
                .collect();
            found.sort_by_key(|t| t.id);
            found
        })
    }

    /// The pass that ends this player's declaration of attackers.
    pub fn attack_pass(&self) -> Option<Arc<Transition>> {
        self.net
            .transitions
            .get(sym!("pass:{}:declareAttackers", self.player))
    }

    /// The attack of `raw` once declared: the steps that end it, and the position. A deck here counters triggered
    /// abilities and one waits, or annihilator has permanents to take: the step goes on, nothing has resolved, and what is
    /// left of it is read by
    /// `WinShare::resolving`, each player choosing for its own (CR 508.2, 117.4). None: an attack requirement is unmet, the
    /// declaration is not a legal one.
    pub fn declared_attack(&self, raw: &Marking) -> Option<Moved> {
        let passing = self.attack_pass()?;
        if let Some(after) = self.net.try_fire(raw, &passing) {
            return Some((vec![Step::new(passing.id)], self.net.settle(&after)));
        }
        let legal = passing
            .guards
            .iter()
            .all(|g| resolves_first(g.place) || g.holds(raw));
        (legal && self.triggers_wait(raw)).then(|| (vec![], raw.clone()))
    }

    /// The moves that resolve a trigger the end of the declaration waits for, each with the place it waits at.
    fn attack_triggers(&self) -> &[(Sym, Arc<Transition>)] {
        self.attack_triggers.get_or_init(|| {
            let waits: rustc_hash::FxHashSet<Sym> = self
                .attack_pass()
                .iter()
                .flat_map(|t| &t.guards)
                .map(|g| g.place)
                .filter(|p| p.starts_with("trig:"))
                .collect();
            let mut found: Vec<(Sym, Arc<Transition>)> = vec![];
            for t in self
                .net
                .transitions
                .values()
                .filter(|t| t.is("trigger") && !t.urgent)
            {
                let place = t.inputs.iter().map(|(p, _)| *p).find(|p| waits.contains(p));
                found.extend(place.map(|p| (p, t.clone())));
            }
            found.sort_by_key(|(place, t)| (*place, t.id));
            found
        })
    }

    fn triggers_wait(&self, marking: &Marking) -> bool {
        self.attack_pass().is_some_and(|t| {
            t.guards
                .iter()
                .any(|g| resolves_first(g.place) && marking.at(g.place) > 0.0)
        })
    }

    /// Attackers are declared here and the step has not ended, in a net whose passes wait for the triggers.
    pub fn attack_goes_on(&self, marking: &Marking) -> bool {
        let attacker = format!("atk:{}:", self.player);
        self.attack_pass()
            .is_some_and(|t| t.guards.iter().any(|g| resolves_first(g.place)))
            && (self.triggers_wait(marking)
                || marking
                    .iter()
                    .any(|(p, n)| n > 0.0 && p.starts_with(&attacker)))
    }

    /// The triggers that may resolve now, each with its ways, and whose they are: the defending player's first (CR 603.3b).
    pub fn waiting_triggers(&self, marking: &Marking) -> (Sym, Vec<Vec<Arc<Transition>>>) {
        for side in [self.opponent, self.player] {
            let mut found: Vec<(Sym, Vec<Arc<Transition>>)> = vec![];
            for (place, t) in self.attack_triggers() {
                if t.side != Some(side) || !self.net.enabled(marking, t) {
                    continue;
                }
                match found.last_mut() {
                    Some((held, ways)) if held == place => ways.push(t.clone()),
                    _ => found.push((*place, vec![t.clone()])),
                }
            }
            if !found.is_empty() {
                return (side, found.into_iter().map(|(_, ways)| ways).collect());
            }
        }
        (self.player, vec![])
    }

    /// `marking` without the triggers that nothing can resolve: one with no legal target leaves the stack (CR 603.3d).
    pub fn without_idle_triggers(&self, marking: &Marking) -> Option<Marking> {
        let passing = self.attack_pass()?;
        let mut left = marking.clone();
        for g in passing
            .guards
            .iter()
            .filter(|g| g.place.starts_with("trig:"))
        {
            left.set(g.place, 0.0);
        }
        (left != *marking).then(|| self.net.settle(&left))
    }

    /// The attack with every creature that can, declared (`declared_attack`).
    pub fn all_out_attack(&self, marking: &Marking) -> Option<Moved> {
        if self.attack_goes_on(marking) {
            return None; // (declared already)
        }
        let mut current = self.net.settle(marking);
        let mut steps: Vec<Step> = Vec::new();
        for t in self.attack_moves() {
            for _ in 0..MAX_BATCH {
                let Some(next) = self.net.try_fire(&current, t) else {
                    break;
                };
                current = next;
                steps.push(Step::new(t.id));
            }
        }
        if steps.is_empty() {
            return None;
        }
        let (more, end) = self.declared_attack(&current)?;
        (more.is_empty() || end.at(phase_place(&self.player, "declareBlockers")) >= 1.0)
            .then(|| (joined(&steps, &more), end))
    }
}

// Not used by v5, not ported: BlockOrder._best_answers, BlockOrder.best_block_sets, BlockOrder.guaranteed_damage
