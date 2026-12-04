//! Runtime proofs of the antecedent registry's batch-17 producers. A batch
//! attack event records the attackers it matched as one object set
//! (`Whenever one or more creatures attack, ... those creatures`, CR 508.1,
//! 603.2c), which the lowered `decisionResult` of the registry's reserved
//! decision reads back; and the any-target union anaphor (`that permanent
//! or player`, CR 115.4) reads the declared slot itself, so a player chosen
//! for it is the recipient. The parser side is pinned by the parser fixture
//! `antecedent-registry-batch17.json`.
use super::*;

fn stack_source(card: CardInstance, controller: &str) -> StackObject {
    StackObject {
        id: format!("stack:{}", card.instance_id),
        controller: controller.to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn put(engine: &mut GameEngine, player: usize, id: &str, type_line: &str) -> CardInstance {
    let card = test_instance(
        id,
        test_definition(id, type_line),
        &format!("player-{player}"),
    );
    engine.state.players[player].battlefield.push(card.clone());
    card
}

#[test]
fn an_attack_batch_records_exactly_the_attackers_its_pattern_matched() {
    let mut engine = test_engine(2);
    let source = put(
        &mut engine,
        0,
        "gideon",
        "Legendary Planeswalker \u{2014} Gideon",
    );
    put(&mut engine, 0, "insect-a", "Creature \u{2014} Insect");
    put(&mut engine, 0, "bear", "Creature \u{2014} Bear");
    put(&mut engine, 0, "insect-b", "Creature \u{2014} Insect");
    put(&mut engine, 1, "their-insect", "Creature \u{2014} Insect");
    let rule = json!({"kind":"triggeredAbility",
        "event":{"kind":"controlledCreaturesAttacked",
            "player":{"kind":"controllerOf","object":{"kind":"self"}},
            "where":{"kind":"subtypeContains","value":"Insect"}},
        "effects":[]});
    let attackers = ["insect-a", "bear", "insect-b", "their-insect"].map(str::to_string);
    let mut decisions = BTreeMap::new();
    engine.bind_attack_batch_count(&rule, &source, &attackers, &mut decisions);
    assert_eq!(decisions["eventObjectCount"], json!(2));
    // The set is the matched attackers in declaration order: neither the
    // controller's non-Insect nor another player's Insect joins it.
    assert_eq!(
        decisions[super::super::references::EVENT_OBJECT_SET_DECISION],
        json!(["insect-a", "insect-b"])
    );

    // `those creatures` of the body reads the recorded set back.
    let mut trigger = stack_source(source, "player-0");
    trigger.decisions = decisions;
    let set = engine
        .resolve_runtime_object_ids_checked(
            &json!({"kind":"decisionResult","decisionId":"triggeringPermanentIds"}),
            &trigger,
            &BTreeMap::new(),
            &trigger.decisions,
        )
        .expect("the recorded batch is a complete object set");
    assert_eq!(set, vec!["insect-a".to_string(), "insect-b".to_string()]);
}

#[test]
fn a_batch_trigger_without_a_recorded_set_is_an_explicit_failure() {
    // A trigger that recorded no batch (a created trigger, another event)
    // never resolves `those creatures` to an empty set.
    let mut engine = test_engine(2);
    let source = put(&mut engine, 0, "field", "Enchantment");
    let trigger = stack_source(source, "player-0");
    assert!(
        engine
            .resolve_runtime_object_ids_checked(
                &json!({"kind":"decisionResult","decisionId":"triggeringPermanentIds"}),
                &trigger,
                &BTreeMap::new(),
                &trigger.decisions,
            )
            .is_err()
    );
}

#[test]
fn the_any_target_union_anaphor_resolves_to_the_declared_player() {
    // Riddle of Lightning: `Choose any target. ... deals damage ... to that
    // permanent or player.` The anaphor lowers to the declared slot; the
    // player chosen for it is the recipient (CR 115.4, 120.1).
    let engine = test_engine(2);
    let riddle = test_instance("riddle", test_definition("riddle", "Instant"), "player-0");
    let mut spell = stack_source(riddle, "player-0");
    spell.ability_kind = Some("spellAbility".to_string());
    spell.targets.insert(
        "target-0".to_string(),
        TargetRef::Player {
            player_id: "player-1".to_string(),
        },
    );
    assert_eq!(
        engine.resolve_target(
            &json!({"kind":"chosenTarget","id":"target-0"}),
            &spell,
            &BTreeMap::new(),
        ),
        Some(TargetRef::Player {
            player_id: "player-1".to_string(),
        })
    );
}
