//! A card that transforms: each ability of the face it shows has the number the Engine gives it, on the net too, and the card in
//! play is found in the deck, which names it by its front.

use crate::{Match, Printed, answer, at, nothing, read};
use deepdeck_card_compiler::{PlayableCardInput, compile_playable_card};
use deepdeck_engine_runtime::engine::{CardDefinition, DecisionKind};
use deepdeck_net::build::core::{back_face, front_face};
use deepdeck_net::{Ir, Set};
use deepdeck_oracle::oracle::{OracleCardFace, OracleCardParseRequest};
use serde_json::{Value, json};

pub const TAMIYO: [Printed; 2] = [
    (
        "Tamiyo, Inquisitive Student",
        "Legendary Creature — Moonfolk Wizard",
        "{U}",
        "0/3",
        "Flying\nWhenever Tamiyo attacks, investigate. (Create a Clue token. It's an artifact with \"{2}, Sacrifice this token: Draw a card.\")\nWhen you draw your third card in a turn, exile Tamiyo, then return her to the battlefield transformed under her owner's control.",
    ),
    (
        "Tamiyo, Seasoned Scholar",
        "Legendary Planeswalker — Tamiyo",
        "",
        "2",
        "+2: Until your next turn, whenever a creature attacks you or a planeswalker you control, it gets -1/-0 until end of turn.\n−3: Return target instant or sorcery card from your graveyard to your hand. If it's a green card, add one mana of any color.\n−7: Draw cards equal to half the number of cards in your library, rounded up. You get an emblem with \"You have no maximum hand size.\"",
    ),
];
const JACE: [Printed; 2] = [
    (
        "Jace, Vryn's Prodigy",
        "Legendary Creature — Human Wizard",
        "{1}{U}",
        "0/2",
        "{T}: Draw a card, then discard a card. If there are five or more cards in your graveyard, exile Jace, then return him to the battlefield transformed under his owner's control.",
    ),
    (
        "Jace, Telepath Unbound",
        "Legendary Planeswalker — Jace",
        "",
        "5",
        "+1: Up to one target creature gets -2/-0 until your next turn.\n−3: You may cast target instant or sorcery card from your graveyard this turn. If that spell would be put into your graveyard, exile it instead.\n−9: You get an emblem with \"Whenever you cast a spell, target opponent mills five cards.\"",
    ),
];
const LANDING: [Printed; 2] = [
    (
        "Legion's Landing",
        "Legendary Enchantment",
        "{W}",
        "",
        "When Legion's Landing enters, create a 1/1 white Vampire creature token with lifelink.\nWhenever you attack with three or more creatures, transform Legion's Landing.",
    ),
    (
        "Adanto, the First Fort",
        "Legendary Land",
        "",
        "",
        "{T}: Add {W}.\n{2}{W}, {T}: Create a 1/1 white Vampire creature token with lifelink.",
    ),
];
const MAP: [Printed; 2] = [
    (
        "Treasure Map",
        "Artifact",
        "{2}",
        "",
        "{1}, {T}: Scry 1. Put a landmark counter on Treasure Map. Then if there are three or more landmark counters on it, remove those counters, transform Treasure Map, and create three Treasure tokens.",
    ),
    (
        "Treasure Cove",
        "Land",
        "",
        "",
        "{T}: Add {C}.\n{T}, Sacrifice a Treasure: Draw a card.",
    ),
];
const BRAINSTORM: Printed = (
    "Brainstorm",
    "Instant",
    "{U}",
    "",
    "Draw three cards, then put two cards from your hand on top of your library in any order.",
);
const PLAINS: Printed = ("Plains", "Basic Land — Plains", "", "", "{T}: Add {W}.");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");

