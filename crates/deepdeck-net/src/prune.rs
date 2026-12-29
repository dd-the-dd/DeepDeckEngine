//! `prune.py`: the transitions no marking reachable from a position can ever enable, dropped.
//!
//! `closure` is an over-approximate reachability over places (guards, variable weights and token removal
//! ignored), so a transition outside it can never fire from the seeds.

use crate::kernel::Live;
use crate::marking::Marking;
use crate::moves::{Moves, Numbers};
use crate::net::{PetriNet, Transition};
use crate::sym;
use crate::sym::Sym;
use crate::{Map, Set};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;

fn needs(t: &Transition) -> Set<Sym> {
    t.inputs
        .iter()
        .chain(&t.reads)
        .filter(|(_, w)| w.needs())
        .map(|(p, _)| *p)
        .collect()
}

/// Card places a hidden card may mark.
pub fn hidden_seeds(net: &PetriNet, marking: &Marking) -> Set<Sym> {
    let mut out = Set::default();
    for player in &net.players {
        let (lib, hand) = (format!("lib:{player}:"), format!("hand:{player}:"));
        let library = marking.at(sym!("lib:{player}")) > 0.0;
        let mut named = 0.0;
        for (_, v) in marking.iter().filter(|(p, _)| p.starts_with(&hand)) {
            named += v;
        }
        let hidden = marking.at(sym!("hand:{player}")) > named;
        if library || hidden {
            out.extend(
                net.places
                    .keys()
                    .filter(|p| library && p.starts_with(&lib) || hidden && p.starts_with(&hand)),
            );
        }
    }
    out
}

/// The places marked in any of `markings`, and the ones their hidden cards may mark.
pub fn seeds<'a>(net: &PetriNet, markings: impl IntoIterator<Item = &'a Marking>) -> Set<Sym> {
    let mut out = Set::default();
    for marking in markings {
        out.extend(marking.iter().filter(|(_, v)| *v > 0.0).map(|(p, _)| p));
        out.extend(hidden_seeds(net, marking));
    }
    out
}

/// (the transitions that may fire, the places that may be marked) from the `marked` places.
pub fn closure(
    net: &PetriNet,
    marked: impl IntoIterator<Item = Sym>,
) -> (FxHashSet<Sym>, FxHashSet<Sym>) {
    let mut missing: Vec<usize> = Vec::with_capacity(net.transitions.len());
    let mut waiting: FxHashMap<Sym, Vec<usize>> = FxHashMap::default();
    let mut ready = Vec::new();
    for (i, t) in net.transitions.values().enumerate() {
        net.breath.take();
        let needs = needs(t);
        missing.push(needs.len());
        if needs.is_empty() {
            ready.push(i);
        }
        for place in needs {
            waiting.entry(place).or_default().push(i);
        }
    }
    let mut reached: FxHashSet<Sym> = FxHashSet::default();
    let mut stack: Vec<Sym> = marked.into_iter().filter(|p| reached.insert(*p)).collect();
    let mut live: FxHashSet<Sym> = FxHashSet::default();
    let mut moved: FxHashMap<Sym, Vec<Sym>> = FxHashMap::default();
    while !stack.is_empty() || !ready.is_empty() {
        while let Some(place) = stack.pop() {
            for i in waiting.get(&place).into_iter().flatten() {
                missing[*i] -= 1;
                if missing[*i] == 0 {
                    ready.push(*i);
                }
            }
            for target in moved.remove(&place).unwrap_or_default() {
                if reached.insert(target) {
                    stack.push(target);
                }
            }
        }
        while let Some(i) = ready.pop() {
            let t = net.transitions.at(i);
            live.insert(t.id);
            for (place, _) in &t.outputs {
                if reached.insert(*place) {
                    stack.push(*place);
                }
            }
            for (source, target) in &t.transfers {
                if !reached.contains(source) {
                    moved.entry(*source).or_default().push(*target);
                } else if reached.insert(*target) {
                    stack.push(*target);
                }
            }
        }
    }
    (live, reached)
}

/// A copy of `net` with only the `live` transitions; its moves, places, cards and kinds are shared.
pub fn pruned(net: &Arc<PetriNet>, live: &FxHashSet<Sym>) -> PetriNet {
    let mut out = PetriNet::clone(net);
    let mut moves: Moves = net
        .transitions
        .values()
        .filter(|t| live.contains(&t.id))
        .cloned()
        .collect();
    if net.transitions.numbers.is_some() {
        moves.numbers = Some(Arc::new(Numbers::new(&moves)));
    }
    out.transitions = moves;
    out.resolvers = net
        .resolvers
        .iter()
        .map(|(place, steps)| {
            (
                *place,
                steps
                    .iter()
                    .copied()
                    .filter(|id| live.contains(id))
                    .collect::<Vec<_>>(),
            )
        })
        .collect::<Map<_, _>>();
    out.full = Some(net.full.clone().unwrap_or_else(|| net.clone()));
    out
}

/// A net pruned for some positions, and the closed set of places it may reach.
#[derive(Debug)]
pub struct Pruned {
    pub base: Arc<PetriNet>,
    pub net: Live,
    pub dropped: usize,
    reached: FxHashSet<Sym>,
    /// With `strangers`: every place some move of the full net needs or moves tokens from.
    felt: Option<FxHashSet<Sym>>,
}

impl Pruned {
    pub fn new<'a>(
        base: &Arc<PetriNet>,
        markings: impl IntoIterator<Item = &'a Marking>,
        strangers: bool,
    ) -> Self {
        let (live, reached) = closure(base, seeds(base, markings));
        let felt = strangers.then(|| {
            base.transitions
                .values()
                .flat_map(|t| {
                    needs(t)
                        .into_iter()
                        .chain(t.transfers.iter().map(|(a, _)| *a))
                })
                .collect()
        });
        Self {
            base: base.clone(),
            dropped: base.transitions.len() - live.len(),
            net: Live::new(Arc::new(pruned(base, &live))),
            reached,
            felt,
        }
    }

    /// Every seed of `marking` is inside the closed place set: nothing outside the pruned net can fire from it.
    pub fn covers(&self, marking: &Marking) -> bool {
        let outside: Vec<Sym> = seeds(&self.base, [marking])
            .into_iter()
            .filter(|p| !self.reached.contains(p))
            .collect();
        outside.is_empty()
            || self
                .felt
                .as_ref()
                .is_some_and(|felt| outside.iter().all(|p| !felt.contains(p)))
    }
}
