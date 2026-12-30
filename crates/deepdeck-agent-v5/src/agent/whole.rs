//! Whether a net has all that a position has, and which attackers the Engine offers.
//!
//! A decision is read on no net made for another position when that net lacks a card in play, in my hand, on the stack to answer, or
//! of a move the Engine offers. What even the net made for the position does not read (`unread`) is told with the decision.

use crate::agent::decision::{Card, Decision, text};
use crate::agent::planner::{acting_card, declare, is_mine, kind_name, names, stacked_spells};
use deepdeck_net::build::names::naming;
use deepdeck_net::build::reader::hidden_card;
use deepdeck_net::cards::cast_profile::matches;
use deepdeck_net::{Ir, Map, PetriNet, Set, Sym};

const MOVES: [(&str, &str); 3] = [
    ("castSpell", "cast"),
    ("playLand", "land"),
    ("activateAbility", "activate"),
];

/// Each move the Engine offers that is no mana ability: its kind in the net, and its card with whether it is mine.
fn offered(decision: &Decision) -> Vec<(&'static str, Card, bool)> {
    let mut out = vec![];
    for (kind, what) in MOVES {
        for action in decision.actions_of(kind) {
            if action.decisions().get("manaAbility").truthy() {
                continue;
            }
            if let Some(card) = decision.card_for(&action) {
                let mine = card.owner().is_empty() || card.owner() == decision.player_id;
                out.push((what, card, mine));
            }
        }
    }
    out
}

/// The names of the cards of the moves the Engine offers, their faces too.
pub fn offered_cards(decision: &Decision) -> Set<Sym> {
    offered(decision)
        .into_iter()
        .flat_map(|(_, card, _)| names(Some(card.name())))
        .collect()
}

/// The names of the cards in graveyards that a card of mine, in hand or in play, can bring back: to a hand, to a library, onto the
/// battlefield, or by an ability it gives them. Read in the rules, for the Engine may not list its moves (`Decision::deferred`).
pub fn brought_back(raw: &Ir, player_id: Sym) -> Set<Sym> {
    let players = || raw.get("players").items().iter().filter(|p| p.is_map());
    let mine = |p: &&Ir| text(p.get("id")) == player_id;
    let sources = players()
        .filter(mine)
        .flat_map(|p| ["hand", "battlefield"].map(|zone| p.get(zone)))
        .flat_map(Ir::items);
    let mut out = Set::default();
    for rule in sources.flat_map(|card| card.get("definition").get("rules").items()) {
        for (from, wanted) in returns(rule) {
            let any = from.kind() == "anyGraveyard";
            for card in players()
                .filter(|p| any || mine(p))
                .flat_map(|p| p.get("graveyard").items())
            {
                let card = card.get("definition");
                if matches(card, wanted) {
                    out.extend(names(Some(text(card.get("name")))));
                }
            }
        }
    }
    out
}

/// The names of the cards this player knows on top of their library, the Engine listing its top last.
pub fn known_on_top(raw: &Ir, player_id: Sym) -> Set<Sym> {
    let players = raw.get("players").items().iter().filter(|p| p.is_map());
    players
        .filter(|p| text(p.get("id")) == player_id)
        .flat_map(|p| p.get("library").items().iter().rev())
        .take_while(|card| card.is_map() && !hidden_card(card))
        .flat_map(|card| names(Some(text(card.get("definition").get("name")))))
        .collect()
}

