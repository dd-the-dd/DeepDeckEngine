//! What a player owes at a later step: "at the beginning of your next upkeep, pay {2}{G}{G}. If you don't, you lose the
//! game" (the Pacts). The net has both ways, paid and unpaid; here they are played as the turns pass, and a position whose
//! debt will not be paid is worth a loss.

use crate::search::mover::Mover;
use crate::search::step::{MarkingKey, Moved, Step, marking_key};
use crate::search::win_share::{LATER, MEMO, OPEN, WALK, WinShare};
use deepdeck_net::pynum::{first_max, pymax};
use deepdeck_net::{Live, Map, Marking, Set, Sym, Transition, sym};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::sync::Arc;

/// The delayed triggers of a net (`later_triggers`) that may lose the game to their player.
#[derive(Default)]
pub struct Debts {
    /// By the place of the trigger once it is on the stack: its player, and the ways to resolve it.
    due: Map<Sym, (Sym, Vec<Arc<Transition>>)>,
    /// The places, waiting for the step or fired, whose trigger may lose its player the game.
    places: Vec<Sym>,
    /// The spells of each player that make mana.
    rituals: Map<Sym, Vec<Arc<Transition>>>,
    /// Who loses, by position.
    doomed: RefCell<FxHashMap<MarkingKey, Option<Sym>>>,
}

impl Debts {
    /// `TreeAgent::turned`
    pub fn turned(&self) {
        crate::later::drops(self.doomed.take());
    }
}

fn loses(t: &Transition) -> bool {
    t.told("loses").truthy()
}

impl Debts {
    pub fn of(net: &Live) -> Self {
        let listed = || net.transitions.values();
        let mut out = Self::default();
        for t in listed().filter(|t| t.is("trigger") && t.told("later").truthy()) {
            let fired = t.inputs.iter().map(|(p, _)| *p);
            let (Some(place), Some(side)) = (
                fired
                    .into_iter()
                    .find(|p| p.starts_with("trig:") && p.contains(":later:")),
                t.side,
            ) else {
                continue;
            };
            let held = out.due.entry(place).or_insert_with(|| (side, vec![]));
            held.1.push(t.clone());
            if loses(t) && !out.places.contains(&place) {
                out.places.push(place);
            }
        }
        // (the other delayed triggers wait for the turn's own search, as any trigger)
        out.due.retain(|_, (_, ways)| ways.iter().any(|t| loses(t)));
        if out.places.is_empty() {
            return out;
        }
        for t in listed() {
            for (from, to) in &t.transfers {
                if out.places.contains(to) && !out.places.contains(from) {
                    out.places.push(*from);
                }
            }
            if t.is("cast")
                && let Some(side) = t.side
            {
                let front = format!("mana:{side}");
                if t.outputs.iter().any(|(p, _)| p.starts_with(&front)) {
                    out.rituals.entry(side).or_default().push(t.clone());
                }
            }
        }
        out
    }

    pub fn owed(&self, marking: &Marking) -> bool {
        self.places.iter().any(|p| marking.at(*p) >= 1.0)
    }

    fn count(&self, marking: &Marking) -> f64 {
        self.places.iter().map(|p| marking.at(*p)).sum()
    }
}

/// What `value` is once its player loses at a later step: a loss, a little better than one now, the order kept.
fn lost_later(value: f64) -> f64 {
    LATER * value - (1.0 - LATER)
}

impl WinShare {
    /// A delayed trigger that waits, resolved by its player the way that is worth the most to it. None: none waits, or no
    /// way is open.
    pub(super) fn resolved(&self, marking: &Marking) -> Option<(Step, Marking)> {
        for (place, (side, ways)) in &self.debts.due {
            if marking.at(*place) < 1.0 {
                continue;
            }
            let seat = self.seat(*side);
            let mover = &*seat.all_my_moves;
            let mut open = self.resolutions(mover, marking, ways);
            if open.iter().all(|(t, _)| loses(t))
                && ways.iter().any(|t| loses(t))
                && let Some(paid) = self.paid_with_spells(mover, marking, ways, *side)
            {
                open.push(paid);
            }
            let best = first_max(open, |(t, after)| {
                (self.signed(marking, after, *side), t.id)
            });
            if let Some((t, after)) = best {
                return Some((Step::new(t.id), after));
            }
        }
        None
    }

    fn resolutions(
        &self,
        mover: &Mover,
        marking: &Marking,
        ways: &[Arc<Transition>],
    ) -> Vec<(Arc<Transition>, Marking)> {
        let moves: Vec<Moved> = mover.moves(marking, Some(ways), false, None, true, true);
        moves
            .into_iter()
            .filter_map(|(steps, after)| {
                let t = self.net.transitions.need(steps.last()?.transition);
                Some((t, self.net.settle(&after)))
            })
            .collect()
    }

    /// The trigger paid with the mana of spells cast while it waits (a ritual), when that is the only way.
    fn paid_with_spells(
        &self,
        mover: &Mover,
        marking: &Marking,
        ways: &[Arc<Transition>],
        side: Sym,
    ) -> Option<(Arc<Transition>, Marking)> {
        let rituals = self.debts.rituals.get(&side)?;
        let mut ahead = vec![marking.clone()];
        let mut seen: Set<MarkingKey> = [marking_key(marking)].into_iter().collect();
        while let Some(at) = ahead.pop() {
            self.check();
            for (_, after) in mover.moves(&at, Some(rituals), false, None, true, true) {
                let after = self.net.settle(&after);
                let paid = self
                    .resolutions(mover, &after, ways)
                    .into_iter()
                    .find(|(t, _)| !loses(t));
                if paid.is_some() {
                    return paid;
                }
                if seen.insert(marking_key(&after)) {
                    ahead.push(after);
                }
            }
        }
        None
    }

