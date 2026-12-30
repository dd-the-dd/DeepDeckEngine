//! "Whenever a spell or ability an opponent controls destroys a noncreature permanent you control" (CR 701.8, 603.2): once
//! per permanent destroyed, those destroyed at once too, and seen by a source destroyed with them (CR 603.10a).

use super::core::Builder;
use super::tools::{parts, text_of};
use crate::cards::graph::other;
use crate::net::BIG_GUARD;
use crate::zones::BATTLEFIELD_ZONES;
use crate::{Expr, Ir, Sym, Transition, least, lin, sym};

/// The event of a permanent destroyed by what an opponent of its controller controls.
pub const DESTROYED_BY_FOE: &str = "opponentDestroyedControlledPermanent";

/// A trigger that waits for it: (its place, its side, its card, its rule, which permanents).
pub type Waiting = (Sym, Sym, Sym, i64, Ir);

impl Builder {
    /// Each move of the other player's that destroys such a permanent fires what watches it, once per copy there. Run once
    /// every move that destroys is written, before what reads a source in play is told where its copies are.
    pub fn destructions_watched(&mut self) {
        for (place, side, card, index, where_) in std::mem::take(&mut self.destroyed_watchers) {
            let there = self.on_battlefield(side, card);
            for t in self.net.transitions.all() {
                if t.side != Some(other(side)) {
                    continue;
                }
                if t.told("effect").text() == "destroyPermanent" {
                    let target = text_of(t.told("target"));
                    let hit = self.leaving(&t).into_iter().any(|(q, kind, _)| {
                        q == side && kind == target && self.destroyed_counts(side, kind, &where_)
                    });
                    if hit {
                        self.at(t.id).outputs.push((place, there));
                    }
                    continue;
                }
                let swept = self.swept_away(&t, side, &where_);
                if swept.is_empty() {
                    continue;
                }
                let several = (self.counts.get(&side)).and_then(|held| held.get(&card));
                if several.is_some_and(|n| *n > 1) {
                    // (each copy sees each permanent: a product no weight says)
                    let reading = self.reading;
                    self.now_reading(side, card, index);
                    self.said("trigger:opponentDestroyedControlledPermanent:several");
                    self.reading = reading;
                }
                let whole = there.as_lin().map_or(there, |held| {
                    let terms = held.terms.iter();
                    lin(0.0, terms.map(|t| (BIG_GUARD, t.place, false)), 0.0)
                });
                let each: Expr = lin(0.0, swept.into_iter().map(|p| (1.0, p, false)), 0.0);
                self.at(t.id).outputs.push((place, least(each, whole)));
            }
        }
    }

    /// Whether a permanent of `side`'s, a creature kind or another card, is one the trigger asks for.
    fn destroyed_counts(&self, side: Sym, kind: Sym, where_: &Ir) -> bool {
        match self.net.kinds.get(&(side, kind)) {
            Some(info) => {
                let definition = self.definition_of(side, kind, info);
                self.kind_accepts(Some(&definition), info, where_)
            }
            None => self.matches(&self.card_def(side, kind), where_),
        }
    }

    /// The places of `side`'s such permanents a "destroy each" of `t` empties (`destroy_each`).
    fn swept_away(&self, t: &Transition, side: Sym, where_: &Ir) -> Vec<Sym> {
        let held = |place: Sym| {
            let (zone, q, kind) = parts(place);
            (BATTLEFIELD_ZONES.contains(&zone) && side == *q && !kind.is_empty())
                .then(|| Sym::new(kind))
        };
        let cards = t.transfers.iter().filter(|(_, to)| to.starts_with("gy:"));
        let tokens = t.told("destroysTokens").items();
        let mut places: Vec<Sym> = cards
            .map(|(from, _)| *from)
            .chain(tokens.iter().filter_map(Ir::sym))
            .filter(|p| held(*p).is_some_and(|kind| self.destroyed_counts(side, kind, where_)))
            .collect();
        places.sort_unstable();
        places.dedup();
        let destroys = || {
            let card = self.card_of_move(t);
            card.get("rules").walk().iter().any(|node| {
                node.kind() == "destroyPermanent" && node.get("permanent").kind() == "eachPermanent"
            })
        };
        if places.is_empty() || !destroys() {
            return vec![];
        }
        places
    }
}
