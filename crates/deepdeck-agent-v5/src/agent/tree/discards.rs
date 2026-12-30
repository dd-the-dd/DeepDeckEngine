//! Which cards are discarded, from my hand (at the end of the turn or as a spell or ability resolves) or from the opponent's
//! when I choose: one choice of all the cards. Each set is a position without them, played out over the next turns; equal
//! cards count once. The sets that look best go first, and the others follow until the time ends; too many to be listed are
//! searched (`sets`).

use super::sets::{Among, LISTED, told};
use super::{LEAST, V5, front, py_name, ranked};
use crate::agent::adversary::{candidates, card_ids, card_name};
use crate::agent::decision::{Action, Decision, attempt, text, whole};
use crate::agent::stack::{Pending, read_stack};
use crate::agent::value::{Found, TreeAgent, me};
use crate::search::turn_tree::{Tirage, TurnTree};
use deepdeck_net::cards::readers::mana_value;
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Ir, Map, Marking, Sym, ir, sym};
use std::rc::Rc;

const CLEANUP: &str = "cleanupDiscard:";
/// The Engine's names of a choice of cards to discard.
const ASKED: [&str; 2] = ["discardCards", "discardedCard"];

/// What is chosen among: the sets, each the cards it names, and the answer that takes one.
struct Sets {
    /// The player whose hand it is.
    side: Sym,
    of: Vec<Vec<Sym>>,
    /// In place of `of`, when there are too many.
    among: Option<Among>,
}

impl Sets {
    fn cards(&self) -> Vec<Sym> {
        let listed = self.of.iter().flatten().copied();
        listed
            .chain(self.among.iter().flat_map(Among::cards))
            .collect()
    }
}

impl TreeAgent {
    /// The cards to discard. None for any other question.
    pub(super) fn discards(&self, decision: &Decision) -> Option<Ir> {
        let request = decision.request_id;
        let cleanup = request.starts_with(CLEANUP);
        let choice = decision.choice();
        let named = format!("{request}:{}", text(choice.get("decisionId")));
        if !cleanup
            && !(decision.is("resolutionChoice")
                && named.split(':').any(|part| ASKED.contains(&part)))
        {
            return None;
        }
        let actions = decision.actions();
        if cleanup {
            // the rest of the cards chosen at once
            let left = self.discarding.borrow().clone();
            let next = left
                .iter()
                .find_map(|id| actions.iter().find(|a| a.card_instance_id() == Some(*id)));
            if let Some(next) = next {
                self.discarding
                    .borrow_mut()
                    .retain(|id| Some(*id) != next.card_instance_id());
                self.say(
                    decision,
                    next.label(),
                    format!("{}: with the cards chosen before it.", next.label()),
                    ir!({"model": V5}),
                );
                return Some(decision.choose(next));
            }
        }
        let sets = self.sets(decision, cleanup, &actions)?;
        let chosen = if let [only] = &sets.of[..] {
            self.count("discard.only");
            self.say(
                decision,
                called(decision, only),
                "The only cards there are to discard.".into(),
                ir!({"model": V5}),
            );
            only.clone()
        } else {
            let read = attempt(|| self.discards_weighed(decision, &sets).ok().flatten());
            read.unwrap_or_else(|error| {
                self.note(error);
                None
            })
            .unwrap_or_else(|| {
                self.count("discard.unread");
                let worth = |id: Sym| {
                    let card = decision.game.card(Some(id));
                    card.map_or(0.0, |c| mana_value(c.definition()))
                };
                let whole = |set: &Vec<Sym>| set.iter().map(|id| worth(*id)).sum::<f64>();
                let listed = first_max(sets.of.iter(), |set| whole(set)).cloned();
                let dearest = || sets.among.as_ref()?.dearest(&worth);
                let set = &listed.or_else(dearest).expect("a set");
                self.say(
                    decision,
                    called(decision, set),
                    "The position is not read: the dearest cards are discarded.".into(),
                    ir!({"model": V5, "unread": "discard"}),
                );
                set.clone()
            })
        };
        if cleanup {
            let first = actions
                .iter()
                .find(|a| a.card_instance_id() == chosen.first().copied())?;
            *self.discarding.borrow_mut() = chosen[1..].to_vec();
            return Some(decision.choose(first));
        }
        if choice.kind() == "cardSelection" {
            return Some(decision.choose_cards(&chosen));
        }
        let mut wanted = chosen;
        wanted.sort();
        let action = actions
            .iter()
            .find(|a| cards_of(decision, a) == wanted)
            .expect("a set is an option's");
        Some(decision.choose(action))
    }

