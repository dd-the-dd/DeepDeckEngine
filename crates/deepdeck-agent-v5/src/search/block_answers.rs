//! Port of `block_answers.py`: the defender's block declarations.

use crate::search::landmarks::Landmarks;
use crate::search::seat::Seat;
use crate::search::step::{MarkingKey, Moved, Step, joined, marking_key};
use deepdeck_net::kinds::{power_of, toughness_left};
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Expr, Map, Marking, Set, Sym, Transition, sym};
use rustc_hash::FxHashSet;
use std::rc::Rc;
use std::sync::Arc;

pub const BLOCK_CACHE: usize = 50000;
pub const COMBAT_PASSES: usize = 16;

/// Declarations, each with the places the blocks look at after it.
pub type Declared = Vec<Moved>;

fn helps(t: &Transition) -> bool {
    t.id.contains("#help")
}

/// A creature of a block: its power and the damage it still takes to kill it (None: a kind the net does not have, 0/1),
/// whether it has deathtouch, and whether it strikes first.
type Fighter = (Option<(Expr, Expr)>, bool, bool);

/// The attacker and the blockers of a block.
pub(crate) type Fight = (Fighter, Vec<Fighter>);

/// (power, damage left to kill it) at `marking`.
fn sized(fighter: &Fighter, marking: &Marking) -> (f64, f64) {
    let sizes = fighter.0.as_ref();
    sizes.map_or((0.0, 1.0), |(p, t)| (p.value(marking), t.value(marking)))
}

/// Whether damage `power` from a creature kills one that has `left` toughness left.
fn kills(power: f64, deathtouch: bool, left: f64) -> bool {
    power >= left || deathtouch && power > 0.0
}

/// (attacker's side, attacker kind, blockers' side, blocker kinds, one per creature).
pub fn block_parts(t: &Transition) -> (Sym, Sym, Sym, Vec<Sym>) {
    let first = |arcs: &[(Sym, deepdeck_net::Expr)], zone: &str| {
        arcs.iter().map(|(p, _)| *p).find(|p| p.starts_with(zone))
    };
    let attacker = first(&t.inputs, "atk:")
        .or_else(|| first(&t.reads, "blockedKind:"))
        .map_or("", Sym::as_str);
    let mut parts = attacker.splitn(3, ':').skip(1);
    let (p, a) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let (mut q, mut names) = ("", Vec::new());
    for (place, weight) in t.inputs.iter().filter(|(p, _)| p.starts_with("bf:")) {
        let mut parts = place.as_str().splitn(3, ':').skip(1);
        q = parts.next().unwrap_or("");
        let b = Sym::new(parts.next().unwrap_or(""));
        let times = weight.constant().filter(|n| *n != 0.0).unwrap_or(1.0) as i64;
        names.extend((0..times).map(|_| b));
    }
    (Sym::new(p), Sym::new(a), Sym::new(q), names)
}

impl Seat {
    pub fn block_sets(&self, marking: &Marking, landmarks: &Landmarks) -> Vec<Moved> {
        self.blocks_complete.set(true);
        if self.blocks.is_empty() {
            return vec![];
        }
        if let Some(every) = self.every_block_set(marking, &self.blocks, None) {
            return every;
        }
        self.blocks_complete.set(false);
        let alone: Vec<Arc<Transition>> =
            self.blocks.iter().filter(|t| !helps(t)).cloned().collect();
        self.natural_block_sets(marking, landmarks, &alone)
    }

    pub fn every_block_set(
        &self,
        marking: &Marking,
        blocks: &[Arc<Transition>],
        limit: Option<i64>,
    ) -> Option<Vec<Moved>> {
        let cap = limit.unwrap_or(self.max_block_sets.get());
        let places = self.block_places_of(blocks);
        // (in the marking's order, not in the set's: only sums and keys are made of it)
        let part: Marking = marking
            .iter()
            .filter(|(p, v)| *v != 0.0 && places.contains(p))
            .collect();
        let declared = self.block_declarations(&part, blocks, cap)?;
        let rest: Marking = marking
            .iter()
            .filter(|(p, v)| *v != 0.0 && !places.contains(p))
            .collect();
        let mut out: Vec<Moved> = Vec::new();
        let mut seen: FxHashSet<MarkingKey> = FxHashSet::default();
        for (chosen, after) in declared.iter() {
            let mut whole = rest.clone();
            for (p, v) in after.iter() {
                whole.set(p, v);
            }
            let settled = self.their_moves.settle(&whole);
            if seen.insert(marking_key(&settled)) {
                out.push((chosen.clone(), settled));
            }
        }
        Some(out)
    }

