//! Several cards taken at once (Doomsday, Intuition, "up to three cards"): the net's moves take one card, so a set is the
//! position it leaves. Where the cards go is read from the rule: all to one zone, some to another as the opponent chooses (the
//! way worth the least to me), or alone in my library. What else the spell does is the same whatever is taken, and is left out.

use super::picks::names_of;
use super::sets::{Among, told};
use super::{V5, front, py_name, ranked};
use crate::agent::adversary::card_name;
use crate::agent::decision::{Decision, text, whole};
use crate::agent::value::{Found, TreeAgent, me, signed};
use crate::search::turn_tree::{Ordre, Tirage, TurnTree};
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Ir, Map, Marking, Sym, ir, sym};
use std::rc::Rc;

/// The ways to split a set that are looked at; a set that has more is not read.
const SPLITS: usize = 100;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Zone {
    Hand,
    Graveyard,
    Exile,
    /// Its top.
    Library,
    /// Its bottom.
    Bottom,
}

/// Where the cards of a set go.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Goes {
    /// So many of them, chosen by the opponent, go there.
    split: Option<(usize, Zone)>,
    rest: Zone,
    /// The other cards of my library and graveyard are exiled.
    alone: bool,
    /// Where the other cards that were looked at go, if they leave the top of my library.
    away: Option<Zone>,
}

/// The position a set leaves in this deal, and the libraries; `true`: as the search of the sets sees it.
pub(super) type After = Rc<dyn Fn(&[Sym], &Tirage, bool) -> (Marking, Ordre)>;

/// A card taken: the zone it leaves, and its name.
type Card = (&'static str, Sym);

/// The zone an instruction moves cards to. None: the battlefield, or one that is not told.
fn zone(to: &Ir) -> Option<Zone> {
    match to.kind() {
        "hand" => Some(Zone::Hand),
        "graveyard" => Some(Zone::Graveyard),
        "exile" => Some(Zone::Exile),
        "library" if *to.get("position") == *"top" => Some(Zone::Library),
        "library" if *to.get("position") == *"bottom" => Some(Zone::Bottom),
        _ => None,
    }
}

/// Where the rule puts the cards of the decision `asked`. None when that is not read.
fn goes(rule: &Ir, asked: Sym) -> Option<Goes> {
    let nodes = rule.walk();
    let of =
        |node: &Ir, id: Sym| node.kind() == "decisionResult" && text(node.get("decisionId")) == id;
    let moves = |cards: &dyn Fn(&Ir) -> bool| -> Vec<Option<Zone>> {
        nodes
            .iter()
            .filter(|n| n.kind() == "moveCards" && cards(n.get("cards")))
            .map(|n| zone(n.get("to")))
            .collect()
    };
    let without = |node: &Ir, id: Sym| node.kind() == "setDifference" && of(node.get("right"), id);
    // the set itself, or its cards once they are ordered
    let mut named = vec![asked];
    let orders = nodes
        .iter()
        .filter(|n| n.kind() == "chooseOrder" && of(n.get("objects"), asked));
    named.extend(orders.map(|n| text(n.get("id"))));
    let whole_set = moves(&|cards| named.iter().any(|id| of(cards, *id)));
    // the other cards that were looked at, or once they are ordered
    let looked = |node: &Ir| without(node, asked) && node.get("left").kind() == "boundObjects";
    let ordered: Vec<Sym> = nodes
        .iter()
        .filter(|n| n.kind() == "chooseOrder" && looked(n.get("objects")))
        .map(|n| text(n.get("id")))
        .collect();
    let away = moves(&|cards| looked(cards) || ordered.iter().any(|id| of(cards, *id)));
    let away = match away[..] {
        [] | [Some(Zone::Library)] => None,
        [Some(to)] => Some(to),
        _ => return None,
    };
    // the other cards of my library
    let others =
        moves(&|cards| without(cards, asked) && !looked(cards) && !of(cards.get("left"), asked));
    let alone = match others[..] {
        [] => false,
        [Some(Zone::Exile)] => true,
        _ => return None,
    };
    if let [to] = whole_set[..] {
        let rest = to.filter(|to| *to != Zone::Bottom)?; // (a card on the bottom is worth nothing here)
        return (!alone || rest == Zone::Library).then_some(Goes {
            split: None,
            rest,
            alone,
            away,
        });
    }
    if !whole_set.is_empty() || alone || away.is_some() {
        return None;
    }
    let mut choices = nodes
        .iter()
        .filter(|n| n.kind() == "chooseCards" && of(n.get("from"), asked));
    let choice = choices.next()?;
    if choices.next().is_some() || choice.get("performer").kind() != "chosenTarget" {
        return None;
    }
    let count = choice.get("count");
    let numbers: Vec<&Ir> = if count.kind() == "minimum" {
        count.get("operands").items().iter().collect()
    } else {
        vec![count]
    };
    let count = numbers
        .into_iter()
        .find(|n| n.kind() == "integer")
        .and_then(|n| whole(n.get("value")))?;
    let picked = text(choice.get("id"));
    let there = moves(&|cards| of(cards, picked));
    let rest = moves(&|cards| without(cards, picked) && of(cards.get("left"), asked));
    let ([there], [rest]) = (&there[..], &rest[..]) else {
        return None;
    };
    if [*there, *rest].contains(&Some(Zone::Bottom)) {
        return None;
    }
    Some(Goes {
        split: Some((usize::try_from(count).ok()?, (*there)?)),
        rest: (*rest)?,
        alone,
        away,
    })
}

/// Each way to choose `count` of `n`, up to one more than `SPLITS`.
fn splits(n: usize, count: usize) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = vec![vec![]];
    for _ in 0..count.min(n) {
        out = out
            .iter()
            .flat_map(|held| {
                let from = held.last().map_or(0, |last| last + 1);
                (from..n).map(move |i| held.iter().copied().chain([i]).collect())
            })
            .take(SPLITS + 1)
            .collect();
    }
    out
}