/// A transforming card, from what each of its faces prints.
pub fn two_faced(faces: [Printed; 2]) -> CardDefinition {
    let [front, back] = faces;
    let both = |of: fn(Printed) -> &'static str| format!("{} // {}", of(front), of(back));
    let name = both(|face| face.0);
    let size = |size: &str| -> [Option<String>; 2] {
        match size.split_once('/') {
            Some((power, toughness)) => [Some(power.into()), Some(toughness.into())],
            None => [None, None],
        }
    };
    let face = |id: &str, (name, type_line, cost, printed, text): Printed| {
        let [power, toughness] = size(printed);
        let loyalty = (power.is_none() && !printed.is_empty()).then(|| printed.to_owned());
        OracleCardFace {
            id: id.into(),
            name: name.into(),
            type_line: type_line.into(),
            mana_cost: Some(cost.into()),
            oracle_text: text.into(),
            power,
            toughness,
            loyalty,
        }
    };
    let [power, toughness] = size(front.3);
    let made = compile_playable_card(PlayableCardInput {
        id: name.clone(),
        face_id: Some("t:0".into()),
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power,
        toughness,
        oracle: OracleCardParseRequest {
            card_name: name.clone(),
            type_line: both(|face| face.1),
            mana_cost: Some(front.2.into()),
            oracle_text: None,
            layout: Some("transform".into()),
            faces: vec![face("t:0", front), face("t:1", back)],
        },
    });
    made.unwrap_or_else(|error| panic!("{name}: {error}")).card
}

/// A deck with this card, and the position where it shows this face.
fn showing(card: &CardDefinition, back: bool) -> (Match, Value) {
    let mut cards = Match::new(&[BRAINSTORM, PLAINS, ISLAND], &[BEAR]);
    cards.decks[0].push(card.clone());
    let mut shown = json!({"noEnterTriggers": true});
    if back {
        shown["transformed"] = json!(true);
        shown["counters"] = json!({"loyalty": 10});
    }
    let mut mine: Vec<Value> = ["Plains", "Plains", "Island", "Island", "Island"]
        .map(|land| at(land, json!({})))
        .to_vec();
    mine.push(at(&card.id, shown));
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": mine, "graveyard": [at("Brainstorm", json!({}))],
         "library": vec![at("Island", json!({})); 9]},
        {"playerId": "opponent", "life": 20, "battlefield": [at("Bear", json!({}))], "library": vec![at("Bear", json!({})); 9]}
    ]});
    (cards, position)
}

/// The numbers the Engine gives the abilities of the card (none that makes mana), and the numbers they have on the net; an error
/// when the two do not list the same rules at the same places.
fn numbers(card: &CardDefinition, back: bool) -> Result<[Set<i64>; 2], String> {
    let (cards, position) = showing(card, back);
    let whole = read(card);
    let face = if back {
        back_face(&whole)
    } else {
        Some(front_face(&whole))
    };
    let face = face.ok_or("no such face")?;
    // (read before it is played: nobody is asked anything when nothing can be done)
    let engine = cards.engine(&position);
    let mut mine = engine.state().players[0].battlefield.iter();
    let there = mine.find(|c| c.definition.id == card.id).expect("the card");
    let shown = read(&there.definition);
    let mut offered = Set::default();
    cards.play(&position, |_, request| {
        for option in &request.options {
            let option = read(option);
            let decisions = option.get("decisions");
            if option.get("cardInstanceId").py_str() == there.instance_id
                && !decisions.get("manaAbility").truthy()
                && let Ir::Int(number) = decisions.get("abilityRuleIndex")
            {
                offered.insert(*number);
            }
        }
        None
    });
    let abilities = |rules: &Ir| -> Vec<(usize, String)> {
        let rules = rules.items().iter().enumerate();
        rules
            .filter(|(_, rule)| rule.kind() != "rulesMarker")
            .map(|(i, rule)| (i, rule.without(&["activeFaceIndex"]).py_str()))
            .collect()
    };
    let (there, ours) = (abilities(shown.get("rules")), abilities(face.get("rules")));
    if there != ours {
        return Err(format!("the Engine has {there:?}, the net {ours:?}"));
    }
    let name = face.get("name").py_str();
    let net = cards.net();
    let made = net
        .transitions
        .values()
        .filter(|t| t.of("me") && t.is("activate"));
    let made = made
        .filter_map(|t| {
            t.id.as_str()
                .split_once(&format!(":{name}:")).or_else(|| t.id.as_str().split_once(&format!(":{full}:")).filter(|_| index == 0))
                .map(|(_, rest)| rest)
        })
        .filter_map(|rest| rest.split([':', '@']).next()?.parse().ok())
        .collect();
    Ok([offered, made])
}

