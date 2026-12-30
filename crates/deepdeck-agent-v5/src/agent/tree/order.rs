//! The order of triggers put on the stack together (CR 603.3b): every order that is not the same as another is one choice,
//! played out over the next turns; the questions that follow have the answers of the order chosen.

use super::looks::orders;
use super::{V5, ranked};
use crate::agent::decision::{Decision, attempt, text};
use crate::agent::stack::{Pending, read_stack};
use crate::agent::value::{Found, TreeAgent, me};
use crate::search::turn_tree::Tirage;
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Ir, Map, Sym, ir, sym};
use std::rc::Rc;

const ASKED: &str = "triggerOrder:";
/// The most triggers whose orders are all told apart (120 orders). Of more, each is tried first, the others as they came: the
/// Engine asks again for those left.
const ORDERED: usize = 5;

fn waits_for_its_place(item: &Ir) -> bool {
    *item.get("abilityKind") == *"triggeredAbility"
        && !item.get("decisions").get("triggerOrderSettled").truthy()
}

/// What tells two triggers apart.
fn look(item: &Ir) -> String {
    let card = item.get("card").get("definition").get("name").py_str();
    let told = ["abilityRule", "targets", "decisions"].map(|k| item.get(k).json(true));
    format!("{card} {}", told.join(" "))
}

fn id_of(item: &Ir) -> Sym {
    text(item.get("id"))
}

fn called(item: &Ir) -> Sym {
    text(item.get("card").get("definition").get("name"))
}

impl TreeAgent {
    /// Which of my triggers resolves first. None for any other question.
    pub(super) fn trigger_order(&self, decision: &Decision) -> Option<Ir> {
        if !decision.request_id.starts_with(ASKED) {
            return None;
        }
        let actions = decision.actions();
        let given = actions.first()?;
        let ids: Vec<Sym> = actions
            .iter()
            .filter_map(|a| a.id().as_str().strip_prefix(ASKED).map(Sym::new))
            .collect();
        let choose = |id: Sym| actions.iter().find(|a| *a.id() == *sym!("{ASKED}{id}"));
        let left = |order: &[Sym]| -> Vec<Sym> {
            let left = order.iter().filter(|id| ids.contains(id));
            left.copied().collect()
        };
        let planned = left(&self.first_to_last.borrow());
        if planned.len() == ids.len()
            && let Some(action) = planned.first().and_then(|id| choose(*id))
        {
            self.count("order.planned");
            return Some(decision.choose(action));
        }
        let read = attempt(|| self.orders_weighed(decision, &ids).ok().flatten());
        let order = read.unwrap_or_else(|error| {
            self.note(error);
            None
        });
        if let Some(action) = order.as_ref().and_then(|order| choose(*order.first()?)) {
            *self.first_to_last.borrow_mut() = if ids.len() > ORDERED {
                vec![]
            } else {
                order.unwrap_or_default()
            };
            return Some(decision.choose(action));
        }
        self.count("order.unread");
        self.say(
            decision,
            given.label(),
            format!(
                "{}: what these triggers do is not read; as they came.",
                given.label()
            ),
            ir!({"model": V5, "unread": given.label()}),
        );
        Some(decision.choose(given))
    }