    /// The sets of cards the question allows, those of the same names once. None when it is not a choice of cards of one hand.
    fn sets(&self, decision: &Decision, cleanup: bool, actions: &[Action]) -> Option<Sets> {
        let choice = decision.choice();
        let (from, least, most) = if cleanup {
            let hand: Vec<Sym> = actions
                .iter()
                .filter_map(Action::card_instance_id)
                .collect();
            let count = self.excess(decision, hand.len());
            (hand, count, count)
        } else if choice.kind() == "cardSelection" {
            let from = candidates(&choice);
            let bound = |key: &str, or: usize| {
                choice
                    .find(key)
                    .and_then(whole)
                    .map_or(or, |n| usize::try_from(n).unwrap_or(0))
                    .min(from.len())
            };
            let (least, most) = (bound("minimum", 0), bound("maximum", from.len()));
            (from, least, most)
        } else {
            (vec![], 0, 0)
        };
        let mut seen: Map<Vec<Sym>, Vec<Sym>> = Map::default();
        let mut many = None;
        if from.is_empty() {
            for action in actions {
                let ids = cards_of(decision, action);
                seen.entry(names_of(decision, &ids)).or_insert(ids);
            }
        } else {
            let asks = if cleanup { Ir::Null } else { choice };
            let among = Among::new(&from, (least, most), &|id| name_of(decision, id), asks);
            if among.count() > LISTED as f64 {
                many = Some(among);
            } else {
                for ids in among.all() {
                    seen.insert(names_of(decision, &ids), ids);
                }
            }
        }
        let of: Vec<Vec<Sym>> = seen.into_values().collect();
        let mut sets = Sets {
            side: me(),
            of,
            among: many,
        };
        let all = sets.cards();
        let in_hand = |mine: bool| {
            let mut hands = decision
                .game
                .players()
                .filter(|p| (p.get("id").py_str() == decision.player_id.as_str()) == mine);
            hands.any(|p| {
                let held = p.get("hand").items();
                all.iter()
                    .all(|id| held.iter().any(|c| *c.get("instanceId") == **id))
            })
        };
        if all.is_empty() {
            return None;
        }
        if !in_hand(true) {
            if !in_hand(false) {
                return None; // (cards of another zone: not a hand's)
            }
            sets.side = Sym::new("opponent");
        }
        Some(sets)
    }

    /// How many cards go at the end of the turn.
    fn excess(&self, decision: &Decision, held: usize) -> usize {
        let bare = decision.bare();
        let limit = attempt(|| {
            let seat = self.seat(&bare).ok()?;
            Some(seat.marking.at(Sym::new("handLimit:me")))
        });
        let limit = limit.ok().flatten().filter(|n| *n > 0.0).unwrap_or(7.0);
        held.saturating_sub(limit as usize).max(1)
    }