/// The position with these cards put there.
fn put(tree: &TurnTree, m: &mut Marking, cards: &[Card], to: Zone) {
    let mut step = |place: Sym, by: f64| {
        if tree.net.has(place) {
            let there = m.at(place) + by;
            m.set(place, there.max(0.0));
        }
    };
    let to = match to {
        Zone::Hand => "hand",
        Zone::Graveyard => "gy",
        Zone::Exile => "exile",
        Zone::Library | Zone::Bottom => "lib",
    };
    for (from, name) in cards {
        step(sym!("{from}:me"), -1.0);
        step(sym!("{from}:me:{name}"), -1.0);
        if *from == "lib" && to != "lib" {
            step("libOut:me".into(), 1.0);
        }
        step(sym!("{to}:me"), 1.0);
        step(sym!("{to}:me:{name}"), 1.0);
    }
}

/// The position once the cards looked at have left the top of my library, and its order: `left` go there, the others are taken.
fn put_away(
    tree: &TurnTree,
    m: Marking,
    order: &mut Ordre,
    taken: &[Card],
    left: &[Card],
    to: Zone,
) -> Marking {
    let mut m: Marking = m
        .iter()
        .filter(|(p, _)| *p != *"known:me" && !p.starts_with("top:me:"))
        .collect();
    let mine = order.entry(me()).or_default();
    for (_, name) in taken.iter().chain(left) {
        if let Some(at) = mine.iter().position(|card| card == name) {
            mine.remove(at);
        }
    }
    if to == Zone::Bottom {
        mine.extend(left.iter().map(|(_, name)| *name));
    } else {
        put(tree, &mut m, left, to);
    }
    m
}

/// The position with my library and graveyard exiled.
fn exiled(tree: &TurnTree, m: &mut Marking) {
    let gone: Vec<Sym> = m
        .iter()
        .map(|(place, _)| place)
        .filter(|place| {
            ["lib:me", "gy:me"].iter().any(|zone| {
                let rest = place.as_str().strip_prefix(zone);
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
            })
        })
        .collect();
    let out = m.at("lib:me".into()) + m.at("gy:me".into());
    gone.iter().for_each(|place| m.set(*place, 0.0));
    if tree.net.has("exile:me".into()) {
        m.add("exile:me".into(), out);
    }
}

