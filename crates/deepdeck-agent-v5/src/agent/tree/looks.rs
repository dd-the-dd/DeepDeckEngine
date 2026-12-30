//! Scry and surveil: which cards stay on top, and in what order, is one choice, played out over the next turns with those
//! cards on top of my library. The order asked for after it is the one chosen. An order of cards that go to the bottom or to a
//! graveyard is kept as it is given. "You may shuffle" is that order against any other.

use super::ways::{from_best, swapped};
use super::{V5, front, py_name, ranked};
use crate::agent::adversary::{candidates, card_name};
use crate::agent::decision::{Decision, attempt, text, whole};
use crate::agent::stack::read_stack;
use crate::agent::value::{Found, TreeAgent, me};
use crate::search::turn_tree::Tirage;
use deepdeck_net::build::reader::hidden_card;
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Ir, Map, Marking, Sym, ir, sym};
use std::rc::Rc;

/// Where the cards that do not stay on top go.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Away {
    Bottom,
    Graveyard,
    /// They all stay.
    Nowhere,
    /// They all stay, or the library is shuffled (none on top).
    Shuffled,
}

/// "You may shuffle", as the Engine asks it.
const KEEP: &str = "Keep the current order";
const SHUFFLE: &str = "Shuffle the library";

/// One way to leave the library: the cards on top, the first one drawn first, and those put away.
#[derive(Clone)]
struct Left {
    top: Vec<Sym>,
    away: Vec<Sym>,
}

fn asked(decision: &Decision) -> Sym {
    text(decision.choice().get("decisionId"))
}

/// Whether an instruction's name for its choice is the one the Engine asks with (`effect0:scryTopOrder`).
fn names(asked: Sym, id: &Ir) -> bool {
    let id = text(id);
    !id.is_empty() && (asked == id || asked.ends_with(&format!(":{id}")))
}

/// Where the cards of an order go, read from the card that asks for it.
fn goes_to_top(decision: &Decision) -> bool {
    let raw = decision.raw();
    let asked = asked(decision);
    let rules = raw.get("sourceCard").get("definition").get("rules");
    rules.walk().into_iter().any(|node| {
        node.kind() == "moveCards"
            && names(asked, node.get("order").get("decisionId"))
            && *node.get("to").get("position") == *"top"
    })
}

/// `resolution:stack:7:remainderOrder`: the object that resolves, `resolution:stack:7`.
fn resolves(decision: &Decision) -> String {
    let id = decision.request_id.as_str();
    id.split(':').take(3).collect::<Vec<&str>>().join(":")
}

/// "You may shuffle."
fn may_shuffle(effect: &Ir) -> bool {
    let done = effect.get("effects").items();
    effect.kind() == "optionalEffects"
        && matches!(done, [only] if only.kind() == "shuffleZone" && only.get("zone").kind() == "library")
}

/// The cards its player draws once the choice is made ("scry 2, then draw a card"; the draw of a spell may be its next
/// paragraph). None: how many is not read.
fn draws_after(decision: &Decision) -> Option<f64> {
    let raw = decision.raw();
    let asked = asked(decision);
    let shuffles = asked.starts_with("chooseOption:");
    let asks = |effect: &Ir| {
        effect.is_map()
            && if shuffles {
                may_shuffle(effect)
            } else {
                names(asked, effect.get("id"))
            }
    };
    let rules = raw.get("sourceCard").get("definition").get("rules").items();
    let (list, at, next) = rules.iter().enumerate().find_map(|(i, rule)| {
        let nodes = rule.walk().into_iter();
        let mut lists = nodes
            .flat_map(|node| node.entries().iter().map(|(_, value)| value))
            .filter(|value| value.is_list());
        lists.find_map(|list| Some((list, list.items().iter().position(asks)?, i + 1)))
    })?;
    let spell = |rule: &&Ir| rule.kind() == "spellAbility";
    let after = rules[next..]
        .iter()
        .filter(|rule| spell(rule) && spell(&&rules[next - 1]))
        .flat_map(|rule| rule.get("effects").items());
    let mut drawn = 0.0;
    for effect in list.items()[at..]
        .iter()
        .chain(after)
        .filter(|e| e.kind() == "drawCards")
    {
        let mine = effect.get("player").kind() == "controllerOf";
        drawn += effect.get("count").get("value").num().filter(|_| mine)?;
    }
    Some(drawn)
}

