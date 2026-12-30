//! The objects given up when the Engine asks for a set of them and not for one of its options: they were too many to list. A
//! payment already weighed (`tolls`) has its set. For another one, and for "you may sacrifice any number of creatures" as a
//! creature enters, each set is the position it leaves: the sets are searched (`sets`), and the best ones are played out over the
//! next turns, beside a few that are always tried: none, all, those that bring more than they are.

use super::entries::entered;
use super::sets::{Among, told};
use super::taken::called;
use super::{V5, front};
use crate::agent::adversary::candidates;
use crate::agent::decision::{Decision, attempt, text, whole};
use crate::agent::value::{Found, TreeAgent, me, signed};
use crate::deck::card_sets::{admits, legal_set};
use crate::search::turn_tree::Tirage;
use deepdeck_net::cards::cast_profile::amount;
use deepdeck_net::cards::readers::mana_value;
use deepdeck_net::pynum::{first_max, round_to};
use deepdeck_net::{Ir, Map, Marking, Sym, ir, sym};
use std::rc::Rc;

/// The end of the Engine's name of a question that asks for the objects of a payment.
pub(super) const OBJECTS: &str = ":objects";
/// The sets played out at most.
const PLAYED_OUT: usize = 5;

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

/// The counters a card enters with for each object given up.
fn counters_each(card: &Ir) -> Vec<(Sym, f64)> {
    let rules = card.get("definition").get("rules").walk();
    let puts = rules.into_iter();
    let puts = puts.filter(|node| node.kind() == "putEnteringCounters");
    let each = puts.filter_map(|node| {
        let count = node.get("count");
        let each = match count.kind() {
            "decisionResult" => 1.0,
            "multiply" if count.get("right").kind() == "decisionResult" => {
                amount(count.get("left"), 0)? as f64
            }
            _ => return None,
        };
        Some((text(node.get("counter")), each))
    });
    each.collect()
}

/// The card with the counters it enters with for so many objects given up.
fn counted(card: &Ir, given: usize) -> Ir {
    let mut counters = card.get("counters").clone();
    for (name, each) in counters_each(card) {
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
        let (tree, root) = (
            self.turn_tree(&seat, decision),
            Rc::new(seat.marking.clone()),
        );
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
        // the sets played out: those always tried, then the best ones by the position alone
        let power = |id: &Sym| {
            let card = decision.game.card(Some(*id));
            card.map_or(0, |card| card.power()) as f64
        };
        let grows = counters_each(source).into_iter();
        let grows: f64 = grows
            .filter(|(name, _)| *name == *"+1/+1")
            .map(|(_, each)| each)
            .sum();
        let all: Vec<Sym> = among.cards().collect();
        let less = all.iter().copied().filter(|id| power(id) < grows);
        let tried = [vec![], less.collect(), all.clone()].into_iter();
        let mut sets: Vec<Vec<Sym>> = tried.filter(|set| among.allows(set)).collect();
        let sorted = |set: &[Sym]| {
            let mut set = set.to_vec();
            set.sort();
            set
        };
        for (set, _) in found.into_iter().take(PLAYED_OUT) {
            if !sets.iter().any(|held| sorted(held) == sorted(&set)) {
                sets.push(set);
            }
        }
        sets.truncate(PLAYED_OUT);
        // (worth the same: the fewest objects, told first)
        sets.sort_by_key(Vec::len);
        sets.dedup();
        if sets.is_empty() {
            return Ok(None);
        }
        let there: Map<Sym, Rc<Marking>> = sets
            .iter()
            .enumerate()
            .map(|(at, set)| {
                let there = self.planner.marking(&seat.net, &bare.at(left(set)));
                (sym!("gives {at}"), Rc::new(there))
            })
            .collect();
        let there = Rc::new(there);
        // (what it entered with has left the stack, or what asks is resolving: the rest is still to resolve)
        let under = self.under(decision, &tree, &root, "given");
        let after = {
            let (tree, root, there) = (tree.clone(), root.clone(), there.clone());
            Rc::new(move |key: Sym, deal: &Tirage| {
                *tree.root.borrow_mut() = root.clone();
                let (m, mut order) = tree.melange(&there[&key], deal);
                let left = under.iter().map(|object| &*object.obj);
                (tree.pile(m, left, &root, &mut order), order)
            })
        };
        let deals = self.deals(&bare, &root);
        let first = deals.get(0);
        let prior: Map<Sym, f64> = there
            .keys()
            .map(|key| (*key, tree.note(&root, &after(*key, &first).0, me())))
            .collect();
        let labels: Map<Sym, Sym> = there
            .keys()
            .zip(&sets)
            .map(|(key, set)| (*key, sym!("give up {}", set.len())))
            .collect();
        let play = |key: Sym, deal: &Rc<Tirage>| {
            let (after, deal) = (after.clone(), deal.clone());
            self.game_of(&tree, &root, move || after(key, &deal))
        };
        let played = self
            .explore(
                &tree,
                &prior,
                &play,
                &bare,
                &root,
                &labels,
                None,
                Some(&deals),
            )
            .unwrap_or_else(|| prior.clone());
        let score = |key: &Sym| {
            let score = played.get(key).copied();
            round_to(score.unwrap_or(f64::NEG_INFINITY), 9)
        };
        let keys = there.keys().zip(&sets);
        let (key, set) = first_max(keys, |(key, _)| score(key)).expect("a set is played out");
        let worth = score(key);
        self.count("given.weighed");
        let name = text(source.get("definition").get("name"));
        self.say(
            decision,
            called(decision, set),
            format!(
                "{name}: {} given up ({}); {looked} sets looked at, {} offered.",
                set.len(),
                signed(worth),
                told(among.count())
            ),
            ir!({"model": V5, "looked": i64::from(looked), "sets": among.count()}),
        );
        Ok(Some(set.clone()))
    }
}
