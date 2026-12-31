//! The targets of a trigger of mine: those the plan had in mind when the card was played, else the ones worth the most over the
//! next turns, each played out by the net's move that takes it. Targets no move takes are counted by card.

use super::unless::with_permanents;
use super::{V5, ranked};
use crate::agent::adversary::{Fit, fits_targets, named_ids};
use crate::agent::decision::{Action, Card, Decision, attempt, text};
use crate::agent::planner::{meet, names};
use crate::agent::stack::{read_stack, ways};
use crate::agent::value::{Found, TreeAgent, me, signed};
use crate::search::turn_tree::{Objet, Tirage, TurnTree};
use deepdeck_net::build::flags::untap_chosen;
use deepdeck_net::cards::game_pieces::paid_then_triggers;
use deepdeck_net::cards::readers::mana_value;
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Ir, Map, Marking, Sym, Transition, ir, sym};
use std::rc::Rc;
use std::sync::Arc;

const ASKED: &str = "triggerTargets:";
/// "When you do, ... target ...": asked as the ability that made it resolves, once what it asks for is paid (CR 603.12).
const REFLEXIVE: &str = "reflexiveTargets:";
const REFLEXES: &str = "reflexiveTargets";
/// What an instruction does to a target its controller would rather see on the other side.
const HURTS: [&str; 14] = [
    "destroy",
    "exile",
    "dealDamage",
    "returnToOwnersHand",
    "tap",
    "counterSpell",
    "discard",
    "sacrifice",
    "loseLife",
    "mill",
    "gainControl",
    "installLoseAllAbilities",
    "fight",
    "revealHand",
];

fn aims_at_nothing(action: &Action) -> bool {
    named_ids(action.targets(), true).is_empty() && !action.decisions().get("chosenModes").truthy()
}

/// What the player sees of a choice of targets: two that look the same are one choice.
fn looks(decision: &Decision, action: &Action) -> String {
    let seen = |id: Sym| match decision.game.card(Some(id)) {
        Some(card) => {
            let raw = card.raw();
            let stats = decision.game.raw.get("calculatedStats").get(&id);
            format!(
                "{} {} {} {} {}",
                card.name(),
                card.controller(),
                raw.get("tapped").truthy(),
                raw.get("counters").json(true),
                stats.json(true)
            )
        }
        None => format!("player {id}"),
    };
    let slots: Vec<String> = action
        .targets()
        .entries()
        .iter()
        .map(|(slot, aimed)| {
            let mut ids: Vec<String> = named_ids(aimed, true).into_iter().map(seen).collect();
            ids.sort();
            format!("{slot}: {}", ids.join(", "))
        })
        .collect();
    format!(
        "{} {}",
        slots.join("; "),
        action.decisions().get("chosenModes").json(true)
    )
}

/// What an option does: a move of the net has it left to do, or the position it leaves is seen.
#[derive(Clone)]
enum Done {
    Move(Rc<Objet>),
    Seen(Rc<Marking>),
}

/// "You may tap or untap target creature", its target chosen: the position once that permanent is turned, read on the board
/// itself, and what was done to it. None for an ability that does anything else.
pub(super) fn turned(
    decision: &Decision,
    rule: &Ir,
    targets: &Ir,
) -> Option<(Ir, Arc<Transition>)> {
    untap_chosen(rule)?;
    let aimed = named_ids(targets, false);
    let [id] = aimed.iter().copied().collect::<Vec<Sym>>()[..] else {
        return None;
    };
    let card = decision.game.permanent(Some(id))?;
    let tapped = card.tapped();
    let bare = decision.game.raw.with("stack", Ir::list(Vec::<Ir>::new()));
    let seen = with_permanents(&bare, |held| {
        Some(if held.get("instanceId").py_str() == id.as_str() {
            held.with("tapped", !tapped)
        } else {
            held.clone()
        })
    });
    let (does, says) = if tapped {
        ("untapPermanent", "untap")
    } else {
        ("tapPermanent", "tap")
    };
    let label = sym!("{says} {}", called(decision, &card));
    let mut way = Transition::new(sym!("turned:{id}"), "trigger", Some(me()), None, label);
    way.tell("effect", does);
    way.tell("mine", card.controller() == decision.player_id);
    Some((seen, Arc::new(way)))
}

