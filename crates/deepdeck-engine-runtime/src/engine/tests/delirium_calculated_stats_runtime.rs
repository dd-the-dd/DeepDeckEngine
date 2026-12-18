use super::*;

const DRAGONS_RAGE_CHANNELER: &str = "Whenever you cast a noncreature spell, surveil 1. (Look at the top card of your library. You may put that card into your graveyard.)\nDelirium — As long as there are four or more card types among cards in your graveyard, this creature gets +2/+2, has flying, and attacks each combat if able.";

fn parsed_rules(name: &str, type_line: &str, oracle: &str) -> Vec<Value> {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{R}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{name} compiles");
    let rules = parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("each ability emits primitive IR"))
        .collect::<Vec<_>>();
    assert!(rules.iter().all(|rule| rule_is_executable(rule)));
    rules
}

fn graveyard_card(id: &str, type_line: &str) -> CardInstance {
    test_instance(id, test_definition(id, type_line), "player-0")
}

/// The published stats (`calculatedStats`) of a delirium creature follow the
/// graveyard: 1/1 without flying below four card types, 3/3 with flying at
/// four (Dragon's Rage Channeler, CR 207.2c ability word, 613.4c).
#[test]
fn delirium_static_changes_the_published_power_toughness_and_keywords() {
    let mut definition = test_definition("dragons-rage-channeler", "Creature — Human Shaman");
    definition.power = Some("1".to_string());
    definition.toughness = Some("1".to_string());
    definition.rules = parsed_rules(
        "Dragon's Rage Channeler",
        "Creature — Human Shaman",
        DRAGONS_RAGE_CHANNELER,
    );
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![test_instance("channeler", definition, "player-0")];
    engine.state.players[0].graveyard = vec![
        graveyard_card("grave-land", "Land"),
        graveyard_card("grave-instant", "Instant"),
        graveyard_card("grave-sorcery", "Sorcery"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");

    let before = &GameEngine::calculated_permanent_stats(&engine.state)["channeler"];
    assert_eq!(
        (before.current_power, before.current_toughness),
        (Some(1), Some(1))
    );
    assert!(!before.keywords.iter().any(|keyword| keyword == "flying"));

    engine.state.players[0]
        .graveyard
        .push(graveyard_card("grave-artifact", "Artifact"));
    let after = &GameEngine::calculated_permanent_stats(&engine.state)["channeler"];
    assert_eq!(
        (after.current_power, after.current_toughness),
        (Some(3), Some(3)),
        "delirium grants +2/+2 in the published stats"
    );
    assert!(
        after.keywords.iter().any(|keyword| keyword == "flying"),
        "delirium grants flying in the published keywords: {:?}",
        after.keywords
    );
}

const BARROWGOYF: &str = "Deathtouch, lifelink\nBarrowgoyf's power is equal to the number of card types among cards in all graveyards and its toughness is equal to that number plus 1.\nWhenever this creature deals combat damage to a player, you may mill that many cards. If you do, you may put a creature card from among them into your hand.";

/// The same card-type count, read as a characteristic-defining P/T over all
/// graveyards (Barrowgoyf, CR 604.3), reaches the published stats and counts
/// each type of a multi-type card once.
#[test]
fn card_type_count_defines_the_published_power_toughness_over_all_graveyards() {
    let mut definition = test_definition("barrowgoyf", "Creature — Lhurgoyf");
    definition.power = Some("*".to_string());
    definition.toughness = Some("1+*".to_string());
    definition.rules = parsed_rules("Barrowgoyf", "Creature — Lhurgoyf", BARROWGOYF);
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![test_instance("goyf", definition, "player-0")];
    engine.state.players[0].graveyard = vec![graveyard_card("grave-land", "Land")];
    engine.state.players[1].graveyard = vec![test_instance(
        "grave-artifact-creature",
        test_definition("grave-artifact-creature", "Artifact Creature — Golem"),
        "player-1",
    )];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");

    let stats = &GameEngine::calculated_permanent_stats(&engine.state)["goyf"];
    assert_eq!(
        (stats.current_power, stats.current_toughness),
        (Some(3), Some(4)),
        "land, artifact and creature across both graveyards"
    );
    for keyword in ["deathtouch", "lifelink"] {
        assert!(stats.keywords.iter().any(|published| published == keyword));
    }
}

const SHIFTING_WOODLAND: &str = "This land enters tapped unless you control a Forest.\n{T}: Add {G}.\nDelirium — {2}{G}{G}: This land becomes a copy of target permanent card in your graveyard until end of turn. Activate only if there are four or more card types among cards in your graveyard.";

/// Shifting Woodland: with delirium, the land becomes a copy of a permanent
/// card declared in its controller's graveyard (CR 707.2, copiable values in
/// any zone) until end of turn, then is itself again after cleanup (CR
/// 514.2). Below four card types the ability isn't offered.
#[test]
fn a_land_becomes_a_copy_of_a_graveyard_card_until_end_of_turn() {
    let rules = parsed_rules("Shifting Woodland", "Land", SHIFTING_WOODLAND);
    let mut woodland_definition = test_definition("shifting-woodland", "Land");
    woodland_definition.name = "Shifting Woodland".to_string();
    woodland_definition.rules = rules.clone();
    let woodland = test_instance("shifting-woodland", woodland_definition, "player-0");

    let mut bear_definition = test_definition("grave-bear", "Creature - Bear");
    bear_definition.name = "Grave Bear".to_string();
    bear_definition.power = Some("2".to_string());
    bear_definition.toughness = Some("2".to_string());
    let bear = test_instance("grave-bear", bear_definition, "player-0");

    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        woodland.clone(),
        mana_source("forest-1", "Basic Land - Forest", "{G}", None),
        mana_source("forest-2", "Basic Land - Forest", "{G}", None),
        mana_source("forest-3", "Basic Land - Forest", "{G}", None),
        mana_source("forest-4", "Basic Land - Forest", "{G}", None),
    ];
    engine.state.players[0].graveyard = vec![
        bear,
        graveyard_card("grave-instant", "Instant"),
        graveyard_card("grave-sorcery", "Sorcery"),
    ];
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::PrecombatMain;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let copy_offered = |engine: &GameEngine| {
        engine.legal_priority_actions(0).iter().any(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("shifting-woodland")
                && action.targets.values().any(|target| {
                    *target
                        == TargetRef::Card {
                            instance_id: "grave-bear".to_string(),
                        }
                })
        })
    };
    assert!(!copy_offered(&engine), "three card types: no delirium");
    engine.state.players[0]
        .graveyard
        .push(graveyard_card("grave-artifact", "Artifact"));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    assert!(
        copy_offered(&engine),
        "four card types: the copy is offered"
    );
    assert!(
        !engine.legal_priority_actions(0).iter().any(|action| {
            action.card_instance_id.as_deref() == Some("shifting-woodland")
                && action.targets.values().any(|target| {
                    *target
                        == TargetRef::Card {
                            instance_id: "grave-instant".to_string(),
                        }
                })
        }),
        "only a permanent card is a legal copy target"
    );

    let rule = rules
        .iter()
        .find(|rule| rule["kind"] == "activatedAbility")
        .expect("the delirium copy ability")
        .clone();
    let stack_object = StackObject {
        id: "stack:shifting-woodland".to_string(),
        controller: "player-0".to_string(),
        card: woodland,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "copiedCardTarget0".to_string(),
            TargetRef::Card {
                instance_id: "grave-bear".to_string(),
            },
        )]),
    };
    engine
        .execute_effects(
            &rule["effects"],
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the land becomes a copy of the graveyard card");
    let copied = &engine.state.players[0].battlefield[0];
    assert_eq!(copied.instance_id, "shifting-woodland");
    assert_eq!(copied.definition.name, "Grave Bear");
    assert_eq!(copied.definition.power.as_deref(), Some("2"));
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "grave-bear"),
        "the copied card stays in the graveyard"
    );

    engine
        .cleanup(&mut EmeritusDecisionProvider)
        .expect("cleanup ends the copy");
    assert_eq!(
        engine.state.players[0].battlefield[0].definition.name,
        "Shifting Woodland"
    );
}
