//! "You may ...": no and each way to do it, played out over the next turns; the better one is the answer, and the questions
//! asked while it is done have the answers of that way. A position no transition of the net reads is counted by card.

use super::targets::turned;
use super::unless::once_paid;
use super::{V5, front, ranked};
use crate::agent::decision::{Action, Decision, text, whole};
use crate::agent::planner::{meet, names};
use crate::agent::stack::{Pending, on_targets, read_stack, seen, target_unread, ways};
use crate::agent::value::{Found, TreeAgent, me, signed};
use crate::search::turn_tree::{Objet, Ordre, Tirage, TurnTree};
use deepdeck_net::build::effects::pay_or_lose;
use deepdeck_net::build::flags::untap_chosen;
use deepdeck_net::cards::readers::{
    X_DECISION, discards_to_draw, is_may, mana_value, offered_at_a_price, takes_from_its_player,
    turns_over_when_won,
};
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Ir, Map, Marking, Sym, Transition, ir, sym};
use std::rc::Rc;
use std::sync::Arc;

const PERFORM: &str = "performOptionalAction";
const NO: &str = "no";
/// "Pay {3}{U}{U}. If you don't, you lose the game", "you may pay {1}. If you do, draw a card."
const PAYMENT: &str = "optionalPayment:";
/// A payment tried in the middle of an ability, by the instruction's name for it.
const TRIED: &str = "costPayment:";
const DECLINE: &str = "declinePayment";
const PAYS: &str = "optionalPayCostPerformEffects";

/// The way an optional action is being done, for the questions asked meanwhile.
#[derive(Clone)]
pub struct Performed {
    pub(super) stack: Sym,
    pub(super) way: Arc<Transition>,
}

/// How doing it is read.
#[derive(Clone)]
enum Way {
    /// A move of the net, what it has left to do.
    Move(Rc<Objet>),
    /// A permanent tapped or untapped, which no move of the net does to it: the position that leaves, and what is done.
    Turned(Rc<Marking>, Arc<Transition>),
    /// "Reveal the top card: if it has that spell's mana value, counter it": the spell's place on the stack and its value.
    Matches(usize, f64),
}

/// The object that asks for a payment: `optionalPayment:stack:20`, or `costPayment:stack:12:resolutionPayment0`.
pub(super) fn charging(decision: &Decision) -> Option<Sym> {
    let id = decision.request_id.as_str();
    let tried = || Some(id.strip_prefix(TRIED)?.rsplit_once(':')?.0);
    id.strip_prefix(PAYMENT).or_else(tried).map(Sym::new)
}

/// `optionalAction:stack:75:1554`, or `resolution:stack:75:chooseOption:stack:75:1554`: the object that resolves, `stack:75`.
pub(super) fn resolving(decision: &Decision) -> Option<Sym> {
    if let Some(stack) = charging(decision) {
        return Some(stack);
    }
    let id = decision.request_id.as_str();
    let (_, rest) = ["optionalAction:", "chooseOption:"]
        .iter()
        .find_map(|asked| id.split_once(asked))?;
    Some(Sym::new(rest.rsplit_once(':')?.0))
}

/// To pay, and not to.
pub(super) fn pay_or_not(actions: &[Action]) -> Option<(&Action, &Action)> {
    let find = |declines: bool| actions.iter().find(|a| a.is(DECLINE) == declines);
    find(false).zip(find(true))
}

/// "You may discard a card": of the options that pay, each with its card, the one that gives the card this way gives.
pub(super) fn paying<'a>(
    decision: &Decision,
    actions: &'a [Action],
    way: &Transition,
) -> Option<&'a Action> {
    let gives = way.told("discards").sym()?;
    actions.iter().find(|action| {
        let card = action.decisions().get("costDiscardCard").sym();
        let card = card.and_then(|id| decision.game.card(Some(id)));
        card.is_some_and(|card| meet(&names(Some(card.name())), &names(Some(gives))))
    })
}

