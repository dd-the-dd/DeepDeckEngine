//! A payment of objects a player chooses ("unless you sacrifice any number of creatures with total power 12 or greater", the
//! net's `toll:`): what may be given up, and the position each choice leaves. The sets are looked for as those of cards are
//! (`Among`): all of them when they are few, never one by one when they are many.

use crate::agent::tree::sets::Among;
use deepdeck_net::{Expr, Ir, Live, Map, Marking, Sym, Transition, constant, ir, sym};
use std::sync::Arc;

/// An object, or several alike, that may be given up.
pub struct Way {
    /// The net's move that chooses one.
    pub choose: Arc<Transition>,
    held: Sym,
    mark: Sym,
    /// The cards of a hand that are not known, beside those that are.
    beside: bool,
    /// A copy of the permanent that asks. That one is no payment: "another", or it goes as when nothing is paid.
    itself: bool,
    worth: Expr,
}

pub struct Toll {
    pub place: Sym,
    pub side: Sym,
    paid: Arc<Transition>,
    refused: Arc<Transition>,
    pub ways: Vec<Way>,
    least: usize,
    most: Option<usize>,
    total: Option<f64>,
}

impl Toll {
    /// Every payment of this kind the net knows.
    pub fn all(net: &Live) -> Vec<Self> {
        let mut moves: Map<Sym, Vec<Arc<Transition>>> = Map::default();
        for t in net.transitions.values().filter(|t| t.told("toll").truthy()) {
            if let Some(place) = t.told("owes").sym() {
                moves.entry(place).or_default().push(t.clone());
            }
        }
        moves
            .into_iter()
            .filter_map(|(place, moves)| Self::of(place, moves))
            .collect()
    }

    fn of(place: Sym, moves: Vec<Arc<Transition>>) -> Option<Self> {
        let (mut paid, mut refused, mut ways) = (None, None, vec![]);
        let sum = sym!("{place}:total");
        for t in moves {
            if t.told("tollPaid").truthy() {
                paid = Some(t);
            } else if let Some(held) = t.told("tollHeld").sym() {
                let worth = t.outputs.iter().find(|(p, _)| *p == sum);
                ways.push(Way {
                    held,
                    mark: t.told("tollMark").sym()?,
                    beside: t.told("tollBeside").truthy(),
                    itself: t.told("tollItself").truthy(),
                    worth: worth.map_or(constant(0.0), |(_, w)| *w),
                    choose: t,
                });
            } else {
                refused = Some(t);
            }
        }
        let paid = paid?;
        Some(Self {
            place,
            side: paid.side?,
            refused: refused?,
            ways,
            least: paid.told("tollLeast").num().unwrap_or(0.0) as usize,
            most: paid.told("tollMost").num().map(|most| most as usize),
            total: paid.told("tollTotal").num(),
            paid,
        })
    }

    /// Whether the permanent that asks is no payment (`Way::itself`).
    pub fn spares_itself(&self) -> bool {
        self.ways.iter().any(|way| way.itself)
    }

    pub fn waits(&self, marking: &Marking) -> bool {
        marking.at(self.place) >= 1.0
    }

    /// The sets of objects there that pay, each object told by its way (`way_of`). None when there are too few.
    pub(crate) fn among(&self, marking: &Marking) -> Option<Among> {
        let mut there: Vec<i64> = self
            .ways
            .iter()
            .map(|way| marking.at(way.held) as i64)
            .collect();
        let known: i64 = (self.ways.iter().zip(&there))
            .filter(|(way, _)| !way.beside)
            .map(|(_, n)| n)
            .sum();
        for (way, n) in self.ways.iter().zip(&mut there) {
            if way.beside {
                *n -= known;
            }
        }
        // (the one that asks is not given up: it has just come, or any of them is it)
        let mut copies = (0..there.len()).filter(|i| self.ways[*i].itself && there[*i] > 0);
        let new = |i: &usize| self.ways[*i].held.starts_with("new:");
        let asks = copies.clone().find(new).or_else(|| copies.next());
        if let Some(asks) = asks {
            there[asks] -= 1;
        }
        let from: Vec<Sym> = there
            .iter()
            .enumerate()
            .flat_map(|(i, n)| (0..*n).map(move |k| sym!("{i}.{k}")))
            .collect();
        if from.len() < self.least {
            return None;
        }
        let choice = self.total.map_or(Ir::Null, |total| {
            let worth = |id: &Sym| Ir::Float(self.ways[way_of(*id)].worth.value(marking));
            let values: Map<Sym, Ir> = from.iter().map(|id| (*id, worth(id))).collect();
            let rule =
                ir!({"kind": "totalAtLeast", "value": total}).with("values", Ir::map(values));
            let bounds = ir!({"minimum": self.least as i64, "maximum": from.len() as i64});
            bounds.with("setConstraints", Ir::list([rule]))
        });
        let most = self.most.unwrap_or(from.len());
        let name = |id: Sym| sym!("{}", way_of(id));
        let among = Among::new(&from, (self.least, most), &name, choice);
        Some(among)
    }

    /// The position once these are given up, whatever they add up to.
    pub fn given(&self, net: &Live, marking: &Marking, set: &[Sym]) -> Marking {
        let mut m = marking.clone();
        m.set(self.place, 0.0);
        if !self.paid.outputs.is_empty() {
            // what paying brings ("when you do"), said of the number given up
            let chosen = marking.with(sym!("{}:count", self.place), set.len() as f64);
            for (place, brought) in &self.paid.outputs {
                m.add(*place, brought.value(&chosen));
            }
        }
        for id in set {
            m.add(self.ways[way_of(*id)].mark, 1.0);
        }
        net.settle(&m)
    }

    /// The position once nothing is.
    pub fn refused(&self, net: &Live, marking: &Marking) -> Marking {
        net.settle(&net.fire(marking, &self.refused))
    }
}

/// The objects of `Toll::among` given up in these ways.
pub fn objects_of(ways: &[usize]) -> Vec<Sym> {
    let before = |i: usize| ways[..i].iter().filter(|way| **way == ways[i]).count();
    let objects = ways.iter().enumerate();
    objects
        .map(|(i, way)| sym!("{way}.{}", before(i)))
        .collect()
}

/// The way an object of `Toll::among` is given up.
pub fn way_of(id: Sym) -> usize {
    let (way, _) = id.as_str().split_once('.').expect("an object of a toll");
    way.parse().expect("a way of a toll")
}
