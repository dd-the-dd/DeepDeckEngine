//! A card of my graveyard that can come back is worth what it will do once it is back: it is not spent for less, now or in the
//! turns a playout goes through.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_agent_v5::search::turn_tree::{Ordre, Partie};
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::{Marking, Sym};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

const THUG: Printed = (
    "Small Thug",
    "Creature — Zombie",
    "{B}",
    "3/1",
    "Haste\nDredge 2 (If you would draw a card, you may mill two cards instead. If you do, return this card from your graveyard to your hand.)",
);
const IDOL: Printed = (
    "Bone Idol",
    "Artifact",
    "{2}",
    "",
    "{B}, {T}, Exile two cards from your graveyard: Bone Idol deals 2 damage to any target.",
);
const TOLL: Printed = (
    "Slow Toll",
    "Enchantment",
    "{2}{B}",
    "",
    "At the beginning of your upkeep, each opponent loses 2 life.",
);
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");

fn row(cards: &[(&str, usize)]) -> Vec<Value> {
    let each = |(name, n): &(&str, usize)| vec![at(name, json!({})); *n];
    cards.iter().flat_map(each).collect()
}

fn position(mine: Value, theirs: Value) -> Value {
    json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [mine, theirs]})
}

/// I lose in two turns of theirs, and draw lands only. The Idol now takes two of their three life, and the Thug with it; kept
/// in the graveyard, the Thug comes back next turn and takes the three.
fn last_turns() -> (Match, Value) {
    let cards = Match::new(&[THUG, IDOL, SWAMP], &[TOLL, SWAMP]);
    let there = position(
        json!({"playerId": "me", "life": 3, "hand": row(&[("Swamp", 1)]), "battlefield": row(&[("Bone Idol", 1), ("Swamp", 1)]),
            "graveyard": row(&[("Small Thug", 1), ("Swamp", 1)]), "library": row(&[("Swamp", 12)])}),
        json!({"playerId": "opponent", "life": 3, "battlefield": row(&[("Slow Toll", 1)]), "library": row(&[("Swamp", 12)])}),
    );
    (cards, there)
}

/// Who wins, and what I did; `draws`: each of my draws is a card of the library, whatever the agent would answer.
fn winner(draws: bool) -> (Option<String>, String) {
    let (cards, there) = last_turns();
    let agent = cards.agent();
    let did = RefCell::new(vec![]);
    let won = cards.outcome_in(&there, 4, |state, request| {
        if request.player_id != "me" {
            return nothing(request);
        }
        let replaced = request.kind == DecisionKind::ReplacementChoice;
        let taken = if replaced && draws {
            let mut labels = request.options.iter().map(|o| o.label.as_str());
            labels.position(|l| l == "Draw a card").expect("a draw")
        } else {
            answer(&agent, state, request)
        };
        let label = &request.options[taken].label;
        let why = agent.explanation.borrow();
        did.borrow_mut()
            .push(format!("{}: {label} {why:?}", state.turn_number));
        taken
    });
    (won, did.take().join("; "))
}

#[test]
fn a_card_that_can_come_back_is_not_spent() {
    let (won, did) = winner(false);
    assert_eq!(won.as_deref(), Some("me"), "{did}");
}

#[test]
fn it_is_lost_when_nothing_comes_back() {
    let (won, did) = winner(true);
    assert_eq!(won.as_deref(), Some("opponent"), "{did}");
}

/// The turns of a playout where I play nothing now: the cards played in each, and what is left of mine after it.
fn waited() -> Vec<String> {
    let (cards, there) = last_turns();
    let agent = cards.agent();
    let told = RefCell::new(vec![]);
    cards.play(&there, |state, request| {
        if request.kind != DecisionKind::Priority || request.player_id != "me" {
            return Some(nothing(request));
        }
        answer(&agent, state, request);
        let decision = asked(state, request).bare();
        let seat = agent.seat(&decision).expect("a net");
        let tree = agent.turn_tree(&seat, &decision);
        let root = Rc::new(seat.marking.clone());
        tree.compte(&root);
        let orders: Ordre = ["me", "opponent"]
            .into_iter()
            .map(|q| (Sym::new(q), vec![Sym::new("Swamp"); 12]))
            .collect();
        let (t, r) = (tree.clone(), root.clone());
        let opens = Rc::new(move || t.melange(&r, &(Marking::default(), orders.clone())));
        let game = Partie::new(&tree, root.clone(), opens, 4, true);
        while game.avance() {}
        let played = game.jouees.borrow();
        for (left, played) in game.bouts.borrow().iter().zip(played.iter()) {
            let n = |place: &str| left.at(Sym::new(place));
            told.borrow_mut().push(format!(
                "played {played:?}: Thug in the graveyard {}, in hand {}; life lost by me {}, by them {}; score {:+.3}",
                n("gy:me:Small Thug"),
                n("hand:me:Small Thug"),
                n("lifeLost:me"),
                n("lifeLost:opponent"),
                tree.note(&root, left, Sym::new("me")),
            ));
        }
        None
    });
    told.take()
}

/// The playout must not spend the Thug in their turn: it comes back in mine.
#[test]
fn a_playout_keeps_what_can_come_back() {
    let told = waited();
    let theirs = told.get(1).expect("their turn");
    assert!(theirs.contains("Thug in the graveyard 1"), "{told:#?}");
}

/// The Engine: waiting, then bringing the Thug back, casting it and attacking wins.
#[test]
fn keeping_it_wins() {
    let (cards, there) = last_turns();
    let mut did = vec![];
    let won = cards.outcome_in(&there, 4, |state, request| {
        if request.player_id != "me" || state.turn_number == 5 {
            return nothing(request);
        }
        let of = |wanted: &dyn Fn(&str) -> bool| {
            let mut labels = request.options.iter().map(|o| o.label.as_str());
            labels.position(wanted)
        };
        let taken = if request.kind == DecisionKind::ReplacementChoice {
            of(&|l| l != "Draw a card")
        } else {
            of(&|l| l.starts_with("Cast Small Thug") || l.starts_with("Attack with Small Thug"))
        };
        let taken = taken.unwrap_or_else(|| nothing(request));
        did.push(format!(
            "{}: {}",
            state.turn_number, request.options[taken].label
        ));
        taken
    });
    assert_eq!(won.as_deref(), Some("me"), "{did:?}");
}
