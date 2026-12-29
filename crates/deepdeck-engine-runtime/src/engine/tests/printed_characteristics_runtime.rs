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

/// The result of starting a game with this card in the first player's deck.
fn start(card: CardDefinition) -> Result<(), String> {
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
    GameEngine::new(setup, 1)
        .map(|_| ())
        .map_err(|error| error.to_string())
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