    /// Every place a block reads or writes. Computed once, for the first `blocks` asked, as in Python.
    pub fn block_places_of(&self, blocks: &[Arc<Transition>]) -> &Set<Sym> {
        self.block_places.get_or_init(|| {
            let mut places: Set<Sym> = Set::default();
            for t in blocks {
                for (p, w) in t.inputs.iter().chain(&t.reads).chain(&t.outputs) {
                    places.insert(*p);
                    places.extend(w.reads());
                }
                for g in &t.guards {
                    places.insert(g.place);
                    places.extend(g.rhs.reads());
                }
                places.extend(t.resets.iter().copied());
                places.extend(t.transfers.iter().flat_map(|(a, b)| [*a, *b]));
                if t.max_fires.is_some() {
                    places.insert(sym!("fired:{}", t.id));
                }
                if let Some((side, w)) = t.generic {
                    let (pool, coloured) = (format!("mana:{side}"), format!("mana:{side}:"));
                    places.extend(
                        self.net
                            .places
                            .keys()
                            .copied()
                            .filter(|p| **p == *pool || p.starts_with(&coloured)),
                    );
                    places.extend(w.reads());
                }
            }
            places
        })
    }

    pub fn block_declarations(
        &self,
        part: &Marking,
        blocks: &[Arc<Transition>],
        cap: i64,
    ) -> Option<Rc<Declared>> {
        let cache_key = (marking_key(part), cap);
        if let Some(known) = self.declared.borrow().get(&cache_key) {
            return known.clone();
        }
        let order = self.able_blocks(blocks, part);
        let mut out: Declared = Vec::new();
        let mut seen: FxHashSet<MarkingKey> = FxHashSet::default();
        let mut over = false;
        let mut stack: Vec<(Marking, usize, Vec<Step>)> = vec![(part.clone(), 0, vec![])];
        'walk: while let Some((current, first, steps)) = stack.pop() {
            for (j, t) in order.iter().enumerate().skip(first) {
                let Some(child) = self.net.try_fire(&current, t) else {
                    continue;
                };
                let chosen = joined(&steps, &[Step::new(t.id)]);
                if seen.insert(marking_key(&child)) {
                    out.push((chosen.clone(), child.clone()));
                    if out.len() as i64 > cap {
                        over = true;
                        break 'walk;
                    }
                }
                stack.push((child, j, chosen));
            }
        }
        let made = out.len();
        let result = (!over).then(|| Rc::new(out));
        let mut declared = self.declared.borrow_mut();
        if self.declared_size.get() + made > BLOCK_CACHE {
            declared.clear();
            self.declared_size.set(0);
        }
        declared.insert(cache_key, result.clone());
        self.declared_size
            .set(self.declared_size.get() + if over { 1 } else { made });
        result
    }

    pub fn able_blocks(
        &self,
        blocks: &[Arc<Transition>],
        marking: &Marking,
    ) -> Vec<Arc<Transition>> {
        let needs = self.block_needs.get_or_init(|| {
            let made: Set<Sym> = blocks
                .iter()
                .flat_map(|t| &t.outputs)
                .map(|(p, _)| *p)
                .collect();
            blocks
                .iter()
                .map(|t| {
                    (
                        t.id,
                        t.inputs
                            .iter()
                            .chain(&t.reads)
                            .filter(|(p, w)| w.constant().unwrap_or(0.0) > 0.0 && !made.contains(p))
                            .map(|(p, _)| *p)
                            .collect(),
                    )
                })
                .collect::<Map<Sym, Set<Sym>>>()
        });
        let mut able: Vec<Arc<Transition>> = blocks
            .iter()
            .filter(|t| needs[&t.id].iter().all(|p| marking.at(*p) > 0.0))
            .cloned()
            .collect();
        able.sort_by_key(|t| (helps(t), t.id));
        able
    }

    pub fn natural_block_sets(
        &self,
        marking: &Marking,
        landmarks: &Landmarks,
        blocks: &[Arc<Transition>],
    ) -> Vec<Moved> {
        let mut out: Vec<Moved> = Vec::new();
        let listed: FxHashSet<Sym> = blocks.iter().map(|t| t.id).collect();
        let blocks: Vec<Arc<Transition>> = self
            .able_blocks(&self.blocks, marking)
            .into_iter()
            .filter(|t| listed.contains(&t.id))
            .collect();
        // (as many blocks as can be; those the defender gains or trades by; those it only gains by, and gang blocks)
        for least in 0..=2 {
            let mut current = marking.clone();
            let mut steps: Vec<Step> = Vec::new();
            for _ in 0..64 {
                let options = blocks.iter().filter(|t| {
                    self.net.enabled(&current, t)
                        && (least == 0 || self.block_trade(&current, t) >= least)
                });
                // (each attacker gets its blocker before one gets a second)
                let Some(t) = first_max(options, |t| {
                    (
                        !helps(t),
                        self.attacker_power(&current, t),
                        self.block_trade(&current, t),
                        t.id,
                    )
                }) else {
                    break;
                };
                current = self.net.fire(&current, t);
                steps.push(Step::new(t.id));
            }
            if least == 2 {
                self.gang_up(&blocks, &mut current, &mut steps);
            }
            if !steps.is_empty() && out.iter().all(|(known, _)| *known != steps) {
                let end = self.their_moves.settle(&current);
                out.push((steps, end));
            }
        }
        let mut attackers: Vec<Sym> = blocks
            .iter()
            .map(|t| block_parts(t))
            .filter(|(p, a, _, _)| landmarks.places.contains(&sym!("atk:{p}:{a}")))
            .map(|(_, a, _, _)| a)
            .collect();
        attackers.sort_unstable();
        attackers.dedup();
        for a in attackers {
            let options = blocks
                .iter()
                .filter(|t| block_parts(t).1 == a && self.net.enabled(marking, t));
            if let Some(t) = first_max(options, |t| (self.block_trade(marking, t), t.id)) {
                out.push((
                    vec![Step::new(t.id)],
                    self.their_moves.settle(&self.net.fire(marking, t)),
                ));
            }
        }
        out
    }

    /// Adds to a declaration the blocks where several creatures together kill an attacker nothing blocks yet, the strongest
    /// attacker first, with as few creatures as can be.
    fn gang_up(&self, blocks: &[Arc<Transition>], current: &mut Marking, steps: &mut Vec<Step>) {
        let (helpers, first): (Vec<_>, Vec<_>) = blocks.iter().partition(|t| helps(t));
        let mut attackers: Vec<(f64, Sym)> = first
            .iter()
            .map(|t| (self.attacker_power(current, t), block_parts(t).1))
            .collect();
        attackers.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        attackers.dedup_by_key(|(_, a)| *a);
        for (_, a) in attackers {
            let (mut raw, mut made, mut power) = (current.clone(), vec![], 0.0);
            loop {
                let of = if made.is_empty() { &first } else { &helpers };
                let options = of
                    .iter()
                    .filter(|t| block_parts(t).1 == a && self.net.enabled(&raw, t))
                    .filter(|t| {
                        let (p, _, _, _) = block_parts(t);
                        !made.is_empty() || raw.at(sym!("blockedKind:{p}:{a}")) < 1.0
                    });
                let strength = |t: &Transition| -> f64 {
                    let blockers = &self.fight_of(t).1;
                    blockers.iter().map(|b| sized(b, &raw).0).sum()
                };
                let Some(t) = first_max(options, |t| (strength(t), t.id)) else {
                    break;
                };
                let (more, left) = (strength(t), sized(&self.fight_of(t).0, &raw).1);
                if more <= 0.0 {
                    break;
                }
                power += more;
                raw = self.net.fire(&raw, t);
                made.push(Step::new(t.id));
                if power >= left {
                    *current = raw;
                    steps.append(&mut made);
                    break;
                }
            }
        }
    }

    /// The power of the attacker `t` blocks, as it is at `marking`.
    pub fn attacker_power(&self, marking: &Marking, t: &Transition) -> f64 {
        sized(&self.fight_of(t).0, marking).0
    }

    /// How a block goes at `marking`, at the sizes its creatures have there: one for an attacker killed, one for a blocker
    /// that survives.
    pub fn block_trade(&self, marking: &Marking, t: &Transition) -> i64 {
        let fight = self.fight_of(t);
        let (attacker, blockers) = (&fight.0, &fight.1);
        let (hit, left) = sized(attacker, marking);
        // (a creature that dies before it strikes deals no damage, CR 510.4)
        let struck: Vec<(f64, bool, bool)> = blockers
            .iter()
            .map(|b| {
                let (power, tough) = sized(b, marking);
                let dies = kills(hit, attacker.1, tough);
                let late = blockers.len() == 1 && dies && attacker.2 && !b.2;
                (if late { 0.0 } else { power }, b.1, dies)
            })
            .collect();
        let power = struck.iter().fold(0.0, |s, b| s + b.0);
        let killed = kills(power, struck.iter().any(|b| b.1 && b.0 > 0.0), left);
        let first = killed && !attacker.2 && blockers.iter().all(|b| b.2);
        let survives = first || struck.iter().any(|b| !b.2);
        i64::from(killed) + i64::from(survives)
    }

    fn fight_of(&self, t: &Transition) -> Rc<Fight> {
        if let Some(found) = self.fights.borrow().get(&t.id) {
            return found.clone();
        }
        let (p, a, q, names) = block_parts(t);
        let fighter = |side: Sym, kind: Sym| -> Fighter {
            self.net
                .kinds
                .get(&(side, kind))
                .map_or((None, false, false), |k| {
                    let sizes = (power_of(side, kind, k), toughness_left(side, kind, k));
                    let first = ["firstStrike", "doubleStrike"];
                    (
                        Some(sizes),
                        k.keywords.has("deathtouch"),
                        first.iter().any(|word| k.keywords.has(word)),
                    )
                })
        };
        let found = Rc::new((
            fighter(p, a),
            names.iter().map(|b| fighter(q, *b)).collect(),
        ));
        self.fights.borrow_mut().insert(t.id, found.clone());
        found
    }

    pub fn stopped(&self, marking: &Marking, t: &Transition) -> f64 {
        let stops = self.stop_arcs(t);
        let side = t.side.map_or("None", Sym::as_str);
        let hurt = [sym!("lifeLost:{side}"), sym!("poison:{side}")];
        let dealt = |moves: &[Arc<Transition>]| {
            moves
                .iter()
                .flat_map(|h| &h.outputs)
                .filter(|(p, _)| hurt.contains(p))
                .fold(0.0, |s, (_, w)| s + w.value(marking))
        };
        dealt(&stops.0) - dealt(&stops.1)
    }

    fn stop_arcs(&self, t: &Transition) -> Rc<(Vec<Arc<Transition>>, Vec<Arc<Transition>>)> {
        if let Some(done) = self.stops.borrow().get(&t.id) {
            return done.clone();
        }
        let attacker = t
            .inputs
            .iter()
            .map(|(p, _)| *p)
            .find(|p| p.starts_with("atk:"));
        let pairs: Vec<Sym> = t
            .outputs
            .iter()
            .map(|(p, _)| *p)
            .filter(|p| p.starts_with("pair:"))
            .collect();
        let (mut hits, mut strikes) = (Vec::new(), Vec::new());
        if let Some(attacker) = attacker {
            let struck = sym!("struck:{}", &attacker[4..]);
            for other in self.net.transitions.values() {
                if other.is("hit")
                    && other
                        .inputs
                        .iter()
                        .any(|(p, _)| *p == attacker || *p == struck)
                {
                    hits.push(other.clone());
                } else if other.is("strike") && other.reads.iter().any(|(p, _)| pairs.contains(p)) {
                    strikes.push(other.clone());
                }
            }
        }
        let done = Rc::new((hits, strikes));
        self.stops.borrow_mut().insert(t.id, done.clone());
        done
    }
}

// Not used by v5, not ported: BlockAnswers._walk_over, BlockAnswers._block_answers, BlockAnswers._walk_blocks, BlockAnswers._block_walk, BlockAnswers._next_block_set, BlockAnswers._survives_combat, BlockAnswers._gang_blocks, BlockAnswers._stopping_blocks
