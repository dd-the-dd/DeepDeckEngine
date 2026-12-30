//! "..., unless its controller pays {1}": to pay, with the lands it taps, and not to, with what happens then, are played out over
//! the next turns. What happens is read for a counterspell, a permanent sacrificed and cards drawn; another one is counted by
//! card, and paid for. A payment that is not mana is counted too, and refused.

use super::{V5, ranked};
use crate::agent::decision::{Action, Decision, attempt, text, whole};
use crate::agent::stack::read_stack;
use crate::agent::value::{Found, TreeAgent, me, signed};
use crate::search::turn_tree::{Ordre, Tirage, TurnTree};
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Ir, Map, Marking, Sym, ir, sym};
use std::rc::Rc;

const ASKED: &str = "costPayment:";
const DECLINE: &str = "declinePayment";

/// What happens when nothing is paid.
#[derive(Clone)]
enum Else {
    /// This object of the stack, by its place from the top, is countered.
    Countered(usize),
    /// The source is sacrificed.
    Sacrificed,
    /// This player draws cards.
    Draws(Sym, f64),
}

/// `costPayment:stack:7:unlessPayment0`: the object that resolves, `stack:7`, and the instruction's name for its cost.
fn payment(decision: &Decision) -> Option<(Sym, Sym)> {
    let rest = decision.request_id.as_str().strip_prefix(ASKED)?;
    let (stack, cost) = rest.rsplit_once(':')?;
    Some((Sym::new(stack), Sym::new(cost)))
}

/// The one thing a card does when this cost is not paid.
fn unpaid(card: &Ir, cost: Sym) -> Option<Ir> {
    let rules = card.get("definition").get("rules");
    let after = rules.walk().into_iter().find(|node| {
        let condition = node.get("condition");
        node.kind() == "conditional"
            && condition.kind() == "costWasPaid"
            && *condition.get("value") == Ir::Bool(false)
            && text(condition.get("decisionId")) == cost
            && !node.get("else").truthy()
    })?;
    let mut done = after.get("then").items();
    while let [only] = done {
        if only.kind() != "optionalEffects" {
            return Some(only.clone());
        }
        done = only.get("effects").items();
    }
    None
}

/// `raw` with this change made to every permanent that has it; one not kept goes to its owner's graveyard.
pub(super) fn with_permanents(raw: &Ir, change: impl Fn(&Ir) -> Option<Ir>) -> Ir {
    let seats = raw.get("players").items().iter().map(|seat| {
        let mut gone = seat.get("graveyard").items().to_vec();
        let mut kept: Vec<Ir> = vec![];
        for card in seat.get("battlefield").items() {
            match change(card) {
                Some(card) => kept.push(card),
                None => gone.push(card.clone()),
            }
        }
        seat.with("battlefield", Ir::list(kept))
            .with("graveyard", Ir::list(gone))
    });
    raw.with("players", Ir::list(seats.collect::<Vec<Ir>>()))
}

/// `raw` once this payment is made: what it taps is tapped, and the mana it takes has left the pool.
pub(super) fn once_paid(raw: &Ir, player: Sym, pay: &Action) -> Ir {
    let sources: Vec<String> = pay
        .raw()
        .get("paymentSources")
        .items()
        .iter()
        .map(Ir::py_str)
        .collect();
    let tapped = with_permanents(raw, |card| {
        let taps = sources.contains(&card.get("instanceId").py_str());
        Some(if taps {
            card.with("tapped", true)
        } else {
            card.clone()
        })
    });
    let spent = pay.decisions().get("manaPoolPayment").clone();
    let seats = tapped.get("players").items().iter().map(|seat| {
        if seat.get("id").py_str() != player.as_str() {
            return seat.clone();
        }
        let pool = seat.get("manaPool").items().iter().enumerate();
        let left =
            pool.filter(|(at, _)| !spent.items().iter().any(|i| whole(i) == Some(*at as i64)));
        seat.with("manaPool", Ir::list(left.map(|(_, unit)| unit.clone())))
    });
    tapped.with("players", Ir::list(seats.collect::<Vec<Ir>>()))
}