/// The graveyards this rule chooses cards in to bring them back, with what it asks of them.
fn returns(rule: &Ir) -> Vec<(&Ir, &Ir)> {
    let nodes = rule.walk();
    let brings = |id: &Ir| {
        nodes.iter().any(|node| {
            let what = match node.kind() {
                "moveCards"
                    if ["hand", "library", "battlefield"].contains(&node.get("to").kind()) =>
                {
                    node.get("cards")
                }
                "grantAbility" => node.get("object"),
                _ => return false,
            };
            id.truthy() && (what.get("id") == id || what.get("decisionId") == id)
        })
    };
    nodes
        .iter()
        .filter(|node| ["chooseTargets", "chooseCards"].contains(&node.kind()))
        .filter(|node| brings(node.get("id")))
        .map(|node| node.get("candidates").or(node.get("from")))
        .map(|cards| (cards.get("zone"), cards.get("where")))
        .filter(|(zone, _)| ["graveyard", "anyGraveyard"].contains(&zone.kind()))
        .collect()
}

/// The cards in play, in my hand and on the stack to answer: the definition of each, and whether it is mine (its owner's side).
pub fn present(raw: &Ir, player_id: Sym) -> Vec<(Ir, bool)> {
    let mut out = vec![];
    for player in raw.get("players").items().iter().filter(|p| p.is_map()) {
        let whose = text(player.get("id"));
        let hand = (whose == player_id).then_some("hand");
        for card in ["battlefield"]
            .into_iter()
            .chain(hand)
            .flat_map(|zone| player.get(zone).items())
        {
            if !card.is_map() || hidden_card(card) {
                continue;
            }
            let owner = text(card.get("owner"));
            let owner = if owner.is_empty() { whose } else { owner };
            out.push((card.get("definition").clone(), owner == player_id));
        }
    }
    out.extend(
        stacked_spells(raw, player_id)
            .into_iter()
            .map(|c| (c, false)),
    );
    out
}

/// The permanent that asks for the card name it will keep (Disruptor Flute): it has left the stack and is not in play yet, so
/// in no zone. A net without it has no place for the name, and every name is worth nothing there.
fn naming_card(decision: &Decision) -> Option<(Ir, bool)> {
    let raw = decision.raw();
    let card = raw.get("sourceCard");
    let definition = card.get("definition");
    if hidden_card(card) || naming(definition).is_none() {
        return None;
    }
    let owner = text(card.get("owner"));
    let mine = owner.is_empty() || owner == decision.player_id;
    Some((definition.clone(), mine))
}

/// The cards a net has to have for this decision to be read on it: those that are there, those of the moves offered, and the
/// one that asks for a card name.
pub fn needed(decision: &Decision) -> Vec<(Ir, bool)> {
    let mut out = present(&decision.game.raw, decision.player_id);
    out.extend(naming_card(decision));
    let offered = offered(decision).into_iter();
    out.extend(offered.map(|(_, card, mine)| (card.definition().clone(), mine)));
    out
}

/// The cards of the position that are not in the net, by the side of their owner.
pub fn lacking(net: &PetriNet, decision: &Decision) -> Set<Sym> {
    absent(net, &needed(decision))
}

/// Those of these cards the net does not have on their side. (One with no name to go by is not said to be missing.)
pub fn absent(net: &PetriNet, needed: &[(Ir, bool)]) -> Set<Sym> {
    let mut known: [Set<Sym>; 2] = Default::default(); // the opponent's, mine
    let mut knows =
        |side: &str, name: Sym| known[usize::from(side == "me")].extend(names(Some(name)));
    for key in net.cards.keys() {
        if let Some((side, name)) = key.as_str().split_once(':') {
            knows(side, Sym::new(name));
        }
    }
    for (side, kind) in net.kinds.keys() {
        knows(side.as_str(), *kind);
        knows(side.as_str(), kind_name(net, *side, *kind));
    }
    needed
        .iter()
        .map(|(card, mine)| (text(card.get("name")), *mine))
        .filter(|(name, mine)| {
            let called = names(Some(*name));
            !called.is_empty() && !called.iter().any(|n| known[usize::from(*mine)].contains(n))
        })
        .map(|(name, _)| name)
        .collect()
}

