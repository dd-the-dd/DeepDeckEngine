//! The cards a spell or ability of mine takes from a zone as it resolves: a tutor's, a fetch land's, the one returned from a
//! graveyard. The card is certain once chosen: each choice is the net's move that takes that card, played out over the next
//! turns. What no move takes is counted by card, and the dearest card is taken.

use super::V5;
use crate::agent::adversary::{candidates, card_ids, card_name};
use crate::agent::decision::{Action, Decision, attempt, text, whole};
use crate::agent::value::TreeAgent;
use deepdeck_net::cards::readers::mana_value;
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Ir, Map, Sym, ir};

/// The Engine's names of a choice of cards in a zone.
const ASKED: [&str; 2] = ["searchedCards", "chosenZoneCards"];

/// `resolution:stack:10:searchedCards`: whether it asks for such cards, and the object that resolves, `stack:10`.
fn asks(decision: &Decision) -> Option<Sym> {
    let named = format!(
        "{}:{}",
        decision.request_id,
        text(decision.choice().get("decisionId"))
    );
    let parts: Vec<&str> = named.split(':').collect();
    // (a card's second choice of the kind is `searchedCards2`)
    let of_kind = |part: &&str| {
        ASKED
            .iter()
            .any(|kind| part.trim_end_matches(|c: char| c.is_ascii_digit()) == *kind)
    };
    if !parts.iter().any(|part| of_kind(part)) {
        return None;
    }
    let at = parts.iter().position(|part| *part == "stack")?;
    Some(Sym::from(format!("stack:{}", parts.get(at + 1)?)))
}

/// The object that resolves when I was asked nothing while it was on the stack: its card's spell, or the only ability of its
/// card that asks for such cards.
fn unseen(decision: &Decision, card: &Ir) -> Option<Ir> {
    let definition = card.get("definition");
    let item =
        ir!({"card": card.clone(), "controller": decision.player_id, "targets": Ir::empty()});
    let line = definition.get("typeLine").py_str();
    if ["Instant", "Sorcery"]
        .iter()
        .any(|kind| line.contains(kind))
    {
        return Some(item);
    }
    let asks = |rule: &&Ir| {
        rule.walk().into_iter().any(|node| {
            let id = text(node.get("id"));
            let named = id.as_str().trim_end_matches(|c: char| c.is_ascii_digit());
            ASKED.contains(&named)
        })
    };
    let mut rules = definition.get("rules").items().iter().filter(asks);
    let only = rules.next()?;
    rules.next().is_none().then(|| {
        item.with("abilityKind", only.kind())
            .with("abilityRule", only.clone())
    })
}

/// The cards an option takes, as a move of the net is compared with them.
fn taking(ids: &[Sym]) -> Action {
    let cards = ids
        .iter()
        .map(|id| ir!({"instanceId": *id}))
        .collect::<Vec<Ir>>();
    Action(ir!({"id": "taken", "targets": ir!({"cards": Ir::list(cards)})}))
}

impl TreeAgent {
    /// The cards to take. None for any other question.
    pub(super) fn picked(&self, decision: &Decision) -> Option<Ir> {
        let stack = asks(decision)?;
        let actions = decision.actions();
        if actions.is_empty() {
            return None;
        }
        // the card the plan had in mind when it was played: it was chosen among all of them
        if let Some(planned) = self.planner.planned_sacrifice(decision) {
            self.count("picks.planned");
            return Some(planned);
        }
        let choice = decision.choice();
        let selects = choice.kind() == "cardSelection";
        let sets = if selects {
            self.sets_of(decision, &choice)?
        } else {
            let mut seen: Map<Vec<Sym>, Vec<Sym>> = Map::default();
            for action in &actions {
                let ids = card_ids(decision, action.decisions());
                seen.entry(names_of(decision, &ids)).or_insert(ids);
            }
            seen.into_values().collect()
        };
        let card = decision.raw().get("sourceCard").clone();
        let name = text(card.get("definition").get("name"));
        let best = if sets.len() == 1 {
            self.count("picks.only");
            0
        } else {
            let options: Vec<Action> = sets.iter().map(|ids| taking(ids)).collect();
            let item = self.on_stack.borrow().get(&stack).cloned();
            let item = item.or_else(|| unseen(decision, &card));
            let read = attempt(|| {
                let leaves = |at: usize| moved(decision, &card, &sets[at]);
                self.way_weighed(decision, item.as_ref()?, name, &options, "picks", &leaves)
                    .ok()
                    .flatten()
            });
            read.unwrap_or_else(|error| {
                self.note(error);
                None
            })
            .unwrap_or_else(|| {
                self.count(&format!("picks.unread.{name}"));
                let worth = |at: &usize| {
                    sets[*at]
                        .iter()
                        .filter_map(|id| decision.game.card(Some(*id)))
                        .map(|c| 1.0 + mana_value(c.definition()))
                        .sum::<f64>()
                };
                let best = first_max(0..sets.len(), worth).expect("a set");
                self.say(
                    decision,
                    Sym::from(
                        names_of(decision, &sets[best])
                            .iter()
                            .map(Sym::to_string)
                            .collect::<Vec<_>>()
                            .join(" + "),
                    ),
                    format!("{name}: what it does is not read; the dearest card is taken."),
                    ir!({"model": V5, "unread": name}),
                );
                best
            })
        };
        if selects {
            return Some(decision.choose_cards(&sets[best]));
        }
        let action = actions
            .iter()
            .find(|a| card_ids(decision, a.decisions()) == sets[best])
            .expect("a set is an option's");
        Some(decision.choose(action))
    }