impl TreeAgent {
    /// Whether to pay for what resolves. None for another choice.
    pub(super) fn unless_paid(&self, decision: &Decision) -> Option<Ir> {
        let (stack, cost) = payment(decision)?;
        let actions = decision.actions();
        let pay = actions.iter().find(|a| !a.is(DECLINE))?;
        let decline = actions.iter().find(|a| a.is(DECLINE))?;
        let card = decision.raw().get("sourceCard").clone();
        let name = text(card.get("definition").get("name"));
        let then = unpaid(&card, cost)?;
        // (only mana is read as a payment: what else it takes, objects or life, is not given up without being weighed)
        if pay.decisions().find("manaPayment").is_none() {
            self.count(&format!("unless.unread.{name}"));
            self.say(
                decision,
                decline.label(),
                format!(
                    "{}: what {name} takes is not read, and is not paid.",
                    decline.label()
                ),
                ir!({"model": V5, "unread": name}),
            );
            return Some(decision.choose(decline));
        }
        let read = attempt(|| {
            self.unless_weighed(decision, &card, stack, &then, pay, decline)
                .unwrap_or_else(|_| {
                    self.note("unless: no net".into());
                    None
                })
        });
        let own = read.unwrap_or_else(|error| {
            self.note(error);
            None
        });
        Some(own.unwrap_or_else(|| {
            self.count(&format!("unless.unread.{name}"));
            self.say(
                decision,
                pay.label(),
                format!(
                    "{}: what {name} does otherwise is not read, and it is paid for.",
                    pay.label()
                ),
                ir!({"model": V5, "unread": name}),
            );
            decision.choose(pay)
        }))
    }

    /// What happens when nothing is paid, as the turns are played out with it.
    fn otherwise(&self, decision: &Decision, card: &Ir, stack: Sym, then: &Ir) -> Option<Else> {
        let held = self.on_stack.borrow().get(&stack).cloned();
        let by = held
            .as_ref()
            .map_or(card, |item| item)
            .get("controller")
            .py_str();
        let side = if by == decision.player_id.as_str() {
            me()
        } else {
            Sym::new("opponent")
        };
        let of_source =
            |player: &Ir| player.kind() == "controllerOf" && player.get("object").kind() == "self";
        match then.kind() {
            "counterSpell" | "counterStackObject" => {
                let left = beneath(decision, stack);
                let Some(held) = held else {
                    // (the Engine passes for who has nothing to do: I was asked nothing while it was there. Its controller
                    // pays, so it is aimed at something of mine: the only one, or it is not told which)
                    let mut mine = left.iter().rev().enumerate().filter(|(_, item)| {
                        item.get("controller").py_str() == decision.player_id.as_str()
                    });
                    let (at, _) = mine.next()?;
                    return mine.next().is_none().then_some(Else::Countered(at));
                };
                let targets = held.get("targets").clone();
                let aimed: Vec<String> = targets
                    .walk()
                    .into_iter()
                    .flat_map(|node| node.entries().iter().map(|(_, value)| value.py_str()))
                    .collect();
                let hit = |item: &Ir| aimed.contains(&item.get("id").py_str());
                let at = left.iter().rev().position(hit)?;
                Some(Else::Countered(at))
            }
            "sacrificePermanent" if then.get("permanent").kind() == "self" => {
                Some(Else::Sacrificed)
            }
            "drawCards" if of_source(then.get("player")) => {
                let count = then.get("count");
                let n = count
                    .get("value")
                    .num()
                    .filter(|_| count.kind() == "integer")?;
                Some(Else::Draws(side, n))
            }
            _ => None,
        }
    }