    /// The best order of `ids`, the first to resolve first. None when none of them is read, or something else on the stack.
    fn orders_weighed(&self, decision: &Decision, ids: &[Sym]) -> Found<Option<Vec<Sym>>> {
        let raw = &decision.game.raw;
        let stack = raw.get("stack").items();
        let Some(mine) = ids
            .iter()
            .map(|id| stack.iter().find(|item| id_of(item) == *id))
            .collect::<Option<Vec<&Ir>>>()
        else {
            return Ok(None);
        };
        // the next to resolve first: what waits for its place goes over the rest, the active player's under the other's
        let settled = stack
            .iter()
            .rposition(|item| !waits_for_its_place(item))
            .map_or(0, |at| at + 1);
        let (under, waiting) = stack.split_at(settled);
        let is_mine = |item: &&Ir| item.get("controller").py_str() == decision.player_id.as_str();
        let theirs: Vec<&Ir> = waiting.iter().rev().filter(|item| !is_mine(item)).collect();
        // (placed already, by the answers before this one: they resolve before those left)
        let placed: Vec<&Ir> = waiting
            .iter()
            .rev()
            .filter(|item| is_mine(item) && !ids.contains(&id_of(item)))
            .collect();
        let my_turn = decision.game.is_my_turn();
        let over = placed.len() + if my_turn { theirs.len() } else { 0 };
        let (before, after) = if my_turn {
            (theirs, vec![])
        } else {
            (vec![], theirs)
        };
        let whole: Vec<Ir> = before
            .into_iter()
            .chain(placed)
            .chain(mine.iter().copied())
            .chain(after)
            .chain(under.iter().rev())
            .rev()
            .cloned()
            .collect();
        self.max_ms.set(self.full_ms);
        self.begins();
        let bare = decision.bare();
        let seat = self.seat(&bare)?;
        let (tree, root) = (
            self.turn_tree(&seat, decision),
            Rc::new(seat.marking.clone()),
        );
        let raw = raw.with("stack", Ir::list(whole));
        let Some(objects) = read_stack(&tree, &root, &raw, decision.player_id) else {
            return Ok(None);
        };
        let own: &[Pending] = &objects[over..over + ids.len()];
        for (item, object) in mine.iter().zip(own) {
            if !object.read {
                self.count(&format!("order.partly.{}", called(item)));
            }
        }
        if own.iter().all(|object| !object.read) {
            return Ok(None);
        }
        let places: Vec<Sym> = (0..ids.len()).map(|i| sym!("{i}")).collect();
        let tried: Vec<Vec<Sym>> = if ids.len() <= ORDERED {
            orders(&places)
        } else {
            self.count("order.firstOnly");
            (0..places.len())
                .map(|i| {
                    let mut order = places.clone();
                    let first = order.remove(i);
                    order.insert(0, first);
                    order
                })
                .collect()
        };
        let looks: Vec<String> = mine.iter().map(|item| look(item)).collect();
        let mut apart: Map<Vec<&String>, Vec<usize>> = Map::default();
        for order in tried {
            let order: Vec<usize> = order
                .iter()
                .map(|place| place.parse().expect("a place"))
                .collect();
            let seen = order.iter().map(|i| &looks[*i]).collect();
            apart.entry(seen).or_insert(order);
        }
        let ways: Map<Sym, Vec<usize>> = apart
            .into_values()
            .enumerate()
            .map(|(i, order)| (sym!("order {i}"), order))
            .collect();
        let named = |order: &[usize]| -> Vec<Sym> { order.iter().map(|i| ids[*i]).collect() };
        if let [only] = &ways.values().collect::<Vec<_>>()[..] {
            return Ok(Some(named(only)));
        }
        let (objects, ways) = (Rc::new(objects), Rc::new(ways));
        let resolved = {
            let (tree, root, ways) = (tree.clone(), root.clone(), ways.clone());
            Rc::new(move |key: Sym, deal: &Tirage| {
                let (m, mut order) = tree.melange(&root, deal);
                *tree.root.borrow_mut() = root.clone();
                let way = &ways[&key];
                let (first, rest) = objects.split_at(over);
                let (own, last) = rest.split_at(way.len());
                let all = first
                    .iter()
                    .chain(way.iter().map(|i| &own[*i]))
                    .chain(last)
                    .map(|p| &*p.obj);
                (tree.pile(m, all, &root, &mut order), order)
            })
        };
        let deals = self.deals(&bare, &root);
        let first = deals.get(0);
        let mut prior: Vec<(Sym, f64)> = ways
            .keys()
            .map(|key| (*key, tree.note(&root, &resolved(*key, &first).0, me())))
            .collect();
        prior.sort_by(|a, b| b.1.total_cmp(&a.1)); // (between equal ones, as they came)
        let prior: Map<Sym, f64> = prior.into_iter().collect();
        let labels: Map<Sym, Sym> = ways
            .iter()
            .map(|(key, order)| {
                let names: Vec<String> =
                    order.iter().map(|i| called(mine[*i]).to_string()).collect();
                (*key, Sym::from(names.join(", then ")))
            })
            .collect();
        let play = |key: Sym, deal: &Rc<Tirage>| {
            let (resolved, deal) = (resolved.clone(), deal.clone());
            self.game_of(&tree, &root, move || resolved(key, &deal))
        };
        self.count("order.weighed");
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
        let best = *first_max(prior.keys(), |key| score(key)).expect("there is an order");
        let shown: Vec<String> = ranked(&found)
            .iter()
            .take(4)
            .map(|(key, v)| format!("{v:+.2} ({})", labels[key]))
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
        Ok(Some(named(&ways[&best])))
    }
}