/// The ways next to this one, `least` to `most` cards put away: two cards on top exchanged, one more put away, one less, or one
/// exchanged with one on top.
fn next_to(way: &Left, least: usize, most: usize) -> Vec<Left> {
    let mut out: Vec<Left> = swapped(&way.top)
        .into_iter()
        .map(|top| Left {
            top,
            away: way.away.clone(),
        })
        .collect();
    if way.away.len() < most {
        for i in 0..way.top.len() {
            let mut next = way.clone();
            next.away.push(next.top.remove(i));
            out.push(next);
        }
    }
    for gone in 0..way.away.len() {
        if way.away.len() > least {
            for at in 0..=way.top.len() {
                let mut next = way.clone();
                next.top.insert(at, next.away.remove(gone));
                out.push(next);
            }
        }
        for at in 0..way.top.len() {
            let mut next = way.clone();
            std::mem::swap(&mut next.top[at], &mut next.away[gone]);
            out.push(next);
        }
    }
    out
}

impl TreeAgent {
    /// What stays on top of my library, or an order of cards. None for any other question.
    pub(super) fn looked(&self, decision: &Decision) -> Option<Ir> {
        let choice = decision.choice();
        if choice.kind() == "cardOrder" {
            return self.ordered(decision, &choice);
        }
        if let Some(own) = self.shuffled(decision) {
            return Some(own);
        }
        let asked = asked(decision);
        let away = match asked.rsplit(':').next() {
            Some("scryBottomCards") => Away::Bottom,
            Some("surveilGraveyardCards") => Away::Graveyard,
            _ => return None,
        };
        if choice.kind() != "cardSelection" {
            return None;
        }
        let seen = candidates(&choice);
        let bound = |key: &str, or: usize| {
            let given = choice.find(key).and_then(whole);
            given.map_or(or, |n| usize::try_from(n).unwrap_or(0))
        };
        let least = bound("minimum", 0).min(seen.len());
        let most = bound("maximum", seen.len()).clamp(least, seen.len());
        let (top, gone) = seen.split_at(seen.len() - least);
        let first = Left {
            top: top.to_vec(),
            away: gone.to_vec(),
        };
        let best = self.left_weighed(decision, first, &|way| next_to(way, least, most), away);
        *self.on_top.borrow_mut() = best.top;
        Some(decision.choose_cards(&best.away))
    }

    fn ordered(&self, decision: &Decision, choice: &Ir) -> Option<Ir> {
        let cards: Vec<Sym> = choice
            .get("cardInstanceIds")
            .items()
            .iter()
            .map(|id| Sym::from(id.py_str()))
            .collect();
        let chosen = self.on_top.borrow().clone();
        if chosen.len() == cards.len() && cards.iter().all(|id| chosen.contains(id)) {
            self.on_top.borrow_mut().clear();
            self.say(
                decision,
                called(decision, &chosen),
                "The order chosen with the cards kept.".into(),
                ir!({"model": V5}),
            );
            return Some(decision.choose_cards(&chosen));
        }
        if let Some(planned) = self.planner.planned_sacrifice(decision) {
            return Some(planned);
        }
        if cards.len() < 2 || !goes_to_top(decision) {
            self.count("order.kept");
            self.say(
                decision,
                called(decision, &cards),
                "The order they are in: they do not go on top of my library.".into(),
                ir!({"model": V5}),
            );
            return Some(decision.choose_cards(&cards));
        }
        let first = Left {
            top: cards,
            away: vec![],
        };
        let best = self.left_weighed(decision, first, &|way| next_to(way, 0, 0), Away::Nowhere);
        *self.just_ordered.borrow_mut() = (resolves(decision), best.top.clone());
        Some(decision.choose_cards(&best.top))
    }