    fn unless_weighed(
        &self,
        decision: &Decision,
        card: &Ir,
        stack: Sym,
        then: &Ir,
        pay: &Action,
        decline: &Action,
    ) -> Found<Option<Ir>> {
        let Some(otherwise) = self.otherwise(decision, card, stack, then) else {
            self.note(format!("unless: {} is not read", then.kind()));
            return Ok(None);
        };
        self.max_ms.set(self.full_ms); // (as much as a play: a spell may depend on it)
        self.begins();
        let bare = decision.bare();
        let raw = &bare.game.raw;
        let tapped = once_paid(raw, decision.player_id, pay);
        let source = card.get("instanceId").py_str();
        let without = with_permanents(raw, |card| {
            let stays =
                !matches!(otherwise, Else::Sacrificed) || card.get("instanceId").py_str() != source;
            stays.then(|| card.clone())
        });
        let seat = self.seat(&bare)?;
        let tree = self.turn_tree(&seat, decision);
        let root = Rc::new(seat.marking.clone());
        let paid = Rc::new(self.planner.marking(&seat.net, &bare.at(tapped)));
        let not = Rc::new(self.planner.marking(&seat.net, &bare.at(without)));
        let left = beneath(decision, stack);
        let spell = match otherwise {
            Else::Countered(at) => left.iter().rev().nth(at).cloned(),
            _ => None,
        };
        let under = read_stack(
            &tree,
            &root,
            &decision.game.raw.with("stack", Ir::list(left)),
            decision.player_id,
            &|what| self.count(what),
        );
        let under = Rc::new(match (under, &otherwise) {
            (Some(under), _) => under,
            (None, Else::Countered(_)) => {
                self.note("unless: the stack is not read".into());
                return Ok(None);
            }
            (None, _) => {
                self.count("unless.stackUnread");
                vec![]
            }
        });
        let (yes, no) = (Sym::new("pay"), Sym::new("no"));
        let after = {
            let root = root.clone();
            Rc::new(
                move |tree: &TurnTree, key: Sym, deal: &Tirage| -> (Marking, Ordre) {
                    *tree.root.borrow_mut() = root.clone();
                    let from = if key == yes { &paid } else { &not };
                    let (mut m, mut order) = tree.melange(from, deal);
                    let mut step = |place: Sym, by: f64| {
                        if tree.net.has(place) {
                            let there = m.at(place) + by;
                            m.set(place, there);
                        }
                    };
                    let mut skipped = None;
                    match &otherwise {
                        _ if key == yes => {}
                        Else::Countered(at) => {
                            skipped = Some(*at);
                            if let Some(item) =
                                spell.as_ref().filter(|i| !i.get("abilityKind").truthy())
                            {
                                let owner = under.get(*at).map_or(me(), |object| object.side);
                                let name = text(item.get("card").get("definition").get("name"));
                                step(sym!("gy:{owner}"), 1.0);
                                step(sym!("gy:{owner}:{name}"), 1.0);
                            }
                        }
                        Else::Draws(side, n) => step(sym!("drawReq:{side}"), *n),
                        Else::Sacrificed => {}
                    }
                    let m = tree.pioche(tree.net.settle(&m), &mut order);
                    let resolves = under
                        .iter()
                        .enumerate()
                        .filter(|(at, _)| Some(*at) != skipped)
                        .map(|(_, object)| &*object.obj);
                    (tree.pile(m, resolves, &root, &mut order), order)
                },
            )
        };
        let deals = self.deals(&bare, &root);
        let first = deals.get(0);
        let mut prior: Vec<(Sym, f64)> = [yes, no]
            .into_iter()
            .map(|key| {
                let there = after(&tree, key, &first).0;
                (key, tree.note(&root, &there, me()))
            })
            .collect();
        prior.sort_by(|a, b| b.1.total_cmp(&a.1));
        let prior: Map<Sym, f64> = prior.into_iter().collect();
        let labels: Map<Sym, Sym> = [(yes, pay.label()), (no, decline.label())]
            .into_iter()
            .collect();
        let play = |key: Sym, deal: &Rc<Tirage>| {
            let (after, tree_, deal) = (after.clone(), tree.clone(), deal.clone());
            self.game_of(&tree, &root, move || after(&tree_, key, &deal))
        };
        self.count("unless.weighed");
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
        let best = *first_max(prior.keys(), |key| score(key)).expect("two answers");
        let action = if best == yes { pay } else { decline };
        let shown: Vec<String> = ranked(&found)
            .iter()
            .map(|(key, v)| format!("{} ({})", signed(*v), labels[key]))
            .collect();
        self.say(
            decision,
            action.label(),
            format!(
                "{}: {} over the next turns.",
                action.label(),
                shown.join(", ")
            ),
            ir!({"model": V5}),
        );
        Ok(Some(decision.choose(action)))
    }
}

/// What is on the stack, the first cast first, but for the object that resolves.
fn beneath(decision: &Decision, stack: Sym) -> Vec<Ir> {
    let items = decision.game.raw.get("stack").items().iter();
    items
        .filter(|item| item.get("id").py_str() != stack.as_str())
        .cloned()
        .collect()
}