#[test]
fn an_ability_has_the_number_the_engine_gives_it() {
    for (faces, front, back) in [
        (TAMIYO, vec![], vec![0, 1, 2]),
        (JACE, vec![0], vec![0, 1, 2]),
        (LANDING, vec![], vec![1]),
        (MAP, vec![0], vec![]),
    ] {
        let card = two_faced(faces);
        for (shows_back, expected) in [(false, front), (true, back)] {
            let [offered, made] = numbers(&card, shows_back).expect("the same rules");
            let name = &card.id;
            assert_eq!(
                offered,
                Set::<i64>::from_iter(expected),
                "{name}, back: {shows_back}"
            );
            let unread: Vec<&i64> = offered.difference(&made).collect();
            assert!(
                unread.is_empty(),
                "{name}, back: {shows_back}: {unread:?} not on the net, which has {made:?}"
            );
        }
    }
}

#[test]
fn a_card_that_shows_its_back_is_found_in_the_deck() {
    for faces in [TAMIYO, JACE, LANDING] {
        let card = two_faced(faces);
        let (cards, position) = showing(&card, true);
        let agent = cards.counted_agent(true);
        cards.play(&position, |state, request| {
            if request.player_id != "me" || request.kind != DecisionKind::Priority {
                return Some(nothing(request));
            }
            answer(&agent, state, request);
            None
        });
        let record = agent.decision_record().expect("it was weighed");
        assert_eq!(record.get("net").py_str(), "['atHand']", "{}", card.id);
        assert_eq!(record.get("unread").py_str(), "[]", "{}", card.id);
    }
}
/// A transforming card, from what each of its faces prints.
fn modal_two_faced(faces: [Printed; 2]) -> CardDefinition {
    let [front, back] = faces;
    let both = |of: fn(Printed) -> &'static str| format!("{} // {}", of(front), of(back));
    let name = both(|face| face.0);
    let size = |size: &str| -> [Option<String>; 2] {
        match size.split_once('/') {
            Some((power, toughness)) => [Some(power.into()), Some(toughness.into())],
            None => [None, None],
        }
    };
    let face = |id: &str, (name, type_line, cost, printed, text): Printed| {
        let [power, toughness] = size(printed);
        let loyalty = (power.is_none() && !printed.is_empty()).then(|| printed.to_owned());
        OracleCardFace {
            id: id.into(),
            name: name.into(),
            type_line: type_line.into(),
            mana_cost: Some(cost.into()),
            oracle_text: text.into(),
            power,
            toughness,
            loyalty,
        }
    };
    let [power, toughness] = size(front.3);
    let made = compile_playable_card(PlayableCardInput {
        id: name.clone(),
        face_id: Some("t:0".into()),
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power,
        toughness,
        oracle: OracleCardParseRequest {
            card_name: name.clone(),
            type_line: both(|face| face.1),
            mana_cost: Some(front.2.into()),
            oracle_text: None,
            layout: Some("modal_dfc".into()),
            faces: vec![face("t:0", front), face("t:1", back)],
        },
    });
    made.unwrap_or_else(|error| panic!("{name}: {error}")).card
}

#[test]
fn bulk_modal() {
    let big = std::thread::Builder::new().stack_size(1 << 30);
    big.spawn(modal_bulk).expect("a thread").join().expect("the cards");
}