/// Mana and a player's own counters are there to be spent: a payment of these is made when what it buys is not read.
fn spends_little(pay: &Action) -> bool {
    let decisions = pay.decisions();
    ["manaPayment", "playerCounterPayment"]
        .iter()
        .any(|key| decisions.find(key).is_some())
}

/// The Engine's yes and no.
pub(super) fn yes_and_no(actions: &[Action]) -> Option<(&Action, &Action)> {
    let says = |yes: bool| {
        let option = if yes {
            "Perform the optional effects"
        } else {
            "Decline"
        };
        actions.iter().find(|a| {
            let said = a.decisions();
            *said.get(PERFORM) == Ir::Bool(yes)
                || said
                    .entries()
                    .iter()
                    .any(|(_, v)| matches!(v.items(), [only] if *only == *option))
        })
    };
    says(true).zip(says(false))
}

/// Counterbalance's shape: the top card revealed counters the spell that triggered it when their mana values are the same.
fn counters_by_value(rule: &Ir) -> bool {
    let [effect] = rule.get("effects").items() else {
        return false;
    };
    let ([top, shown], [then]) = (
        effect.get("actions").items(),
        effect.get("onPerformed").items(),
    ) else {
        return false;
    };
    let (seen, condition) = (top.get("value"), then.get("condition"));
    let like = condition.get("where");
    let [countered] = then.get("then").items() else {
        return false;
    };
    seen.kind() == "libraryTopCards"
        && whole(seen.get("count").get("value")) == Some(1)
        && shown.kind() == "revealCards"
        && then.kind() == "conditional"
        && condition.kind() == "objectMatchesFilter"
        && condition.get("object").kind() == "triggeringStackObject"
        && like.kind() == "sharesCharacteristic"
        && *like.get("characteristic") == *"manaValue"
        && !then.get("else").truthy()
        && countered.kind() == "counterSpell"
        && countered.get("spell").kind() == "triggeringStackObject"
}

/// The mana value of a spell on the stack, its X as announced (CR 202.3e).
fn value_of(item: &Ir) -> f64 {
    let definition = item.get("card").get("definition");
    let xs = definition.get("manaCost").py_str().matches("{X}").count() as f64;
    mana_value(definition) + xs * item.get("decisions").get(X_DECISION).num().unwrap_or(0.0)
}

impl TreeAgent {
    /// The objects of the stack as they are seen, for when one is asked about after it left it.
    pub fn remember_stack(&self, decision: &Decision) {
        let mut held = self.on_stack.borrow_mut();
        if held.len() > 200 {
            held.clear();
        }
        for item in decision.game.stack() {
            held.insert(text(item.get("id")), item.clone());
        }
    }

    /// "You may ...", or a question of the action being done. None for another choice.
    pub(super) fn optional(&self, decision: &Decision) -> Option<Ir> {
        let actions = decision.actions();
        let pays = charging(decision).is_some();
        if let ([only], true) = (&actions[..], pays) {
            self.count("payment.impossible");
            self.say(
                decision,
                only.label(),
                format!("{}: nothing else can be answered.", only.label()),
                ir!({"model": V5}),
            );
            return Some(decision.choose(only));
        }
        let asked = if pays {
            pay_or_not(&actions)
        } else {
            yes_and_no(&actions)
        };
        let Some((yes, no)) = asked else {
            return self.as_performed(decision);
        };
        *self.performed.borrow_mut() = None;
        let card = decision.raw().get("sourceCard").clone();
        let name = text(card.get("definition").get("name"));
        let (rule, index) = self.optional_rule(decision, &card).unzip();
        let read = crate::agent::decision::attempt(|| {
            self.optional_weighed(decision, &card, rule.as_ref()?, index?, yes, no)
                .ok()
                .flatten()
        });
        let own = read.unwrap_or_else(|error| {
            self.note(error);
            None
        });
        Some(own.unwrap_or_else(|| {
            // no transition reads it: done only when it takes nothing from its player
            self.count(&format!("optional.unread.{name}"));
            let does = if pays {
                spends_little(yes)
            } else {
                rule.as_ref()
                    .is_some_and(|rule| !takes_from_its_player(rule))
            };
            let action = if does { yes } else { no };
            self.say(
                decision,
                action.label(),
                format!(
                    "{}: what {name} does is not read, and it {}.",
                    action.label(),
                    if does && pays {
                        "takes only mana or counters of mine"
                    } else if does {
                        "takes nothing from me"
                    } else {
                        "may cost me"
                    }
                ),
                ir!({"model": V5, "unread": name}),
            );
            decision.choose(action)
        }))
    }

