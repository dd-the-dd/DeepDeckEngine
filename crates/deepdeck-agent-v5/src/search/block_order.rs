//! Port of `block_order.py`: block declarations best defence first, and an attack with everything.
//!
//! What turns a declaration into a node of the proof tree (`_through`, `_block_reply`, `_credit`, `grouped_block_sets`,
//! `_best_answers`) is not ported: no decision of v5 makes a proof.

use crate::search::block_answers::COMBAT_PASSES;
use crate::search::proof_tree::{BestWalk, Entry};
use crate::search::seat::Seat;
use crate::search::step::{MAX_BATCH, MarkingKey, Moved, Step, joined, marking_key};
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
                .cloned()
                .collect()
        });
        let ready: rustc_hash::FxHashSet<Sym> = mover
            .candidates(marking, false)
            .iter()
            .map(|t| t.id)
            .collect();
        let choices: Vec<Arc<Transition>> = replies
            .iter()
            .filter(|t| ready.contains(&t.id))
            .cloned()
            .collect();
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

    /// `_best_walk`, on a position where blocks may be declared.
    pub fn best_walk(&self, marking: &Marking) -> BestWalk {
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
        let mut walk = BestWalk::new(marking, order, gains, takes, limited.then_some(blockers));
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
        let trade = 0.5 * (self.block_trade(t) as f64 - 1.0);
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

    /// The moves that resolve a trigger the end of the declaration waits for.
    fn attack_triggers(&self) -> &[Arc<Transition>] {
        self.attack_triggers.get_or_init(|| {
            let waits: rustc_hash::FxHashSet<Sym> = self
                .attack_pass()
                .iter()
                .flat_map(|t| &t.guards)
                .map(|g| g.place)
                .filter(|p| p.starts_with("trig:"))
                .collect();
            let mut found: Vec<Arc<Transition>> = self
                .net
                .transitions
                .values()
                .filter(|t| t.is("trigger") && t.inputs.iter().any(|(p, _)| waits.contains(p)))
                .cloned()
                .collect();
            found.sort_by_key(|t| t.id);
            found
        })
    }

    /// Every way the declaration of the attackers in `raw` can end: the steps after it, and the settled position. A
    /// trigger that waits (a deck here counters triggered abilities) resolves before the step ends (CR 508.2, 117.4), once
    /// per choice it leaves. None: an attack requirement is unmet, the declaration is not a legal one.
    pub fn attack_ends(&self, raw: &Marking) -> Vec<Moved> {
        let Some(passing) = self.attack_pass() else {
            return vec![];
        };
        let ended = |steps: &[Step], at: &Marking| {
            let after = self.net.try_fire(at, &passing)?;
            Some((
                joined(steps, &[Step::new(passing.id)]),
                self.net.settle(&after),
            ))
        };
        if let Some(end) = ended(&[], raw) {
            return vec![end];
        }
        // (what the triggers do does not mend a requirement unmet as the attackers are declared)
        let legal = passing
            .guards
            .iter()
            .all(|g| g.place.starts_with("trig:") || g.holds(raw));
        if !legal || self.attack_triggers().is_empty() {
            return vec![];
        }
        let mut found: Vec<Moved> = vec![];
        let mut seen: rustc_hash::FxHashSet<MarkingKey> = Default::default();
        let mut ahead = vec![(vec![], self.net.settle(raw))];
        while let Some((steps, at)) = ahead.pop() {
            if !seen.insert(marking_key(&at)) {
                continue;
            }
            if let Some(end) = ended(&steps, &at) {
                found.push(end);
                continue;
            }
            // (the last one pushed is read first: the moves stay in their order)
            for t in self.attack_triggers().iter().rev() {
                if let Some(next) = self.net.try_fire(&at, t) {
                    ahead.push((joined(&steps, &[Step::new(t.id)]), self.net.settle(&next)));
                }
            }
        }
        found
    }

    /// The attack with every creature that can, its declaration not ended.
    pub fn everybody(&self, marking: &Marking) -> Option<Moved> {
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
        (!steps.is_empty()).then_some((steps, current))
    }

    /// The attack with every creature that can, once per way it ends (`attack_ends`).
    pub fn all_out_attack(&self, marking: &Marking) -> Vec<Moved> {
        let Some((steps, raw)) = self.everybody(marking) else {
            return vec![];
        };
        let blocks = phase_place(&self.player, "declareBlockers");
        self.attack_ends(&raw)
            .into_iter()
            .filter(|(_, end)| end.at(blocks) >= 1.0)
            .map(|(more, end)| (joined(&steps, &more), end))
            .collect()
    }
}

// Not used by v5, not ported: BlockOrder._best_answers, BlockOrder.best_block_sets, BlockOrder.guaranteed_damage