    /// Who loses the game to a debt of its own, when nobody does anything more: the turns pass until it is due.
    pub fn doomed(&self, marking: &Marking) -> Option<Sym> {
        if !self.debts.owed(marking) {
            return None;
        }
        let key = marking_key(marking);
        if let Some(known) = self.debts.doomed.borrow().get(&key) {
            return *known;
        }
        let mut current = self.net.settle(marking);
        let mut found = None;
        for _ in 0..2 * WALK {
            if self.result(&current, self.player).is_some() || !self.debts.owed(&current) {
                break;
            }
            let Some(stepped) = self.advanced(&current) else {
                // (a request the library does not name an answer to, a card to draw: the turns pass all the same)
                let asked = |p: &Sym| p.split(':').next().is_some_and(|z| z.ends_with("Req"));
                let rest: Marking = current.iter().filter(|(p, _)| !asked(p)).collect();
                if marking_key(&rest) == marking_key(&current) {
                    break;
                }
                current = self.net.settle(&rest);
                continue;
            };
            let t = self.net.transitions.need(stepped.0.transition);
            if loses(&t) {
                found = t.side;
                break;
            }
            // (a trigger with nothing to choose resolves with the pass into its step)
            if self.debts.count(&stepped.1) < self.debts.count(&current)
                && let Some(over) = self.result(&stepped.1, self.player)
            {
                found = match over {
                    v if v < 0.0 => Some(self.player),
                    v if v > 0.0 => Some(self.opponent),
                    _ => None,
                };
                break;
            }
            current = stepped.1.clone();
        }
        let mut held = self.debts.doomed.borrow_mut();
        if held.len() >= MEMO {
            held.clear();
        }
        held.insert(key, found);
        found
    }

    /// The same, when the player may still play a land this turn: it loses only if no land it can play pays.
    pub fn doomed_yet(&self, marking: &Marking) -> Option<Sym> {
        let side = self.doomed(marking)?;
        let (active, step) = self.where_(marking);
        if active != Some(side) || marking.at(sym!("landDrops:{side}")) < 1.0 || step > MAIN2 {
            return Some(side);
        }
        if step < MAIN1 {
            return None; // (its draw is to come)
        }
        let hand = format!("hand:{side}:");
        let named: f64 = marking
            .iter()
            .filter(|(p, _)| p.starts_with(&hand))
            .map(|(_, v)| v)
            .sum();
        if marking.at(sym!("hand:{side}")) > named {
            return None; // (a card not seen may be a land)
        }
        let saved = self
            .net
            .transitions
            .values()
            .filter(|t| t.is("land") && t.side == Some(side))
            .filter_map(|t| self.net.try_fire(marking, t))
            .any(|after| self.doomed(&self.net.settle(&after)).is_none());
        (!saved).then_some(side)
    }

    /// `value` for `player` at a position where `loser` will lose to its debt.
    pub fn with_debt(&self, value: f64, marking: &Marking, player: Sym, loser: Option<Sym>) -> f64 {
        let Some(loser) = loser.filter(|_| value.abs() < 1.0) else {
            return value;
        };
        if loser == player {
            return lost_later(value);
        }
        let hand = format!("hand:{loser}:");
        let named: f64 = marking
            .iter()
            .filter(|(p, _)| p.starts_with(&hand))
            .map(|(_, v)| v)
            .sum();
        if marking.at(sym!("hand:{loser}")) > named {
            pymax(value, OPEN) // (a card not seen may pay)
        } else {
            -lost_later(-value)
        }
    }

    /// Whether `t` leaves its player a debt.
    pub fn makes_debt(&self, t: &Transition) -> bool {
        t.outputs.iter().any(|(p, _)| self.debts.places.contains(p))
    }

    pub fn has_debts(&self) -> bool {
        !self.debts.places.is_empty()
    }
}

const MAIN1: i64 = crate::search::win_share::step_index("main1");
const MAIN2: i64 = crate::search::win_share::step_index("main2");

/// A score of `TurnTree::acquis` for a player who will lose to its debt: below every other, the order kept, so that a move
/// that gets it out of debt is worth everything.
pub fn in_debt(value: f64) -> f64 {
    if value <= -1.0 { -4.0 } else { value - 2.0 }
}

/// Such a score on the scale of the values.
pub fn on_scale(value: f64) -> f64 {
    if value <= -3.0 {
        -1.0
    } else if value < -1.0 {
        lost_later(value + 2.0)
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_debt_that_cannot_be_paid_is_a_loss_and_keeps_the_order() {
        let (worse, better) = (lost_later(-0.5), lost_later(0.5));
        assert!(-1.0 < worse && worse < better && better < -0.99);
        assert_eq!(on_scale(in_debt(0.5)), better);
        assert_eq!(on_scale(in_debt(-1.0)), -1.0);
        assert_eq!(on_scale(0.3), 0.3);
        assert!(in_debt(-1.0) < in_debt(-0.99) && in_debt(0.99) < -1.0);
    }
}
