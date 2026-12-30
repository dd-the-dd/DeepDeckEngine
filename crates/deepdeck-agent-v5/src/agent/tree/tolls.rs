//! "Sacrifice it unless you sacrifice any number of creatures with total power 12 or greater": refusing, and each set of
//! objects the net may pay with, played out over the next turns. The better one is the answer.

use super::{V5, ranked};
use crate::agent::decision::{Action, Decision, attempt, text};
use crate::agent::planner::{meet, names};
use crate::agent::stack::read_stack;
use crate::agent::value::{Found, TreeAgent, me, signed};
use crate::search::turn_tree::{Tirage, TurnTree};
use deepdeck_net::cards::readers::unless_paid;
use deepdeck_net::kinds::power_of;
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Ir, Map, Marking, Sym, Transition, ir, sym};
use std::rc::Rc;
use std::sync::Arc;

/// The Engine's name of a payment asked in the middle of an ability.
const ASKED: &str = "costPayment:";
const NO: &str = "no";

/// A way to pay: the moves of the net that choose the objects and give them up; and the Engine's option.
struct Paid {
    moves: Vec<Arc<Transition>>,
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
        attempt(|| {
            self.toll_weighed(decision, stack, name, index, &actions, no)
                .ok()
                .flatten()
        })
        .unwrap_or_else(|error| {
            self.note(error);
            None
        })
    }

    fn toll_weighed(
        &self,
        decision: &Decision,
        stack: &str,
        name: Sym,
        index: usize,
        actions: &[Action],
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
        let asks = tree.net.transitions.values().find_map(|t| {
            let place = t
                .told("owes")
                .sym()
                .filter(|_| t.told("tollPaid").truthy())?;
            (t.side == Some(me())
                && t.card.is_some_and(|c| meet(&own, &names(Some(c))))
                && place.ends_with(&end))
            .then_some(place)
        });
        let Some(place) = asks else {
            return Ok(None);
        };
        let asked = |m: &Marking| {
            let mut m = m.clone();
            m.set(place, 1.0);
            m
        };
        let mut refusal: Option<Arc<Transition>> = None;
        let mut paid: Vec<Paid> = vec![];
        let moves: Vec<Arc<Transition>> = tree
            .net
            .transitions
            .values()
            .filter(|t| t.told("owes").sym() == Some(place))
            .cloned()
            .collect();
        for t in &moves {
            if !t.told("tollPaid").truthy() && t.told("tollTakes").is_null() {
                refusal = Some(t.clone());
            }
        }
        let Some(refusal) = refusal else {
            return Ok(None);
        };
        each_payment(
            &tree,
            &asked(&root),
            &moves,
            &mut vec![],
            &mut |chosen: &[Arc<Transition>]| {
                if let Some(action) = option_of(&tree, &root, decision, actions, chosen) {
                    paid.push(Paid {
                        moves: chosen.to_vec(),
                        action,
                    });
                }
            },
        );
        if paid.is_empty() {
            return Ok(None);
        }
        // what resolves after the object that asks
        let raw = &decision.game.raw;
        let under: Vec<Ir> = raw
            .get("stack")
            .items()
            .iter()
            .filter(|item| item.get("id").py_str() != stack)
            .cloned()
            .collect();
        let under = read_stack(
            &tree,
            &root,
            &raw.with("stack", Ir::list(under)),
            decision.player_id,
        );
        if under.is_none() {
            self.count("toll.stackUnread");
        }
        let under = Rc::new(under.unwrap_or_default());
        let no_key = Sym::new(NO);
        let mut ways: Map<Sym, Rc<Vec<Arc<Transition>>>> = Map::default();
        ways.insert(no_key, Rc::new(vec![refusal]));
        for (at, way) in paid.iter().enumerate() {
            ways.insert(sym!("pays {at}"), Rc::new(way.moves.clone()));
        }
        let after = {
            let (tree, root) = (tree.clone(), root.clone());
            Rc::new(move |moves: &[Arc<Transition>], deal: &Tirage| {
                let (m, mut order) = tree.melange(&root, deal);
                *tree.root.borrow_mut() = root.clone();
                let mut m = m;
                m.set(place, 1.0);
                for t in moves {
                    m = tree.net.fire(&m, t);
                }
                let m = tree.net.settle(&m);
                let left = under.iter().map(|p| &*p.obj);
                (tree.pile(m, left, &root, &mut order), order)
            })
        };
        let deals = self.deals(&bare, &root);
        let first = deals.get(0);
        let mut prior: Vec<(Sym, f64)> = ways
            .iter()
            .map(|(key, moves)| (*key, tree.note(&root, &after(moves, &first).0, me())))
            .collect();
        prior.sort_by(|a, b| b.1.total_cmp(&a.1));
        let prior: Map<Sym, f64> = prior.into_iter().collect();
        let labels: Map<Sym, Sym> = ways
            .iter()
            .map(|(key, moves)| {
                let given: Vec<String> = moves
                    .iter()
                    .filter_map(|t| t.told("tollTakes").sym())
                    .map(|given| given.to_string())
                    .collect();
                let label = if *key == no_key {
                    no.label()
                } else {
                    sym!("give up {}", given.join(" + "))
                };
                (*key, label)
            })
            .collect();
        let play = |key: Sym, deal: &Rc<Tirage>| {
            let (after, deal, moves) = (after.clone(), deal.clone(), ways[&key].clone());
            self.game_of(&tree, &root, move || after(&moves, &deal))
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
        let best = *first_max(prior.keys(), |key| score(key)).expect("refusing is always possible");
        let action = match best.strip_prefix("pays ").map(str::parse::<usize>) {
            Some(Ok(at)) => &paid[at].action,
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
                "{name}: {}: {} over the next turns.",
                labels[&best],
                shown.join(", ")
            ),
            ir!({"model": V5}),
        );
        Ok(Some(decision.choose(action)))
    }
}