fn modal_face(printed: [Printed; 2], index: usize) -> String {
    const PLAINS_: Printed = ("Plains", "Basic Land — Plains", "", "", "{T}: Add {W}.");
    const SWAMP_: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");
    const ISLAND_: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
    const MOUNTAIN_: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");
    const FOREST_: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");
    let card = modal_two_faced(printed);
    let mut cards = Match::new(&[BRAINSTORM, PLAINS_, ISLAND_, SWAMP_, MOUNTAIN_, FOREST_, BEAR], &[BEAR]);
    cards.decks[0].push(card.clone());
    let mut mine: Vec<Value> = vec![];
    for land in ["Plains", "Island", "Swamp", "Mountain", "Forest"] { for _ in 0..3 { mine.push(at(land, json!({}))); } }
    mine.push(at("Bear", json!({})));
    let many = |n: &str, k: usize| vec![at(n, json!({})); k];
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": mine, "graveyard": many("Bear", 2), "hand": [at(&card.id, json!({})), at("Island", json!({}))], "library": many("Island", 12)},
        {"playerId": "opponent", "life": 20, "battlefield": many("Bear", 2), "graveyard": many("Bear", 1), "library": many("Bear", 12)}
    ]});
    let name = printed[index].0;
    let (mut done, mut seen, mut offered, mut labels) = (false, false, Set::<i64>::default(), vec![]);
    cards.play_turns(&position, 3, |state, request| {
        if request.player_id != "me" { return Some(nothing(request)); }
        let there = state.players[0].battlefield.iter().find(|c| c.definition.name == name || c.definition.id == card.id);
        if there.is_some() { seen = true; }
        for (i, option) in request.options.iter().enumerate() {
            let o = read(option); let d = o.get("decisions");
            if !done && request.kind == DecisionKind::Priority {
                let said = o.py_str();
                if said.contains(name) && !option.label.to_lowercase().contains("activate") && (*d.get("splitFaceIndex") == Ir::Int(index as i64) || option.label.contains(name) && !option.label.contains(printed[1 - index].0)) {
                    done = true; return Some(i);
                }
                if labels.len() < 60 && !option.label.contains("Island") { labels.push(option.label.clone()); }
            }
            if let Some(there) = there && o.get("cardInstanceId").py_str() == there.instance_id && !d.get("manaAbility").truthy() && let Ir::Int(n) = d.get("abilityRuleIndex") { offered.insert(*n); }
        }
        Some(nothing(request))
    });
    let net = cards.net();
    let full = format!("{} // {}", printed[0].0, printed[1].0); let of = |t: &str| t == name || index == 0 && t == full;
    let plays: Vec<String> = net.transitions.values().filter(|t| t.of("me") && (t.is("cast") || t.is("land")) && t.card.is_some_and(|c| of(c.as_str()))).map(|t| t.id.to_string()).collect();
    let made: Set<i64> = net.transitions.values().filter(|t| t.of("me") && t.is("activate"))
        .filter_map(|t| t.id.as_str().split_once(&format!(":{name}:")).or_else(|| t.id.as_str().split_once(&format!(":{full}:")).filter(|_| index == 0)).and_then(|(_, r)| r.split([':', '@']).next()?.parse().ok())).collect();
    let missing: Vec<i64> = offered.difference(&made).copied().collect();
    let unread: Vec<String> = net.unread.iter().filter(|(n, _)| n.as_str().contains(name)).map(|(n, p)| format!("{n}: {p:?}")).collect();
    let verdict = if !done { "ENGINE DOES NOT OFFER IT" } else if plays.is_empty() { "NOT ON THE NET" } else if !missing.is_empty() { "ABILITY NOT ON THE NET" } else { "GOOD" };
    format!("{verdict} | {} | in play {seen} offered {offered:?} net {made:?} | unread {unread:?}{}", printed[index].1, if done { String::new() } else { format!(" | labels {:?}", labels.iter().take(8).collect::<Vec<_>>()) })
}

fn modal_bulk() {
    let text = std::fs::read_to_string(std::env::var("TWO_FACED").expect("a list")).expect("the list");
    let cards: Vec<Value> = serde_json::from_str(&text).expect("plain data");
    let leak = |v: &Value| -> &'static str { Box::leak(v.as_str().unwrap_or("").to_owned().into_boxed_str()) };
    std::panic::set_hook(Box::new(|_| {}));
    for card in &cards {
        let faces = card["card_faces"].as_array().unwrap();
        let one = |f: &Value| -> Printed {
            let size = match (f["power"].as_str(), f["toughness"].as_str(), f["loyalty"].as_str()) {
                (Some(p), Some(t), _) => format!("{p}/{t}"), (_, _, Some(l)) => l.to_owned(), _ => String::new() };
            (leak(&f["name"]), leak(&f["type_line"]), leak(&f["mana_cost"]), Box::leak(size.into_boxed_str()), leak(&f["oracle_text"]))
        };
        let printed = [one(&faces[0]), one(&faces[1])];
        for index in [0, 1] {
            eprintln!("TRY {}", printed[index].0);
            let said = std::panic::catch_unwind(|| modal_face(printed, index)).unwrap_or_else(|e| {
                let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                format!("PANIC {}", why.chars().take(300).collect::<String>())
            });
            println!("FACE {index} {} | {said}", printed[index].0);
        }
    }
}
