//! Runtime proofs of card-population statics (CR 113.6, 115.4): a rule
//! granted to the cards of a graveyard population functions from that
//! zone while the grantor is on the battlefield and stops when it leaves;
//! a graveyard population that can't be targeted leaves target candidates
//! and stays selectable by a choice that does not target.
use super::*;

fn test_definition(id: &str, type_line: &str, mana_cost: &str) -> CardDefinition {
    let mut definition: CardDefinition = serde_json::from_value(json!({
        "id": id, "name": id, "typeLine": type_line,
        "power": (type_line == "Creature").then_some("2"),
        "toughness": (type_line == "Creature").then_some("2"),
    }))
    .expect("standalone test definition is valid");
    definition.mana_cost = mana_cost.to_string();
    definition
}

fn test_instance(id: &str, definition: CardDefinition, owner: &str) -> CardInstance {
    let mut instance = card_instance(owner, &definition, 0);
    instance.instance_id = id.into();
    instance
}

fn test_engine() -> GameEngine {
    let filler = test_definition("filler", "Basic Land - Plains", "");
    let mut engine = GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|index| PlayerDeck {
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        1613,
    )
    .expect("standalone test engine is valid");
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    for player in &mut engine.state.players {
        player.hand.clear();
        player.graveyard.clear();
    }
    engine
}

fn population_static(modifier: Value) -> Value {
    json!({"kind":"staticAbility","source":{"kind":"self"},
        "activeWhile":{"kind":"inZone","object":{"kind":"self"},"zone":{"kind":"battlefield"}},
        "modifiers":[modifier]})
}

/// `Each nonland card in your graveyard has escape. The escape cost is
/// equal to the card's mana cost plus exile three other cards from your
/// graveyard.` as the parser lowers it (filter elided: the population
/// filter is the shared card filter).
fn breach_rule() -> Value {
    population_static(json!({"kind":"grantCardRule",
        "cards":{"kind":"cardsInZone","zone":{"kind":"graveyard",
            "player":{"kind":"controllerOf","object":{"kind":"self"}}}},
        "ability":{"kind":"keywordAbility","source":{"kind":"self"},
            "ability":{"kind":"escape","costs":[
                {"kind":"payMana","manaCost":{"kind":"manaCostOf","card":{"kind":"abilitySource"}}},
                {"kind":"exileGraveyardCards",
                    "player":{"kind":"controllerOf","object":{"kind":"self"}},
                    "where":null,"excludeSource":true,
                    "quantity":{"kind":"exactly","count":{"kind":"integer","value":3}},
                    "decisionId":"escapeExileCards"}]}}}))
}

fn graveyard_card<'a>(engine: &'a GameEngine, id: &str) -> &'a CardInstance {
    engine.state.players[0]
        .graveyard
        .iter()
        .find(|card| card.instance_id == id)
        .expect("the card is in the graveyard")
}

