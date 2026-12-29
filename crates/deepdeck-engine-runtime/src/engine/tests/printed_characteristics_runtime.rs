//! What a card's type makes it print (CR 208.1, 301.7a, 306.5a, 310.4a): a game
//! refuses a card that arrives without it instead of reading a silent zero, and
//! a permanent enters with its printed loyalty or defense whatever brought it.
use super::*;

const WALKER: &str = "Legendary Planeswalker \u{2014} Vela";

fn compiled(oracle: OracleCardParseRequest) -> CardDefinition {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            compile_playable_card(PlayableCardInput {
                id: "probe".to_string(),
                face_id: None,
                is_token: false,
                is_game_piece: false,
                is_sideboard: false,
                power: None,
                toughness: None,
                oracle,
            })
        })
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes")
        .expect("the card compiles")
        .card
}

fn spell_rule(type_line: &str, oracle: &str) -> Value {
    let mut definition = compiled(OracleCardParseRequest {
        card_name: "Probe".to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{0}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    definition.rules.remove(0)
}

/// A planeswalker as a compiled deck card states it.
fn walker(id: &str, loyalty: Value) -> CardDefinition {
    let mut definition = test_definition(id, WALKER);
    definition.rules = vec![json!({
        "kind": "rulesMarker",
        "text": "Starting loyalty",
        "startingLoyalty": loyalty,
    })];
    definition
}

fn four() -> Value {
    json!({ "kind": "integer", "value": 4 })
}

fn resolve(engine: &mut GameEngine, rule: &Value, target: TargetRef) {
    let target_id = rule["declaration"]["decisions"][0]["id"]
        .as_str()
        .expect("a declared target")
        .to_string();
    let stack = StackObject {
        id: "stack:probe".to_string(),
        controller: "player-0".to_string(),
        card: test_instance("spell", test_definition("spell", "Sorcery"), "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(target_id, target)]),
    };
    execute_effects_at_resolution_start(
        engine,
        &rule["effects"],
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the spell resolves");
}

/// The loyalty of every planeswalker the first player controls.
fn loyalties(engine: &GameEngine) -> Vec<i32> {
    engine.state.players[0]
        .battlefield
        .iter()
        .filter(|card| has_card_type(&card.definition, "Planeswalker"))
        .map(|card| card.counters.get("loyalty").copied().unwrap_or(0))
        .collect()
}

/// Casts the card from hand with the decision named, and resolves it.
fn cast(definition: CardDefinition, decision: (&str, i64)) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.players[0].mana_pool = (0..7)
        .map(|_| FloatingMana {
            symbol: "R".to_string(),
            spend_restriction: None,
        })
        .collect();
    engine.state.players[0].hand = vec![test_instance("probe", definition, "player-0")];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.decisions.get(decision.0).and_then(Value::as_i64) == Some(decision.1)
        })
        .expect("the card can be cast that way");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("the card is cast");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the spell resolves");
    engine
}

#[test]
fn a_reanimated_planeswalker_enters_with_its_loyalty() {
    let rule = spell_rule(
        "Sorcery",
        "Return target planeswalker card from your graveyard to the battlefield.",
    );
    let mut engine = test_engine(2);
    engine.state.players[0].graveyard.push(test_instance(
        "vela",
        walker("vela", four()),
        "player-0",
    ));
    resolve(
        &mut engine,
        &rule,
        TargetRef::Card {
            instance_id: "vela".to_string(),
        },
    );
    assert_eq!(loyalties(&engine), [4]);
}

#[test]
fn a_planeswalker_back_from_exile_has_its_printed_loyalty_again() {
    let rule = spell_rule(
        "Instant",
        "Exile target permanent you control, then return that card to the battlefield under your control.",
    );
    let mut engine = test_engine(2);
    let mut vela = test_instance("vela", walker("vela", four()), "player-0");
    vela.counters.insert("loyalty".to_string(), 1);
    engine.state.players[0].battlefield.push(vela);
    resolve(
        &mut engine,
        &rule,
        TargetRef::Permanent {
            instance_id: "vela".to_string(),
        },
    );
    assert_eq!(loyalties(&engine), [4]);
}

#[test]
fn a_token_copy_of_a_planeswalker_enters_with_the_printed_loyalty() {
    let rule = spell_rule(
        "Sorcery",
        "Create a token that's a copy of target planeswalker you control.",
    );
    let mut engine = test_engine(2);
    let mut vela = test_instance("vela", walker("vela", four()), "player-0");
    vela.counters.insert("loyalty".to_string(), 1);
    engine.state.players[0].battlefield.push(vela);
    resolve(
        &mut engine,
        &rule,
        TargetRef::Permanent {
            instance_id: "vela".to_string(),
        },
    );
    assert_eq!(loyalties(&engine), [1, 4]);
}

fn modal_card(back_loyalty: Option<&str>) -> CardDefinition {
    let face =
        |id: &str, type_line: &str, stats: Option<&str>, loyalty: Option<&str>| OracleCardFace {
            id: id.to_string(),
            name: id.to_string(),
            type_line: type_line.to_string(),
            mana_cost: Some("{0}".to_string()),
            oracle_text: String::new(),
            power: stats.map(str::to_string),
            toughness: stats.map(str::to_string),
            loyalty: loyalty.map(str::to_string),
        };
    compiled(OracleCardParseRequest {
        card_name: "front // back".to_string(),
        type_line: format!("Creature \u{2014} God // {WALKER}"),
        mana_cost: None,
        oracle_text: None,
        layout: Some("modal_dfc".to_string()),
        faces: vec![
            face("front", "Creature \u{2014} God", Some("2"), None),
            face("back", WALKER, None, back_loyalty),
        ],
    })
}

#[test]
fn the_planeswalker_back_of_a_modal_card_enters_with_its_loyalty() {
    let engine = cast(modal_card(Some("5")), ("splitFaceIndex", 1));
    assert_eq!(loyalties(&engine), [5]);
}

#[test]
fn a_printed_x_loyalty_is_the_x_chosen_for_the_spell() {
    let mut definition = walker("nahla", json!({ "kind": "printedX" }));
    definition.mana_cost = "{X}{R}".to_string();
    let engine = cast(definition, ("xValue", 3));
    assert_eq!(loyalties(&engine), [3]);
}

/// A card that transforms from a front of this type into a planeswalker whose
/// back prints no loyalty.
fn transforming(front_type: &str, front: Value) -> CardDefinition {
    let mut faces = json!([
        { "name": "front", "typeLine": front_type, "manaCost": "{3}{G}" },
        { "name": "back", "typeLine": WALKER, "manaCost": "" },
    ]);
    faces[0]
        .as_object_mut()
        .expect("a face")
        .extend(front.as_object().expect("printed values").clone());
    let mut definition = test_definition("probe", front_type);
    definition.rules = vec![json!({ "kind": "rulesMarker", "transformFaces": faces })];
    definition
}

/// A game started with this card in the first player's deck.
fn game_with(card: CardDefinition) -> Result<GameEngine, String> {
    let mut cards = (0..7)
        .map(|index| test_definition(&format!("card-{index}"), "Instant"))
        .collect::<Vec<_>>();
    let others = cards.clone();
    cards.push(card);
    let setup: GameSetup = serde_json::from_value(json!({
        "openingHandSize": 7,
        "players": [
            {"id": "a", "name": "Ana", "startingLife": 20, "cards": cards},
            {"id": "b", "name": "Bo", "startingLife": 20, "cards": others},
        ],
    }))
    .expect("a valid setup");
    GameEngine::new(setup, 1).map_err(|error| error.to_string())
}

fn start(card: CardDefinition) -> Result<(), String> {
    game_with(card).map(|_| ())
}

fn printed(type_line: &str, power: Option<&str>, toughness: Option<&str>) -> CardDefinition {
    let mut definition = test_definition("probe", type_line);
    definition.power = power.map(str::to_string);
    definition.toughness = toughness.map(str::to_string);
    definition
}

#[test]
fn a_game_refuses_a_card_without_what_its_type_prints() {
    for (card, missing) in [
        (printed(WALKER, None, None), "loyalty"),
        (printed("Creature", None, None), "power and toughness"),
        (printed("Creature", Some("2"), None), "power and toughness"),
        (
            printed("Artifact \u{2014} Vehicle", None, None),
            "power and toughness",
        ),
        (printed("Battle \u{2014} Siege", None, None), "defense"),
    ] {
        let error = start(card).expect_err(missing);
        assert!(
            error.contains("Ana") && error.contains(&format!("probe (no {missing})")),
            "{error}"
        );
    }
    let error = start(modal_card(None)).expect_err("a back face without loyalty");
    assert!(error.contains("front (no loyalty)"), "{error}");
    // It enters as its back face, so that face needs its loyalty.
    let creature = transforming("Creature", json!({ "power": "0", "toughness": "3" }));
    let error = start(creature).expect_err("a creature that comes back as a planeswalker");
    assert!(error.contains("probe (no loyalty)"), "{error}");
}

#[test]
fn a_game_accepts_every_value_a_card_can_print() {
    let mut token = printed("Token Creature \u{2014} Goblin", None, None);
    token.is_token = true;
    let mut battle = test_definition("probe", "Battle \u{2014} Siege");
    battle.rules = vec![json!({ "kind": "rulesMarker", "startingDefense": four() })];
    for card in [
        printed("Creature", Some("*"), Some("1+*")),
        printed("Creature", Some("0"), Some("0")),
        walker("probe", json!({ "kind": "printedX" })),
        walker("probe", four()),
        modal_card(Some("5")),
        // Garruk Relentless: the back prints none, the counters stay.
        transforming(WALKER, json!({ "loyalty": "3" })),
        printed("Artifact // Planeswalker", None, None),
        battle,
        token,
    ] {
        let type_line = card.type_line.clone();
        assert_eq!(start(card), Ok(()), "{type_line}");
    }
}

fn named(name: &str, mut card: CardDefinition) -> CardDefinition {
    card.name = name.to_string();
    card
}

/// The card as the game holds it once started.
fn held(card: CardDefinition) -> CardInstance {
    let id = card.id.clone();
    let engine = game_with(card).expect("the game starts");
    let player = &engine.state.players[0];
    player
        .library
        .iter()
        .chain(&player.hand)
        .find(|card| card.definition.id == id)
        .expect("the card is in the deck")
        .clone()
}

fn stats(card: &CardInstance) -> (Option<&str>, Option<&str>) {
    (
        card.definition.power.as_deref(),
        card.definition.toughness.as_deref(),
    )
}

/// A two-faced card whose caller states no printed value.
fn two_faced(layout: &str, faces: [(&str, &str); 2]) -> CardDefinition {
    let mut definition = named(faces[0].0, test_definition("probe", faces[0].1));
    let faces = faces.map(|(name, type_line)| {
        json!({ "name": name, "typeLine": type_line, "manaCost": "{0}", "rules": [] })
    });
    definition.rules = vec![json!({ "kind": "rulesMarker", layout: faces })];
    definition
}

#[test]
fn a_known_planeswalker_enters_with_its_printed_loyalty_whatever_the_caller_states() {
    let rule = spell_rule(
        "Sorcery",
        "Return target planeswalker card from your graveyard to the battlefield.",
    );
    // Its loyalty is stated by nobody, then stated wrongly.
    for card in [printed(WALKER, None, None), walker("probe", four())] {
        let mut engine = test_engine(2);
        let karn = held(named("Karn, the Great Creator", card)).definition;
        engine.state.players[0]
            .graveyard
            .push(test_instance("karn", (*karn).clone(), "player-0"));
        resolve(
            &mut engine,
            &rule,
            TargetRef::Card {
                instance_id: "karn".to_string(),
            },
        );
        assert_eq!(loyalties(&engine), [5]);
    }
}

#[test]
fn a_known_creature_has_its_printed_power_and_toughness() {
    for (name, power, toughness) in [
        ("Grizzly Bears", "2", "2"),
        ("Tarmogoyf", "*", "1+*"),
        ("Ornithopter", "0", "2"),
    ] {
        for stated in [None, Some("9")] {
            let card = held(named(name, printed("Creature", stated, stated)));
            let printed = card.printed_definition.as_ref().expect("a printed card");
            assert_eq!(printed.power.as_deref(), Some(power), "{name}");
            assert_eq!(printed.toughness.as_deref(), Some(toughness), "{name}");
        }
    }
}

#[test]
fn every_face_of_a_known_card_has_its_printed_values() {
    let modal = two_faced(
        "splitFaces",
        [
            ("Valki, God of Lies", "Legendary Creature \u{2014} God"),
            (
                "Tibalt, Cosmic Impostor",
                "Legendary Planeswalker \u{2014} Tibalt",
            ),
        ],
    );
    let card = held(modal);
    let faces = &card.definition.printed_rules()[0]["splitFaces"];
    assert_eq!(faces[0]["power"], "2");
    assert_eq!(faces[0]["toughness"], "1");
    assert_eq!(faces[1]["loyalty"], "5");

    let transforming = two_faced(
        "transformFaces",
        [
            (
                "Nicol Bolas, the Ravager",
                "Legendary Creature \u{2014} Elder Dragon",
            ),
            (
                "Nicol Bolas, the Arisen",
                "Legendary Planeswalker \u{2014} Bolas",
            ),
        ],
    );
    let mut card = held(transforming);
    assert_eq!(stats(&card), (Some("4"), Some("4")));
    assert!(apply_card_face(&mut card, 1));
    assert_eq!(stats(&card), (None, None));
    assert!(
        card.definition
            .printed_rules()
            .iter()
            .any(|rule| rule["startingLoyalty"]["value"] == 7)
    );

    let battle = two_faced(
        "transformFaces",
        [
            ("Invasion of Zendikar", "Battle \u{2014} Siege"),
            ("Awakened Skyclave", "Creature \u{2014} Elemental"),
        ],
    );
    let mut card = held(battle);
    assert!(
        card.definition
            .printed_rules()
            .iter()
            .any(|rule| rule["startingDefense"]["value"] == 3)
    );
    assert!(apply_card_face(&mut card, 1));
    assert_eq!(stats(&card), (Some("4"), Some("4")));
}

#[test]
fn a_card_the_engine_cannot_identify_keeps_what_the_caller_states() {
    // A custom card, six cards of one name, and a token named like a card.
    let mut token = named("Grizzly Bears", printed("Creature", Some("9"), Some("9")));
    token.is_token = true;
    for card in [
        named("Homemade Bears", printed("Creature", Some("9"), Some("9"))),
        named(
            "Garbage Elemental",
            printed("Creature", Some("9"), Some("9")),
        ),
        token,
    ] {
        let mut kept = card.clone();
        deepdeck_engine_state::restore_printed_values(&mut kept);
        assert_eq!(kept, card);
    }
    let unknown = named("Homemade Bears", printed("Creature", None, None));
    let error = start(unknown).expect_err("nobody states its values");
    assert!(error.contains("no power and toughness"), "{error}");
}
