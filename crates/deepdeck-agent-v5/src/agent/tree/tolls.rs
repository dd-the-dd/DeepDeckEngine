//! "Sacrifice it unless you sacrifice any number of creatures with total power 12 or greater": refusing, and each set of
//! objects the net may pay with, played out over the next turns. The better one is the answer.

use super::sets::told;
use super::{V5, front, ranked};
use crate::agent::decision::{Action, Card, Decision, attempt, text};
use crate::agent::planner::{meet, names};
use crate::agent::value::{Found, TreeAgent, me, signed};
use crate::search::tolls::{Toll, Way, way_of};
use crate::search::turn_tree::{Tirage, TurnTree};
use deepdeck_net::cards::readers::unless_paid;
use deepdeck_net::kinds::power_of;
use deepdeck_net::pynum::{first_max, round_to};
use deepdeck_net::{Ir, Map, Marking, Sym, ir, sym};
use std::rc::Rc;

/// The Engine's name of a payment asked in the middle of an ability.
const ASKED: &str = "costPayment:";
const NO: &str = "no";

/// A way to pay: the objects given up, as the net tells them, and the Engine's option.
struct Paid {
    set: Vec<Sym>,
    action: Action,
}

impl TreeAgent {
    /// What to pay with, or nothing. None for a payment that is no choice of objects, or that the net does not read.
    pub(super) fn toll(&self, decision: &Decision) -> Option<Ir> {
        let (stack, _) = decision
            .request_id
            .as_str()
            .strip_prefix(ASKED)?
            .rsplit_once(':')?;
        let actions = decision.actions();
        let no = actions.iter().find(|a| a.is("declinePayment"))?;
        if actions.len() == 1 {
            return Some(decision.choose(no));
        }
        let card = decision.raw().get("sourceCard").clone();
        let name = text(card.get("definition").get("name"));
        let rules = card.get("definition").get("rules").items();
        let held = self.on_stack.borrow().get(&Sym::new(stack)).cloned();
        let rule = held.map(|item| item.get("abilityRule").clone());
        let index = rules
            .iter()
            .position(|r| rule.as_ref().is_some_and(|rule| rule == r))
            .or_else(|| {
                // (never seen on the stack: the only one of its card)
                let mut asks = (0..rules.len()).filter(|at| unless_paid(&rules[*at]).is_some());
                asks.next().filter(|_| asks.next().is_none())
            })?;
        unless_paid(&rules[index])?;
        let objects = Objects::of(decision, &actions);
        if objects.options.is_empty() {
            return None; // (mana, life: no choice of objects)
        }
        let read = attempt(|| {
            self.toll_weighed(decision, name, index, &actions, &objects, no)
                .ok()
                .flatten()
        });
        let read = read.unwrap_or_else(|error| {
            self.note(error);
            None
        });
        Some(read.unwrap_or_else(|| {
            self.count(&format!("toll.unread.{name}"));
            self.say(
                decision,
                no.label(),
                format!("{name}: what it asks for is not read; nothing is given up."),
                ir!({"model": V5, "unread": name}),
            );
            decision.choose(no)
        }))
    }

    /// No other object pays: the one that asks goes.
    fn nothing_to_give(&self, decision: &Decision, name: Sym, no: &Action) -> Ir {
        self.count("toll.nothingToGive");
        self.say(
            decision,
            no.label(),
            format!("{name}: nothing else there pays what it asks for."),
            ir!({"model": V5}),
        );
        decision.choose(no)
    }