fn setup_breach() -> GameEngine {
    let mut engine = test_engine();
    engine.state.players[0].mana_pool = vec![FloatingMana {
        symbol: "R".into(),
        spend_restriction: None,
    }];
    engine.state.players[0].battlefield.push(test_instance(
        "breach",
        {
            let mut breach = test_definition("breach", "Enchantment", "{1}{R}");
            breach.rules.push(breach_rule());
            breach
        },
        "player-0",
    ));
    engine.state.players[0].graveyard.push(test_instance(
        "escaping-card",
        test_definition("escaping-card", "Creature", "{R}"),
        "player-0",
    ));
    for id in ["fuel-a", "fuel-b", "fuel-c"] {
        // No mana cost: a granted escape cost equal to it does not exist.
        engine.state.players[0].graveyard.push(test_instance(
            id,
            test_definition(id, "Instant", ""),
            "player-0",
        ));
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

#[test]
fn card_population_statics_are_supported_battlefield_statics() {
    assert!(battlefield_static_rule_supported(&breach_rule()));
    assert!(battlefield_static_rule_supported(&population_static(
        json!({"kind":"cardsCantBeTargeted","sources":[{"stackObject":"spell"},{"stackObject":"ability"}],
            "cards":{"kind":"cardsInZone","zone":{"kind":"graveyard","players":{"kind":"eachPlayer"}}}})
    )));
    // A rule that the engine does not read from a card is refused.
    assert!(!battlefield_static_rule_supported(&population_static(
        json!({"kind":"grantCardRule",
            "cards":{"kind":"cardsInZone","zone":{"kind":"graveyard",
                "player":{"kind":"controllerOf","object":{"kind":"self"}}}},
            "ability":{"kind":"keywordAbility","source":{"kind":"self"},
                "ability":{"kind":"unknownKeyword"}}})
    )));
    // Opponent-only sources depend on the targeting player alone.
    assert!(battlefield_static_rule_supported(&population_static(
        json!({"kind":"cardsCantBeTargeted","sources":[
                {"stackObject":"spell","controller":{"kind":"opponentsOf","player":{"kind":"controllerOf","object":{"kind":"self"}}}},
                {"stackObject":"ability","controller":{"kind":"opponentsOf","player":{"kind":"controllerOf","object":{"kind":"self"}}}}],
            "cards":{"kind":"cardsInZone","zone":{"kind":"graveyard","players":{"kind":"eachPlayer"}}}})
    )));
    // Spells only, or a source characteristic, needs the targeting spell or
    // ability, which a card target's choice does not know: refused.
    for sources in [
        json!([{"stackObject":"spell"}]),
        json!([{"stackObject":"spell","where":{"color":"white"}},{"stackObject":"ability"}]),
        json!([]),
    ] {
        assert!(!battlefield_static_rule_supported(&population_static(
            json!({"kind":"cardsCantBeTargeted","sources":sources,
                "cards":{"kind":"cardsInZone","zone":{"kind":"graveyard","players":{"kind":"eachPlayer"}}}})
        )));
    }
    // A population on the battlefield is no card population.
    assert!(!battlefield_static_rule_supported(&population_static(
        json!({"kind":"cardsCantBeTargeted","sources":[{"stackObject":"spell"},{"stackObject":"ability"}],
            "cards":{"kind":"cardsInZone","zone":{"kind":"battlefield","players":{"kind":"eachPlayer"}}}})
    )));
}

#[test]
fn granted_escape_casts_a_graveyard_card_for_its_own_mana_cost() {
    let mut engine = setup_breach();
    engine.check_state_based_actions();
    let escaping = graveyard_card(&engine, "escaping-card");
    assert_eq!(escape_mana_cost(&escaping.definition), Some("{R}"));
    assert!(escape_ability(&graveyard_card(&engine, "fuel-a").definition).is_none());
    let escapes = engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.card_instance_id.as_deref() == Some("escaping-card")
                && action.decisions.get("useEscape").and_then(Value::as_bool) == Some(true)
        })
        .collect::<Vec<_>>();
    assert_eq!(escapes.len(), 1, "the one triple of other graveyard cards");
    engine
        .apply_priority_action(&escapes[0], &mut FirstOption)
        .expect("escape casts the card and exiles its three payment cards");
    assert_eq!(engine.state.players[0].exile.len(), 3);
    assert_eq!(
        engine
            .state
            .stack
            .last()
            .map(|object| object.card.instance_id.as_str()),
        Some("escaping-card")
    );
    // On the stack the card is no longer in the population (CR 400.7).
    engine.check_state_based_actions();
    assert!(
        engine
            .state
            .stack
            .last()
            .is_some_and(|object| escape_ability(&object.card.definition).is_none())
    );
}

