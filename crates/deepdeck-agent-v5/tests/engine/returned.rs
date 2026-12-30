//! A card in a graveyard that a walker brings back wins the game: it is read with the cards at hand.

use crate::faces::{TAMIYO, two_faced};
use crate::{Match, Printed, answer_to, asked, at, nothing, read};
use deepdeck_agent_v5::agent::decision::Decision;
use deepdeck_agent_v5::agent::whole::brought_back;
use deepdeck_engine_runtime::engine::{DecisionKind, EngineDecisionRequest, GameState};
use deepdeck_net::Sym;
use serde_json::{Value, json};

const TRAP: Printed = (
    "Archive Trap",
    "Instant — Trap",
    "{3}{U}{U}",
    "",
    "If an opponent searched their library this turn, you may pay {0} rather than pay this spell's mana cost.\nTarget opponent mills thirteen cards.",
);
const EXTRACTION: Printed = (
    "Surgical Extraction",
    "Instant",
    "{B/P}",
    "",
    "({B/P} can be paid with either {B} or 2 life.)\nChoose target card in a graveyard other than a basic land card. Search its owner's graveyard, hand, and library for any number of cards with the same name as that card and exile them. Then that player shuffles.",
);
const REVIVAL: Printed = (
    "Noxious Revival",
    "Instant",
    "{G/P}",
    "",
    "({G/P} can be paid with either {G} or 2 life.)\nPut target card from a graveyard on top of its owner's library.",
);
const BRAINSTORM: Printed = (
    "Brainstorm",
    "Instant",
    "{U}",
    "",
    "Draw three cards, then put two cards from your hand on top of your library in any order.",
);
const SANCTUARY: Printed = (
    "Mystic Sanctuary",
    "Land — Island",
    "",
    "",
    "({T}: Add {U}.)\nMystic Sanctuary enters tapped unless you control three or more other Islands.\nWhen Mystic Sanctuary enters untapped, you may put target instant or sorcery card from your graveyard on top of your library.",
);
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");
const PLAINS: Printed = ("Plains", "Basic Land — Plains", "", "", "{T}: Add {W}.");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");

fn cards() -> Match {
    let mut cards = Match::new(
        &[
            TRAP, EXTRACTION, REVIVAL, BRAINSTORM, ISLAND, PLAINS, SWAMP, MOUNTAIN, FOREST, BEAR,
        ],
        &[FOREST, BEAR],
    );
    cards.decks[0].push(two_faced(TAMIYO));
    cards
}

/// My walker in play, a mill of thirteen in my graveyard, `library` cards in theirs, and creatures that kill me next turn.
fn there(library: usize, loyalty: i64, life: i64, hand: &[&str]) -> Value {
    let mut mine = vec![at("Island", json!({})); 7];
    mine.push(at(
        &two_faced(TAMIYO).id,
        json!({"transformed": true, "counters": {"loyalty": loyalty}, "noEnterTriggers": true}),
    ));
    let named = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    json!({"turnNumber": 13, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": life, "hand": named(hand), "battlefield": mine, "library": vec![at("Island", json!({})); 12],
         "graveyard": named(&["Archive Trap", "Noxious Revival", "Brainstorm", "Archive Trap", "Surgical Extraction"])},
        {"playerId": "opponent", "life": 18, "battlefield": vec![at("Bear", json!({})); 4],
         "library": vec![at("Forest", json!({})); library]}
    ]})
}

/// Who wins from there when the agent plays my side; what it did is told when I do not.
fn winner(there: &Value, at_hand: bool) -> (Option<String>, Vec<String>) {
    winner_with(&cards(), there, at_hand)
}

/// The question as a player sees it: the Islands of my library and all of theirs are cards nobody knows.
fn unseen(state: &GameState, request: &EngineDecisionRequest) -> Decision {
    let mut shown = serde_json::to_value(state).expect("plain data");
    for player in shown["players"].as_array_mut().expect("players") {
        for (i, card) in player["library"]
            .as_array_mut()
            .expect("cards")
            .iter_mut()
            .enumerate()
        {
            if ["Island", "Forest"].contains(&card["definition"]["name"].as_str().unwrap_or("")) {
                *card = json!({"instanceId": format!("hidden:{i}")});
            }
        }
    }
    Decision::new(
        Sym::new(&request.id),
        Sym::new(&request.player_id),
        read(request),
        read(&shown),
        None,
    )
}