impl TreeAgent {
    /// The targets of a trigger put on the stack. None for any other question.
    pub(super) fn trigger_targets(&self, decision: &Decision) -> Option<Ir> {
        let asked = decision.request_id.as_str();
        let (id, kind) = match asked.strip_prefix(ASKED) {
            Some(id) => (id, "triggerTargets"),
            None => (asked.strip_prefix(REFLEXIVE)?, REFLEXES),
        };
        let actions = decision.actions();
        if actions.is_empty() {
            return None;
        }
        if let Some(planned) = self.planner.planned_target(decision) {
            self.count("triggerTargets.planned");
            return Some(planned);
        }
        // equal cards count once
        let mut options: Map<String, Action> = Map::default();
        for action in actions {
            options.entry(looks(decision, &action)).or_insert(action);
        }
        let options: Vec<Action> = options.into_values().collect();
        let card = decision.raw().get("sourceCard").clone();
        let held = self.on_stack.borrow().get(&Sym::new(id)).cloned();
        let item = held.or_else(|| {
            // (never seen on the stack: the only one of its card that makes such a trigger)
            let rules = card.get("definition").get("rules").items().iter();
            let makes = |rule: &&Ir| {
                let mut nodes = rule.walk().into_iter();
                nodes.any(|node| node.kind() == "createReflexiveTrigger")
            };
            let mut found = rules.filter(makes).filter(|_| kind == REFLEXES);
            let rule = found.next().filter(|_| found.next().is_none())?;
            Some(ir!({
                "abilityKind": rule.kind(), "abilityRule": rule.clone(), "card": card.clone(),
                "controller": decision.player_id, "targets": Ir::empty()
            }))
        });
        // (what the net reads as an ability of its own is that one, no more the one that asked for the payment)
        let item = item.map(|item| match paid_then_triggers(item.get("abilityRule")) {
            Some((_, made)) if kind == REFLEXES => item.with("abilityRule", made),
            _ => item,
        });
        let name = text(card.get("definition").get("name"));
        if let [only] = &options[..] {
            self.count(&format!("{kind}.only"));
            self.say(
                decision,
                only.label(),
                format!("{name}: the only targets there are."),
                ir!({"model": V5}),
            );
            return Some(decision.choose(only));
        }
        let read = attempt(|| {
            let rule = item.as_ref()?.get("abilityRule");
            let leaves = |at: usize| Some(turned(decision, rule, options[at].targets())?.0);
            let weighed = self.way_weighed(decision, item.as_ref()?, name, &options, kind, &leaves);
            let best = weighed.ok().flatten()?;
            if let Some((_, way)) = turned(decision, rule, options[best].targets()) {
                self.carries_on(decision, way.label, way.id);
            }
            Some(decision.choose(&options[best]))
        });
        let own = read.unwrap_or_else(|error| {
            self.note(error);
            None
        });
        Some(own.unwrap_or_else(|| {
            self.count(&format!("{kind}.unread.{name}"));
            let rule = item.as_ref().map(|item| item.get("abilityRule"));
            let action = self.by_side(decision, rule.unwrap_or(&Ir::Null), &options);
            self.say(
                decision,
                action.label(),
                format!(
                    "{name}: what it does is not read; the dearest target on the side it is meant for."
                ),
                ir!({"model": V5, "unread": name}),
            );
            decision.choose(&action)
        }))
    }

    /// The stated rule for what no move reads: what hurts goes to the other player's side, the rest to mine; then the most
    /// mana value.
    fn by_side(&self, decision: &Decision, rule: &Ir, options: &[Action]) -> Action {
        let hurts = rule
            .get("effects")
            .walk()
            .into_iter()
            .any(|node| HURTS.iter().any(|word| node.kind().starts_with(word)));
        let worth = |action: &Action| {
            named_ids(action.targets(), true)
                .into_iter()
                .map(|id| {
                    let card = decision.game.card(Some(id));
                    let mine = card.as_ref().map_or(id == decision.player_id, |c| {
                        c.controller() == decision.player_id
                    });
                    let value = card.map_or(0.0, |c| mana_value(c.raw().get("definition")));
                    if mine == hurts {
                        -100.0 - value
                    } else {
                        100.0 + value
                    }
                })
                .sum::<f64>()
        };
        first_max(options.iter(), |a| worth(a))
            .expect("there is an option")
            .clone()
    }

