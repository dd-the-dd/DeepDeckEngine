//! Created triggers over a followed object (CR 603.7c, 400.7): `Whenever
//! that creature deals combat damage to a player this turn`, `Whenever that
//! creature is dealt damage this turn`. The event is the printed
//! source-subject event; the created trigger observes it through the object
//! it captured, only while that object is the same object, and its source
//! stays the source of the ability that created it (CR 603.7d).
use super::*;
use crate::engine::source_damage_observation::DamageRecipientRef;

fn creature(id: &str, owner: &str) -> CardInstance {
    test_instance(id, test_definition(id, "Creature"), owner)
}

fn parsed_rule(name: &str, type_line: &str, text: &str) -> Value {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(
        parsed.status, "canonical",
        "{name}: {:#?}",
        parsed.abilities
    );
    let rule = parsed.abilities[0].rule.clone().expect("a canonical rule");
    assert!(rule_is_executable(&rule), "{name}: {rule:#}");
    rule
}

/// The created trigger's install action and the declared target it follows.
fn followed_install(rule: &Value) -> (Value, String) {
    let install = rule["effects"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|effect| value_kind(effect) == Some("installCreatedTrigger"))
        .cloned()
        .unwrap_or_else(|| panic!("a created trigger: {rule:#}"));
    let followed = install["followedObject"]
        .as_str()
        .unwrap_or_else(|| panic!("a followed object: {install:#}"));
    let target = install["captureReferences"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|capture| capture["binding"].as_str() == Some(followed))
        .and_then(|capture| capture["reference"]["id"].as_str())
        .unwrap_or_else(|| panic!("the followed target is captured: {install:#}"))
        .to_string();
    (install, target)
}

/// Runs the install action alone, with `followed` as its declared target.
fn install_followed(engine: &mut GameEngine, rule: &Value, followed: &str) {
    let (install, target) = followed_install(rule);
    let stack = StackObject {
        id: "stack:followed-object".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "followed-object-source",
            test_definition("followed-object-source", "Instant"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            target,
            TargetRef::Permanent {
                instance_id: followed.to_string(),
            },
        )]),
    };
    execute_effects_at_resolution_start(
        engine,
        &json!([install]),
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut RandomAi::seeded(7),
    )
    .expect("the creating effect resolves");
    assert!(engine.state.stack.is_empty());
}