fn winner_with(cards: &Match, there: &Value, at_hand: bool) -> (Option<String>, Vec<String>) {
    let agent = cards.counted_agent(at_hand);
    let mut taken = vec![];
    let winner = cards.outcome_in(there, 2, |state, request| {
        if request.player_id != "me" {
            return nothing(request);
        }
        let option = answer_to(&agent, &unseen(state, request), request);
        let read_on = agent
            .decision_record()
            .map(|record| record.get("net").py_str());
        println!("\nWHY {} {}", request.options[option].label, format!("{:?}", agent.explanation.borrow()).chars().take(1800).collect::<String>());
        taken.push(format!(
            "{:?} {} {read_on:?}",
            request.kind, request.options[option].label
        ));
        option
    });
    (winner, taken)
}

#[test]
fn a_mill_brought_back_wins_at_their_next_draw() {
    for (library, loyalty, life) in [(13, 4, 5), (6, 10, 2)] {
        let (winner, taken) = winner(&there(library, loyalty, life, &[]), false);
        assert_eq!(winner.as_deref(), Some("me"), "{taken:#?}");
    }
}

#[test]
fn it_is_seen_with_the_cards_at_hand_alone() {
    let (winner, taken) = winner(&there(13, 4, 5, &[]), true);
    assert!(taken[0].contains("atHand"), "{taken:#?}");
    assert_eq!(winner.as_deref(), Some("me"), "{taken:#?}");
}

#[test]
fn what_can_come_back_is_told_from_the_rules() {
    let back = |hand: &[&str], walker: bool| {
        let mut position = there(13, 4, 5, hand);
        if !walker {
            let mine = position["players"][0]["battlefield"].as_array_mut();
            mine.expect("cards").pop();
        }
        let mut found = vec![];
        cards().play(&position, |state, request| {
            if request.player_id != "me" || request.kind != DecisionKind::Priority {
                return Some(nothing(request));
            }
            let decision = asked(state, request);
            let names = brought_back(&decision.game.raw, decision.player_id);
            found = names.iter().map(ToString::to_string).collect();
            found.sort_unstable();
            None
        });
        found
    };
    // instants and sorceries, by the walker; nothing by a spell that exiles what it aims at; any card by the last one
    let all = [
        "archive trap",
        "brainstorm",
        "noxious revival",
        "surgical extraction",
    ];
    let folded = |found: Vec<String>| -> Vec<String> {
        found.iter().map(|name| name.to_lowercase()).collect()
    };
    assert_eq!(folded(back(&[], true)), all);
    assert!(back(&["Surgical Extraction"], false).is_empty());
    assert_eq!(folded(back(&["Noxious Revival"], false)), all);
}

/// The mill of thirteen is in my graveyard, and I lose next turn: it wins only put on top of my library, drawn and cast this turn.
#[test]
fn a_card_put_on_top_is_drawn_and_cast_the_same_turn() {
    let cards = Match::new(
        &[
            TRAP, EXTRACTION, REVIVAL, BRAINSTORM, ISLAND, SANCTUARY, PLAINS, SWAMP, MOUNTAIN,
            FOREST, BEAR,
        ],
        &[FOREST, BEAR],
    );
    let many = |name: &str, n: usize| vec![at(name, json!({})); n];
    let mut lost = vec![];
    for first in ["Mystic Sanctuary", "Noxious Revival"] {
        let hand = [first, "Brainstorm"].map(|name| at(name, json!({})));
        let there = json!({"turnNumber": 13, "activePlayerId": "me", "step": "precombatMain", "players": [
            {"playerId": "me", "life": 5, "hand": hand, "battlefield": many("Island", 7), "library": many("Island", 12),
             "graveyard": many("Archive Trap", 1)},
            {"playerId": "opponent", "life": 18, "battlefield": many("Bear", 4), "library": many("Forest", 13)}
        ]});
        for at_hand in [false, true] {
            let (winner, taken) = winner_with(&cards, &there, at_hand);
            if winner.as_deref() != Some("me") {
                lost.push((first, at_hand, taken));
            }
        }
    }
    assert!(lost.is_empty(), "{lost:#?}");
}
