//! A card in a graveyard that a walker brings back wins the game: it is read with the cards at hand, and the ability chosen is the
//! one played.

use crate::{Match, Printed, answer, asked, at, nothing, read};
use deepdeck_agent_v5::agent::whole::brought_back;
use deepdeck_card_compiler::{PlayableCardInput, compile_playable_card};
use deepdeck_engine_runtime::engine::{CardDefinition, DecisionKind};
use deepdeck_net::{Set, Sym};
use deepdeck_oracle::oracle::{OracleCardFace, OracleCardParseRequest};
use serde_json::{Value, json};

const TAMIYO: &str = "Tamiyo, Inquisitive Student // Tamiyo, Seasoned Scholar";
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
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");
const PLAINS: Printed = ("Plains", "Basic Land — Plains", "", "", "{T}: Add {W}.");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");

fn tamiyo() -> CardDefinition {
    let front = "Flying\nWhenever Tamiyo attacks, investigate. (Create a Clue token. It's an artifact with \"{2}, Sacrifice this token: Draw a card.\")\nWhen you draw your third card in a turn, exile Tamiyo, then return her to the battlefield transformed under her owner's control.";
    let back = "+2: Until your next turn, whenever a creature attacks you or a planeswalker you control, it gets -1/-0 until end of turn.\n−3: Return target instant or sorcery card from your graveyard to your hand. If it's a green card, add one mana of any color.\n−7: Draw cards equal to half the number of cards in your library, rounded up. You get an emblem with \"You have no maximum hand size.\"";
    let face = |id: &str,
                name: &str,
                type_line: &str,
                cost: &str,
                text: &str,
                size: Option<(&str, &str)>,
                loyalty: Option<&str>| OracleCardFace {
        id: id.into(),
        name: name.into(),
        type_line: type_line.into(),
        mana_cost: Some(cost.into()),
        oracle_text: text.into(),
        power: size.map(|s| s.0.into()),
        toughness: size.map(|s| s.1.into()),
        loyalty: loyalty.map(Into::into),
    };
    let made = compile_playable_card(PlayableCardInput {
        id: TAMIYO.into(),
        face_id: Some("t:0".into()),
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: Some("0".into()),
        toughness: Some("3".into()),
        oracle: OracleCardParseRequest {
            card_name: TAMIYO.into(),
            type_line: "Legendary Creature — Moonfolk Wizard // Legendary Planeswalker — Tamiyo"
                .into(),
            mana_cost: Some("{U}".into()),
            oracle_text: None,
            layout: Some("transform".into()),
            faces: vec![
                face(
                    "t:0",
                    "Tamiyo, Inquisitive Student",
                    "Legendary Creature — Moonfolk Wizard",
                    "{U}",
                    front,
                    Some(("0", "3")),
                    None,
                ),
                face(
                    "t:1",
                    "Tamiyo, Seasoned Scholar",
                    "Legendary Planeswalker — Tamiyo",
                    "",
                    back,
                    None,
                    Some("2"),
                ),
            ],
        },
    })
    .expect("Tamiyo");
    assert_eq!(made.unexecutable_rule_count, 0);
    made.card
}

fn cards() -> Match {
    let mut cards = Match::new(
        &[
            TRAP, EXTRACTION, REVIVAL, BRAINSTORM, ISLAND, PLAINS, SWAMP, MOUNTAIN, FOREST, BEAR,
        ],
        &[FOREST, BEAR],
    );
    cards.decks[0].push(tamiyo());
    cards
}

/// My walker in play, a mill of thirteen in my graveyard, `library` cards in theirs, and creatures that kill me next turn.
fn there(library: usize, loyalty: i64, life: i64, hand: &[&str]) -> Value {
    let mut mine = vec![at("Island", json!({})); 7];
    mine.push(at(
        TAMIYO,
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
    let cards = cards();
    let agent = cards.counted_agent(at_hand);
    let mut taken = vec![];
    let winner = cards.outcome_in(there, 2, |state, request| {
        if request.player_id != "me" {
            return nothing(request);
        }
        let option = answer(&agent, state, request);
        let read_on = agent
            .decision_record()
            .map(|record| record.get("net").py_str());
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
fn an_ability_has_the_number_the_engine_gives_it() {
    let cards = cards();
    let net = cards.net();
    let mut offered = vec![];
    cards.play(&there(13, 8, 5, &[]), |_, request| {
        let abilities = request
            .options
            .iter()
            .filter(|o| o.label.contains("Tamiyo") && !o.decisions["loyaltyChange"].is_null());
        offered.extend(abilities.map(|o| {
            let number = |key: &str| o.decisions[key].as_i64().expect("a number");
            (number("abilityRuleIndex"), number("loyaltyChange"))
        }));
        None
    });
    offered.sort_unstable();
    offered.dedup();
    assert_eq!(offered, [(0, 2), (1, -3), (2, -7)]);
    let made: Set<Sym> = net
        .transitions
        .values()
        .filter(|t| t.id.starts_with("act:me:Tamiyo, Seasoned Scholar:"))
        .map(|t| t.id)
        .collect();
    let numbers: Set<&str> = made
        .iter()
        .filter_map(|id| id.as_str().split([':', '@']).nth(3))
        .collect();
    assert_eq!(numbers, Set::from_iter(["0", "1", "2"]), "{made:?}");
    let returns = |id: &&Sym| id.as_str().contains("Archive Trap");
    let trap = made.iter().find(returns).expect("the spell is returned");
    assert!(
        trap.starts_with("act:me:Tamiyo, Seasoned Scholar:1"),
        "{trap}"
    );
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
