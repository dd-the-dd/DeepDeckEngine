//! Which cards are discarded, from my hand (at the end of the turn or as a spell or ability resolves) or from the opponent's
//! when I choose: one choice of all the cards. Each set is a position without them, played out over the next turns; equal
//! cards count once. The sets that look best go first, and the others follow until the time ends.

use super::{V5, front, py_name, ranked};
use crate::agent::adversary::{candidates, card_ids, card_name};
use crate::agent::decision::{Action, Decision, attempt, text, whole};
use crate::agent::stack::read_stack;
use crate::agent::value::{Found, TreeAgent, me};
use crate::deck::card_sets::admits;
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
                let worth = |set: &Vec<Sym>| {
                    set.iter()
                        .filter_map(|id| decision.game.card(Some(*id)))
                        .map(|c| mana_value(c.definition()))
                        .sum::<f64>()
                };
                let set = first_max(sets.of.iter(), |set| worth(set)).expect("a set");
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
        if from.is_empty() {
            for action in actions {
                let ids = cards_of(decision, action);
                seen.entry(names_of(decision, &ids)).or_insert(ids);
            }
        } else {
            let sets = sets_among(&from, (least, most), &|id| name_of(decision, id), &|ids| {
                cleanup || admits(&choice, ids)
            });
            for ids in sets {
                seen.insert(names_of(decision, &ids), ids);
            }
        }
        let of: Vec<Vec<Sym>> = seen.into_values().collect();
        let all: Vec<Sym> = of.iter().flatten().copied().collect();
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
        if of.is_empty() || all.is_empty() {
            return None;
        }
        let side = if in_hand(true) {
            me()
        } else if in_hand(false) {
            Sym::new("opponent")
        } else {
            return None; // (cards of another zone: not a hand's)
        };
        Some(Sets { side, of })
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
        let known = |set: &Vec<Sym>| {
            set.iter()
                .all(|id| root.at(sym!("hand:{side}:{}", name_of(decision, *id))) >= 1.0)
        };
        if side != me() && !sets.of.iter().all(known) {
            return Ok(None); // (the net does not know a card of their hand)
        }
        // what resolves after the object that asks
        let raw = &decision.game.raw;
        let asks = format!("{}:", decision.request_id);
        let under: Vec<Ir> = raw
            .get("stack")
            .items()
            .iter()
            .filter(|item| !asks.contains(&format!("{}:", item.get("id").py_str())))
            .cloned()
            .collect();
        let under = read_stack(
            &tree,
            &root,
            &raw.with("stack", Ir::list(under)),
            decision.player_id,
        );
        if under.is_none() {
            self.count("discard.stackUnread");
        }
        let under = Rc::new(under.unwrap_or_default());
        let names: Vec<Rc<Vec<Sym>>> = sets
            .of
            .iter()
            .map(|set| Rc::new(names_of(decision, set)))
            .collect();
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
        // the order: what each card is worth alone, then the set as a whole while a third of the time lasts
        let whole_hand = note(&[]);
        let mut alone: Map<Sym, f64> = Map::default();
        for name in names.iter().flat_map(|names| names.iter()) {
            if !alone.contains_key(name) {
                alone.insert(*name, note(&[*name]) - whole_hand);
            }
        }
        let mut guess: Vec<(usize, f64)> = names
            .iter()
            .enumerate()
            .map(|(i, names)| {
                let lost: f64 = names.iter().map(|name| alone[name]).sum();
                (i, whole_hand + lost)
            })
            .collect();
        guess.sort_by(|a, b| b.1.total_cmp(&a.1));
        let until = self.now() + self.left().max(0.0) / 3.0;
        let mut looked = 0;
        for (i, value) in &mut guess {
            if self.now() > until || self.counted.is_some() && looked >= COUNTED {
                break;
            }
            *value = note(&names[*i]);
            looked += 1;
        }
        guess.sort_by(|a, b| b.1.total_cmp(&a.1));
        let key = |i: usize| sym!("discard {i}");
        let index: Map<Sym, usize> = guess.iter().map(|(i, _)| (key(*i), *i)).collect();
        let prior: Map<Sym, f64> = guess.iter().map(|(i, v)| (key(*i), *v)).collect();
        let labels: Map<Sym, Sym> = index
            .iter()
            .map(|(key, i)| (*key, called(decision, &sets.of[*i])))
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
        if valued < prior.len() {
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
                prior.len()
            ),
            ir!({"model": V5, "valued": valued as i64, "sets": prior.len() as i64}),
        );
        Ok(Some(sets.of[index[&best]].clone()))
    }
}

/// The sets looked at before any is played out, when the work is counted and not timed.
const COUNTED: usize = 200;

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

/// The sets of `least` to `most` of these cards that are allowed; of cards of one name, which one is no matter.
pub(super) fn sets_among(
    from: &[Sym],
    (least, most): (usize, usize),
    name: &dyn Fn(Sym) -> Sym,
    allowed: &dyn Fn(&[Sym]) -> bool,
) -> Vec<Vec<Sym>> {
    let mut kinds: Map<Sym, Vec<Sym>> = Map::default();
    for id in from {
        kinds.entry(name(*id)).or_default().push(*id);
    }
    let kinds: Vec<Vec<Sym>> = kinds.into_values().collect();
    let mut out = vec![];
    for count in least..=most {
        each_set(&kinds, count, &mut vec![], &mut |ids| {
            if allowed(ids) {
                out.push(ids.to_vec());
            }
        });
    }
    out
}

/// Each way to take `count` cards, so many of each kind.
fn each_set(kinds: &[Vec<Sym>], count: usize, taken: &mut Vec<Sym>, found: &mut dyn FnMut(&[Sym])) {
    if count == 0 {
        found(taken);
        return;
    }
    let Some((kind, rest)) = kinds.split_first() else {
        return;
    };
    if kinds.iter().map(Vec::len).sum::<usize>() < count {
        return;
    }
    for n in (0..=kind.len().min(count)).rev() {
        taken.extend(&kind[..n]);
        each_set(rest, count - n, taken, found);
        taken.truncate(taken.len() - n);
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_cards_count_once() {
        let kind = |ids: &[&str]| -> Vec<Sym> { ids.iter().map(|i| Sym::new(i)).collect() };
        let kinds = [kind(&["a1", "a2"]), kind(&["b1"]), kind(&["c1"])];
        let mut seen = vec![];
        each_set(&kinds, 2, &mut vec![], &mut |ids| {
            seen.push(ids.iter().map(Sym::to_string).collect::<Vec<_>>().join(" "));
        });
        assert_eq!(seen, ["a1 a2", "a1 b1", "a1 c1", "b1 c1"]);
    }
}