    fn discards_weighed(&self, decision: &Decision, sets: &Sets) -> Found<Option<Vec<Sym>>> {
        self.max_ms.set(self.full_ms); // (as much as a play: a reanimator's play is what it discards)
        self.begins();
        let bare = decision.bare();
        let seat = self.seat(&bare)?;
        let (tree, root) = (
            self.turn_tree(&seat, decision),
            Rc::new(seat.marking.clone()),
        );
        let side = sets.side;
        let known = |id: &Sym| root.at(sym!("hand:{side}:{}", name_of(decision, *id))) >= 1.0;
        if side != me() && !sets.cards().iter().all(known) {
            return Ok(None); // (the net does not know a card of their hand)
        }
        let under = self.under(decision, &tree, &root, "discard");
        let after = {
            let (tree, root) = (tree.clone(), root.clone());
            Rc::new(move |names: &[Sym], deal: &Tirage| {
                let (m, mut order) = tree.melange(&root, deal);
                *tree.root.borrow_mut() = root.clone();
                let m = tree.net.settle(&without(&tree, m, side, names));
                let left = under.iter().map(|p| &*p.obj);
                (tree.pile(m, left, &root, &mut order), order)
            })
        };
        let deals = self.deals(&bare, &root);
        let first = deals.get(0);
        let note = |names: &[Sym]| tree.note(&root, &after(names, &first).0, me());
        let count = sets
            .among
            .as_ref()
            .map_or(sets.of.len() as f64, Among::count);
        let (of, known) = match &sets.among {
            Some(among) => {
                let found =
                    among.looked(&mut |set| note(&names_of(decision, set)), &self.searching());
                let found = found.into_iter().take(self.within_reach());
                found.unzip()
            }
            None => (sets.of.clone(), vec![]),
        };
        let names: Vec<Rc<Vec<Sym>>> = of
            .iter()
            .map(|set| Rc::new(names_of(decision, set)))
            .collect();
        // the order: what each card is worth alone, then the set as a whole while a third of the time lasts
        let mut guess: Vec<(usize, f64)> = known.into_iter().enumerate().collect();
        if sets.among.is_none() {
            let whole_hand = note(&[]);
            let mut alone: Map<Sym, f64> = Map::default();
            for (i, names) in names.iter().enumerate() {
                let read = names.iter().all(|name| alone.contains_key(name));
                if !read && guess.len() > 1 && self.late() {
                    self.count("choice.notReached");
                    continue;
                }
                for name in names.iter() {
                    if !alone.contains_key(name) {
                        alone.insert(*name, note(&[*name]) - whole_hand);
                    }
                }
                let lost: f64 = names.iter().map(|name| alone[name]).sum();
                guess.push((i, whole_hand + lost));
            }
            guess.sort_by(|a, b| b.1.total_cmp(&a.1));
            let on = self.searching();
            for (looked, (i, value)) in guess.iter_mut().enumerate() {
                if !on(1.0, looked) {
                    break;
                }
                *value = note(&names[*i]);
            }
            guess.sort_by(|a, b| b.1.total_cmp(&a.1));
        }
        let key = |i: usize| sym!("discard {i}");
        let index: Map<Sym, usize> = guess.iter().map(|(i, _)| (key(*i), *i)).collect();
        let prior: Map<Sym, f64> = guess.iter().map(|(i, v)| (key(*i), *v)).collect();
        let labels: Map<Sym, Sym> = index
            .iter()
            .map(|(key, i)| (*key, called(decision, &of[*i])))
            .collect();
        let play = |key: Sym, deal: &Rc<Tirage>| {
            let (after, deal, names) = (after.clone(), deal.clone(), names[index[&key]].clone());
            self.game_of(&tree, &root, move || after(&names, &deal))
        };
        self.count("discard.weighed");
        let found = self.explore(
            &tree,
            &prior,
            &play,
            &bare,
            &root,
            &labels,
            None,
            Some(&deals),
        );
        let valued = found.as_ref().map_or(0, Map::len);
        if (valued as f64) < count {
            self.count("discard.notAllValued");
        }
        let found = found.unwrap_or_else(|| prior.clone());
        let best = *first_max(found.keys(), |key| found[*key]).expect("there is a set");
        let shown: Vec<String> = ranked(&found)
            .iter()
            .take(4)
            .map(|(key, v)| format!("{v:+.2} ({})", labels[key]))
            .collect();
        self.say(
            decision,
            labels[&best],
            format!(
                "Discard {}: {} over the next turns; {valued} of {} sets valued.",
                labels[&best],
                shown.join(", "),
                told(count)
            ),
            ir!({"model": V5, "valued": valued as i64, "sets": count}),
        );
        Ok(Some(of[index[&best]].clone()))
    }