/// The moves the Engine offers that the net has none for, though it has their card (`cast:Card`).
pub fn unread(net: &PetriNet, decision: &Decision) -> Set<Sym> {
    let offered = offered(decision);
    let mut out = Set::default();
    if offered.is_empty() {
        return out;
    }
    let mut has: Map<Sym, Set<Sym>> = Map::default();
    for t in net.transitions.values().filter(|t| is_mine(t)) {
        if MOVES.iter().any(|(_, what)| t.is(what)) {
            has.entry(t.kind).or_default().extend(acting_card(net, t));
        }
    }
    let has: Map<Sym, Set<Sym>> = has
        .into_iter()
        .map(|(kind, cards)| {
            (
                kind,
                cards.into_iter().flat_map(|c| names(Some(c))).collect(),
            )
        })
        .collect();
    for (what, card, _) in offered {
        let card = card.name();
        let read = has
            .get(&Sym::new(what))
            .is_some_and(|cards| names(Some(card)).iter().any(|n| cards.contains(n)));
        if !read {
            out.insert(Sym::from(format!("{what}:{card}")));
        }
    }
    out
}

fn attacking(decision: &Decision) -> Set<Sym> {
    let combat = decision.game.raw.get("combat").get("attackers");
    combat
        .items()
        .iter()
        .map(|a| text(a.get("attackerId")))
        .collect()
}

/// The position, my creatures the Engine offers no attack for as if they had just come: the search attacks with none of them, and
/// they still block. None when there is none.
pub fn held_back(decision: &Decision) -> Option<Decision> {
    if !decision.is("attackers") || decision.deferred() {
        return None;
    }
    let mut free = attacking(decision);
    free.extend(
        decision
            .actions_of("declareAttacker")
            .iter()
            .filter_map(|a| a.attacker_id()),
    );
    let raw = &decision.game.raw;
    let mut held = false;
    let players: Vec<Ir> = raw
        .get("players")
        .items()
        .iter()
        .map(|player| {
            if text(player.get("id")) != decision.player_id {
                return player.clone();
            }
            let cards: Vec<Ir> = player
                .get("battlefield")
                .items()
                .iter()
                .map(|card| {
                    let id = text(card.get("instanceId"));
                    let creature = text(card.get("definition").get("typeLine"))
                        .contains("Creature")
                        || raw.get("calculatedStats").get(&id).has("currentPower");
                    if !creature || card.get("tapped").truthy() || free.contains(&id) {
                        return card.clone();
                    }
                    held = true;
                    card.with("summoningSick", true)
                })
                .collect();
            player.with("battlefield", Ir::list(cards))
        })
        .collect();
    held.then(|| decision.seen_as(raw.with("players", Ir::list(players))))
}

/// Whether the Engine offers an attack to each of these, one creature each.
pub fn all_offered(decision: &Decision, cards: &[Option<Sym>], listed: &Set<Sym>) -> bool {
    let mut left = decision.actions_of("declareAttacker");
    cards.iter().all(|card| {
        let one = declare(
            &decision.narrowed(&left),
            *card,
            None,
            listed,
            &Map::default(),
            0,
        );
        let Some(id) = one.and_then(|a| a.attacker_id()) else {
            return false;
        };
        left.retain(|a| a.attacker_id() != Some(id));
        true
    })
}

/// What is left of `cards` once `done` is taken out; None when one of `done` is not among them.
pub fn less(cards: &[Option<Sym>], done: &[Option<Sym>]) -> Option<Vec<Option<Sym>>> {
    let mut left = cards.to_vec();
    for card in done {
        let at = left.iter().position(|c| c == card)?;
        left.remove(at);
    }
    Some(left)
}

/// Whether the Engine offers the attacker chosen last once more, and does not have it in combat.
pub fn ignored(decision: &Decision, last: Sym) -> bool {
    !attacking(decision).contains(&last)
        && decision
            .actions_of("declareAttacker")
            .iter()
            .any(|a| a.attacker_id() == Some(last))
}
