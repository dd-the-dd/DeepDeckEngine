//! "Untap up to four target artifacts and/or creatures" (CR 701.26b): the permanents are the targets of the spell, any that
//! its filter accepts, whoever controls them. The spell leaves a token for each (`untapChosen:side:card`), each untaps one
//! tapped permanent, all of them before its controller does anything else (CR 608.2).

use super::core::Builder;
use super::tools::{none_in, one, some_in};
use crate::cards::graph::other;
use crate::cards::readers::{controller_of_self, is_type};
use crate::net::Family;
use crate::{Expr, Ir, Sym, Transition, constant, ir, sym};

const CHOSEN: &str = "untapChosen:";

/// What a spell untaps: the place of its tokens, its controller, its card, whose permanents, which ones.
pub type Untapped = (Sym, Sym, Sym, Vec<Sym>, Ir);

fn whole(count: &Ir) -> Option<f64> {
    let held = if count.kind() == "integer" {
        count.get("value")
    } else {
        count
    };
    held.num().filter(|n| *n >= 1.0)
}

impl Builder {
    /// The tokens of an `untapPermanents` of the targets of the spell being read; None for objects chosen another way, a
    /// number the card does not give, a least number of targets.
    pub fn untap_targets(&mut self, side: Sym, rule: &Ir, effect: &Ir) -> Option<(Sym, Expr)> {
        let objects = effect.get("objects");
        let (card, _) = self.reading?;
        if objects.kind() != "chosenTargets" {
            return None;
        }
        let decisions = rule.get("declaration").get("decisions").items();
        let choice = decisions
            .iter()
            .find(|d| d.get("id") == objects.get("id"))?;
        let (asked, least) = (choice.get("candidates"), choice.get("minimum"));
        let least = if least.kind() == "integer" {
            least.get("value")
        } else {
            least
        };
        if asked.kind() != "permanents" || least.num() != Some(0.0) {
            return None;
        }
        let most = whole(choice.get("maximum"))?;
        let whose = asked.get("controller");
        let owners = match whose.kind() {
            _ if !whose.truthy() => vec![side, other(side)],
            "opponent" | "opponentsOf" => vec![other(side)],
            _ if controller_of_self(whose) => vec![side],
            _ => return None,
        };
        let place = self.rule_place(sym!("{CHOSEN}{side}:{card}"), side);
        if !self.untapped_targets.iter().any(|(p, ..)| *p == place) {
            let where_ = asked.get("where").clone();
            self.untapped_targets
                .push((place, side, card, owners, where_));
        }
        Some((place, constant(most)))
    }

    /// The moves that spend those tokens, and the one that leaves the rest. A creature tapped to attack stays in the combat
    /// untapped: the net keeps no such attacker apart, said. Run once every kind and every move is there: the last loop makes
    /// its controller choose before anything else (as `untaps_at_once`).
    pub fn chosen_untaps(&mut self) {
        for (place, side, card, owners, where_) in self.untapped_targets.clone() {
            let told = ir!({"card": card, "path": "untapPermanents"});
            self.net.add(Transition {
                guards: vec![some_in(place)],
                resets: vec![place],
                provenance: told.clone(),
                ..Transition::new(
                    sym!("untapChosen:{side}:{card}:done"),
                    "untap",
                    Some(side),
                    Some(card),
                    sym!("{card} untaps nothing more"),
                )
            });
            let (mut names, mut attackers) = (vec![], false);
            for ((q, kind), info) in self.sorted_kinds() {
                let definition = self.definition_of(q, kind, &info);
                if owners.contains(&q) && self.kind_accepts(Some(&definition), &info, &where_) {
                    names.push((q, kind));
                    attackers = true;
                }
            }
            for q in owners {
                for (name, definition) in self.sorted_definitions(q) {
                    if !is_type(&definition, "Creature".into())
                        && !names.contains(&(q, name))
                        && (!where_.truthy() || self.matches(&definition, &where_))
                    {
                        names.push((q, name));
                    }
                }
            }
            for (q, name) in names {
                let tapped = sym!("tapped:{q}:{name}");
                if !self.net.has(tapped) {
                    continue; // no tapped permanent of that name (an instant, a card never tapped)
                }
                self.net.add(Transition {
                    inputs: vec![(place, one()), (tapped, one())],
                    outputs: vec![(sym!("bf:{q}:{name}"), one())],
                    provenance: told.clone(),
                    ..Transition::new(
                        sym!("untapChosen:{side}:{card}:{q}:{name}"),
                        "untap",
                        Some(side),
                        Some(card),
                        sym!("{card} untaps {name} ({q})"),
                    )
                });
            }
            if attackers {
                self.now_reading(side, card, -1);
                self.said("untap:attacking");
                self.reading = None;
            }
        }
        for (place, side, ..) in self.untapped_targets.clone() {
            for t in self.net.transitions.all() {
                if t.side == Some(side)
                    && !t.urgent
                    && !t.inputs.iter().any(|(p, _)| *p == place)
                    && !t.guards.iter().any(|g| g.place == place)
                {
                    let waits = none_in(place).family(Family::Prohibition);
                    self.at(t.id).guards.push(waits);
                }
            }
        }
    }
}