    /// The order just chosen, or a library shuffled. None for any other question.
    fn shuffled(&self, decision: &Decision) -> Option<Ir> {
        let actions = decision.actions();
        let says = |option: &str| {
            actions.iter().find(|a| {
                let said = a.decisions();
                let mut given = said.entries().iter().map(|(_, v)| v.items());
                given.any(|v| matches!(v, [only] if *only == *option))
            })
        };
        let (keep, shuffle) = (says(KEEP)?, says(SHUFFLE)?);
        let (of, mut top) = self.just_ordered.take();
        if of != resolves(decision) {
            top.clear();
        }
        if top.is_empty() {
            // (ordered by another player: what I see of my library from the top)
            let raw = &decision.game.raw;
            let seats = raw.get("players").items();
            let seat = seats
                .iter()
                .find(|p| *p.get("id") == *decision.player_id.as_str())?;
            let cards = seat.get("library").items().iter().rev();
            top = cards
                .take_while(|card| !hidden_card(card))
                .map(|card| text(card.get("instanceId")))
                .collect();
        }
        let kept = Left { top, away: vec![] };
        let other = |way: &Left| {
            let top = if way.top.is_empty() {
                kept.top.clone()
            } else {
                vec![]
            };
            vec![Left { top, away: vec![] }]
        };
        let best = self.left_weighed(decision, kept.clone(), &other, Away::Shuffled);
        Some(decision.choose(if best.top.is_empty() { shuffle } else { keep }))
    }

    /// The best way to leave the library, from `first` to those `near` gives; ways that look the same count once.
    fn left_weighed(
        &self,
        decision: &Decision,
        first: Left,
        near: &dyn Fn(&Left) -> Vec<Left>,
        away: Away,
    ) -> Left {
        let look = named(decision, &first);
        if near(&first).iter().all(|way| named(decision, way) == look) {
            return first;
        }
        let read = attempt(|| {
            let first = first.clone();
            self.left_played(decision, first, near, away).ok()
        });
        read.unwrap_or_else(|error| {
            self.note(error);
            None
        })
        .unwrap_or_else(|| {
            self.count("look.unread");
            self.say(
                decision,
                "as they are",
                "The position is not read: the cards stay where they are.".into(),
                ir!({"model": V5, "unread": "look"}),
            );
            first
        })
    }