    /// Each set of cards the selection allows, of the same names once.
    fn sets_of(&self, decision: &Decision, choice: &Ir) -> Option<Vec<Vec<Sym>>> {
        let from = candidates(choice);
        let bound = |key: &str, or: usize| {
            choice
                .find(key)
                .and_then(whole)
                .map_or(or, |n| usize::try_from(n).unwrap_or(0))
                .min(from.len())
        };
        let sets = super::discards::sets_among(
            &from,
            (bound("minimum", 0), bound("maximum", from.len())),
            &|id| card_name(decision, id).unwrap_or_else(|| Sym::new("")),
            &|ids| crate::deck::card_sets::admits(choice, ids),
        );
        (!sets.is_empty()).then_some(sets)
    }
}

/// The observation once these cards are where the instruction puts them. None when that is not told, or when a card does something
/// as it enters.
fn moved(decision: &Decision, source: &Ir, ids: &[Sym]) -> Option<Ir> {
    let raw = &decision.game.raw;
    let named = format!(
        "{}:{}",
        decision.request_id,
        text(decision.choice().get("decisionId"))
    );
    let rules = source.get("definition").get("rules");
    let to = rules.walk().into_iter().find_map(|node| {
        let id = text(node.get("cards").get("decisionId"));
        let asked = !id.is_empty() && named.split(':').any(|part| part == id.as_str());
        (node.kind() == "moveCards" && asked).then(|| node.get("to"))
    })?;
    let zone = ["battlefield", "hand", "graveyard"]
        .into_iter()
        .find(|zone| *zone == to.kind())?;
    let mut cards: Vec<Ir> = vec![];
    for id in ids {
        let card = decision.game.card(Some(*id))?.raw().clone();
        let acts = |rule: &Ir| {
            let event = rule.get("event");
            event.kind() == "enterBattlefield" && event.get("object").kind() == "self"
                || rule.kind() == "replacementEffect"
        };
        if zone == "battlefield" && card.get("definition").get("rules").items().iter().any(acts) {
            return None;
        }
        cards.push(
            card.with("controller", decision.player_id)
                .with("tapped", to.get("tapped").truthy())
                .with("summoningSick", true),
        );
    }
    let gone = |card: &Ir| {
        ids.iter()
            .any(|id| card.get("instanceId").py_str() == id.as_str())
    };
    let seats = raw.get("players").items().iter().map(|seat| {
        let mut out = seat.clone();
        for from in ["library", "graveyard", "hand", "exile"] {
            let held = seat.get(from).items();
            if held.iter().any(gone) {
                let left = held.iter().filter(|card| !gone(card)).cloned();
                out = out.with(from, Ir::list(left.collect::<Vec<Ir>>()));
            }
        }
        if seat.get("id").py_str() == decision.player_id.as_str() {
            let mut there = out.get(zone).items().to_vec();
            there.extend(cards.iter().cloned());
            out = out.with(zone, Ir::list(there));
        }
        out
    });
    Some(raw.with("players", Ir::list(seats.collect::<Vec<Ir>>())))
}

fn names_of(decision: &Decision, ids: &[Sym]) -> Vec<Sym> {
    let mut names: Vec<Sym> = ids
        .iter()
        .filter_map(|id| card_name(decision, *id))
        .collect();
    names.sort();
    names
}
