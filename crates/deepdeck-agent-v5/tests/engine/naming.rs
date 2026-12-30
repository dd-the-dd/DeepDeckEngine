//! The card name a permanent asks for as it enters: one that changes what the opponent may do.

use crate::{Match, Printed, answer, asked, at, compiled, nothing};
use deepdeck_agent_v5::agent::whole::needed;
use deepdeck_card_compiler::{PlayableCardInput, compile_playable_card};
use deepdeck_engine_runtime::engine::{ActionKind, CardDefinition};
use deepdeck_oracle::oracle::{OracleCardFace, OracleCardParseRequest};
use serde_json::{Value, json};

const DELVER: &str = "Delver of Secrets // Insectile Aberration";
const FACES: [Printed; 2] = [
    (
        "Delver of Secrets",
        "Creature — Human Wizard",
        "{U}",
        "1/1",
        "At the beginning of your upkeep, look at the top card of your library. You may reveal that card. If an instant or sorcery card is revealed this way, transform this creature.",
    ),
    (
        "Insectile Aberration",
        "Creature — Human Insect",
        "",
        "3/2",
        "Flying",
    ),
];
const FLUTE: Printed = (
    "Disruptor Flute",
    "Artifact",
    "{2}",
    "",
    "Flash\nAs this artifact enters, choose a card name.\nSpells with the chosen name cost {3} more to cast.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.",
);
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const NEEDLE: Printed = (
    "Pithing Needle",
    "Artifact",
    "{1}",
    "",
    "As this artifact enters, choose a card name.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.",
);
const BRAINSTORM: Printed = (
    "Brainstorm",
    "Instant",
    "{U}",
    "",
    "Draw three cards, then put two cards from your hand on top of your library in any order.",
);
const SHADE: Printed = (
    "Frozen Shade",
    "Creature — Shade",
    "{2}{B}",
    "0/1",
    "{B}: Frozen Shade gets +1/+1 until end of turn.",
);
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");
const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");

/// A transforming card, by its two faces as printed.
fn transforming(name: &str, faces: [Printed; 2]) -> CardDefinition {
    let size = |size: &str| -> (Option<String>, Option<String>) {
        size.split_once('/')
            .map_or((None, None), |(p, t)| (Some(p.into()), Some(t.into())))
    };
    let [front, back] = faces;
    let (power, toughness) = size(front.3);
    let compilation = compile_playable_card(PlayableCardInput {
        id: name.into(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power,
        toughness,
        oracle: OracleCardParseRequest {
            card_name: name.into(),
            type_line: format!("{} // {}", front.1, back.1),
            mana_cost: Some(front.2.into()),
            oracle_text: None,
            layout: Some("transform".into()),
            faces: faces
                .iter()
                .map(|(name, type_line, cost, printed, text)| {
                    let (power, toughness) = size(printed);
                    OracleCardFace {
                        id: (*name).into(),
                        name: (*name).into(),
                        type_line: (*type_line).into(),
                        mana_cost: Some((*cost).into()),
                        oracle_text: (*text).into(),
                        power,
                        toughness,
                        loyalty: None,
                    }
                })
                .collect(),
        },
    })
    .unwrap_or_else(|error| panic!("{name}: {error}"));
    assert_eq!(compilation.unexecutable_rule_count, 0, "{name}");
    // (a deck list has the whole name, the Engine shows the face that is up)
    CardDefinition {
        name: name.into(),
        ..compilation.card
    }
}

/// The name the agent chooses for this card, cast from my hand.
fn chosen(card: Printed, theirs: Vec<CardDefinition>, board: &[Value], gone: &[Value]) -> String {
    let cards = Match {
        decks: [vec![compiled(card), compiled(ISLAND)], theirs],
    };
    let spare = vec![at("Island", json!({})); 12];
    let position = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 12, "hand": [at(card.0, json!({}))], "library": spare,
             "battlefield": [at("Island", json!({})), at("Island", json!({}))]},
            {"playerId": "opponent", "life": 20, "battlefield": board, "graveyard": gone},
        ],
    });
    let mut named = None;
    cards.play(&position, |state, request| {
        let label = |i: usize| request.options[i].label.clone();
        if (0..request.options.len()).any(|i| label(i).starts_with("Choose ")) {
            let needs = needed(&asked(state, request));
            let mine =
                |(d, mine): &(deepdeck_net::Ir, bool)| *mine && d.get("name").py_str() == card.0;
            assert!(needs.iter().any(mine), "the net has the card that asks");
            named = Some(label(answer(&cards.agent(), state, request)));
            return None;
        }
        let cast = |o: &deepdeck_engine_runtime::engine::LegalAction| {
            request.player_id == "me" && o.kind == ActionKind::CastSpell
        };
        let found = request.options.iter().position(cast);
        Some(found.unwrap_or_else(|| nothing(request)))
    });
    named.expect("a name is asked")
}

#[test]
fn the_back_of_a_transforming_card_is_not_named_against_its_casts() {
    let theirs = vec![
        transforming(DELVER, FACES),
        compiled(BRAINSTORM),
        compiled(ISLAND),
    ];
    let board = [
        at(DELVER, json!({"transformed": true})),
        at("Island", json!({})),
    ];
    let name = chosen(FLUTE, theirs, &board, &[at("Brainstorm", json!({}))]);
    assert_eq!(name, "Choose Brainstorm");
}

#[test]
fn a_needle_names_a_card_with_an_ability_to_stop() {
    let theirs = [SHADE, SWAMP, GIANT].map(compiled).to_vec();
    let board = ["Frozen Shade", "Hill Giant", "Swamp"].map(|name| at(name, json!({})));
    let name = chosen(NEEDLE, theirs, &board, &[]);
    assert_eq!(name, "Choose Frozen Shade");
}