    fn toll_weighed(
        &self,
        decision: &Decision,
        name: Sym,
        index: usize,
        actions: &[Action],
        objects: &Objects,
        no: &Action,
    ) -> Found<Option<Ir>> {
        self.max_ms.set(self.full_ms); // (as much as a play: what it keeps may be the reason of the play)
        self.begins();
        let bare = decision.bare();
        let seat = self.seat(&bare)?;
        let (tree, root) = (
            self.turn_tree(&seat, decision),
            Rc::new(seat.marking.clone()),
        );
        let own = names(Some(name));
        let end = format!(":{index}");
        let mut tolls = Toll::all(&tree.net).into_iter();
        let toll = tolls.find(|toll| {
            let card = toll.ways.first().and_then(|way| way.choose.card);
            toll.side == me()
                && toll.place.ends_with(&end)
                && card.is_some_and(|c| meet(&own, &names(Some(c))))
        });
        let Some(toll) = toll.map(Rc::new) else {
            return Ok(None);
        };
        let asked = {
            let mut m = Marking::clone(&root);
            m.set(toll.place, 1.0);
            m
        };
        let Some(among) = toll.among(&asked) else {
            return Ok(Some(self.nothing_to_give(decision, name, no)));
        };
        // what resolves after the object that asks
        let under = self.under(decision, &tree, &root, "toll");
        let after = {
            let (tree, root, toll) = (tree.clone(), root.clone(), toll.clone());
            Rc::new(move |set: Option<&[Sym]>, deal: &Tirage| {
                let (mut m, mut order) = tree.melange(&root, deal);
                *tree.root.borrow_mut() = root.clone();
                m.set(toll.place, 1.0);
                let m = match set {
                    Some(set) => toll.given(&tree.net, &m, set),
                    None => toll.refused(&tree.net, &m),
                };
                let left = under.iter().map(|p| &*p.obj);
                (tree.pile(m, left, &root, &mut order), order)
            })
        };
        let deals = self.deals(&bare, &root);
        let first = deals.get(0);
        let note = |set: Option<&[Sym]>| tree.note(&root, &after(set, &first).0, me());
        // few sets: each; many: searched, for a third of the time (`sets`)
        let count = among.count();
        let mut looked = 0;
        let found = among.looked(
            &mut |set| {
                looked += 1;
                note(Some(set))
            },
            &self.searching(),
        );
        if found.is_empty() {
            return Ok(Some(self.nothing_to_give(decision, name, no)));
        }
        let given = given_by(&tree, &toll, &root);
        let paid: Vec<(Paid, f64)> = found
            .into_iter()
            .filter_map(|(set, worth)| {
                let wanted: Vec<Given> = set.iter().map(|id| given[way_of(*id)]).collect();
                let action = actions[objects.option(wanted)?].clone();
                Some((Paid { set, action }, worth))
            })
            .take(self.within_reach())
            .collect();
        if paid.is_empty() {
            return Ok(None);
        }
        let no_key = Sym::new(NO);
        let mut prior = vec![(no_key, note(None))];
        let mut ways: Map<Sym, Option<Rc<Vec<Sym>>>> = Map::default();
        ways.insert(no_key, None);
        for (at, (way, worth)) in paid.iter().enumerate() {
            let key = sym!("pays {at}");
            ways.insert(key, Some(Rc::new(way.set.clone())));
            prior.push((key, *worth));
        }
        // (worth the same: the fewest objects given up first)
        let size = |key: &Sym| ways[key].as_ref().map_or(0, |set| set.len());
        let same = |worth: f64| round_to(worth, 9);
        prior.sort_by(|a, b| {
            let worth = same(b.1).total_cmp(&same(a.1));
            worth.then_with(|| size(&a.0).cmp(&size(&b.0)))
        });
        let prior: Map<Sym, f64> = prior.into_iter().collect();
        let labels: Map<Sym, Sym> = ways
            .iter()
            .map(|(key, set)| {
                let label = set.as_ref().map_or_else(
                    || no.label(),
                    |set| {
                        let named =
                            |id: &Sym| toll.ways[way_of(*id)].choose.told("tollTakes").py_str();
                        let given: Vec<String> = set.iter().map(named).collect();
                        sym!("give up {}", given.join(" + "))
                    },
                );
                (*key, label)
            })
            .collect();
        let play = |key: Sym, deal: &Rc<Tirage>| {
            let (after, deal, set) = (after.clone(), deal.clone(), ways[&key].clone());
            self.game_of(&tree, &root, move || {
                after(set.as_ref().map(|set| &set[..]), &deal)
            })
        };
        self.count("toll.weighed");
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
        let score = |key: &Sym| found.get(key).copied().unwrap_or(f64::NEG_INFINITY);
        let better = |key: &&Sym| (same(score(key)), std::cmp::Reverse(size(key)));
        let best = *first_max(prior.keys(), better).expect("refusing is always possible");
        let action = match best.strip_prefix("pays ").map(str::parse::<usize>) {
            Some(Ok(at)) => &paid[at].0.action,
            _ => no,
        };
        let shown: Vec<String> = ranked(&found)
            .iter()
            .take(4)
            .map(|(key, v)| format!("{} ({})", signed(*v), labels[key]))
            .collect();
        self.say(
            decision,
            labels[&best],
            format!(
                "{name}: {}: {} over the next turns; {looked} sets looked at of {} at most, {} played out.",
                labels[&best],
                shown.join(", "),
                told(count),
                found.len()
            ),
            ir!({"model": V5, "looked": looked as i64, "sets": count, "valued": found.len() as i64}),
        );
        Ok(Some(decision.choose(action)))
    }
}

