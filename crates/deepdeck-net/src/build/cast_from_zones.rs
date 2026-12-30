//! Cards cast from another zone than the hand by a static ability of their own (CR 601.3b, 604.3): from exile, whatever
//! put them there. The graveyard: `own_graveyard_gates`.

use super::casts::Way;
use super::core::{Builder, card_of};
use super::tools::{one, parts, tok};
use crate::cards::readers::{GIVEN, kicker, own_casts_from};
use crate::kinds::owner_of;
use crate::zones::IN_PLAY_ZONES;
use crate::{Set, Sym, sym};

/// Where a move finds a card, or leaves it.
#[derive(Clone, Copy, PartialEq)]
enum Found {
    /// In a zone that is not exile.
    Elsewhere,
    /// In exile, with what may be done with it there.
    Exiled,
}

impl Builder {
    /// "You may cast this card from exile": the same cast from there, at its cost and its timing. Exile counts the card, and
    /// `exiled:side:card` names it (`exiled_by_name`).
    pub fn cast_from_exile(
        &mut self,
        side: Sym,
        name: Sym,
        definition: &crate::Ir,
        (suffix, reads, extra, cost): &Way,
    ) {
        let Some((_, rule)) = own_casts_from(definition, "exile").next() else {
            return;
        };
        if rule.get("condition").truthy() {
            self.said("castFromExile:condition");
            return;
        }
        if !suffix.is_empty() && !suffix.starts_with("@flash") {
            if !suffix.starts_with("@free") {
                self.said("castFromExile:otherCost");
            }
            return;
        }
        if kicker(definition).is_some() {
            self.said("castFromExile:kicker");
        }
        self.rule_place(sym!("exiled:{side}:{name}"), side);
        let built: Set<Sym> = self.net.transitions.ids().into_iter().collect();
        self.cast(
            side,
            name,
            definition,
            sym!("{suffix}@fromExile"),
            reads,
            extra,
            cost,
            "exiled".into(),
            "graveyard".into(),
            None,
            &[],
            None,
        );
        let (counted, exile) = (sym!("exiled:{side}"), sym!("exile:{side}"));
        for id in self.net.transitions.ids() {
            if !built.contains(&id) && self.net.transitions.need(id).takes(counted) {
                let inputs = self.at(id).inputs.iter_mut();
                inputs
                    .filter(|(p, _)| *p == counted)
                    .for_each(|arc| arc.0 = exile);
            }
        }
    }

    /// The card a place holds, when it is that one of that owner.
    fn found_in(&self, place: Sym, owner: Sym, card: Sym) -> Option<Found> {
        let (zone, side, held) = parts(place);
        if matches!(zone, "hand" | "gy" | "lib" | "aside") {
            return (owner == *side && card == *held).then_some(Found::Elsewhere);
        }
        if IN_PLAY_ZONES.contains(&zone) {
            let (side, kind) = (Sym::new(side), Sym::new(held));
            let its = match self.net.kinds.get(&(side, kind)) {
                Some(info) => !info.token && card_of(info, kind) == card,
                None => kind == card,
            };
            return (its && owner_of(side, kind) == owner).then_some(Found::Elsewhere);
        }
        let waits = GIVEN.iter().any(|given| place.starts_with(given))
            || matches!(zone, "playable" | "recast" | "adventure");
        let linked = zone == "held" && place.ends_with(&format!(":{owner}:{card}"))
            || zone == "suspended" && place.starts_with(&format!("suspended:{owner}:{card}:"))
            || waits && owner == *side && card == *held;
        linked.then_some(Found::Exiled)
    }

    /// Every move that exiles a card that may be cast from exile names it there, and every move that takes it out of exile
    /// takes that name. A move that exiles a card the net does not name is said. No move is added: it runs once every other
    /// pass is done with what the moves exile.
    pub fn exiled_by_name(&mut self) {
        let named: Vec<(Sym, Sym, Sym)> = self
            .net
            .places_from("exiled:")
            .into_iter()
            .map(|place| {
                let (_, owner, card) = parts(place);
                (place, Sym::new(owner), Sym::new(card))
            })
            .filter(|(_, _, card)| !card.is_empty())
            .collect();
        for (place, owner, card) in named {
            let (exile, own) = (sym!("exile:{owner}"), sym!("gy:{owner}:{card}"));
            let mut unnamed = false;
            for t in self.net.transitions.all() {
                if t.takes(place) {
                    continue; // its own cast from there
                }
                let whole = t.transfers.contains(&(sym!("gy:{owner}"), exile));
                let puts = whole || t.outputs.iter().any(|(p, _)| *p == exile);
                let takes = t.takes(exile);
                if puts == takes {
                    continue;
                }
                let found = |arc: Sym, how: Found| self.found_in(arc, owner, card) == Some(how);
                let lands = t.outputs.iter().any(|(p, _)| found(*p, Found::Elsewhere));
                if takes {
                    let aside = t.inputs.iter().any(|(p, _)| p.starts_with("aside:"));
                    let there = t.inputs.iter().any(|(p, _)| found(*p, Found::Exiled));
                    if !aside && (lands || there) {
                        self.at(t.id).inputs.push((place, one()));
                    }
                    continue;
                }
                if lands || t.transfers.iter().any(|(_, to)| to.starts_with("aside:")) {
                    continue; // it comes back in the same move
                }
                let mut put: Vec<_> = t
                    .inputs
                    .iter()
                    .filter(|(p, _)| found(*p, Found::Elsewhere))
                    .map(|(_, w)| (place, *w))
                    .collect();
                if whole && t.resets.contains(&own) {
                    put.push((place, tok(own)));
                }
                // a card of a hidden or uncounted zone that no arc names
                unnamed |= !whole
                    && ["lib", "hand", "gy"].iter().any(|zone| {
                        let (all, each) = (sym!("{zone}:{owner}"), format!("{zone}:{owner}:"));
                        t.takes(all) && !t.inputs.iter().any(|(p, _)| p.starts_with(&each))
                    });
                self.at(t.id).outputs.extend(put);
            }
            if unnamed {
                self.now_reading(owner, card, -1);
                self.said("castFromExile:unnamed");
                self.reading = None;
            }
        }
    }
}