    /// Which of these options, each the cards and players it names, is worth the most: what `item` does to them is done, and the
    /// rest played out. None when the net has no move that does it to any of them. `kind` names the counters; `leaves`: the
    /// observation an option leaves when no move of the net does it, if it can be told.
    pub(super) fn way_weighed(
        &self,
        decision: &Decision,
        item: &Ir,
        name: Sym,
        options: &[Action],
        kind: &str,
        leaves: &dyn Fn(usize) -> Option<Ir>,
    ) -> Found<Option<usize>> {
        let raw = &decision.game.raw;
        let (card, rule) = (item.get("card"), item.get("abilityRule"));
        let rules = card.get("definition").get("rules").items();
        let index = rules.iter().position(|r| r == rule);
        self.max_ms.set(self.full_ms); // (as much as a play: its target may be the reason of the play)
        self.begins();
        let bare = decision.bare();
        let seat = self.seat(&bare)?;
        let (tree, root) = (
            self.turn_tree(&seat, decision),
            Rc::new(seat.marking.clone()),
        );
        // (the other player may let me choose for a trigger of theirs)
        let side = if item.get("controller").py_str() == decision.player_id.as_str() {
            me()
        } else {
            Sym::new("opponent")
        };
        // what the moves of this ability take beside the hand and the board
        let mut there: Vec<(Sym, f64)> = vec![];
        if let Some(index) = index.filter(|_| kind == REFLEXES) {
            there.extend(paid_counters(&tree, &root, side, name, index));
        }
        let holding = |m: &Marking| {
            let mut m = m.clone();
            there.iter().for_each(|(p, n)| m.set(*p, *n));
            m
        };
        let at = holding(&root);
        // the net's moves of this trigger, and those that take the targets of each option
        let found = ways(&tree, &at, item, side);
        if let Some(what) = &found.unread {
            self.count(what);
        }
        let moves = found.moves;
        let (line, carried) = self
            .in_line(decision, kind)
            .unwrap_or_else(|| (Sym::new(""), vec![]));
        let mut read: Map<Sym, (Done, usize)> = Map::default();
        let mut unread = 0;
        // (for half the time at most: the options not reached are told as not read)
        let until = self.now() + self.left().max(0.0) / 2.0;
        for (i, action) in options.iter().enumerate() {
            if !read.is_empty() && self.now() > until {
                self.count(&format!("{kind}.outOfTime"));
                unread += options.len() - i;
                break;
            }
            let fits = |(way, _): &&(Arc<Transition>, Arc<Transition>)| {
                carried.contains(&way.id)
                    && fits_targets(decision, &tree.net, way, action) == Fit::Exact
            };
            if let Some((way, _)) = moves.iter().find(fits) {
                self.count(&format!("line.followed.{kind}"));
                self.says_carried(decision, way.label, line);
                return Ok(Some(i));
            }
            let fit = |wanted: Fit| {
                moves
                    .iter()
                    .filter(|(way, _)| fits_targets(decision, &tree.net, way, action) == wanted)
                    .filter_map(|(way, effect)| {
                        let doing = Objet::Effet(way.clone(), effect.clone());
                        let after = tree.resout_si(&at, &doing)?;
                        Some((tree.note(&root, &after, me()), way.id, doing))
                    })
                    .collect::<Vec<_>>()
            };
            let mut found = fit(Fit::Exact);
            if found.is_empty() {
                found = fit(Fit::ByName);
            }
            if found.is_empty() && !moves.is_empty() && aims_at_nothing(action) {
                // "up to one target": with none, it does nothing
                let id = sym!("stack:{side}:{name}:nothing");
                let idle = Arc::new(Transition::new(id, "trigger", Some(side), Some(name), name));
                let doing = Objet::Effet(idle.clone(), idle);
                found.push((tree.note(&root, &tree.resout(&at, &doing), me()), id, doing));
            }
            match first_max(found, |(value, id, _)| (*value, *id)) {
                Some((_, _, doing)) => {
                    read.insert(sym!("target {i}"), (Done::Move(Rc::new(doing)), i));
                }
                None => match leaves(i) {
                    Some(seen) => {
                        self.count(&format!("{kind}.moved"));
                        let there = self.planner.marking(&seat.net, &bare.at(seen));
                        read.insert(sym!("target {i}"), (Done::Seen(Rc::new(there)), i));
                    }
                    None => unread += 1,
                },
            }
        }
        if !carried.is_empty() {
            self.count(&format!("line.notInIt.{kind}"));
        }
        if read.is_empty() {
            return Ok(None);
        }
        if unread > 0 {
            self.count(&format!("{kind}.partly.{name}"));
        }
        // what is on the stack over it resolves before it, the rest after
        let stack = raw.get("stack").items();
        let place = stack
            .iter()
            .rev()
            .position(|x| x.get("id") == item.get("id"));
        let others: Vec<Ir> = stack
            .iter()
            .filter(|x| x.get("id") != item.get("id"))
            .cloned()
            .collect();
        let others = read_stack(
            &tree,
            &root,
            &raw.with("stack", Ir::list(others)),
            decision.player_id,
            &|what| self.count(what),
        );
        if others.is_none() {
            self.count(&format!("{kind}.stackUnread"));
        }
        let others = Rc::new(others.unwrap_or_default());
        let place = place.unwrap_or(0).min(others.len());
        let there = Rc::new(there);
        let after = {
            let (tree, root, others, read) =
                (tree.clone(), root.clone(), others.clone(), read.clone());
            Rc::new(move |key: Sym, deal: &Tirage| {
                let (from, own) = match &read[&key].0 {
                    Done::Move(doing) => (&root, Some(&**doing)),
                    Done::Seen(there) => (there, None),
                };
                let (mut m, mut order) = tree.melange(from, deal);
                *tree.root.borrow_mut() = root.clone();
                if own.is_some() {
                    there.iter().for_each(|(p, n)| m.set(*p, *n));
                }
                let (over, under) = others.split_at(place);
                let all = over
                    .iter()
                    .map(|p| &*p.obj)
                    .chain(own)
                    .chain(under.iter().map(|p| &*p.obj));
                (tree.pile(m, all, &root, &mut order), order)
            })
        };
        let deals = self.deals(&bare, &root);
        let first = deals.get(0);
        let mut prior: Vec<(Sym, f64)> = vec![];
        for key in read.keys() {
            if prior.len() > 1 && self.late() {
                self.count(&format!("{kind}.outOfTime"));
                unread += read.len() - prior.len();
                break;
            }
            prior.push((*key, tree.note(&root, &after(*key, &first).0, me())));
        }
        prior.sort_by(|a, b| b.1.total_cmp(&a.1));
        let prior: Map<Sym, f64> = prior.into_iter().collect();
        let labels: Map<Sym, Sym> = prior
            .keys()
            .map(|key| (*key, self.aimed_at(decision, &options[read[key].1])))
            .collect();
        self.count(&format!("{kind}.weighed"));
        let found = if prior.len() < 2 {
            prior.clone()
        } else {
            let play = |key: Sym, deal: &Rc<Tirage>| {
                let (after, deal) = (after.clone(), deal.clone());
                self.game_of(&tree, &root, move || after(key, &deal))
            };
            self.explore(
                &tree,
                &prior,
                &play,
                &bare,
                &root,
                &labels,
                None,
                Some(&deals),
            )
            .unwrap_or_else(|| prior.clone())
        };
        let score = |key: &Sym| found.get(key).copied().unwrap_or(f64::NEG_INFINITY);
        let best = *first_max(prior.keys(), |key| score(key)).expect("one is read");
        let shown: Vec<String> = ranked(&found)
            .iter()
            .take(4)
            .map(|(key, v)| format!("{} ({})", signed(*v), labels[key]))
            .collect();
        let more = if unread > 0 {
            format!(" {unread} other choices are not read.")
        } else {
            String::new()
        };
        self.say(
            decision,
            labels[&best],
            format!(
                "{name}: {}, {} over the next turns.{more}",
                labels[&best],
                shown.join(", ")
            ),
            ir!({"model": V5}),
        );
        // (what it was aimed for answers what it asks as it resolves)
        if let Done::Move(doing) = &read[&best].0
            && !doing.coup().told("declined").truthy()
        {
            self.carries_on(decision, labels[&best], doing.coup().id);
        }
        Ok(Some(read[&best].1))
    }