impl TreeAgent {
    /// The set worth the most over the next turns. None when where its cards go is not read, or the net cannot be asked.
    pub(super) fn sets_weighed(
        &self,
        decision: &Decision,
        rule: &Ir,
        name: Sym,
        among: &Among,
    ) -> Found<Option<Vec<Sym>>> {
        let raw = &decision.game.raw;
        let choice = decision.choice();
        let named = format!("{}:{}", decision.request_id, text(choice.get("decisionId")));
        let asked = rule
            .walk()
            .into_iter()
            .filter(|node| node.kind() == "chooseCards")
            .map(|node| text(node.get("id")))
            .find(|id| named.split(':').any(|part| part == id.as_str()));
        let Some(goes) = asked.and_then(|asked| goes(rule, asked)) else {
            return Ok(None);
        };
        // the zone of mine each card is in
        let held = |id: Sym, mine: bool, zone: &str| {
            let mut players = raw.get("players").items().iter();
            players.any(|p| {
                let there = p.get(zone).items();
                (p.get("id").py_str() == decision.player_id.as_str()) == mine
                    && there.iter().any(|c| *c.get("instanceId") == *id)
            })
        };
        let mut cards: Map<Sym, Card> = Map::default();
        for id in among.cards() {
            let theirs = ["library", "graveyard", "hand", "exile", "battlefield"];
            if theirs.iter().any(|zone| held(id, false, zone))
                || ["exile", "battlefield"]
                    .iter()
                    .any(|zone| held(id, true, zone))
            {
                return Ok(None);
            }
            let zone = if held(id, true, "graveyard") {
                "gy"
            } else if held(id, true, "hand") {
                "hand"
            } else {
                "lib"
            };
            let name = Sym::new(front(&py_name(card_name(decision, id))));
            cards.insert(id, (zone, name));
        }
        self.max_ms.set(self.full_ms); // (as much as a play: the spell was played for these cards)
        self.begins();
        let bare = decision.bare();
        let seat = self.seat(&bare)?;
        let (tree, root) = (
            self.turn_tree(&seat, decision),
            Rc::new(seat.marking.clone()),
        );
        let under = self.under(decision, &tree, &root, "picks");
        // `seen`: as the search of the sets sees it, the cards put on my library worth what they are in hand (the net's value of
        // a position does not tell which card is drawn next)
        let after = {
            let (tree, root) = (tree.clone(), root.clone());
            Rc::new(
                move |taken: &[Card], left: &[Card], deal: &Tirage, seen: bool| {
                    let (mut m, mut order) = tree.melange(&root, deal);
                    *tree.root.borrow_mut() = root.clone();
                    if let Some(to) = goes.away {
                        m = put_away(&tree, m, &mut order, taken, left, to);
                    }
                    let on_top = goes.rest == Zone::Library && goes.split.is_none();
                    let m = if on_top && seen {
                        put(&tree, &mut m, taken, Zone::Hand);
                        tree.net.settle(&m)
                    } else if let Some((count, there)) = goes.split {
                        let ways = splits(taken.len(), count).into_iter().map(|way| {
                            let mut m = m.clone();
                            for (i, card) in taken.iter().enumerate() {
                                let to = if way.contains(&i) { there } else { goes.rest };
                                put(&tree, &mut m, &[*card], to);
                            }
                            let m = tree.net.settle(&m);
                            (tree.note(&root, &m, me()), m)
                        });
                        let worst = first_max(ways, |(value, _)| -value);
                        worst.expect("there is a way to choose").1
                    } else {
                        if goes.alone {
                            exiled(&tree, &mut m);
                            for (_, name) in taken {
                                put(&tree, &mut m, &[("exile", *name)], Zone::Library);
                            }
                        } else {
                            put(&tree, &mut m, taken, goes.rest);
                        }
                        tree.net.settle(&m)
                    };
                    if on_top && !seen {
                        // (drawn in the order they were wanted: how they are ordered is asked afterwards)
                        let mut top: Vec<Sym> = taken.iter().map(|(_, name)| *name).collect();
                        let held = order.entry(me()).or_default();
                        top.append(held);
                        *held = top;
                    }
                    let left = under.iter().map(|p| &*p.obj);
                    (tree.pile(m, left, &root, &mut order), order)
                },
            )
        };
        if goes
            .split
            .is_some_and(|(count, _)| splits(among.most(), count).len() > SPLITS)
        {
            return Ok(None);
        }
        let after: After = Rc::new(move |ids: &[Sym], deal: &Tirage, seen: bool| {
            let taken: Vec<Card> = ids.iter().map(|id| cards[id]).collect();
            let left = cards.iter().filter(|(id, _)| !ids.contains(id));
            let left: Vec<Card> = left.map(|(_, card)| *card).collect();
            after(&taken, &left, deal, seen)
        });
        self.sets_played(decision, name, among, &bare, (&tree, &root), after)
    }

