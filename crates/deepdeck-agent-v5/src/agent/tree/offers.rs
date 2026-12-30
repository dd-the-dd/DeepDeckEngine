//! "You may cast that card without paying its mana cost" (cascade, a bargained Beseech the Mirror, a suspended card): the
//! question asked as the ability resolves. Each cast the Engine offers and none, played out over the next turns.

use super::{V5, ranked};
use crate::agent::decision::{Action, Decision, attempt, text};
use crate::agent::planner::{meet, names};
use crate::agent::stack::{Pending, read_stack};
use crate::agent::value::{Found, TreeAgent, me, signed};
use crate::search::step::Step;
use crate::search::turn_tree::{Ordre, Tirage, TurnTree};
use deepdeck_net::cards::readers::GIVEN;
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Ir, Map, Marking, Set, Sym, Transition, ir};
use std::rc::Rc;
use std::sync::Arc;

const NO: &str = "no";

/// A cast the net has for an offer, with the Engine's action.
type Offer = (Arc<Transition>, Action);

impl TreeAgent {
    /// None for a question that offers no cast.
    pub(super) fn offered_casts(&self, decision: &Decision) -> Option<Ir> {
        let actions = decision.actions();
        if !actions.iter().any(|a| a.is("castSpell")) {
            return None;
        }
        let read = attempt(|| self.offers_weighed(decision, &actions).ok().flatten());
        let own = read.unwrap_or_else(|error| {
            self.note(error);
            None
        });
        Some(own.unwrap_or_else(|| self.offer_unread(decision, &actions)))
    }

    /// What is not read costs no mana: the first cast that aims at nothing of mine is made, else none.
    fn offer_unread(&self, decision: &Decision, actions: &[Action]) -> Ir {
        let source = text(source_of(decision).get("name"));
        self.count(&format!("offer.unread.{source}"));
        let mine: Vec<Sym> = decision
            .game
            .my_zone("battlefield")
            .iter()
            .map(|card| card.id())
            .chain([decision.player_id])
            .collect();
        let at_me = |action: &Action| {
            action.targets().walk().into_iter().any(|node| {
                ["playerId", "instanceId"]
                    .iter()
                    .any(|key| node.get(key).sym().is_some_and(|id| mine.contains(&id)))
            })
        };
        let taken = actions
            .iter()
            .find(|a| a.is("castSpell") && !at_me(a))
            .or_else(|| actions.iter().find(|a| !a.is("castSpell")))
            .or(actions.first())
            .expect("a question has an answer");
        self.say(
            decision,
            taken.label(),
            format!(
                "{}: what {source} offers is not read, and it costs no mana.",
                taken.label()
            ),
            ir!({"model": V5, "unread": source}),
        );
        decision.choose(taken)
    }