/// An object given up: its card, whether it is tapped, its power.
type Given = (Sym, bool, f64);

fn whole_name(card: Sym) -> Sym {
    Sym::new(front(card.as_str()))
}

/// What each way of the net gives up.
fn given_by(tree: &TurnTree, toll: &Toll, root: &Marking) -> Vec<Given> {
    let given = |way: &Way| {
        let kind = way.choose.told("tollTakes").sym().expect("a named way");
        let from = way.choose.told("tollFrom").text();
        let info = tree.net.kinds.get(&(me(), kind));
        let card = info.and_then(|info| info.card).unwrap_or(kind);
        let there = !matches!(from, "hand" | "gy");
        let power = info.filter(|_| there);
        let power = power.map_or(0.0, |info| power_of(me(), kind, info).value(root));
        (whole_name(card), matches!(from, "tapped" | "done"), power)
    };
    toll.ways.iter().map(given).collect()
}

/// The Engine's options that give up objects: by the cards and whether each is tapped, their powers and their number.
struct Objects {
    options: Map<Vec<(Sym, bool)>, Vec<(Vec<f64>, usize)>>,
}

impl Objects {
    fn of(decision: &Decision, actions: &[Action]) -> Self {
        let stats = decision.game.raw.get("calculatedStats");
        let mut there: Map<Sym, Given> = Map::default();
        for player in decision.game.raw.get("players").items() {
            for zone in ["battlefield", "hand", "graveyard"] {
                for card in player.get(zone).items() {
                    let Some(id) = card.get("instanceId").sym() else {
                        continue;
                    };
                    let card = Card(card.clone());
                    let now = stats.get(&id).get("currentPower").num();
                    let power = now.unwrap_or(card.power() as f64);
                    let power = if zone == "battlefield" { power } else { 0.0 };
                    there.insert(id, (whole_name(card.name()), card.tapped(), power));
                }
            }
        }
        let mut options: Map<Vec<(Sym, bool)>, Vec<(Vec<f64>, usize)>> = Map::default();
        for (at, action) in actions.iter().enumerate() {
            if action.is("declinePayment") {
                continue;
            }
            let mut ids: Vec<Sym> = vec![];
            for (key, value) in action.decisions().entries() {
                if *key != *"manaPayment" {
                    strings(value, &mut |id| {
                        if there.contains_key(&id) && !ids.contains(&id) {
                            ids.push(id);
                        }
                    });
                }
            }
            if !ids.is_empty() {
                let (cards, powers) = apart(ids.iter().map(|id| there[id]).collect());
                options.entry(cards).or_default().push((powers, at));
            }
        }
        Self { options }
    }

    /// The option that gives up the same cards, tapped or not; of several, the one whose powers are the nearest.
    fn option(&self, wanted: Vec<Given>) -> Option<usize> {
        let (cards, powers) = apart(wanted);
        let same = self.options.get(&cards)?;
        let far = |held: &[f64]| -> f64 {
            let apart = held.iter().zip(&powers).map(|(a, b)| (a - b).abs());
            apart.sum()
        };
        first_max(same, |(held, _)| -far(held)).map(|(_, at)| *at)
    }
}

/// Objects in one order: what they are, and their powers.
fn apart(mut given: Vec<Given>) -> (Vec<(Sym, bool)>, Vec<f64>) {
    given.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2)));
    given
        .into_iter()
        .map(|(card, tapped, power)| ((card, tapped), power))
        .unzip()
}

/// Each text in `value`.
fn strings(value: &Ir, found: &mut dyn FnMut(Sym)) {
    if let Some(text) = value.sym() {
        found(text);
    }
    value.items().iter().for_each(|item| strings(item, found));
    let entries = value.entries().iter();
    entries.for_each(|(_, item)| strings(item, found));
}