fn two_allies() -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        creature("followed-ally", "player-0"),
        creature("other-ally", "player-0"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

fn combat_damage_to_opponent(engine: &mut GameEngine, source: &str, amount: i32) {
    engine.enqueue_source_damage_observers(
        source,
        Some("player-0"),
        DamageRecipientRef::Player("player-1"),
        amount,
        true,
    );
}

fn created_triggers(engine: &GameEngine) -> usize {
    engine
        .state
        .rule_modifiers
        .iter()
        .filter(|modifier| value_kind(modifier) == Some("effectCreatedTrigger"))
        .count()
}

fn hunters_insight() -> Value {
    parsed_rule(
        "Hunter's Insight",
        "Instant",
        "Choose target creature you control. Whenever that creature deals combat damage to a player or planeswalker this turn, draw that many cards.",
    )
}

/// Hunter's Insight: only the followed creature's combat damage triggers,
/// each time this turn, and draws as many cards as that damage.
#[test]
fn hunters_insight_draws_the_followed_creatures_combat_damage() {
    let rule = hunters_insight();
    let mut engine = two_allies();
    install_followed(&mut engine, &rule, "followed-ally");

    combat_damage_to_opponent(&mut engine, "other-ally", 2);
    assert!(
        engine.state.stack.is_empty(),
        "another creature's damage is not the followed creature's"
    );

    for _ in 0..2 {
        let hand = engine.state.players[0].hand.len();
        combat_damage_to_opponent(&mut engine, "followed-ally", 2);
        assert_eq!(
            engine.state.stack.len(),
            1,
            "the followed creature's damage"
        );
        engine
            .resolve_top_stack(&mut RandomAi::seeded(7))
            .expect("the created trigger resolves");
        assert_eq!(
            engine.state.players[0].hand.len(),
            hand + 2,
            "draws that many"
        );
    }

    engine.state.turn_number += 1;
    combat_damage_to_opponent(&mut engine, "followed-ally", 1);
    assert!(
        engine.state.stack.is_empty(),
        "the trigger ended with its turn"
    );
}

/// A followed object that left and returned is a new object (CR 400.7):
/// the created trigger no longer triggers and leaves.
#[test]
fn a_followed_object_that_became_a_new_object_ends_the_trigger() {
    let rule = hunters_insight();
    let mut engine = two_allies();
    install_followed(&mut engine, &rule, "followed-ally");
    assert_eq!(created_triggers(&engine), 1);

    let (player, index) = engine
        .permanent_position("followed-ally")
        .expect("the followed creature is on the battlefield");
    let mut returned = engine.state.players[player].battlefield.remove(index);
    GameEngine::clear_tracked_zone_identity(&mut returned);
    engine.state.players[player].battlefield.push(returned);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("the returned object gets a new incarnation");

    combat_damage_to_opponent(&mut engine, "followed-ally", 3);
    assert!(
        engine.state.stack.is_empty(),
        "the new object is not followed"
    );
    assert_eq!(created_triggers(&engine), 0, "the trigger lapsed");
}

/// Unseen combination: the passive damage event of a followed object with
/// another action (`is dealt damage`, `gain that much life`).
#[test]
fn a_followed_object_dealt_damage_gains_that_much_life() {
    let rule = parsed_rule(
        "Test Shared Wound",
        "Instant",
        "Choose target creature. Whenever that creature is dealt damage this turn, you gain that much life.",
    );
    let mut engine = two_allies();
    install_followed(&mut engine, &rule, "followed-ally");
    let life = engine.state.players[0].life;

    engine
        .deal_damage_amount_with_kind_and_origin(
            TargetRef::Permanent {
                instance_id: "other-ally".to_string(),
            },
            1,
            "followed-object-source",
            false,
            QuantityOrigin::Effect,
            None,
        )
        .expect("damage resolves");
    assert!(
        engine.state.stack.is_empty(),
        "another creature was dealt it"
    );

    engine
        .deal_damage_amount_with_kind_and_origin(
            TargetRef::Permanent {
                instance_id: "followed-ally".to_string(),
            },
            1,
            "followed-object-source",
            false,
            QuantityOrigin::Effect,
            None,
        )
        .expect("damage resolves");
    assert_eq!(
        engine.state.stack.len(),
        1,
        "the followed creature was dealt it"
    );
    engine
        .resolve_top_stack(&mut RandomAi::seeded(7))
        .expect("the created trigger resolves");
    assert_eq!(engine.state.players[0].life, life + 1);
}

/// The followed object must be one captured object, and a trigger with no
/// stated duration lasts only while it follows an object or until it
/// triggers once (CR 603.7c).
#[test]
fn followed_object_lifetimes_are_validated() {
    let install = |duration: Value, one_shot: bool, followed: Option<&str>| {
        let mut install = json!({
            "kind": "installCreatedTrigger",
            "controller": { "kind": "controllerOf", "object": { "kind": "self" } },
            "event": { "kind": "permanentBecameBlocked", "object": { "kind": "self" } },
            "oneShot": one_shot,
            "duration": duration,
            "effects": [{
                "kind": "drawCards",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "count": { "kind": "integer", "value": 1 },
            }],
            "captureReferences": [{
                "binding": "delayedCapture0_0",
                "reference": { "kind": "chosenTarget", "id": "followed" },
            }],
        });
        if let Some(followed) = followed {
            install["followedObject"] = json!(followed);
        }
        effect_supported(&install)
    };
    let while_followed = json!({ "kind": "whileFollowedObject" });
    let until_triggered = json!({ "kind": "untilTriggered" });
    assert!(install(
        while_followed.clone(),
        false,
        Some("delayedCapture0_0")
    ));
    assert!(install(until_triggered.clone(), true, None));
    // No followed object to last while.
    assert!(!install(while_followed, false, None));
    // A repeating trigger can't wait for its one occurrence.
    assert!(!install(until_triggered, false, None));
    // The followed object names no capture.
    assert!(!install(
        json!({ "kind": "untilEndOfCurrentTurn" }),
        false,
        Some("delayedCapture9_9"),
    ));
}

/// `Until your next upkeep,` (CR 503.1): the created rule still applies in
/// the untap step of its controller's next turn and ends as that upkeep
/// begins.
#[test]
fn an_until_next_upkeep_lifetime_ends_as_that_upkeep_begins() {
    let rule = parsed_rule(
        "Test Upkeep Watch",
        "Instant",
        "Tap target creature. Until your next upkeep, whenever that creature attacks, draw a card.",
    );
    let (install, _) = followed_install(&rule);
    assert_eq!(
        install["duration"]["kind"], "untilNextUpkeep",
        "{install:#}"
    );
    let mut engine = two_allies();
    install_followed(&mut engine, &rule, "followed-ally");
    let modifier = engine
        .state
        .rule_modifiers
        .iter()
        .find(|modifier| value_kind(modifier) == Some("effectCreatedTrigger"))
        .cloned()
        .expect("the created trigger");
    let next_turn = engine
        .next_turn_number_for_player("player-0")
        .expect("player-0 takes another turn");
    assert_eq!(modifier["endsAtUpkeepOfTurn"], json!(next_turn));

    engine.state.turn_number = next_turn - 1;
    assert!(engine.created_rule_active(&modifier), "the turns before");
    engine.state.turn_number = next_turn;
    engine.state.step = GameStep::Untap;
    assert!(
        engine.created_rule_active(&modifier),
        "that turn's untap step"
    );
    engine.state.step = GameStep::Upkeep;
    assert!(!engine.created_rule_active(&modifier), "that upkeep");
}

/// Barreling Attack: `When that creature becomes blocked this turn, it gets
/// +1/+1 until end of turn for each creature blocking it.` The relation
/// anchor `blocking it` names the declared target, which the created
/// trigger captures with the followed object (CR 603.7c): when it resolves
/// it counts the creatures blocking that creature, here two.
#[test]
fn barreling_attack_counts_the_creatures_blocking_the_followed_creature() {
    let rule = parsed_rule(
        "Barreling Attack",
        "Instant",
        "Target creature gains trample until end of turn. When that creature becomes blocked this turn, it gets +1/+1 until end of turn for each creature blocking it.",
    );
    let (install, _) = followed_install(&rule);
    // The trigger's actions read only captured objects, never the creating
    // spell's target slot, which is gone once that spell resolved.
    assert!(
        !install["effects"].to_string().contains("chosenTarget"),
        "{install:#}"
    );
    let mut engine = two_allies();
    engine.state.players[1].battlefield = vec![
        creature("wall-a", "player-1"),
        creature("wall-b", "player-1"),
        creature("idle", "player-1"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    install_followed(&mut engine, &rule, "followed-ally");
    engine.state.combat.attackers = ["followed-ally", "other-ally"]
        .into_iter()
        .map(|attacker| DeclaredAttacker {
            attacker_id: attacker.to_string(),
            defender: TargetRef::Player {
                player_id: "player-1".to_string(),
            },
            defending_player_id: "player-1".to_string(),
        })
        .collect();
    engine.state.combat.blockers = vec![
        DeclaredBlocker {
            attacker_id: "followed-ally".to_string(),
            blocker_id: "wall-a".to_string(),
        },
        DeclaredBlocker {
            attacker_id: "other-ally".to_string(),
            blocker_id: "idle".to_string(),
        },
    ];
    let other = engine.block_record("other-ally", "idle", "player-1");
    engine
        .publish_block_observer_triggers(&other)
        .expect("the other block publishes");
    assert!(
        engine.state.stack.is_empty(),
        "another creature becoming blocked is not the followed creature's"
    );
    let record = engine.block_record("followed-ally", "wall-a", "player-1");
    engine
        .publish_block_observer_triggers(&record)
        .expect("the block publishes");
    assert_eq!(
        engine.state.stack.len(),
        1,
        "the followed creature is blocked"
    );
    // The second block of the same attacker: it became blocked once (CR
    // 509.1h), and the trigger counts every blocker as it resolves.
    engine.state.combat.blockers.push(DeclaredBlocker {
        attacker_id: "followed-ally".to_string(),
        blocker_id: "wall-b".to_string(),
    });
    let second = engine.block_record("followed-ally", "wall-b", "player-1");
    engine
        .publish_block_observer_triggers(&second)
        .expect("the second block publishes");
    assert_eq!(engine.state.stack.len(), 1, "it became blocked once");
    engine
        .resolve_top_stack(&mut RandomAi::seeded(7))
        .expect("the created trigger resolves");
    let (player, index) = engine
        .permanent_position("followed-ally")
        .expect("the followed creature stays");
    let followed = &engine.state.players[player].battlefield[index];
    assert_eq!(engine.current_power(followed), 4, "2 printed + 2 blockers");
    assert_eq!(engine.current_toughness(followed), 4);
}
