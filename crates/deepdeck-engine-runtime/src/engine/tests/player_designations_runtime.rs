//! Runtime proof of the player-state primitives the clause layer lowers:
//! the Ring's temptation (CR 701.54), the monarch (CR 724), skipped turn
//! parts (CR 500.11), resolved player prohibitions (CR 101.2, 611.2a),
//! phasing out (CR 702.26) and the `assigns no combat damage` marker
//! (CR 510.1).
use super::*;

fn controller_stack_object(card: &CardInstance, controller: &str) -> StackObject {
    StackObject {
        id: "stack:player-designation".to_string(),
        controller: controller.to_string(),
        card: card.clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn run(engine: &mut GameEngine, effect: &Value, stack_object: &StackObject) {
    assert!(effect_supported(effect), "{effect}");
    engine
        .execute_effect(
            effect,
            None,
            stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the primitive resolves");
}

#[test]
fn each_ring_temptation_chooses_a_bearer_and_raises_the_ring_level() {
    let bearer = test_instance(
        "ring-bearer",
        test_definition("ring-bearer", "Creature - Halfling"),
        "player-0",
    );
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![bearer.clone()];
    let stack_object = controller_stack_object(&bearer, "player-0");
    let temptation = json!({ "kind": "temptWithRing", "player": { "kind": "controllerOf", "object": { "kind": "self" } } });
    run(&mut engine, &temptation, &stack_object);
    assert_eq!(
        engine.ring_bearer_level(&engine.state.players[0].battlefield[0]),
        1
    );
    run(&mut engine, &temptation, &stack_object);
    assert_eq!(
        engine.ring_bearer_level(&engine.state.players[0].battlefield[0]),
        2
    );
    assert_eq!(
        engine
            .state
            .events
            .iter()
            .filter(|event| event.kind == "ringTempted")
            .count(),
        2
    );
    // Without a creature the Ring still tempts: the level rises, no bearer.
    let mut empty = test_engine(2);
    run(&mut empty, &temptation, &stack_object);
    assert!(empty.state.rule_modifiers.iter().any(|modifier| {
        value_kind(modifier) == Some("ringEmblem")
            && modifier["level"].as_i64() == Some(1)
            && modifier["bearerId"].is_null()
    }));
}

#[test]
fn becoming_the_monarch_moves_the_designation() {
    let source = test_instance(
        "monarch-source",
        test_definition("monarch-source", "Creature - Human"),
        "player-0",
    );
    let mut engine = test_engine(2);
    let become_monarch = json!({ "kind": "becomeMonarch", "player": { "kind": "controllerOf", "object": { "kind": "self" } } });
    run(
        &mut engine,
        &become_monarch,
        &controller_stack_object(&source, "player-0"),
    );
    run(
        &mut engine,
        &become_monarch,
        &controller_stack_object(&source, "player-1"),
    );
    let monarchs = engine
        .state
        .rule_modifiers
        .iter()
        .filter(|modifier| value_kind(modifier) == Some("monarch"))
        .filter_map(|modifier| modifier["playerId"].as_str())
        .collect::<Vec<_>>();
    assert_eq!(monarchs, ["player-1"]);
}

#[test]
fn a_skipped_turn_passes_to_the_next_player_once() {
    let source = test_instance(
        "skip-source",
        test_definition("skip-source", "Creature - Human"),
        "player-0",
    );
    let mut engine = test_engine(3);
    engine.state.active_player = 0;
    run(
        &mut engine,
        &json!({
            "kind": "skipTurnPart",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "part": "turn",
            "count": 1,
            "thisTurn": false,
        }),
        &controller_stack_object(&source, "player-1"),
    );
    engine
        .pass_to_next_turn(&mut EmeritusDecisionProvider)
        .unwrap();
    assert_eq!(engine.state.active_player, 2);
    // The skip is consumed: player 1 takes their following turn.
    engine
        .pass_to_next_turn(&mut EmeritusDecisionProvider)
        .unwrap();
    assert_eq!(engine.state.active_player, 0);
    engine
        .pass_to_next_turn(&mut EmeritusDecisionProvider)
        .unwrap();
    assert_eq!(engine.state.active_player, 1);
}

#[test]
fn skipped_steps_and_phases_are_consumed_in_order() {
    let mut engine = test_engine(2);
    engine.schedule_skipped_turn_part("player-0", "combatPhase", 1, true);
    engine.schedule_skipped_turn_part("player-0", "untapStep", 2, false);
    assert!(!engine.consume_skipped_turn_part("player-1", "untapStep"));
    assert!(engine.consume_skipped_turn_part("player-0", "untapStep"));
    assert!(engine.consume_skipped_turn_part("player-0", "untapStep"));
    assert!(!engine.consume_skipped_turn_part("player-0", "untapStep"));
    // A `this turn` skip expires with its turn.
    engine.state.turn_number += 1;
    assert!(!engine.consume_skipped_turn_part("player-0", "combatPhase"));
    // A turn skip never carries `this turn`.
    assert!(!effect_supported(&json!({
        "kind": "skipTurnPart",
        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
        "part": "turn",
        "count": 1,
        "thisTurn": true,
    })));
}

#[test]
fn every_combat_phase_of_the_next_turn_is_skipped_once() {
    let mut engine = test_engine(2);
    engine.state.turn_number = 3;
    engine.state.active_player = 1;
    engine.schedule_skipped_turn_part("player-1", "allCombatPhasesOfNextTurn", 1, false);
    // Scheduled during the player's own turn: that turn keeps its combats.
    assert!(!engine.skip_combat_phase_if_scheduled());
    // Another player's turn is not the skipped turn.
    engine.state.turn_number = 4;
    engine.state.active_player = 0;
    assert!(!engine.skip_combat_phase_if_scheduled());
    // The player's next turn loses every combat phase (CR 506.1).
    engine.state.turn_number = 5;
    engine.state.active_player = 1;
    assert!(engine.skip_combat_phase_if_scheduled());
    assert!(engine.skip_combat_phase_if_scheduled());
    // The skip expires with that turn.
    engine.state.turn_number = 7;
    assert!(!engine.skip_combat_phase_if_scheduled());
    assert!(effect_supported(&json!({
        "kind": "skipTurnPart",
        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
        "part": "allCombatPhasesOfNextTurn",
        "count": 1,
        "thisTurn": false,
    })));
}

#[test]
fn a_cast_prohibition_binds_the_acting_player_for_the_turn() {
    let source = test_instance(
        "chant-source",
        test_definition("chant-source", "Instant"),
        "player-0",
    );
    let mut engine = test_engine(2);
    run(
        &mut engine,
        &json!({
            "kind": "restrictPlayerActions",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "castSpells": true,
            "activateAbilities": false,
            "duration": { "kind": "untilEndOfCurrentTurn" },
        }),
        // The performer runs the primitive as its own instruction.
        &controller_stack_object(&source, "player-1"),
    );
    assert!(engine.spell_casting_prohibited("player-1"));
    assert!(!engine.spell_casting_prohibited("player-0"));
    assert!(!engine.player_activations_prohibited("player-1"));
}

#[test]
fn a_rest_of_game_action_prohibition_binds_only_the_resolved_player() {
    // Stigma Lasher, Turf Wound: the shared `gainLife` / `playLand` action
    // names read by `player_action_prohibited` (CR 119.8, 305.1, 611.2a).
    let source = test_instance(
        "lasher-source",
        test_definition("lasher-source", "Creature - Elemental Shaman"),
        "player-0",
    );
    let mut engine = test_engine(2);
    run(
        &mut engine,
        &json!({
            "kind": "restrictPlayerActions",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "castSpells": false,
            "activateAbilities": false,
            "actions": ["gainLife", "playLand"],
            "duration": { "kind": "restOfGame" },
        }),
        &controller_stack_object(&source, "player-1"),
    );
    assert!(engine.player_action_prohibited("player-1", "gainLife"));
    assert!(engine.player_action_prohibited("player-1", "playLand"));
    assert!(!engine.player_action_prohibited("player-0", "gainLife"));
    assert!(!engine.spell_casting_prohibited("player-1"));
    // No turn boundary ends it.
    engine.state.turn_number += 6;
    assert!(engine.player_action_prohibited("player-1", "gainLife"));
    // An action name outside the shared vocabulary is refused.
    assert!(!effect_supported(&json!({
        "kind": "restrictPlayerActions",
        "player": { "kind": "abilityController" },
        "castSpells": false,
        "activateAbilities": false,
        "actions": ["drawCard"],
        "duration": { "kind": "untilEndOfCurrentTurn" },
    })));
}

#[test]
fn a_filtered_cast_prohibition_reads_the_card_and_ends_with_the_turn() {
    // Cease-Fire: `target player can't cast creature spells this turn`.
    let source = test_instance(
        "cease-fire-source",
        test_definition("cease-fire-source", "Instant"),
        "player-0",
    );
    let mut engine = test_engine(2);
    run(
        &mut engine,
        &json!({
            "kind": "restrictPlayerActions",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "castSpells": false,
            "activateAbilities": false,
            "castSpellsWhere": { "kind": "cardTypeContains", "value": "Creature" },
            "duration": { "kind": "untilEndOfCurrentTurn" },
        }),
        &controller_stack_object(&source, "player-1"),
    );
    let creature = test_definition("bear", "Creature - Bear");
    let sorcery = test_definition("ponder", "Sorcery");
    assert!(engine.card_casting_prohibited("player-1", &creature));
    assert!(!engine.card_casting_prohibited("player-1", &sorcery));
    assert!(!engine.card_casting_prohibited("player-0", &creature));
    assert!(!engine.spell_casting_prohibited("player-1"));
    engine.state.turn_number += 1;
    assert!(!engine.card_casting_prohibited("player-1", &creature));
}

#[test]
fn a_phased_out_permanent_phases_in_at_its_controllers_untap() {
    let creature = test_instance(
        "phasing-creature",
        test_definition("phasing-creature", "Creature - Djinn"),
        "player-0",
    );
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![creature.clone()];
    run(
        &mut engine,
        &json!({ "kind": "phaseOutPermanent", "permanent": { "kind": "self" } }),
        &controller_stack_object(&creature, "player-0"),
    );
    let phased = |engine: &GameEngine| {
        engine.state.players[0].battlefield[0]
            .flags
            .get("phasedOut")
            .copied()
            .unwrap_or(false)
    };
    assert!(phased(&engine));
    engine.state.active_player = 0;
    engine
        .start_turn(&mut EmeritusDecisionProvider)
        .expect("the untap step resolves");
    assert!(!phased(&engine));
}

#[test]
fn a_skipped_untap_step_keeps_every_permanent_tapped() {
    let mut creature = test_instance(
        "tapped-creature",
        test_definition("tapped-creature", "Creature - Bear"),
        "player-0",
    );
    creature.tapped = true;
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![creature];
    engine.state.active_player = 0;
    engine.schedule_skipped_turn_part("player-0", "untapStep", 1, false);
    engine
        .start_turn(&mut EmeritusDecisionProvider)
        .expect("the skipped untap step resolves");
    assert!(engine.state.players[0].battlefield[0].tapped);
    engine
        .start_turn(&mut EmeritusDecisionProvider)
        .expect("the next untap step resolves");
    assert!(!engine.state.players[0].battlefield[0].tapped);
}

#[test]
fn a_no_combat_damage_marker_stops_combat_damage_assignment() {
    let attacker = test_instance(
        "quiet-attacker",
        test_definition("quiet-attacker", "Creature - Snake"),
        "player-0",
    );
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![attacker.clone()];
    // A temporary grant tracks the permanent's incarnation (CR 400.7), so
    // the fixture permanent is admitted as a game object first.
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let attacker = engine.state.players[0].battlefield[0].clone();
    assert!(engine.deals_combat_damage_in_step(&attacker, CombatDamageStep::All));
    run(
        &mut engine,
        &json!({
            "kind": "grantKeyword",
            "object": { "kind": "self" },
            "keyword": "assignsNoCombatDamage",
            "duration": { "kind": "untilEndOfCurrentTurn" },
        }),
        &controller_stack_object(&attacker, "player-0"),
    );
    let attacker = engine.state.players[0].battlefield[0].clone();
    assert!(!engine.deals_combat_damage_in_step(&attacker, CombatDamageStep::All));
}

#[test]
fn divided_counters_follow_the_announced_division() {
    let first = test_instance(
        "first-creature",
        test_definition("first-creature", "Creature - Elf"),
        "player-0",
    );
    let second = test_instance(
        "second-creature",
        test_definition("second-creature", "Creature - Elf"),
        "player-1",
    );
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![first.clone()];
    engine.state.players[1].battlefield = vec![second.clone()];
    let effect = json!({
        "kind": "putDividedCounters",
        "targetsDecisionId": "targetCreature",
        "divisionDecisionId": "targetCreature:division",
        "counter": "+1/+1",
    });
    assert!(effect_supported(&effect));
    let mut decisions = BTreeMap::from([
        (
            "targetCreature".to_string(),
            json!([
                { "permanent": { "instanceId": "first-creature" } },
                { "permanent": { "instanceId": "second-creature" } },
            ]),
        ),
        ("targetCreature:division".to_string(), json!([2, 1])),
    ]);
    engine
        .execute_effect(
            &effect,
            None,
            &controller_stack_object(&first, "player-0"),
            &mut BTreeMap::new(),
            &mut decisions,
            &mut EmeritusDecisionProvider,
        )
        .expect("the divided counters resolve");
    let counters = |engine: &GameEngine, player: usize| {
        engine.state.players[player].battlefield[0]
            .counters
            .get("+1/+1")
            .copied()
            .unwrap_or(0)
    };
    assert_eq!(counters(&engine, 0), 2);
    assert_eq!(counters(&engine, 1), 1);
}

#[test]
fn a_creature_removed_from_combat_leaves_the_attacks_and_blocks() {
    let attacker = test_instance(
        "removed-attacker",
        test_definition("removed-attacker", "Creature - Bird"),
        "player-0",
    );
    let mut engine = test_engine(2);
    let mut attacking = attacker.clone();
    attacking.flags.insert("attacking".to_string(), true);
    engine.state.players[0].battlefield = vec![attacking];
    engine.state.combat.attackers.push(DeclaredAttacker {
        attacker_id: "removed-attacker".to_string(),
        defender: TargetRef::Player {
            player_id: "player-1".to_string(),
        },
        defending_player_id: "player-1".to_string(),
    });
    run(
        &mut engine,
        &json!({ "kind": "removeFromCombat", "permanent": { "kind": "self" } }),
        &controller_stack_object(&attacker, "player-0"),
    );
    assert!(engine.state.combat.attackers.is_empty());
    assert!(
        !engine.state.players[0].battlefield[0]
            .flags
            .get("attacking")
            .copied()
            .unwrap_or(false)
    );
    let mut attacks = BTreeMap::from([(
        "removed-attacker".to_string(),
        AttackAssignment {
            defender: TargetRef::Player {
                player_id: "player-1".to_string(),
            },
            defending_player_id: "player-1".to_string(),
        },
    )]);
    let mut blocks = BTreeMap::from([(
        "other-attacker".to_string(),
        vec!["removed-attacker".to_string()],
    )]);
    engine.prune_removed_from_combat(&mut attacks, &mut blocks);
    assert!(attacks.is_empty());
    // The attacker it blocked stays blocked, with no blocker left.
    assert_eq!(blocks["other-attacker"], Vec::<String>::new());
}

/// Runtime evaluation of the player and game-state condition atoms the
/// Oracle condition language lowers (`game_state_condition.rs`): the
/// initiative designation (CR 725.1), the Ring-bearer a temptation chose (CR
/// 701.54a), a player's recorded actions this turn (scry, surveil, dice,
/// loyalty activations), the phase of the controller's turn, and an attack
/// tax restricted to some attackers and extended to planeswalkers (CR
/// 508.1d).
mod game_state_conditions {
    use super::*;

    fn controller() -> Value {
        json!({ "kind": "controllerOf", "object": { "kind": "self" } })
    }

    fn engine_with_source() -> GameEngine {
        let mut engine = test_engine(2);
        engine.state.players[0].battlefield.push(test_instance(
            "condition-source",
            test_definition("condition-source", "Legendary Creature - Human Soldier"),
            "player-0",
        ));
        engine
    }

    fn holds_for_source(engine: &GameEngine, condition: &Value) -> bool {
        let source = engine.state.players[0].battlefield[0].clone();
        assert!(condition_supported(condition), "{condition}");
        engine.condition_value_with_source(condition, "player-0", &BTreeMap::new(), Some(&source))
    }

    fn count_this_turn(event: &str, detail: Option<Value>) -> Value {
        let mut count = json!({
            "kind": "countEventsThisTurn",
            "event": event,
            "player": controller(),
            "where": Value::Null,
        });
        if let Some(detail) = detail {
            count["detail"] = detail;
        }
        count
    }

    fn at_least(left: Value, value: i64) -> Value {
        json!({
            "kind": "compare",
            "operator": ">=",
            "left": left,
            "right": { "kind": "integer", "value": value },
        })
    }

    #[test]
    fn the_initiative_atom_reads_the_one_initiative_holder_for_each_player_reference() {
        let mut engine = engine_with_source();
        let you = json!({ "kind": "playerHasInitiative", "player": controller() });
        let an_opponent = json!({
            "kind": "playerQuantifier",
            "quantifier": "some",
            "players": { "kind": "opponentsOf", "player": controller() },
            "condition": { "kind": "playerHasInitiative", "player": { "kind": "quantifiedPlayer" } },
        });
        assert!(
            !holds_for_source(&engine, &you),
            "nobody has the initiative"
        );
        assert!(!holds_for_source(&engine, &an_opponent));

        engine
            .state
            .rule_modifiers
            .push(json!({ "kind": "initiative", "playerId": "player-1" }));
        assert!(!holds_for_source(&engine, &you));
        assert!(holds_for_source(&engine, &an_opponent));

        engine.state.rule_modifiers.clear();
        engine
            .state
            .rule_modifiers
            .push(json!({ "kind": "initiative", "playerId": "player-0" }));
        assert!(holds_for_source(&engine, &you));
        assert!(!holds_for_source(&engine, &an_opponent));
    }

    #[test]
    fn the_ring_bearer_choice_is_the_latest_temptation_record_other_than_the_source() {
        let mut engine = engine_with_source();
        let other_than_source = json!({
            "kind": "ringBearerChosen",
            "player": controller(),
            "excludeObject": { "kind": "self" },
        });
        assert!(
            !holds_for_source(&engine, &other_than_source),
            "the Ring never tempted the player"
        );

        engine.record_event(
            "ringTempted",
            Some("player-0".to_string()),
            Some("condition-source".to_string()),
            json!({ "level": 1 }),
        );
        assert!(
            !holds_for_source(&engine, &other_than_source),
            "the source itself was chosen"
        );

        engine.record_event(
            "ringTempted",
            Some("player-0".to_string()),
            Some("another-creature".to_string()),
            json!({ "level": 2 }),
        );
        assert!(holds_for_source(&engine, &other_than_source));

        // Another player's temptation is not the controller's choice.
        engine.record_event(
            "ringTempted",
            Some("player-1".to_string()),
            Some("condition-source".to_string()),
            json!({ "level": 1 }),
        );
        assert!(holds_for_source(&engine, &other_than_source));

        // A temptation without a creature to choose chose no Ring-bearer.
        engine.record_event(
            "ringTempted",
            Some("player-0".to_string()),
            None,
            json!({ "level": 3 }),
        );
        assert!(!holds_for_source(&engine, &other_than_source));
    }

    #[test]
    fn performed_actions_count_each_recorded_action_and_compose_with_a_designation() {
        let mut engine = engine_with_source();
        let scried_or_surveilled = at_least(
            json!({
                "kind": "add",
                "left": count_this_turn("abilityPerformed", Some(json!({ "abilityId": "scry" }))),
                "right": count_this_turn("abilityPerformed", Some(json!({ "abilityId": "surveil" }))),
            }),
            1,
        );
        // A previously unused combination: `if you've surveilled this turn and
        // you have the initiative`.
        let surveilled_with_initiative = json!({
            "kind": "and",
            "operands": [
                scried_or_surveilled.clone(),
                { "kind": "playerHasInitiative", "player": controller() },
            ],
        });
        assert!(!holds_for_source(&engine, &scried_or_surveilled));

        // An opponent's surveil is not the controller's action.
        engine.record_event(
            "abilityPerformed",
            Some("player-1".to_string()),
            Some("condition-source".to_string()),
            json!({ "abilityId": "surveil", "payload": Value::Null }),
        );
        assert!(!holds_for_source(&engine, &scried_or_surveilled));

        engine.record_event(
            "abilityPerformed",
            Some("player-0".to_string()),
            Some("condition-source".to_string()),
            json!({ "abilityId": "surveil", "payload": Value::Null }),
        );
        assert!(holds_for_source(&engine, &scried_or_surveilled));
        assert!(!holds_for_source(&engine, &surveilled_with_initiative));
        engine
            .state
            .rule_modifiers
            .push(json!({ "kind": "initiative", "playerId": "player-0" }));
        assert!(holds_for_source(&engine, &surveilled_with_initiative));

        // `rolled three or more dice`: one record per die; `rolled a 6`: the
        // die's recorded result.
        let three_dice = at_least(count_this_turn("dieRolled", None), 3);
        let a_six = at_least(
            count_this_turn("dieRolled", Some(json!({ "result": 6 }))),
            1,
        );
        for result in [2, 6] {
            engine.record_event(
                "dieRolled",
                Some("player-0".to_string()),
                Some("condition-source".to_string()),
                json!({ "sides": 6, "natural": result, "result": result }),
            );
        }
        assert!(!holds_for_source(&engine, &three_dice));
        assert!(holds_for_source(&engine, &a_six));
        engine.record_event(
            "dieRolled",
            Some("player-0".to_string()),
            Some("condition-source".to_string()),
            json!({ "sides": 20, "natural": 11, "result": 11 }),
        );
        assert!(holds_for_source(&engine, &three_dice));

        // `activated a loyalty ability this turn`: only a loyalty activation.
        let loyalty = at_least(
            count_this_turn(
                "activatedAbilityPutOnStack",
                Some(json!({ "loyalty": true })),
            ),
            1,
        );
        engine.record_event(
            "activatedAbilityPutOnStack",
            Some("player-0".to_string()),
            Some("condition-source".to_string()),
            json!({ "objectKind": "activatedAbility", "loyalty": false }),
        );
        assert!(!holds_for_source(&engine, &loyalty));
        engine.record_event(
            "activatedAbilityPutOnStack",
            Some("player-0".to_string()),
            Some("condition-source".to_string()),
            json!({ "objectKind": "activatedAbility", "loyalty": true }),
        );
        assert!(holds_for_source(&engine, &loyalty));
    }

    #[test]
    fn the_controller_phase_is_the_controller_turn_composed_with_the_phase_steps() {
        let mut engine = engine_with_source();
        let main_phase = json!({ "kind": "duringControllerMainPhase", "player": controller() });
        let combat_phase = json!({
            "kind": "and",
            "operands": [
                { "kind": "duringControllerTurn", "player": controller() },
                {
                    "kind": "duringSteps",
                    "steps": [
                        "beginningOfCombat",
                        "declareAttackers",
                        "declareBlockers",
                        "combatDamage",
                        "endOfCombat",
                    ],
                },
            ],
        });
        engine.state.active_player = 0;
        engine.state.step = GameStep::PostcombatMain;
        assert!(holds_for_source(&engine, &main_phase));
        assert!(!holds_for_source(&engine, &combat_phase));

        engine.state.step = GameStep::DeclareBlockers;
        assert!(!holds_for_source(&engine, &main_phase));
        assert!(holds_for_source(&engine, &combat_phase));

        // An opponent's combat phase is not the controller's.
        engine.state.active_player = 1;
        assert!(!holds_for_source(&engine, &combat_phase));
    }

    #[test]
    fn an_attack_tax_applies_to_the_named_attackers_and_to_protected_planeswalkers() {
        let mut engine = test_engine(2);
        let mut tax_definition = test_definition("grass-tax", "Enchantment");
        tax_definition.rules = vec![json!({
            "kind": "staticAbility",
            "source": { "kind": "self" },
            "activeWhile": {
                "kind": "inZone",
                "object": { "kind": "self" },
                "zone": { "kind": "battlefield" },
            },
            "modifiers": [{
                "kind": "attackTax",
                "protectedPlayer": { "kind": "abilityController" },
                "protectPlaneswalkers": true,
                "amount": { "kind": "integer", "value": 1 },
                "attackers": {
                    "kind": "not",
                    "operand": { "kind": "colorContains", "value": "black" },
                },
            }],
        })];
        assert!(battlefield_static_modifier_supported(
            &tax_definition.rules[0]["modifiers"][0]
        ));
        engine.state.players[0].battlefield = vec![
            test_instance("grass-tax", tax_definition, "player-0"),
            test_instance(
                "protected-walker",
                test_definition("protected-walker", "Legendary Planeswalker - Test"),
                "player-0",
            ),
        ];
        let mut black_definition = test_definition("black-attacker", "Creature - Zombie");
        black_definition.mana_cost = "{B}".to_string();
        let mut black = test_instance("black-attacker", black_definition, "player-1");
        black.summoning_sick = false;
        let mut white_definition = test_definition("white-attacker", "Creature - Soldier");
        white_definition.mana_cost = "{W}".to_string();
        let mut white = test_instance("white-attacker", white_definition, "player-1");
        white.summoning_sick = false;
        engine.state.players[1].battlefield = vec![black, white];
        engine.state.active_player = 1;

        let attacks = |actions: &[LegalAction], attacker: &str, defender: &TargetRef| {
            actions.iter().any(|action| {
                action.attacker_id.as_deref() == Some(attacker)
                    && action.targets.get("defender") == Some(defender)
            })
        };
        let player = TargetRef::Player {
            player_id: "player-0".to_string(),
        };
        let walker = TargetRef::Permanent {
            instance_id: "protected-walker".to_string(),
        };
        let actions = engine.legal_attacker_actions(&BTreeSet::new());
        // The black attacker is not taxed; the nonblack one cannot pay.
        assert!(attacks(&actions, "black-attacker", &player));
        assert!(attacks(&actions, "black-attacker", &walker));
        assert!(!attacks(&actions, "white-attacker", &player));
        assert!(!attacks(&actions, "white-attacker", &walker));

        engine.state.players[1].mana_pool.push(FloatingMana {
            symbol: "C".to_string(),
            spend_restriction: None,
        });
        let actions = engine.legal_attacker_actions(&BTreeSet::new());
        assert!(attacks(&actions, "white-attacker", &player));
        assert!(attacks(&actions, "white-attacker", &walker));
    }

    #[test]
    fn the_most_life_compares_the_controller_with_the_greatest_other_player() {
        let mut engine = test_engine(3);
        engine.state.players[0].battlefield.push(test_instance(
            "condition-source",
            test_definition("condition-source", "Creature - Vampire Cleric"),
            "player-0",
        ));
        let greatest_other = json!({
            "kind": "opponentExtremum",
            "extremum": "greatest",
            "player": controller(),
            "value": { "kind": "lifeTotal", "player": { "kind": "quantifiedPlayer" } },
        });
        let own_life = json!({ "kind": "lifeTotal", "player": controller() });
        let most = json!({
            "kind": "compare",
            "operator": ">",
            "left": own_life.clone(),
            "right": greatest_other.clone(),
        });
        let most_or_tied = json!({
            "kind": "compare",
            "operator": ">=",
            "left": own_life,
            "right": greatest_other,
        });
        engine.state.players[0].life = 20;
        engine.state.players[1].life = 20;
        engine.state.players[2].life = 12;
        assert!(!holds_for_source(&engine, &most), "a tie is not the most");
        assert!(holds_for_source(&engine, &most_or_tied));

        engine.state.players[0].life = 21;
        assert!(holds_for_source(&engine, &most));

        engine.state.players[2].life = 30;
        assert!(!holds_for_source(&engine, &most));
        assert!(!holds_for_source(&engine, &most_or_tied));
    }
}