    /// What the targets of an option are called.
    fn aimed_at(&self, decision: &Decision, action: &Action) -> Sym {
        let mut out: Vec<String> = named_ids(action.targets(), true)
            .into_iter()
            .map(|id| match decision.game.card(Some(id)) {
                Some(card) => called(decision, &card),
                None if id == decision.player_id => "me".to_owned(),
                None => "the opponent".to_owned(),
            })
            .collect();
        out.sort();
        if out.is_empty() {
            out.push("nothing".to_owned());
        }
        Sym::from(out.join(" + "))
    }
}

/// The counters of its player that the moves of this ability take: they are paid already, and the moves pay them again.
fn paid_counters(
    tree: &TurnTree,
    root: &Marking,
    side: Sym,
    name: Sym,
    index: usize,
) -> Option<(Sym, f64)> {
    let own = names(Some(name));
    let pool = sym!("counters:{side}");
    let taken = tree.net.transitions.values().filter(|t| {
        t.side == Some(side)
            && *t.told("ability") == Ir::Int(index as i64)
            && meet(&own, &names(t.card))
    });
    let most = taken
        .flat_map(|t| t.inputs.iter().filter(|(p, _)| *p == pool))
        .map(|(_, w)| w.value(root))
        .fold(0.0, f64::max);
    (most > 0.0).then(|| (pool, root.at(pool) + most))
}

fn called(decision: &Decision, card: &Card) -> String {
    let whose = if card.controller() == decision.player_id {
        "my"
    } else {
        "their"
    };
    format!("{whose} {}", card.name())
}