    /// The set worth the most, by the position that `after` says it leaves: those that look best are played out.
    pub(super) fn sets_played(
        &self,
        decision: &Decision,
        name: Sym,
        among: &Among,
        bare: &Decision,
        (tree, root): (&Rc<TurnTree>, &Rc<Marking>),
        after: After,
    ) -> Found<Option<Vec<Sym>>> {
        let deals = self.deals(bare, root);
        let first = deals.get(0);
        let looked = among.looked(
            &mut |ids| tree.note(root, &after(ids, &first, true).0, me()),
            &self.searching(),
        );
        if looked.is_empty() {
            return Ok(None);
        }
        self.count("picks.sets");
        let key = |i: usize| sym!("set {i}");
        let played: Vec<&(Vec<Sym>, f64)> = looked.iter().take(self.within_reach()).collect();
        let index: Map<Sym, usize> = (0..played.len()).map(|i| (key(i), i)).collect();
        let prior: Map<Sym, f64> = index.iter().map(|(key, i)| (*key, played[*i].1)).collect();
        let labels: Map<Sym, Sym> = index
            .iter()
            .map(|(key, i)| (*key, called(decision, &played[*i].0)))
            .collect();
        let taken: Vec<Rc<Vec<Sym>>> = played.iter().map(|(ids, _)| Rc::new(ids.clone())).collect();
        let found = if prior.len() < 2 {
            None
        } else {
            let play = |key: Sym, deal: &Rc<Tirage>| {
                let (after, deal, taken) =
                    (after.clone(), deal.clone(), taken[index[&key]].clone());
                self.game_of(tree, root, move || after(&taken, &deal, false))
            };
            self.explore(tree, &prior, &play, bare, root, &labels, None, Some(&deals))
        };
        let valued = found.as_ref().map_or(0, Map::len);
        let found = found.unwrap_or_else(|| prior.clone());
        let best = *first_max(found.keys(), |key| found[*key]).expect("there is a set");
        let shown: Vec<String> = ranked(&found)
            .iter()
            .take(4)
            .map(|(key, v)| format!("{} ({})", signed(*v), labels[key]))
            .collect();
        self.say(
            decision,
            labels[&best],
            format!(
                "{name}: {}, {} over the next turns; {} of {} sets looked at, {valued} played out.",
                labels[&best],
                shown.join(", "),
                looked.len(),
                told(among.count())
            ),
            ir!({"model": V5, "looked": looked.len() as i64, "valued": valued as i64, "sets": among.count()}),
        );
        Ok(Some(played[index[&best]].0.clone()))
    }
}

/// What a set is called.
pub(super) fn called(decision: &Decision, ids: &[Sym]) -> Sym {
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
    fn a_set_is_split_each_way() {
        assert_eq!(splits(3, 1), [vec![0], vec![1], vec![2]]);
        assert_eq!(splits(4, 2).len(), 6);
        assert_eq!(splits(1, 2), [vec![0]]);
        assert_eq!(splits(40, 20).len(), SPLITS + 1);
    }

    #[test]
    fn where_the_cards_go_is_read_from_the_rule() {
        let set = ir!({"kind": "decisionResult", "decisionId": "searchedCards"});
        let to = |cards: Ir, zone: &str| ir!({"kind": "moveCards", "cards": cards, "to": ir!({"kind": zone})});
        let rule = |effects: Vec<Ir>| ir!({"kind": "spellAbility", "effects": Ir::list(effects)});
        let asked = Sym::new("searchedCards");
        let all = Goes {
            split: None,
            rest: Zone::Graveyard,
            alone: false,
            away: None,
        };
        assert_eq!(
            goes(&rule(vec![to(set.clone(), "graveyard")]), asked),
            Some(all)
        );
        assert_eq!(
            goes(&rule(vec![to(set.clone(), "battlefield")]), asked),
            None
        );
        // one of the cards looked at on top of my library, the others under it
        let looked = ir!({"kind": "boundObjects", "binding": "lookedCards"});
        let others = ir!({"kind": "setDifference", "left": looked, "right": set.clone()});
        let place = |cards: Ir, position: &str| ir!({"kind": "moveCards", "cards": cards, "to": ir!({"kind": "library", "position": position})});
        let on_top = Goes {
            rest: Zone::Library,
            away: Some(Zone::Bottom),
            ..all
        };
        let effects = vec![place(set.clone(), "top"), place(others, "bottom")];
        assert_eq!(goes(&rule(effects), asked), Some(on_top));
        // the opponent chooses one for my hand, the rest goes to my graveyard
        let one = ir!({"kind": "decisionResult", "decisionId": "cardsForHand"});
        let choice = ir!({
            "kind": "chooseCards", "id": "cardsForHand", "from": set.clone(),
            "count": ir!({"kind": "integer", "value": 1_i64}), "performer": ir!({"kind": "chosenTarget"})
        });
        let rest = ir!({"kind": "setDifference", "left": set, "right": one.clone()});
        let split = Goes {
            split: Some((1, Zone::Hand)),
            ..all
        };
        assert_eq!(
            goes(
                &rule(vec![choice, to(one, "hand"), to(rest, "graveyard")]),
                asked
            ),
            Some(split)
        );
    }
}
