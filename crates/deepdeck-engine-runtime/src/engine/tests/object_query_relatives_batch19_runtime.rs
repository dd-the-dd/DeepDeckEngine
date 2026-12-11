//! Runtime proofs of the batch-19 object-query relatives: the creatures that
//! crewed a Vehicle this turn (CR 702.122b), a stack object that targets
//! only / a single object (CR 115.1), a stack object's source read through
//! its last known information (CR 113.7a), and a stack object's controller
//! read relative to the player choosing the target (CR 109.4).
use super::*;

fn compiled(name: &str, type_line: &str, oracle: &str) -> CardDefinition {
    let compilation = compile_playable_card(PlayableCardInput {
        id: name.to_ascii_lowercase().replace(' ', "-"),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: Some("3".to_string()),
        toughness: Some("3".to_string()),
        oracle: OracleCardParseRequest {
            card_name: name.to_string(),
            type_line: type_line.to_string(),
            mana_cost: Some("{3}".to_string()),
            oracle_text: Some(oracle.to_string()),
            layout: Some("normal".to_string()),
            faces: Vec::new(),
        },
    })
    .expect("the card compiles");
    assert_eq!(
        compilation.engine_status, "executable",
        "{name}: {:#?}",
        compilation.parser_result.diagnostics
    );
    compilation.card
}

fn parsed_rules(name: &str, type_line: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{1}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(
        parsed.status, "canonical",
        "{oracle}: {:#?}",
        parsed.abilities
    );
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

/// The first declared candidate domain of `kind` anywhere in `value`.
fn candidates_of_kind<'a>(value: &'a Value, kind: &str) -> Option<&'a Value> {
    if value_kind(value) == Some(kind) && value.get("where").is_some() {
        return Some(value);
    }
    match value {
        Value::Object(map) => map
            .values()
            .find_map(|child| candidates_of_kind(child, kind)),
        Value::Array(items) => items
            .iter()
            .find_map(|child| candidates_of_kind(child, kind)),
        _ => None,
    }
}