    fn offers_weighed(&self, decision: &Decision, actions: &[Action]) -> Found<Option<Ir>> {
        self.max_ms.set(self.full_ms); // (as much as a play: the card given is the reason of the play)
        self.begins();
        let bare = decision.bare();
        let seat = self.seat(&bare)?;
        let tree = self.turn_tree(&seat, decision);
        // each card offered waits where the net has it given
        let source = names(Some(text(source_of(decision).get("name"))));
        let mut offered: Vec<(Sym, Sym)> = vec![];
        for action in actions.iter().filter(|a| a.is("castSpell")) {
            let Some(id) = action.card_instance_id() else {
                return Ok(None);
            };
            if offered.iter().any(|(known, _)| *known == id) {
                continue;
            }
            let Some(place) = decision
                .name_for(action)
                .and_then(|name| given_at(&tree, &source, name))
            else {
                return Ok(None);
            };
            offered.push((id, place));
        }
        let mut there = seat.marking.clone();
        for (_, place) in &offered {
            let zone = place.as_str().rsplit_once(':').expect("a zone").0;
            for p in [*place, Sym::new(zone)] {
                there.set(p, there.at(p) + 1.0);
            }
        }
        let root = Rc::new(there);
        let mut read: Map<Sym, Offer> = Map::default();
        let mut found: Vec<Sym> = vec![];
        for (_, place) in &offered {
            for t in tree.offerts(*place).iter().filter(|t| t.is("cast")) {
                let steps = [Step::new(t.id)];
                // (one of its ways may be closed here: its enter triggers stopped, or not, by what is in play)
                if read.contains_key(&t.id)
                    || !tree.net.enabled(&root, t)
                    || tree.paye(&root, &steps).is_none()
                {
                    continue;
                }
                let own = self.offered(decision, &seat.net, &steps);
                let Some(action) = own.and_then(|own| own.into_iter().next()) else {
                    continue;
                };
                found.push(action.id());
                read.insert(t.id, (t.clone(), action));
            }
        }
        if read.is_empty() {
            return Ok(None);
        }
        // (a cast the net does not have is not weighed: it is counted)
        let missed = |a: &&Action| a.is("castSpell") && !found.contains(&a.id());
        if actions.iter().any(|a| missed(&a)) {
            self.count("offer.partly");
        }
        let none = actions.iter().find(|a| !a.is("castSpell"));
        let raw = &decision.game.raw;
        let beneath = read_stack(&tree, &root, raw, decision.player_id, &|what| {
            self.count(what)
        });
        if beneath.is_none() {
            self.count("offer.stackUnread");
        }
        let beneath: Rc<Vec<Pending>> = Rc::new(beneath.unwrap_or_default());
        let places: Vec<Sym> = offered.iter().map(|(_, place)| *place).collect();
        let after = move |tree: &TurnTree,
                          root: &Rc<Marking>,
                          m: Marking,
                          order: Ordre,
                          cast: Option<Sym>| {
            *tree.root.borrow_mut() = root.clone();
            let mut order = order;
            let (m, own) = match cast {
                Some(id) => match tree.paye(&m, &[Step::new(id)]) {
                    Some((paid, spell)) => (paid, Some(spell)),
                    None => (m, None),
                },
                None => {
                    // none is cast: each goes where the effect leaves it
                    let left = places.iter().fold(m, |m, place| {
                        let leave = tree.offerts(*place).iter().find(|t| !t.is("cast"));
                        leave.and_then(|t| tree.net.try_fire(&m, t)).unwrap_or(m)
                    });
                    (left, None)
                }
            };
            let m = tree.net.settle(&m);
            let objects = own.iter().chain(beneath.iter().map(|p| &*p.obj));
            (tree.pile(m, objects, root, &mut order), order)
        };
        let after = Rc::new(after);
        let deals = self.deals(&bare, &root);
        let first = deals.get(0);
        let no_key = Sym::new(NO);
        let cast_of = move |key: Sym| (key != no_key).then_some(key);
        // (none is looked at first, so that it is always compared, and comes last: of equals, a cast is made)
        let keys = none.map(|_| no_key).into_iter();
        let mut prior = self.in_time(keys.chain(read.keys().copied()), |key| {
            let (m, order) = tree.melange(&root, &first);
            let (m, _) = after(&tree, &root, m, order, cast_of(key));
            tree.note(&root, &m, me())
        });
        if none.is_some() {
            prior.rotate_left(1);
        }
        let prior: Map<Sym, f64> = prior.into_iter().collect();
        let labels: Map<Sym, Sym> = prior
            .keys()
            .map(|key| {
                let label = read.get(key).map(|(t, _)| t.label);
                (*key, label.unwrap_or_else(|| Sym::new("cast nothing")))
            })
            .collect();
        let play = |key: Sym, deal: &Rc<Tirage>| {
            let (t, r, d, after) = (tree.clone(), root.clone(), deal.clone(), after.clone());
            self.game_of(&tree, &root, move || {
                let (m, order) = t.melange(&r, &d);
                after(&t, &r, m, order, cast_of(key))
            })
        };
        self.count("offer.weighed");
        let values = self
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
        let score = |key: &Sym| values.get(key).copied().unwrap_or(f64::NEG_INFINITY);
        let best = *first_max(prior.keys(), |key| score(key)).expect("an offer was read");
        let action = match read.get(&best) {
            Some((_, action)) => action,
            None => none.expect("nothing is cast only when that is offered"),
        };
        self.count(if best == no_key {
            "offer.left"
        } else {
            "offer.cast"
        });
        let shown: Vec<String> = ranked(&values)
            .iter()
            .take(4)
            .map(|(key, v)| format!("{} ({})", signed(*v), labels[key]))
            .collect();
        self.say(
            decision,
            labels[&best],
            format!(
                "{}: {} over the next turns.",
                labels[&best],
                shown.join(", ")
            ),
            ir!({"model": V5}),
        );
        Ok(Some(decision.choose(action)))
    }
}

/// The card whose effect offers the cast.
fn source_of(decision: &Decision) -> Ir {
    decision.raw().get("sourceCard").get("definition").clone()
}

/// The place where the net has this card given by this source; that of another source when it says none.
fn given_at(tree: &TurnTree, source: &Set<Sym>, card: Sym) -> Option<Sym> {
    let card = names(Some(card));
    let places: Vec<Sym> = tree
        .net
        .places
        .keys()
        .copied()
        .filter(|p| {
            let mut parts = p.as_str().splitn(3, ':');
            let zone = parts.next().unwrap_or("");
            GIVEN.iter().any(|g| g.trim_end_matches(':') == zone)
                && parts.next() == Some("me")
                && parts
                    .next()
                    .is_some_and(|name| meet(&card, &names(Some(Sym::new(name)))))
                && !tree.offerts(*p).is_empty()
        })
        .collect();
    let gives = |place: &Sym| {
        tree.net.transitions.values().any(|t| {
            let by = [t.card, t.provenance.get("card").sym()];
            by.iter().any(|c| meet(source, &names(*c))) && t.outputs.iter().any(|(p, _)| p == place)
        })
    };
    let own = places.iter().find(|place| gives(place));
    own.or(places.first()).copied()
}