#[test]
fn granted_escape_stops_when_the_grantor_leaves_the_battlefield() {
    let mut engine = setup_breach();
    engine.check_state_based_actions();
    assert!(escape_ability(&graveyard_card(&engine, "escaping-card").definition).is_some());
    let breach = engine.state.players[0]
        .battlefield
        .iter()
        .position(|card| card.instance_id == "breach")
        .expect("the grantor is on the battlefield");
    let breach = engine.state.players[0].battlefield.remove(breach);
    engine.state.players[0].graveyard.push(breach);
    engine.check_state_based_actions();
    assert!(escape_ability(&graveyard_card(&engine, "escaping-card").definition).is_none());
    assert!(
        engine
            .legal_priority_actions(0)
            .iter()
            .all(|action| action.decisions.get("useEscape").is_none())
    );
}

#[test]
fn graveyard_population_that_cant_be_targeted_leaves_target_candidates() {
    let mut engine = test_engine();
    engine.state.players[1].graveyard.push(test_instance(
        "buried",
        test_definition("buried", "Creature", "{2}"),
        "player-1",
    ));
    let candidates = json!({"kind":"cards","zone":{"kind":"anyGraveyard"}});
    let buried = TargetRef::Card {
        instance_id: "buried".into(),
    };
    assert!(
        engine
            .target_candidates("player-0", &candidates)
            .is_some_and(|targets| targets.contains(&buried))
    );
    engine.state.players[0].battlefield.push(test_instance(
        "ground-seal",
        {
            let mut seal = test_definition("ground-seal", "Enchantment", "{1}{G}");
            seal.rules
                .push(population_static(json!({"kind":"cardsCantBeTargeted","sources":[{"stackObject":"spell"},{"stackObject":"ability"}],
                "cards":{"kind":"cardsInZone","zone":{"kind":"graveyard",
                    "players":{"kind":"eachPlayer"}}}})));
            seal
        },
        "player-0",
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    assert!(engine.card_targeting_prohibited("buried", "player-0"));
    assert!(
        engine
            .target_candidates("player-0", &candidates)
            .is_some_and(|targets| !targets.contains(&buried))
    );
    // A choice that does not target still sees the card (CR 115.10).
    assert!(
        engine
            .selection_candidates_with_decisions("player-0", &candidates, &BTreeMap::new(), false)
            .is_some_and(|targets| targets.contains(&buried))
    );
}

#[test]
fn opponent_scoped_population_prohibition_spares_its_controllers_targets() {
    let mut engine = test_engine();
    engine.state.players[0].graveyard.push(test_instance(
        "own-card",
        test_definition("own-card", "Creature", "{2}"),
        "player-0",
    ));
    let opponents =
        json!({"kind":"opponentsOf","player":{"kind":"controllerOf","object":{"kind":"self"}}});
    engine.state.players[0].battlefield.push(test_instance(
        "warden",
        {
            let mut warden = test_definition("warden", "Enchantment", "{1}{B}");
            warden
                .rules
                .push(population_static(json!({"kind":"cardsCantBeTargeted",
                "sources":[{"stackObject":"spell","controller":opponents.clone()},
                    {"stackObject":"ability","controller":opponents}],
                "cards":{"kind":"cardsInZone","zone":{"kind":"graveyard",
                    "player":{"kind":"controllerOf","object":{"kind":"self"}}}}})));
            warden
        },
        "player-0",
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let candidates = json!({"kind":"cards","zone":{"kind":"anyGraveyard"}});
    let own = TargetRef::Card {
        instance_id: "own-card".into(),
    };
    assert!(!engine.card_targeting_prohibited("own-card", "player-0"));
    assert!(engine.card_targeting_prohibited("own-card", "player-1"));
    assert!(
        engine
            .target_candidates("player-0", &candidates)
            .is_some_and(|targets| targets.contains(&own))
    );
    assert!(
        engine
            .target_candidates("player-1", &candidates)
            .is_some_and(|targets| !targets.contains(&own))
    );
}

struct FirstOption;

impl DecisionProvider for FirstOption {
    fn choose(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(0)
    }
}