fn stack_object(card: CardInstance, controller: &str, kind: Option<&str>) -> StackObject {
    StackObject {
        id: format!("stack:{}", card.instance_id),
        controller: controller.to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: kind.map(ToOwned::to_owned),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn spell_targeting(id: &str, targets: &[TargetRef]) -> StackObject {
    let mut object = stack_object(
        test_instance(id, test_definition(id, "Instant"), "player-1"),
        "player-1",
        None,
    );
    for (index, target) in targets.iter().enumerate() {
        object.targets.insert(format!("t{index}"), target.clone());
    }
    object
}

fn permanent_target(id: &str) -> TargetRef {
    TargetRef::Permanent {
        instance_id: id.to_string(),
    }
}

fn creature(id: &str, power: &str, owner: &str) -> CardInstance {
    let mut definition = test_definition(id, "Creature \u{2014} Test");
    definition.power = Some(power.to_string());
    definition.toughness = Some("2".to_string());
    test_instance(id, definition, owner)
}

fn relation_holds(engine: &GameEngine, atom: &Value, id: &str) -> bool {
    let candidate = engine
        .state
        .players
        .iter()
        .flat_map(|player| player.battlefield.iter())
        .find(|permanent| permanent.instance_id == id)
        .expect("a battlefield candidate");
    engine.eval_object_relation(
        atom,
        super::super::runtime_object_filter::ObjectFilterView::Permanent(candidate),
    )
}

#[test]
fn only_the_creatures_that_crewed_the_vehicle_this_turn_are_its_crew() {
    // Turtle Van / Getaway Car (CR 702.122b): the activation of the crew
    // ability records the creatures tapped to pay its cost; a creature that
    // did not crew, or crewed another turn, is not one of them. The printed
    // `Crew 1` is a keyword the card compiler expands, so the real card is
    // proven through that compilation.
    compiled(
        "Getaway Car",
        "Artifact \u{2014} Vehicle",
        "Haste\nWhenever this Vehicle attacks or blocks, return up to one target creature that crewed it this turn to its owner's hand.\nCrew 1",
    );
    let vehicle = compiled("Test Van", "Artifact \u{2014} Vehicle", "Crew 2");
    let [rule] = vehicle.rules.as_slice() else {
        panic!("one rule: {:#?}", vehicle.rules);
    };
    assert_eq!(rule["keywordProvenance"]["keyword"], "crew");
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].battlefield = vec![
        test_instance("van", vehicle, "player-0"),
        creature("ogre", "2", "player-0"),
        creature("bear", "2", "player-0"),
        creature("elf", "1", "player-0"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let mut action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("van")
        })
        .expect("the crew ability is offered");
    action
        .decisions
        .insert("activationCostTapPower0".to_string(), json!(["ogre"]));
    engine
        .apply_priority_action(&action, &mut RandomAi::seeded(19))
        .expect("the ogre crews the van");
    let activation = engine
        .state
        .events
        .iter()
        .rev()
        .find(|event| event.kind == "activatedAbilityPutOnStack")
        .expect("the activation is recorded");
    assert_eq!(activation.detail["keywordCostTapped"]["keyword"], "crew");
    assert_eq!(
        activation.detail["keywordCostTapped"]["permanents"][0]["id"],
        "ogre"
    );

    let van = engine.state.players[0].battlefield[0].clone();
    let source = stack_object(van, "player-0", Some("triggeredAbility"));
    let unprepared = json!({ "kind": "crewedAnchorThisTurn", "object": { "kind": "self" } });
    assert!(super::super::object_relation_eval::relation_atom_supported(
        &unprepared
    ));
    let crewed_it = engine
        .prepare_object_relation(&unprepared, &source, &BTreeMap::new(), &BTreeMap::new())
        .expect("the source anchor is read");
    assert!(relation_holds(&engine, &crewed_it, "ogre"));
    assert!(!relation_holds(&engine, &crewed_it, "bear"), "did not crew");
    assert!(!relation_holds(&engine, &crewed_it, "elf"), "did not crew");
    // Crewing is not saddling (CR 702.171c), and an unprepared atom has no
    // anchor.
    let saddled_it = engine
        .prepare_object_relation(
            &json!({ "kind": "saddledAnchorThisTurn", "object": { "kind": "self" } }),
            &source,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
        .expect("the source anchor is read");
    assert!(!relation_holds(&engine, &saddled_it, "ogre"));
    assert!(!relation_holds(&engine, &unprepared, "ogre"));
    // Last turn's crew is not this turn's.
    engine.state.turn_number += 1;
    assert!(!relation_holds(&engine, &crewed_it, "ogre"));
}

#[test]
fn a_stack_object_targets_only_or_a_single_object() {
    // Torchling: `target spell that targets only this creature` (CR 115.1);
    // the anchor is bound from the source before candidates are read.
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        creature("torchling", "3", "player-0"),
        creature("bear", "2", "player-0"),
    ];
    let torchling = engine.state.players[0].battlefield[0].clone();
    let mut candidates = json!({
        "kind": "stackItems",
        "where": {
            "kind": "and",
            "operands": [
                { "kind": "isSpell" },
                {
                    "kind": "targets",
                    "only": true,
                    "permanents": {
                        "where": { "kind": "isAnchor", "object": { "kind": "self" } },
                    },
                },
            ],
        },
    });
    assert!(
        super::super::object_predicate::stack_item_candidate_filter_supported(&candidates["where"])
    );
    engine
        .bind_source_relations(&mut candidates, &torchling)
        .expect("the source anchor binds");
    let only_this = &candidates["where"];
    let at_torchling = spell_targeting("shock", &[permanent_target("torchling")]);
    let at_both = spell_targeting(
        "arc",
        &[permanent_target("torchling"), permanent_target("bear")],
    );
    let at_bear = spell_targeting("grow", &[permanent_target("bear")]);
    let untargeted = spell_targeting("wrath", &[]);
    assert!(engine.stack_item_candidate_matches(&at_torchling, only_this, "player-0"));
    assert!(!engine.stack_item_candidate_matches(&at_both, only_this, "player-0"));
    assert!(!engine.stack_item_candidate_matches(&at_bear, only_this, "player-0"));
    assert!(!engine.stack_item_candidate_matches(&untargeted, only_this, "player-0"));

    // `targets only a single creature or player`: one distinct target,
    // however many target words chose it.
    let single = json!({
        "kind": "targets",
        "only": true,
        "single": true,
        "players": "anyPlayer",
        "permanents": { "where": { "kind": "cardTypeContains", "value": "Creature" } },
    });
    assert!(super::super::object_predicate_eval::targets_atom_supported(
        &single
    ));
    let at_player = spell_targeting(
        "blast",
        &[TargetRef::Player {
            player_id: "player-1".to_string(),
        }],
    );
    let twice_at_bear = spell_targeting(
        "split",
        &[permanent_target("bear"), permanent_target("bear")],
    );
    assert!(engine.stack_item_candidate_matches(&at_bear, &single, "player-0"));
    assert!(engine.stack_item_candidate_matches(&at_player, &single, "player-0"));
    assert!(engine.stack_item_candidate_matches(&twice_at_bear, &single, "player-0"));
    assert!(!engine.stack_item_candidate_matches(&at_both, &single, "player-0"));
    assert!(!engine.stack_item_candidate_matches(&untargeted, &single, "player-0"));
}

#[test]
fn an_ability_source_is_read_through_its_last_known_information() {
    // Rust: `activated ability from an artifact source` (CR 113.7a). The
    // parsed counter declares a stack-item source filter; a source that left
    // the battlefield after activation is still read as an artifact.
    let rust = parsed_rules(
        "Rust",
        "Instant",
        "Counter target activated ability from an artifact source. (Mana abilities can't be targeted.)",
    );
    let declared = rust
        .iter()
        .find_map(|rule| candidates_of_kind(rule, "stackItems"))
        .expect("a declared stack-item target");
    assert!(
        declared.to_string().contains("sourceMatches"),
        "{declared:#}"
    );
    assert!(
        super::super::object_predicate::stack_item_candidate_filter_supported(&declared["where"])
    );
    let filter = &declared["where"];

    let mut engine = test_engine(2);
    engine.state.players[1].battlefield = vec![
        test_instance("relic", test_definition("relic", "Artifact"), "player-1"),
        creature("shaman", "1", "player-1"),
    ];
    let relic = engine.state.players[1].battlefield[0].clone();
    let shaman = engine.state.players[1].battlefield[1].clone();
    let relic_ability = stack_object(relic.clone(), "player-1", Some("activatedAbility"));
    let shaman_ability = stack_object(shaman, "player-1", Some("activatedAbility"));
    let relic_trigger = stack_object(relic, "player-1", Some("triggeredAbility"));
    assert!(engine.stack_item_candidate_matches(&relic_ability, filter, "player-0"));
    assert!(!engine.stack_item_candidate_matches(&shaman_ability, filter, "player-0"));
    assert!(!engine.stack_item_candidate_matches(&relic_trigger, filter, "player-0"));

    // The relic is sacrificed while its ability waits on the stack.
    let departed = engine.state.players[1].battlefield.remove(0);
    engine.state.players[1].graveyard.push(departed);
    assert!(engine.stack_item_candidate_matches(&relic_ability, filter, "player-0"));
}

#[test]
fn a_stack_object_controller_is_read_relative_to_the_choosing_player() {
    // Nimble Obstructionist: `activated or triggered ability you don't
    // control`; `you` is the player choosing the target (CR 109.4).
    let mut engine = test_engine(3);
    engine.state.players[1].battlefield = vec![creature("shaman", "1", "player-1")];
    let shaman = engine.state.players[1].battlefield[0].clone();
    let theirs = stack_object(shaman.clone(), "player-1", Some("triggeredAbility"));
    let not_yours = json!({
        "kind": "and",
        "operands": [
            {
                "kind": "or",
                "operands": [
                    { "kind": "isActivatedAbility" },
                    { "kind": "isTriggeredAbility" },
                ],
            },
            { "kind": "controlledBy", "controller": "notAbilityController" },
        ],
    });
    let yours = json!({ "kind": "controlledBy", "controller": "abilityController" });
    assert!(super::super::object_predicate::stack_item_candidate_filter_supported(&not_yours));
    assert!(
        !super::super::object_predicate::stack_item_candidate_filter_supported(
            &json!({ "kind": "controlledBy", "controller": "unsupported" })
        )
    );
    assert!(engine.stack_item_candidate_matches(&theirs, &not_yours, "player-0"));
    assert!(engine.stack_item_candidate_matches(&theirs, &not_yours, "player-2"));
    assert!(!engine.stack_item_candidate_matches(&theirs, &not_yours, "player-1"));
    assert!(engine.stack_item_candidate_matches(&theirs, &yours, "player-1"));
    assert!(!engine.stack_item_candidate_matches(&theirs, &yours, "player-0"));
    // A spell is neither an activated nor a triggered ability.
    let spell = stack_object(shaman, "player-1", None);
    assert!(!engine.stack_item_candidate_matches(&spell, &not_yours, "player-0"));
}
