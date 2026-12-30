//! The cards a spell or ability of mine takes from a zone as it resolves: a tutor's, a fetch land's, the one returned from a
//! graveyard. The card is certain once chosen: each choice is the net's move that takes that card, played out over the next
//! turns; several cards at once are the position they leave (`taken`). What is not read is counted by card, and the dearest
//! cards are taken.

use super::V5;
use super::sets::{Among, LISTED};
use super::taken::called;
use crate::agent::adversary::{candidates, card_ids, card_name, pick_names};
use crate::agent::decision::{Action, Decision, attempt, text, whole};
use crate::agent::planner::same_card;
use crate::agent::value::TreeAgent;
use deepdeck_net::cards::readers::mana_value;
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Ir, Map, Sym, ir};

/// "Put one of them into your hand and the rest on the bottom of your library": wherever they go, they were looked at.
const LOOKED_AT: &str = "cardsForHand";
/// The Engine's names of a choice of cards in a zone.
const ASKED: [&str; 4] = [
    "searchedCards",
    "chosenZoneCards",
    LOOKED_AT,
    // "you may put a land card from your hand onto the battlefield"
    "optionalCardDeployment",
];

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
        let card = decision.raw().get("sourceCard").clone();
        let name = text(card.get("definition").get("name"));
        let among = selects.then(|| among(decision, &choice));
        let looked_at = decision.request_id.contains(LOOKED_AT)
            || text(choice.get("decisionId")).contains(LOOKED_AT);
        let theirs = {
            let held = self.on_stack.borrow();
            let held = held.get(&stack).map(|item| item.get("controller").py_str());
            looked_at && held.is_some_and(|player| player != decision.player_id.as_str())
        };
        // (the cards left go somewhere too: the move that takes one does not say it)
        let several = |a: &&Among| (a.most() > 1 || looked_at) && a.count() > 1.0 && !theirs;
        if let Some(among) = among.as_ref().filter(several) {
            let item = self.on_stack.borrow().get(&stack).cloned();
            let item = item.or_else(|| unseen(decision, &card));
            let read = attempt(|| {
                let item = item.as_ref()?;
                let rule = item.get("abilityRule");
                let rule = if rule.is_map() {
                    rule
                } else {
                    item.get("card").get("definition").get("rules")
                };
                self.sets_weighed(decision, rule, name, among)
                    .ok()
                    .flatten()
            });
            match read {
                Ok(Some(set)) => return Some(decision.choose_cards(&set)),
                Ok(None) => {}
                Err(error) => self.note(error),
            }
        }
        let sets = if let Some(among) = &among {
            if among.count() <= LISTED as f64 {
                among.all()
            } else {
                self.count(&format!("picks.partly.{name}"));
                self.sets_named(decision, name, among)
            }
        } else {
            let mut seen: Map<Vec<Sym>, Vec<Sym>> = Map::default();
            for action in &actions {
                let ids = card_ids(decision, action.decisions());
                seen.entry(names_of(decision, &ids)).or_insert(ids);
            }
            seen.into_values().collect()
        };
        let worth = |id: Sym| {
            let card = decision.game.card(Some(id));
            let worth = card.map_or(0.0, |c| 1.0 + mana_value(c.definition()));
            if theirs { -worth } else { worth }
        };
        let dearest = |sets: &[Vec<Sym>]| -> Option<Vec<Sym>> {
            match &among {
                Some(among) => among.dearest(&worth),
                None => {
                    let whole = |set: &&Vec<Sym>| set.iter().map(|id| worth(*id)).sum::<f64>();
                    first_max(sets, whole).cloned()
                }
            }
        };
        let every = among.as_ref().is_none_or(|a| a.count() <= LISTED as f64);
        let set = if every && sets.len() == 1 {
            self.count("picks.only");
            sets[0].clone()
        } else {
            let options: Vec<Action> = sets.iter().map(|ids| taking(ids)).collect();
            let item = self.on_stack.borrow().get(&stack).cloned();
            let item = item.or_else(|| unseen(decision, &card));
            let read = attempt(|| {
                if theirs {
                    return None; // (what their spell does with the card I choose is not read)
                }
                let leaves = |at: usize| moved(decision, &card, &sets[at]);
                self.way_weighed(decision, item.as_ref()?, name, &options, "picks", &leaves)
                    .ok()
                    .flatten()
            });
            let read = read.unwrap_or_else(|error| {
                self.note(error);
                None
            });
            if let Some(best) = read {
                sets[best].clone()
            } else {
                self.count(&format!("picks.unread.{name}"));
                let set = dearest(&sets)?;
                self.say(
                    decision,
                    called(decision, &set),
                    format!(
                        "{name}: what it does is not read; the {} card is taken.",
                        if theirs { "cheapest" } else { "dearest" }
                    ),
                    ir!({"model": V5, "unread": name}),
                );
                set
            }
        };
        if selects {
            return Some(decision.choose_cards(&set));
        }
        let action = actions
            .iter()
            .find(|a| card_ids(decision, a.decisions()) == set)
            .expect("a set is an option's");
        Some(decision.choose(action))
    }

    /// The sets the net's moves of this card take by name: no other can be read on it, so they are not listed.
    fn sets_named(&self, decision: &Decision, name: Sym, among: &Among) -> Vec<Vec<Sym>> {
        let Ok(net) = self.net_of(&decision.bare()) else {
            return vec![];
        };
        let mut out: Map<Vec<Sym>, Vec<Sym>> = Map::default();
        if among.allows(&[]) {
            out.insert(vec![], vec![]);
        }
        for t in net.transitions.values() {
            let Some(picked) = t.told("picks").sym() else {
                continue;
            };
            if !same_card(Some(name), t.card) {
                continue;
            }
            let mut set: Vec<Sym> = vec![];
            for (wanted, count) in pick_names(picked) {
                let of_name = among
                    .cards()
                    .filter(|id| same_card(Some(wanted), card_name(decision, *id)));
                set.extend(of_name.take(usize::try_from(count).unwrap_or(0)));
            }
            if !set.is_empty() && among.allows(&set) {
                out.entry(names_of(decision, &set)).or_insert(set);
            }
        }
        if out.values().all(Vec::is_empty) {
            return vec![]; // (nothing is no answer when no card can be read)
        }
        out.into_values().collect()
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

/// The cards the selection allows, of the same names together, and how many.
pub(super) fn among(decision: &Decision, choice: &Ir) -> Among {
    let from = candidates(choice);
    let bound = |key: &str, or: usize| {
        choice
            .find(key)
            .and_then(whole)
            .map_or(or, |n| usize::try_from(n).unwrap_or(0))
            .min(from.len())
    };
    let bounds = (bound("minimum", 0), bound("maximum", from.len()));
    let name = |id| card_name(decision, id).unwrap_or_else(|| Sym::new(""));
    Among::new(&from, bounds, &name, choice.clone())
}

pub(super) fn names_of(decision: &Decision, ids: &[Sym]) -> Vec<Sym> {
    let mut names: Vec<Sym> = ids
        .iter()
        .filter_map(|id| card_name(decision, *id))
        .collect();
    names.sort();
    names
}
