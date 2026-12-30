//! The objects given up when the Engine asks for a set of them and not for one of its options: they were too many to list. A
//! payment already weighed (`tolls`) has its set. For another one, and for "you may sacrifice any number of creatures" as a
//! creature enters, each set is the position it leaves; the sets are searched (`sets`), and the best one is the answer.

use super::entries::entered;
use super::sets::{Among, told};
use super::taken::called;
use super::{V5, front};
use crate::agent::adversary::{candidates, card_name};
use crate::agent::decision::{Card, Decision, attempt, text, whole};
use crate::agent::value::{Found, TreeAgent, me, signed};
use crate::deck::card_sets::{admits, legal_set};
use deepdeck_net::cards::readers::mana_value;
use deepdeck_net::pynum::{first_max, round_to};
use deepdeck_net::{Ir, Sym, ir, sym};
use std::cmp::Reverse;

/// The end of the Engine's name of a question that asks for the objects of a payment.
pub(super) const OBJECTS: &str = ":objects";

/// Where the objects chosen go, or what becomes of them.
fn goes(rules: &Ir, entering: bool) -> Option<&'static str> {
    let found = rules.walk().into_iter().find_map(|node| {
        let told = match node.kind() {
            "sacrificeEntryChoices" | "discardEntryChoices" => (true, "graveyard"),
            "revealEntryChoices" => (true, "kept"),
            "forage" | "exileCardsWithTotalManaValue" => (false, "exile"),
            "putCardsInLibrary" => (false, "library"),
            "tapPermanents" => (false, "tapped"),
            "payChosenObjects" => {
                let action = text(node.get("action"));
                let to = match action.as_str() {
                    "sacrifice" | "discard" => "graveyard",
                    "returnToOwnersHand" => "hand",
                    "tap" => "tapped",
                    "exile" => "exile",
                    _ => return None,
                };
                (false, to)
            }
            _ => return None,
        };
        (told.0 == entering).then_some(told.1)
    });
    // (the only other set asked for as a card enters: the lands sacrificed for it)
    found.or(entering.then_some("graveyard"))
}

/// The observation once these objects went there. A token that leaves the battlefield is no more.
fn without(raw: &Ir, ids: &[Sym], to: &str) -> Ir {
    if to == "kept" {
        return raw.clone();
    }
    let given = |card: &Ir| {
        let id = card.get("instanceId").sym();
        id.is_some_and(|id| ids.contains(&id))
    };
    let seats = raw.get("players").items().iter().map(|seat| {
        if to == "tapped" {
            let there = seat.get("battlefield").items().iter();
            let there = there.map(|card| {
                if given(card) {
                    card.with("tapped", true)
                } else {
                    card.clone()
                }
            });
            return seat.with("battlefield", Ir::list(there.collect::<Vec<Ir>>()));
        }
        let (mut out, mut gone) = (seat.clone(), vec![]);
        for zone in ["battlefield", "hand", "graveyard"] {
            let held = seat.get(zone).items();
            if !held.iter().any(given) {
                continue;
            }
            let (taken, kept): (Vec<Ir>, Vec<Ir>) = held.iter().cloned().partition(given);
            let token = |card: &Ir| {
                card.get("isToken").truthy() || card.get("definition").get("isToken").truthy()
            };
            gone.extend(taken.into_iter().filter(|card| !token(card)));
            out = out.with(zone, Ir::list(kept));
        }
        if gone.is_empty() {
            return out;
        }
        let mut there = out.get(to).items().to_vec();
        there.extend(gone);
        out.with(to, Ir::list(there))
    });
    raw.with("players", Ir::list(seats.collect::<Vec<Ir>>()))
}

/// The card with the counters it enters with for so many objects given up.
fn counted(card: &Ir, given: usize) -> Ir {
    let mut counters = card.get("counters").clone();
    for node in card.get("definition").get("rules").walk() {
        if node.kind() != "putEnteringCounters" {
            continue;
        }
        let count = node.get("count");
        let each = match count.kind() {
            "decisionResult" => 1.0,
            "multiply" if count.get("right").kind() == "decisionResult" => {
                count.get("left").num().unwrap_or(0.0)
            }
            _ => 0.0,
        };
        let name = text(node.get("counter"));
        let held = counters.get(name.as_str()).num().unwrap_or(0.0);
        counters = counters.with(name, (held + each * given as f64) as i64);
    }
    card.with("counters", counters)
}