    /// "Pay ... If you don't, you lose the game" (the Pacts): refused, the game is lost as it resolves, and no position is
    /// worth less: it is paid whenever it can be. None for a payment with another price for refusing.
    pub(super) fn paid_or_lost(&self, decision: &Decision) -> Option<Ir> {
        let asked = decision.request_id.as_str();
        let id = asked.strip_prefix(PAYMENT)?;
        let card = decision.raw().get("sourceCard").clone();
        let held = self.on_stack.borrow().get(&Sym::new(id)).cloned();
        let due = match held.as_ref().map(|item| item.get("abilityRule")) {
            Some(rule) => pay_or_lose(rule),
            // (never seen on the stack: the only payment its card asks for)
            None => {
                let mut asks = card
                    .get("definition")
                    .get("rules")
                    .walk()
                    .into_iter()
                    .filter(|node| node.get("effects").items().iter().any(|e| e.kind() == PAYS));
                let only = asks.next()?;
                if asks.next().is_some() {
                    return None;
                }
                pay_or_lose(only)
            }
        };
        if due.is_null() {
            return None;
        }
        let actions = decision.actions();
        let pays = actions.iter().find(|a| !a.is("declinePayment"));
        let action = pays.or(actions.first())?;
        let name = text(card.get("definition").get("name"));
        self.count(if pays.is_some() {
            "payment.paid"
        } else {
            "payment.impossible"
        });
        self.say(
            decision,
            action.label(),
            format!(
                "{}: {name} asks for {}, or the game is lost{}.",
                action.label(),
                due.py_str(),
                if pays.is_some() {
                    ""
                } else {
                    ", and it cannot be paid"
                }
            ),
            ir!({"model": V5}),
        );
        Some(decision.choose(action))
    }

    /// The ability that asks, and its place among its card's.
    fn optional_rule(&self, decision: &Decision, card: &Ir) -> Option<(Ir, usize)> {
        let rules = card.get("definition").get("rules").items();
        let item = resolving(decision).and_then(|id| self.on_stack.borrow().get(&id).cloned());
        if let Some(item) = item {
            let rule = item.get("abilityRule");
            if let Some(index) = rules.iter().position(|r| r == rule) {
                return Some((rule.clone(), index));
            }
        }
        // (never seen on the stack: the only one of its card that asks in this form)
        let form = if charging(decision).is_some() {
            PAYS
        } else if decision.request_id.contains("optionalAction:") {
            "optionalAction"
        } else {
            "optionalEffects"
        };
        let mut asks = rules
            .iter()
            .enumerate()
            .filter(|(_, rule)| rule.walk().iter().any(|node| node.kind() == form));
        let (index, rule) = asks.next()?;
        asks.next().is_none().then(|| (rule.clone(), index))
    }

