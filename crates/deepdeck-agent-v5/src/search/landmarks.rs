//! Port of `landmarks.py` (68 live lines).

use deepdeck_net::expr::Node;
use deepdeck_net::relax::{HResult, Relaxation};
use deepdeck_net::{Expr, Family, Op, Set, Sym, Transition, sym};

/// `landmarks.py:22`
#[derive(Clone, Debug, Default)]
pub struct Landmarks {
    pub places: Set<Sym>,
    pub harmful: Set<Sym>,
    pub plan: Set<Sym>,
}

impl Landmarks {
    pub fn touches(&self, taken: &Set<Sym>, grown: &Set<Sym>) -> bool {
        taken.iter().any(|p| self.places.contains(p))
            || grown.iter().any(|p| self.harmful.contains(p))
    }
}

pub fn expr_places(e: Expr) -> Set<Sym> {
    e.reads()
}

pub fn arcs_of(t: &Transition) -> (Set<Sym>, Set<Sym>) {
    // `(w.constant() or 1.0) > 0`: a weight of 0 counts as 1
    let positive = |w: Expr| w.constant().filter(|c| *c != 0.0).unwrap_or(1.0) > 0.0;
    let mut taken: Set<Sym> = t
        .inputs
        .iter()
        .filter(|(_, w)| positive(*w))
        .map(|(p, _)| *p)
        .collect();
    taken.extend(t.resets.iter().copied());
    taken.extend(t.transfers.iter().map(|(a, _)| *a));
    (taken, t.outputs.iter().map(|(p, _)| *p).collect())
}

pub fn plan_landmarks(
    relaxation: &Relaxation,
    net: &deepdeck_net::PetriNet,
    result: &HResult,
) -> Landmarks {
    let mut places: Set<Sym> = Set::default();
    places.insert(sym!("Victory:{}", relaxation.player));
    let mut harmful: Set<Sym> = Set::default();
    let mut plan: Vec<Sym> = Vec::new();
    for tid in result.plan.keys() {
        match relaxation.pump_bodies.get(tid) {
            Some(body) => plan.extend(body.iter().copied()),
            None => plan.push(*tid),
        }
    }
    for tid in &plan {
        let t = net.transitions.need(*tid);
        for (p, w) in t.inputs.iter().chain(&t.reads) {
            places.insert(*p);
            harmful.extend(harmful_terms(*w));
        }
        if let Some((side, _)) = t.generic {
            places.insert(sym!("mana:{side}"));
        }
        for g in &t.guards {
            if g.op == Op::Ge {
                places.insert(g.place);
                harmful.extend(g.rhs.helpful(true));
            } else {
                harmful.insert(g.place);
                harmful.extend(g.rhs.helpful(false));
            }
            if g.family != Family::Structural {
                harmful.insert(g.place);
            }
        }
        for (_, w) in &t.outputs {
            harmful.extend(inhibitors(*w));
        }
    }
    harmful.retain(|p| !places.contains(p));
    Landmarks {
        places,
        harmful,
        plan: plan.into_iter().collect(),
    }
}

pub fn harmful_terms(weight: Expr) -> Set<Sym> {
    match weight.node() {
        Node::Lin(l) => l
            .terms
            .iter()
            .filter(|t| t.harmful || t.coef > 0.0)
            .map(|t| t.place)
            .collect(),
        Node::Unless(place, inner) => {
            let mut out = harmful_terms(*inner);
            out.insert(*place);
            out
        }
        Node::Least(a, b) => {
            let mut out = harmful_terms(*a);
            out.extend(harmful_terms(*b));
            out
        }
    }
}

pub fn inhibitors(weight: Expr) -> Set<Sym> {
    match weight.node() {
        Node::Lin(_) => Set::default(),
        Node::Unless(place, inner) => {
            let mut out = Set::default();
            out.insert(*place);
            out.extend(inhibitors(*inner));
            out
        }
        Node::Least(a, b) => {
            let mut out = inhibitors(*a);
            out.extend(inhibitors(*b));
            out
        }
    }
}

// Not used by v5, not ported: Landmarks.touched_by, verified_landmarks