impl TreeAgent {
    /// The objects asked for. None for any other question.
    pub(super) fn given_up(&self, decision: &Decision) -> Option<Ir> {
        let choice = decision.choice();
        let entering = decision.is("replacementChoice");
        let paying = decision.request_id.as_str().ends_with(OBJECTS);
        if choice.kind() != "cardSelection" || !(entering || paying) {
            return None;
        }
        let from = candidates(&choice);
        let bound = |key: &str, or: usize| {
            let told = choice.find(key).and_then(whole);
            told.map_or(or, |n| usize::try_from(n).unwrap_or(0))
                .min(from.len())
        };
        let (least, most) = (bound("minimum", 0), bound("maximum", from.len()));
        let owed = self.to_give.borrow().clone();
        if let Some((_, set)) = owed.filter(|(asked, _)| *asked == decision.request_id) {
            let legal = (least..=most).contains(&set.len())
                && set.iter().all(|id| from.contains(id))
                && admits(&choice, &set);
            if legal {
                self.count("given.planned");
                return Some(decision.choose_cards(&set));
            }
        }
        let source = decision.raw().get("sourceCard").clone();
        let name = text(source.get("definition").get("name"));
        let read = attempt(|| {
            let kind = |id: Sym| {
                let card = decision.game.card(Some(id));
                card.map_or(id, |c| {
                    sym!("{}|{}|{}", front(&c.name()), c.tapped(), c.power())
                })
            };
            let among = Among::new(&from, (least, most), &kind, choice.clone());
            self.given_weighed(decision, &source, entering, &among)
                .ok()
                .flatten()
        });
        let read = read.unwrap_or_else(|error| {
            self.note(error);
            None
        });
        if let Some(set) = read {
            return Some(decision.choose_cards(&set));
        }
        // (a stated rule: as few as is allowed, the least dear)
        self.count(&format!("given.unread.{name}"));
        let worth = |id: &Sym| {
            let card = decision.game.card(Some(*id));
            card.map_or(0.0, |c| 1.0 + mana_value(c.definition()))
        };
        let mut cheap = from.clone();
        cheap.sort_by(|a, b| worth(a).total_cmp(&worth(b)));
        let set = legal_set(&choice, &cheap[..least], &cheap);
        self.say(
            decision,
            called(decision, &set),
            format!("{name}: what it takes is not read; as little as is allowed is given up."),
            ir!({"model": V5, "unread": name}),
        );
        Some(decision.choose_cards(&set))
    }

    /// The set that leaves the best position. None when where its objects go is not read.
    fn given_weighed(
        &self,
        decision: &Decision,
        source: &Ir,
        entering: bool,
        among: &Among,
    ) -> Found<Option<Vec<Sym>>> {
        let Some(to) = goes(source.get("definition").get("rules"), entering) else {
            return Ok(None);
        };
        self.max_ms.set(self.full_ms); // (as much as a play: what is given up may be the reason of the play)
        self.begins();
        let bare = decision.bare();
        let seat = self.seat(&bare)?;
        let (tree, root) = (self.turn_tree(&seat, decision), seat.marking.clone());
        let left = |ids: &[Sym]| {
            let raw = without(&bare.game.raw, ids, to);
            if entering {
                entered(&bare.at(raw), &counted(source, ids.len()), false, 0.0)
            } else {
                raw
            }
        };
        let mut looked = 0;
        let found = among.looked(
            &mut |ids| {
                looked += 1;
                let there = self.planner.marking(&seat.net, &bare.at(left(ids)));
                tree.note(&root, &there, me())
            },
            &self.searching(),
        );
        // (worth the same: the fewest objects)
        let better = |(set, worth): &&(Vec<Sym>, f64)| (round_to(*worth, 9), Reverse(set.len()));
        let Some((set, worth)) = first_max(found.iter(), better) else {
            return Ok(None);
        };
        self.count("given.weighed");
        let name = text(source.get("definition").get("name"));
        self.say(
            decision,
            called(decision, set),
            format!(
                "{name}: {} given up ({}); {looked} sets looked at, {} offered.",
                set.len(),
                signed(*worth),
                told(among.count())
            ),
            ir!({"model": V5, "looked": i64::from(looked), "sets": among.count()}),
        );
        Ok(Some(set.clone()))
    }
}
