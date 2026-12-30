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

const CAVERN: Printed = (
    "Cavern of Souls",
    "Land",
    "",
    "",
    "As this land enters, choose a creature type.\n{T}: Add {C}.\n{T}: Add one mana of any color. Spend this mana only to cast a creature spell of the chosen type, and that spell can't be countered.",
);
const FISH: Printed = ("Small Fish", "Creature — Merfolk", "{U}", "2/1", "");
const SOLDIER: Printed = ("Old Soldier", "Creature — Human Soldier", "{W}", "2/1", "");
const SQUIRE: Printed = ("Young Squire", "Creature — Human", "{W}", "1/1", "");
/// Creatures get a bonus: no move of the net reads the type it asks.
const BANNER: Printed = (
    "Old Banner",
    "Artifact",
    "{1}",
    "",
    "As this artifact enters, choose a creature type.\nCreatures you control of the chosen type get +1/+1.",
);

const BRUTE: Printed = (
    "Blind Brute",
    "Creature — Giant",
    "{3}{R}",
    "3/3",
    "This creature can't block.",
);

/// The type the agent chooses as this card enters, twice as many Humans in my deck as Merfolk; and its counters. The Brute
/// kills me in two of their turns: only a creature cast now attacks before that, and it wins.
fn chosen_type(card: Printed, hand: &str) -> (String, String) {
    let cards = Match::new(&[card, FISH, SOLDIER, SQUIRE, SWAMP], &[BRUTE, SWAMP]);
    let agent = cards.agent();
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 6, "hand": [at(card.0, json!({})), at(hand, json!({}))],
         "battlefield": [at("Swamp", json!({}))], "library": vec![at("Swamp", json!({})); 12]},
        {"playerId": "opponent", "life": 2, "battlefield": [at("Blind Brute", json!({}))], "library": vec![at("Swamp", json!({})); 12]},
    ]});
    let (mut named, mut read) = (None, String::new());
    cards.play(&position, |state, request| {
        let typed = |o: &deepdeck_engine_runtime::engine::LegalAction| {
            o.decisions.contains_key("chosenCreatureType")
        };
        if request.options.iter().any(typed) {
            named = Some(
                request.options[answer(&agent, state, request)]
                    .label
                    .clone(),
            );
            let marking = agent
                .seat(&asked(state, request).bare())
                .map(|s| s.marking.clone());
            read = format!("{:?} {marking:?}", agent.explanation.borrow());
            return None;
        }
        let plays = |o: &deepdeck_engine_runtime::engine::LegalAction| {
            request.player_id == "me"
                && [ActionKind::CastSpell, ActionKind::PlayLand].contains(&o.kind)
                && o.label.contains(card.0)
        };
        let found = request.options.iter().position(plays);
        Some(found.unwrap_or_else(|| nothing(request)))
    });
    let mut told = format!("{:?} {:?}", agent.value_counters.borrow(), read);
    for kind in ["Merfolk", "Human"] {
        told += &format!("; {kind}: {}", played_on(&cards, card, &position, kind));
    }
    (named.expect("a type is asked"), told)
}

/// What the agent plays this turn once this type is chosen.
fn played_on(cards: &Match, card: Printed, position: &Value, kind: &str) -> String {
    let agent = cards.agent();
    let mut did = vec![];
    cards.play(position, |state, request| {
        if request.player_id != "me" {
            return Some(nothing(request));
        }
        let labels: Vec<&str> = request.options.iter().map(|o| o.label.as_str()).collect();
        let on_the_way = |label: &&str| {
            label.contains(card.0)
                && !state.players[0]
                    .battlefield
                    .iter()
                    .any(|p| p.definition.name == card.0)
        };
        let taken = labels
            .iter()
            .position(|l| *l == format!("Choose {kind}"))
            .or_else(|| labels.iter().position(|l| on_the_way(l)))
            .unwrap_or_else(|| answer(&agent, state, request));
        did.push(labels[taken].to_owned());
        Some(taken)
    });
    format!("{did:?} {:?}", agent.explanation.borrow())
}

#[test]
fn a_land_names_the_type_of_the_creature_it_can_pay_for() {
    let (named, told) = chosen_type(CAVERN, "Small Fish");
    assert_eq!(named, "Choose Merfolk", "{told}");
    assert!(told.contains("name.weighed"), "{told}");
    let (named, told) = chosen_type(CAVERN, "Old Soldier");
    assert_eq!(named, "Choose Human", "{told}");
}

#[test]
fn a_type_whose_use_is_not_read_is_the_one_of_my_deck_and_counted() {
    let (named, told) = chosen_type(BANNER, "Small Fish");
    assert_eq!(named, "Choose Human", "{told}");
    assert!(told.contains("type.unread.Old Banner"), "{told}");
}