    fn left_played(
        &self,
        decision: &Decision,
        first: Left,
        near: &dyn Fn(&Left) -> Vec<Left>,
        away: Away,
    ) -> Found<Left> {
        self.begins();
        let bare = decision.bare();
        let seat = self.seat(&bare)?;
        let (tree, root) = (
            self.turn_tree(&seat, decision),
            Rc::new(seat.marking.clone()),
        );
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
            &|what| self.count(what),
        );
        if under.is_none() {
            self.count("look.stackUnread");
        }
        let under = Rc::new(under.unwrap_or_default());
        let draws = draws_after(decision).unwrap_or_else(|| {
            self.count("look.drawsUnread");
            0.0
        });
        let after = {
            let (tree, root) = (tree.clone(), root.clone());
            Rc::new(move |top: &[Sym], gone: &[Sym], deal: &Tirage| {
                let (m, mut order) = tree.melange(&root, deal);
                *tree.root.borrow_mut() = root.clone();
                // the cards looked at are no longer where they were
                let mut m: Marking = m
                    .iter()
                    .filter(|(p, _)| *p != *"known:me" && !p.starts_with("top:me:"))
                    .collect();
                let mine = order.entry(me()).or_default();
                for name in top.iter().chain(gone) {
                    if let Some(at) = mine.iter().position(|c| c == name) {
                        mine.remove(at);
                    }
                }
                let below = std::mem::take(mine);
                mine.extend(top.iter().copied().chain(below));
                if away == Away::Bottom {
                    mine.extend(gone.iter().copied());
                }
                let mut step = |place: Sym, by: f64| {
                    if tree.net.has(place) {
                        let there = m.at(place) + by;
                        m.set(place, there.max(0.0));
                    }
                };
                if away == Away::Graveyard {
                    for name in gone {
                        step(Sym::new("lib:me"), -1.0);
                        step(sym!("lib:me:{name}"), -1.0);
                        step(Sym::new("gy:me"), 1.0);
                        step(sym!("gy:me:{name}"), 1.0);
                    }
                }
                if draws > 0.0 {
                    step(Sym::new("drawReq:me"), draws);
                }
                let m = tree.pioche(tree.net.settle(&m), &mut order);
                let left = under.iter().map(|p| &*p.obj);
                (tree.pile(m, left, &root, &mut order), order)
            })
        };
        let deals = self.deals(&bare, &root);
        let deal = deals.get(0);
        let time = self.searching();
        let looked = from_best(
            first,
            &|way| named(decision, way),
            near,
            &mut |way| {
                let (top, gone) = named(decision, way);
                tree.note(&root, &after(&top, &gone, &deal).0, me())
            },
            &|looked| time(1.0, looked),
        );
        if !looked.every {
            self.count("look.outOfTime");
        }
        let played = looked.ways.iter().take(self.within_reach());
        let keys: Map<Sym, (Rc<Named>, Left)> = played
            .enumerate()
            .map(|(i, (way, _))| {
                let names = Rc::new(named(decision, way));
                (sym!("look {i}"), (names, way.clone()))
            })
            .collect();
        let prior: Map<Sym, f64> = keys
            .keys()
            .copied()
            .zip(looked.ways.iter().map(|w| w.1))
            .collect();
        let labels: Map<Sym, Sym> = keys
            .iter()
            .map(|(key, (_, left))| {
                let top = called(decision, &left.top);
                let gone = called(decision, &left.away);
                let label = match away {
                    Away::Shuffled if left.top.is_empty() => "a shuffled library".into(),
                    Away::Nowhere | Away::Shuffled => format!("{top} on top"),
                    Away::Bottom => format!("{top} on top, {gone} at the bottom"),
                    Away::Graveyard => format!("{top} on top, {gone} in the graveyard"),
                };
                (*key, Sym::from(label))
            })
            .collect();
        let play = |key: Sym, deal: &Rc<Tirage>| {
            let (after, deal, names) = (after.clone(), deal.clone(), keys[&key].0.clone());
            self.game_of(&tree, &root, move || after(&names.0, &names.1, &deal))
        };
        self.count("look.weighed");
        let found = self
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
        let best = *first_max(found.keys(), |key| found[*key]).expect("there is a way");
        let shown: Vec<String> = ranked(&found)
            .iter()
            .take(4)
            .map(|(key, v)| format!("{v:+.2} ({})", labels[key]))
            .collect();
        self.say(
            decision,
            labels[&best],
            format!(
                "{}: {} over the next turns; {}.",
                labels[&best],
                shown.join(", "),
                looked.told(keys.len())
            ),
            ir!({"model": V5}),
        );
        Ok(keys[&best].1.clone())
    }
}

/// The names of the cards on top, in order, and of those put away.
type Named = (Vec<Sym>, Vec<Sym>);

/// What tells a way from another.
fn named(decision: &Decision, way: &Left) -> Named {
    let names = |ids: &[Sym]| -> Vec<Sym> {
        ids.iter()
            .map(|id| Sym::new(front(&py_name(card_name(decision, *id)))))
            .collect()
    };
    let mut gone = names(&way.away);
    gone.sort();
    (names(&way.top), gone)
}

fn called(decision: &Decision, ids: &[Sym]) -> Sym {
    if ids.is_empty() {
        return Sym::new("nothing");
    }
    let names: Vec<String> = ids
        .iter()
        .map(|id| py_name(card_name(decision, *id)).to_string())
        .collect();
    Sym::from(names.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every way to leave the library reached from the first one.
    fn ways(n: usize, least: usize, most: usize) -> usize {
        let ids: Vec<Sym> = (0..n).map(|i| sym!("{i}")).collect();
        let (top, away) = ids.split_at(n - least);
        let first = Left {
            top: top.to_vec(),
            away: away.to_vec(),
        };
        let look = |way: &Left| {
            let mut gone = way.away.clone();
            gone.sort();
            (way.top.clone(), gone)
        };
        let near = |way: &Left| next_to(way, least, most);
        let looked = from_best(first, &look, &near, &mut |_| 0.0, &|_| true);
        assert!(looked.every);
        looked.ways.len()
    }

    #[test]
    fn every_way_is_reached() {
        assert_eq!(ways(3, 0, 0), 6); // (their orders)
        assert_eq!(ways(4, 0, 4), 1 + 4 + 12 + 24 + 24);
        assert_eq!(ways(4, 2, 4), 1 + 4 + 12);
        assert_eq!(ways(4, 1, 1), 24);
    }
}