    fn optional_weighed(
        &self,
        decision: &Decision,
        card: &Ir,
        rule: &Ir,
        index: usize,
        yes: &Action,
        no: &Action,
    ) -> Found<Option<Ir>> {
        let raw = &decision.game.raw;
        let whole_rule = matches!(rule.get("effects").items(), [only]
            if is_may(only) && !only.get("onDeclined").truthy()
                || only.kind() == PAYS && !only.get("declineEffects").truthy());
        // (another player's "may" is not a move of mine in the net)
        let controller = resolving(decision)
            .and_then(|id| self.on_stack.borrow().get(&id).cloned())
            .map_or(card.get("controller").clone(), |item| {
                item.get("controller").clone()
            });
        if controller.truthy() && controller != *decision.player_id.as_str() {
            return Ok(None);
        }
        let won = turns_over_when_won(rule).is_some();
        if !whole_rule && !won {
            return Ok(None);
        }
        let actions = decision.actions();
        self.max_ms.set(self.full_ms); // (as much as a play: what is done may be the reason of the play)
        self.begins();
        let bare = decision.bare();
        let seat = self.seat(&bare)?;
        let (tree, root) = (
            self.turn_tree(&seat, decision),
            Rc::new(seat.marking.clone()),
        );
        // (the lands are tapped as the Engine says before it is done. The counters it takes are the move's own)
        let paid = if yes.decisions().find("manaPayment").is_some() {
            let raw = once_paid(&bare.game.raw, decision.player_id, yes);
            Rc::new(self.planner.marking(&seat.net, &bare.at(raw)))
        } else {
            root.clone()
        };
        let beneath = read_stack(&tree, &root, raw, decision.player_id, &|what| {
            self.count(what)
        });
        let on_stack = match resolving(decision) {
            Some(id) => self.on_stack.borrow().get(&id).cloned(),
            None => Some(card.clone()),
        };
        let on_stack = on_stack.unwrap_or(Ir::empty());
        let item = ir!({
            "abilityKind": rule.get("kind").clone(), "abilityRule": rule.clone(), "card": card.clone(),
            "controller": decision.player_id, "targets": on_stack.get("targets").clone(),
            "decisions": on_stack.get("decisions").clone()
        });
        // what the net's transitions of this ability take beside the hand and the board
        let own = names(Some(text(card.get("definition").get("name"))));
        let pool = Sym::new("mana:me");
        let mut there: Vec<(Sym, f64)> = vec![];
        for t in tree.net.transitions.values() {
            let Some(called) = t.card.filter(|c| meet(&own, &names(Some(*c)))) else {
                continue;
            };
            let flip = sym!("won:me:{called}:{index}");
            // (a move that asks for the mana finds what those lands gave)
            if yes.decisions().find("manaPayment").is_some()
                && t.told("paid").truthy()
                && *t.told("ability") == Ir::Int(index as i64)
                && !there.iter().any(|(p, _)| *p == pool)
            {
                let asked = t.inputs.iter().filter(|(p, _)| *p == pool).map(|(_, w)| *w);
                let asked = asked.chain(t.generic.map(|(_, w)| w));
                let mana = asked.map(|w| w.value(&*paid)).sum::<f64>();
                there.push((pool, paid.at(pool) + mana));
            }
            if won && tree.net.has(flip) && !there.iter().any(|(p, _)| *p == flip) {
                there.push((flip, 1.0));
            }
        }
        let holding = move |m: &Marking| {
            let mut m = m.clone();
            there.iter().for_each(|(p, n)| m.set(*p, *n));
            m
        };
        let mut read: Map<Sym, Way> = Map::default();
        if counters_by_value(rule) {
            let Some(objects) = &beneath else {
                return Ok(None);
            };
            let stack = raw.get("stack").items();
            let spell = stack.iter().rev().position(|item| {
                !item.get("abilityKind").truthy()
                    && item.get("controller").py_str() != decision.player_id.as_str()
            });
            let Some(at) = spell.filter(|at| *at < objects.len() && root.of("lib:me") >= 1.0)
            else {
                return Ok(None);
            };
            let value = value_of(&stack[stack.len() - 1 - at]);
            read.insert(Sym::new("reveal"), Way::Matches(at, value));
        } else {
            let at = holding(&paid);
            let found = ways(&tree, &at, &item, me());
            let told = found.unread.is_none();
            if let Some(what) = &found.unread {
                self.count(what);
            }
            let found = found.moves;
            // (its target is chosen already)
            let cards = seen(raw, decision.player_id);
            let found = on_targets(&tree, &at, found, &item, &cards);
            if told && found.is_none() {
                self.count(&target_unread(text(card.get("definition").get("name"))));
            }
            for (way, effect) in found.unwrap_or_default() {
                let turned = way.inputs.iter().any(|(p, _)| p.starts_with("won:"));
                if way.told("declined").truthy() || turned != won {
                    continue;
                }
                let doing = Objet::Effet(way.clone(), effect);
                if tree.resout_si(&at, &doing).is_some() {
                    read.insert(way.id, Way::Move(Rc::new(doing)));
                }
            }
            if discards_to_draw(rule).is_some() || offered_at_a_price(rule) {
                // (my hand is known: no way that does not name what it discards)
                let named = |way: &Way| {
                    matches!(way, Way::Move(doing) if ["discards", "discardsBoth"]
                        .iter()
                        .any(|key| doing.coup().told(key).truthy()))
                };
                if read.values().any(named) {
                    read.retain(|_, way| named(way));
                }
            }
        }
        let mut taps_mine = false;
        if read.is_empty()
            && let Some((seen, way)) = turned(&bare, rule, on_stack.get("targets"))
        {
            taps_mine = way.told("mine").truthy() && *way.told("effect") == *"tapPermanent";
            let there = self.planner.marking(&seat.net, &bare.at(seen));
            read.insert(way.id, Way::Turned(Rc::new(there), way));
        }
        if read.is_empty() {
            return Ok(None);
        }
        let path = format!("rules[{index}]");
        let partly = tree.net.unread.iter().any(|(name, paths)| {
            meet(&own, &names(Some(*name))) && paths.iter().any(|p| p.as_str().contains(&path))
        });
        if partly && !won {
            self.count(&format!(
                "optional.partly.{}",
                text(card.get("definition").get("name"))
            ));
        }
        if beneath.is_none() {
            self.count("optional.stackUnread");
        }
        // (the line the move was chosen for says it already)
        let ids = |way: &Way| match way {
            Way::Move(doing) => Some(doing.coup().id),
            Way::Turned(_, way) => Some(way.id),
            Way::Matches(..) => None,
        };
        if let Some((label, answers)) = self.in_line(decision, "optional") {
            let mut said = answers
                .iter()
                .filter_map(|id| tree.net.transitions.get(*id));
            let refuses = said.any(|t| {
                t.told("declined").truthy()
                    && *t.told("ability") == Ir::Int(index as i64)
                    && meet(&own, &names(t.card))
            });
            if refuses {
                self.count("line.followed.optional");
                self.says_carried(decision, no.label(), label);
                return Ok(Some(decision.choose(no)));
            }
        }
        let named = read.values().filter_map(ids);
        if let Some((label, id)) = self.line_answer(decision, "optional", named) {
            let way = match read.values().find(|way| ids(way) == Some(id)) {
                Some(Way::Move(doing)) => Some(doing.coup().clone()),
                Some(Way::Turned(_, way)) => Some(way.clone()),
                _ => None,
            };
            let action = Self::yes_for(decision, &actions, way.as_deref(), yes);
            let choice = way.as_ref().map_or(yes.label(), |way| way.label);
            *self.performed.borrow_mut() = way
                .zip(resolving(decision))
                .map(|(way, stack)| Performed { stack, way });
            self.says_carried(decision, choice, label);
            return Ok(Some(decision.choose(action)));
        }
        let beneath: Rc<Vec<Pending>> = Rc::new(beneath.unwrap_or_default());
        let holding = Rc::new(holding);
        let after = move |tree: &TurnTree,
                          root: &Rc<Marking>,
                          m: Marking,
                          order: Ordre,
                          way: Option<&Way>| {
            let (mut order, mut skipped) = (order, None);
            *tree.root.borrow_mut() = root.clone();
            let m = match way {
                Some(Way::Move(doing)) => tree
                    .resout_si(&holding(&m), doing)
                    .map_or(m, |done| tree.pioche(done, &mut order)),
                Some(Way::Matches(at, value)) => {
                    let top = order.get(&me()).and_then(|mine| mine.first());
                    let definition = top.and_then(|name| tree.cartes.get(&me())?.get(name));
                    if definition.is_some_and(|d| mana_value(d) == *value) {
                        skipped = Some(*at);
                    }
                    m
                }
                Some(Way::Turned(..)) | None => m,
            };
            let m = tree.net.settle(&m);
            let left = beneath
                .iter()
                .enumerate()
                .filter(|(at, _)| Some(*at) != skipped)
                .map(|(_, object)| &*object.obj);
            (tree.pile(m, left, root, &mut order), order)
        };
        let after = Rc::new(after);
        let no_key = Sym::new(NO);
        let deals = self.deals(&bare, &root);
        let first = deals.get(0);
        let keys = [no_key].into_iter().chain(read.keys().copied());
        // (the position it is done from)
        let from = |key: Sym| match read.get(&key) {
            Some(Way::Turned(there, _)) => there,
            Some(_) => &paid,
            None => &root,
        };
        let mut prior: Vec<(Sym, f64)> = self.in_time(keys, |key| {
            let (m, order) = tree.melange(from(key), &first);
            let (m, _) = after(&tree, &root, m, order, read.get(&key));
            tree.note(&root, &m, me())
        });
        // the best at first sight is played out first; of equals, the one that takes nothing from me
        let free = !takes_from_its_player(rule) && charging(decision).is_none() && !taps_mine;
        prior.sort_by(|a, b| {
            let even = |key: Sym| (key != no_key) != free;
            b.1.total_cmp(&a.1).then(even(a.0).cmp(&even(b.0)))
        });
        let prior: Map<Sym, f64> = prior.into_iter().collect();
        let labels: Map<Sym, Sym> = prior
            .keys()
            .map(|key| {
                let label = match read.get(key) {
                    None => no.label(),
                    Some(Way::Move(doing)) => doing.coup().label,
                    Some(Way::Turned(_, way)) => way.label,
                    Some(Way::Matches(..)) => yes.label(),
                };
                (*key, label)
            })
            .collect();
        let play = |key: Sym, deal: &Rc<Tirage>| {
            let (t, r, from, d, way, after) = (
                tree.clone(),
                root.clone(),
                from(key).clone(),
                deal.clone(),
                read.get(&key).cloned(),
                after.clone(),
            );
            self.game_of(&tree, &root, move || {
                let (m, order) = t.melange(&from, &d);
                after(&t, &r, m, order, way.as_ref())
            })
        };
        self.count("optional.weighed");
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
        // (all that can be done with a permanent of mine tapped can be done with it untapped: doing that alone is worth no less
        // than declining, whatever the deals played say)
        let untaps = |key: &Sym| {
            untap_chosen(rule).is_some()
                && matches!(read.get(key), Some(Way::Move(doing)) if doing.coup().told("untaps").truthy())
        };
        let score = |key: &Sym| {
            if untaps(key) {
                score(key).max(score(&no_key))
            } else {
                score(key)
            }
        };
        let best = *first_max(prior.keys(), |key| (score(key), untaps(key)))
            .expect("no is always possible");
        let action = match read.get(&best) {
            None => no,
            Some(Way::Move(doing)) => paying(decision, &actions, doing.coup()).unwrap_or(yes),
            Some(_) => yes,
        };
        self.count(if best == no_key {
            "optional.no"
        } else {
            "optional.yes"
        });
        let done = match read.get(&best) {
            Some(Way::Move(doing)) => Some(doing.coup().clone()),
            Some(Way::Turned(_, way)) => Some(way.clone()),
            Some(Way::Matches(..)) | None => None,
        };
        *self.performed.borrow_mut() = done
            .zip(resolving(decision))
            .map(|(way, stack)| Performed { stack, way });
        let shown: Vec<String> = ranked(&found)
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

    /// "Tap or untap target creature": the option whose effect is the one of the way being done.
    fn same_effect(&self, decision: &Decision, held: &Performed) -> Option<Action> {
        let does = held.way.told("effect");
        let stack = self.on_stack.borrow();
        let rule = stack.get(&held.stack)?.get("abilityRule");
        let nodes = rule.walk().into_iter();
        let choice = nodes
            .filter(|node| node.kind() == "chooseOneEffect")
            .find(|node| {
                let mut options = node.get("options").items().iter();
                options.all(|o| o.get("effects").items().len() == 1)
            })?;
        let mut options = choice.get("options").items().iter();
        let option = options.find(|o| *does == *o.get("effects").items()[0].kind())?;
        decision.actions().into_iter().find(|a| {
            a.decisions()
                .entries()
                .iter()
                .any(|(_, v)| matches!(v.items(), [only] if only == option.get("label")))
        })
    }

    /// The answer the way being done has for this question: the amount paid, the cards discarded, the effect chosen.
    fn as_performed(&self, decision: &Decision) -> Option<Ir> {
        let held = self.performed.borrow().clone()?;
        let asked = decision.request_id.as_str();
        if !asked.contains(&format!(":{}:", held.stack)) {
            return None;
        }
        let choice = decision.choice();
        if let Some(n) = whole(held.way.told("chosen")).filter(|_| asked.contains("chosenNumber")) {
            let bound = |key: &str| whole(choice.get(key));
            if bound("minimum").is_some_and(|low| n < low)
                || bound("maximum").is_some_and(|high| n > high)
            {
                return None;
            }
            self.count("optional.followed");
            self.say(
                decision,
                n,
                format!("{n}: as it was weighed."),
                ir!({"model": V5}),
            );
            return Some(decision.choose_number(n));
        }
        if let Some(action) = self.same_effect(decision, &held) {
            self.count("optional.followed");
            self.say(
                decision,
                action.label(),
                format!("{}: as it was weighed.", action.label()),
                ir!({"model": V5}),
            );
            return Some(decision.choose(&action));
        }
        let (one, exiled) = (held.way.told("discards"), held.way.told("imprints"));
        let found = held.way.told("picks");
        let wanted: Vec<Sym> = if one.truthy() {
            vec![text(one)]
        } else if exiled.truthy() {
            vec![text(exiled)]
        } else if found.truthy() {
            vec![text(found)]
        } else {
            held.way
                .told("discardsBoth")
                .items()
                .iter()
                .map(text)
                .collect()
        };
        let taken = if exiled.truthy() {
            "chosenZoneCards"
        } else if !one.truthy() && found.truthy() {
            "searchedCards"
        } else {
            "discardSelection"
        };
        if wanted.is_empty() || !asked.contains(taken) {
            return None;
        }
        let mut ids: Vec<Sym> = vec![];
        for name in &wanted {
            let id = choice
                .get("candidateCardInstanceIds")
                .items()
                .iter()
                .map(|id| Sym::from(id.py_str()))
                .find(|id| {
                    let called = decision.game.card(Some(*id)).map(|card| card.name());
                    !ids.contains(id) && meet(&names(called), &names(Some(*name)))
                })?;
            ids.push(id);
        }
        self.count("optional.followed");
        let shown: Vec<&str> = wanted.iter().map(|name| front(name.as_str())).collect();
        self.say(
            decision,
            sym!("{}", shown.join(" + ")),
            format!("{}: as it was weighed.", shown.join(" and ")),
            ir!({"model": V5}),
        );
        Some(decision.choose_cards(&ids))
    }
}