/// Each set of objects that pays: the moves that choose them, then the one that gives them up.
fn each_payment(
    tree: &TurnTree,
    m: &Marking,
    moves: &[Arc<Transition>],
    chosen: &mut Vec<Arc<Transition>>,
    found: &mut dyn FnMut(&[Arc<Transition>]),
) {
    for t in moves {
        let (pays, takes) = (
            t.told("tollPaid").truthy(),
            t.told("tollTakes").sym().is_some(),
        );
        if !(pays || takes) || !tree.net.enabled(m, t) {
            continue;
        }
        chosen.push(t.clone());
        if pays {
            found(chosen);
        } else {
            each_payment(tree, &tree.net.fire(m, t), moves, chosen, found);
        }
        chosen.pop();
    }
}

/// An object given up: its card, whether it is tapped, its power.
type Given = (Sym, bool, f64);

/// Each text in `value`.
fn strings(value: &Ir, found: &mut dyn FnMut(Sym)) {
    if let Some(text) = value.sym() {
        found(text);
    }
    value.items().iter().for_each(|item| strings(item, found));
    value
        .entries()
        .iter()
        .for_each(|(_, item)| strings(item, found));
}

/// The Engine's option that gives up the objects of these moves: the same cards, tapped or not; of several, the one whose
/// powers are the nearest.
fn option_of(
    tree: &TurnTree,
    root: &Marking,
    decision: &Decision,
    actions: &[Action],
    chosen: &[Arc<Transition>],
) -> Option<Action> {
    let sorted = |mut given: Vec<Given>| {
        given.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2)));
        given
    };
    let wanted = sorted(
        chosen
            .iter()
            .filter_map(|t| {
                let kind = t.told("tollTakes").sym()?;
                let from = t.told("tollFrom").text();
                let info = tree.net.kinds.get(&(me(), kind));
                let card = info.and_then(|info| info.card).unwrap_or(kind);
                let power = info.map_or(0.0, |info| power_of(me(), kind, info).value(root));
                Some((
                    card,
                    matches!(from, "tapped" | "done"),
                    if from == "hand" || from == "gy" {
                        0.0
                    } else {
                        power
                    },
                ))
            })
            .collect(),
    );
    let stats = decision.game.raw.get("calculatedStats");
    let players = decision.game.raw.get("players").items();
    let in_play = |id: Sym| {
        players.iter().any(|p| {
            let there = p.get("battlefield").items();
            there.iter().any(|c| *c.get("instanceId") == *id)
        })
    };
    let given = |action: &Action| -> Vec<Given> {
        let mut ids: Vec<Sym> = vec![];
        for (key, value) in action.decisions().entries() {
            if *key == *"manaPayment" {
                continue;
            }
            strings(value, &mut |id| {
                if !ids.contains(&id) && decision.game.card(Some(id)).is_some() {
                    ids.push(id);
                }
            });
        }
        sorted(
            ids.iter()
                .filter_map(|id| {
                    let card = decision.game.card(Some(*id))?;
                    let power = if in_play(*id) {
                        let now = stats.get(id).get("currentPower").num();
                        now.unwrap_or(card.power() as f64)
                    } else {
                        0.0
                    };
                    Some((card.name(), card.tapped(), power))
                })
                .collect(),
        )
    };
    let mut near: Option<(f64, &Action)> = None;
    for action in actions.iter().filter(|a| !a.is("declinePayment")) {
        let held = given(action);
        let same = held.len() == wanted.len()
            && held.iter().zip(&wanted).all(|(a, b)| {
                a.1 == b.1 && (a.0 == b.0 || meet(&names(Some(a.0)), &names(Some(b.0))))
            });
        if !same {
            continue;
        }
        let apart = held.iter().zip(&wanted).map(|(a, b)| (a.2 - b.2).abs());
        let apart: f64 = apart.sum();
        if near.is_none_or(|(least, _)| apart < least) {
            near = Some((apart, action));
        }
    }
    near.map(|(_, action)| action.clone())
}
