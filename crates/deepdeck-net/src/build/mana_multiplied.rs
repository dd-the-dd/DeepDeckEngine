//! "If you tap a permanent for mana, it produces twice as much of that mana instead": the mana abilities of the player who
//! controls such a static (CR 106.12, 614.1a).
//!
//! Each permanent with the static replaces the production once (CR 614.5), so two of them give four times the mana: the
//! factor is a power of the copies in play, which no arc weight says. So each move that taps its source for mana is written
//! once per number of copies the deck can put into play, and a guard keeps the one that fits.

use crate::build::core::Builder;
use crate::build::tools::{none_in, some_in};
use crate::cards::readers::controller_of_self;
use crate::expr::{Node, Term, least, unless};
use crate::net::Family;
use crate::{Expr, Guard, Ir, Sym, Transition, constant, lin, sym};

/// The static of a permanent that multiplies its controller's mana.
#[derive(Clone, Debug)]
pub struct ManaMultiplier {
    /// Its copies in play (`sources_in_play`).
    there: Sym,
    side: Sym,
    name: Sym,
    factor: f64,
}
/// The factor of "it produces N times as much of that mana instead", for its controller; None for another modifier.
pub fn mana_factor(modifier: &Ir) -> Option<f64> {
    let factor = modifier.get("factor").num()?;
    (modifier.kind() == "multiplyManaProduction"
        && controller_of_self(modifier.get("player"))
        && factor >= 1.0)
        .then_some(factor)
}
/// `k` times this weight.
fn times(weight: Expr, k: f64) -> Expr {
    match weight.node() {
        Node::Lin(sum) => lin(
            sum.constant * k,
            sum.terms.iter().map(|term| Term {
                coef: term.coef * k,
                ..*term
            }),
            sum.floor * k,
        ),
        Node::Least(a, b) => least(times(*a, k), times(*b, k)),
        Node::Unless(place, inner) => unless(*place, times(*inner, k)),
    }
}

impl Builder {
    /// Does the net play this modifier of `side`'s `name`? It is kept for `mana_multiplied`.
    pub fn multiplies_mana(&mut self, side: Sym, name: Sym, modifier: &Ir, there: Sym) -> bool {
        let Some(factor) = mana_factor(modifier) else {
            return false;
        };
        self.mana_multipliers.push(ManaMultiplier {
            there,
            side,
            name,
            factor,
        });
        true
    }

    /// The moves that tap a permanent for mana, once per number of the statics in play. Run once every mana move is built,
    /// before a land's mana is replaced by another one's (`land_mana_replaced`: the amount is compared once multiplied) and
    /// before the markers of the sources become their places (`sources_in_play`).
    pub fn mana_multiplied(&mut self) {
        for multiplier in std::mem::take(&mut self.mana_multipliers) {
            let ManaMultiplier {
                there,
                side,
                name,
                factor,
            } = multiplier;
            if self.adds_mana_beside(side) {
                // the mana another ability adds is its own, not the permanent's (CR 106.12a): a move holds the sum
                self.said("mana:multiplied:addedByTrigger");
            }
            let copies = self
                .counts
                .get(&side)
                .and_then(|held| held.get(&name))
                .copied()
                .unwrap_or(1)
                .max(1);
            for t in self.net.transitions.all() {
                if t.side != Some(side) || !t.is("mana") || !self.taps_for_mana(&t) {
                    continue;
                }
                let front = format!("mana:{side}");
                let kept = [
                    format!("retained:{side}:"), // (`restricted_mana` counts it apart, beside the pool)
                    format!("only:{side}:"),
                ];
                let made = |p: Sym| {
                    p == front.as_str()
                        || p.as_str()
                            .strip_prefix(front.as_str())
                            .is_some_and(|rest| rest.starts_with(':'))
                        || kept.iter().any(|kept| p.starts_with(kept))
                };
                if !t.outputs.iter().any(|(p, _)| p == front.as_str()) {
                    continue; // (it pays a cost, and puts nothing into the pool: convoke)
                }
                for n in 1..=copies {
                    let k = factor.powi(i32::try_from(n).unwrap_or(i32::MAX));
                    let mut way = Transition {
                        id: sym!("{}*{name}:{n}", t.id),
                        label: sym!("{} ({k} times as much)", t.label),
                        ..(*t).clone()
                    };
                    for (p, w) in &mut way.outputs {
                        if made(*p) {
                            *w = times(*w, k);
                        }
                    }
                    if n < copies {
                        let exact = constant(n as f64);
                        way.guards
                            .extend([Guard::ge(there, exact), Guard::le(there, exact)]);
                    } else if n == 1 {
                        way.guards.push(some_in(there));
                    } else {
                        way.guards.push(Guard::ge(there, constant(n as f64)));
                    }
                    self.net.add(way);
                }
                self.at(t.id)
                    .guards
                    .push(none_in(there).family(Family::Prohibition));
            }
        }
    }

    /// Does a card of this player add mana as a permanent is tapped for mana (`tapped_creature_mana`)?
    fn adds_mana_beside(&self, side: Sym) -> bool {
        self.sorted_definitions(side).iter().any(|(_, card)| {
            let mut rules = card.get("rules").items().iter();
            rules.any(|r| r.get("event").kind() == "controlledPermanentManaAbilityActivated")
        })
    }
}