    /// What resolves after the object that asks, none when it is not read (counted).
    pub(super) fn under(
        &self,
        decision: &Decision,
        tree: &TurnTree,
        root: &Rc<Marking>,
        kind: &str,
    ) -> Rc<Vec<Pending>> {
        let raw = &decision.game.raw;
        let asks = format!("{}:", decision.request_id);
        let under: Vec<Ir> = raw
            .get("stack")
            .items()
            .iter()
            .filter(|item| !asks.contains(&format!("{}:", item.get("id").py_str())))
            .cloned()
            .collect();
        let left = raw.with("stack", Ir::list(under));
        let under = read_stack(tree, root, &left, decision.player_id, &|what| {
            self.count(what)
        });
        if under.is_none() {
            self.count(&format!("{kind}.stackUnread"));
        }
        Rc::new(under.unwrap_or_default())
    }

    /// What each answer is worth at first sight, in this order, until the question's time is over: two at least, so that the
    /// answer is always one compared with another. Those not reached are counted, and are not among the answers.
    pub(super) fn in_time(
        &self,
        keys: impl Iterator<Item = Sym>,
        mut worth: impl FnMut(Sym) -> f64,
    ) -> Vec<(Sym, f64)> {
        let mut out = vec![];
        for key in keys {
            if out.len() > 1 && self.late() {
                self.count("choice.notReached");
                continue;
            }
            out.push((key, worth(key)));
        }
        out
    }

    /// Whether sets are still looked at: for a third of the time that is left, or `LISTED` of them when the work is counted.
    pub(super) fn searching(&self) -> impl Fn(f64, usize) -> bool + '_ {
        let (began, share) = (self.now(), self.left().max(0.0) / 3.0);
        move |part, looked| {
            if self.counted.is_some() {
                (looked as f64) < part * LISTED as f64
            } else {
                self.now() < began + part * share
            }
        }
    }

    /// How many sets the rest of the time plays out often enough to compare them.
    pub(super) fn within_reach(&self) -> usize {
        let playouts = match self.counted {
            Some(counted) => counted.turns as f64 / self.turns as f64,
            None => self.left().max(0.0) / self.cost.get(),
        };
        ((playouts / LEAST as f64) as usize).max(2)
    }
}

/// The position once these cards of `side`'s hand are in its graveyard.
fn without(tree: &TurnTree, mut m: Marking, side: Sym, names: &[Sym]) -> Marking {
    let mut step = |place: Sym, by: f64| {
        if tree.net.has(place) {
            let there = m.at(place) + by;
            m.set(place, there.max(0.0));
        }
    };
    for name in names {
        step(sym!("hand:{side}"), -1.0);
        step(sym!("hand:{side}:{name}"), -1.0);
        step(sym!("gy:{side}"), 1.0);
        step(sym!("gy:{side}:{name}"), 1.0);
        step(sym!("discarded:{side}"), 1.0);
    }
    m
}

fn name_of(decision: &Decision, id: Sym) -> Sym {
    Sym::new(front(&py_name(card_name(decision, id))))
}

fn names_of(decision: &Decision, ids: &[Sym]) -> Vec<Sym> {
    let mut names: Vec<Sym> = ids.iter().map(|id| name_of(decision, *id)).collect();
    names.sort();
    names
}

fn cards_of(decision: &Decision, action: &Action) -> Vec<Sym> {
    let mut ids: Vec<Sym> = card_ids(decision, action.decisions()).into_iter().collect();
    ids.sort();
    ids
}

fn called(decision: &Decision, ids: &[Sym]) -> Sym {
    if ids.is_empty() {
        return Sym::new("nothing");
    }
    let names: Vec<String> = names_of(decision, ids).iter().map(Sym::to_string).collect();
    Sym::from(names.join(" + "))
}
