//! Runtime proofs of the period histories of the shared object query
//! (`combat_history.rs`, `object_relation_eval.rs`): the windows bounded by
//! one player's turns (`during your last turn`, `since your last turn
//! ended`, `since your last upkeep`), their candidate-controller status
//! atoms and ability-controller relation, a control change between the
//! fact and the question, the reset of a combat block history on the next
//! turn, and the last known characteristics of a departed trigger subject.
use super::*;

fn permanent(id: &str, type_line: &str, controller: &str) -> CardInstance {
    test_instance(id, test_definition(id, type_line), controller)
}

fn stack_source(card: CardInstance, controller: &str) -> StackObject {
    StackObject {
        id: format!("stack:{}", card.instance_id),
        controller: controller.to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn find_permanent<'a>(engine: &'a GameEngine, id: &str) -> &'a CardInstance {
    engine
        .state
        .players
        .iter()
        .flat_map(|player| player.battlefield.iter())
        .find(|permanent| permanent.instance_id == id)
        .expect("a battlefield permanent")
}

/// The candidate-controller status atom `kind` of the permanent `id`.
fn status(engine: &GameEngine, id: &str, kind: &str) -> Option<bool> {
    engine.permanent_history_this_combat(find_permanent(engine, id), kind)
}

fn relation_holds(engine: &GameEngine, atom: &Value, id: &str) -> bool {
    engine.eval_object_relation(
        atom,
        super::super::runtime_object_filter::ObjectFilterView::Permanent(find_permanent(
            engine, id,
        )),
    )
}

/// Begins turn `turn` of the player at `index`, in its untap step.
fn start_turn(engine: &mut GameEngine, turn: u32, index: usize) {
    engine.state.turn_number = turn;
    engine.state.active_player = index;
    engine.state.step = GameStep::Untap;
    let player = engine.state.players[index].id.clone();
    engine.record_event("turnStarted", Some(player), None, json!({}));
}

fn declare(engine: &mut GameEngine, kind: &str, id: &str, controller: &str) {
    engine.record_event(
        kind,
        Some(controller.to_string()),
        Some(id.to_string()),
        json!({}),
    );
}

#[test]
fn period_windows_follow_the_controllers_turns() {
    // Tangle Kelp / Shape of the Wiitigo / Premature Burial (CR 500.1,
    // 503.1): each window is located by the `turnStarted` records of one
    // player, never by the current turn alone.
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        permanent("orc", "Creature \u{2014} Orc", "player-0"),
        permanent("bear", "Creature \u{2014} Bear", "player-0"),
        permanent("elk", "Creature \u{2014} Elk", "player-0"),
    ];
    start_turn(&mut engine, 1, 0);
    engine.state.step = GameStep::PrecombatMain;
    engine.record_event(
        "permanentEnteredBattlefield",
        Some("player-0".to_string()),
        Some("bear".to_string()),
        json!({}),
    );
    engine.state.step = GameStep::DeclareAttackers;
    declare(&mut engine, "attackerDeclared", "orc", "player-0");
    start_turn(&mut engine, 2, 1);
    engine.state.step = GameStep::DeclareBlockers;
    declare(&mut engine, "blockerDeclared", "orc", "player-0");
    engine.record_event(
        "permanentEnteredBattlefield",
        Some("player-0".to_string()),
        Some("elk".to_string()),
        json!({}),
    );
    start_turn(&mut engine, 3, 0);
    engine.state.step = GameStep::Upkeep;

    // `during its controller's last turn`: turn 1, not the opponent's turn 2.
    assert_eq!(
        status(&engine, "orc", "attackedDuringControllerLastTurn"),
        Some(true)
    );
    assert_eq!(
        status(&engine, "orc", "blockedDuringControllerLastTurn"),
        Some(false),
        "the block was in the opponent's turn"
    );
    assert_eq!(
        status(&engine, "bear", "attackedDuringControllerLastTurn"),
        Some(false)
    );
    // `since its controller's last turn ended`: every turn after turn 1.
    assert_eq!(
        status(&engine, "orc", "blockedSinceControllerLastTurnEnded"),
        Some(true)
    );
    assert_eq!(
        status(&engine, "elk", "enteredSinceControllerLastTurnEnded"),
        Some(true)
    );
    assert_eq!(
        status(&engine, "bear", "enteredSinceControllerLastTurnEnded"),
        Some(false),
        "the bear entered during that turn"
    );
    // `since its controller's last upkeep`, asked during that upkeep: the
    // window starts with the previous turn of the player.
    assert_eq!(
        status(&engine, "orc", "attackedSinceControllerLastUpkeep"),
        Some(true)
    );
    // Once the upkeep is over, the current turn's upkeep is the last one.
    engine.state.step = GameStep::PrecombatMain;
    assert_eq!(
        status(&engine, "orc", "attackedSinceControllerLastUpkeep"),
        Some(false)
    );
    assert_eq!(
        status(&engine, "orc", "attackedSinceControllerLastWeek"),
        None,
        "an unknown window is refused, never read as false"
    );
}

#[test]
fn a_period_without_a_previous_turn_is_empty_or_the_whole_game() {
    // A player who took no earlier turn has no `last turn`: nothing
    // happened during it, while everything happened since it ended.
    let mut engine = test_engine(2);
    engine.state.players[1].battlefield =
        vec![permanent("imp", "Creature \u{2014} Imp", "player-1")];
    start_turn(&mut engine, 1, 0);
    engine.state.step = GameStep::DeclareBlockers;
    declare(&mut engine, "blockerDeclared", "imp", "player-1");
    assert_eq!(
        status(&engine, "imp", "blockedDuringControllerLastTurn"),
        Some(false)
    );
    assert_eq!(
        status(&engine, "imp", "blockedSinceControllerLastTurnEnded"),
        Some(true)
    );
    assert_eq!(
        status(&engine, "imp", "blockedSinceControllerLastUpkeep"),
        Some(true)
    );
}

#[test]
fn the_ability_controllers_period_survives_a_control_change() {
    // Giant Turtle / Goblin Rock Sled read `your last turn` through the
    // ability's controller; `its controller's last turn` reads the
    // candidate's current controller. A control change between the attack
    // and the question keeps the object's history (the same incarnation,
    // CR 400.7) but moves the candidate-controller window to the new
    // controller's turns.
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield =
        vec![permanent("raider", "Creature \u{2014} Human", "player-0")];
    start_turn(&mut engine, 1, 0);
    engine.state.step = GameStep::DeclareAttackers;
    declare(&mut engine, "attackerDeclared", "raider", "player-0");
    start_turn(&mut engine, 2, 1);
    engine.state.step = GameStep::PrecombatMain;
    // Player 1 gains control of the raider during its own turn.
    let mut raider = engine.state.players[0].battlefield.remove(0);
    raider.controller = "player-1".to_string();
    engine.state.players[1].battlefield.push(raider);

    let atom = json!({
        "kind": "historyInPeriod",
        "fact": "attacked",
        "window": "lastTurn",
        "player": "abilityController",
    });
    assert!(super::super::object_relation_eval::relation_atom_supported(
        &atom
    ));
    assert!(
        !super::super::object_relation_eval::relation_atom_supported(&json!({
            "kind": "historyInPeriod",
            "fact": "dealtDamage",
            "window": "lastTurn",
            "player": "abilityController",
        })),
        "a fact the window does not read is refused"
    );
    assert!(
        !super::super::object_relation_eval::relation_atom_supported(&json!({
            "kind": "historyInPeriod",
            "fact": "attacked",
            "window": "lastTurn",
            "player": "opponentOfAbilityController",
        })),
        "`during an opponent's last turn` has no single window"
    );
    let first_source = stack_source(
        permanent("turtle", "Creature \u{2014} Turtle", "player-0"),
        "player-0",
    );
    let first = engine
        .prepare_object_relation(&atom, &first_source, &BTreeMap::new(), &BTreeMap::new())
        .expect("the ability controller resolves");
    assert!(
        relation_holds(&engine, &first, "raider"),
        "it attacked during player 0's last turn"
    );
    let second_source = stack_source(
        permanent("sled", "Creature \u{2014} Goblin", "player-1"),
        "player-1",
    );
    let second = engine
        .prepare_object_relation(&atom, &second_source, &BTreeMap::new(), &BTreeMap::new())
        .expect("the ability controller resolves");
    assert!(
        !relation_holds(&engine, &second, "raider"),
        "player 1 took no earlier turn"
    );
    assert_eq!(
        status(&engine, "raider", "attackedDuringControllerLastTurn"),
        Some(false),
        "its controller is now player 1"
    );
    // An unprepared relation never matches.
    assert!(!relation_holds(&engine, &atom, "raider"));
}

#[test]
fn a_combat_block_history_resets_on_the_next_turn() {
    // Ride Down: `blocked by that creature this combat` is the current
    // combat's declarations; the next turn has another combat or none.
    let mut engine = test_engine(2);
    engine.state.players[1].battlefield =
        vec![permanent("wall", "Creature \u{2014} Wall", "player-1")];
    start_turn(&mut engine, 1, 0);
    engine.state.step = GameStep::BeginningOfCombat;
    engine.record_event("combatPhaseStarted", None, None, json!({}));
    engine.state.step = GameStep::DeclareBlockers;
    declare(&mut engine, "blockerDeclared", "wall", "player-1");
    assert_eq!(status(&engine, "wall", "blockedThisCombat"), Some(true));
    start_turn(&mut engine, 2, 1);
    assert_eq!(
        status(&engine, "wall", "blockedThisCombat"),
        Some(false),
        "no combat this turn"
    );
    engine.state.step = GameStep::BeginningOfCombat;
    engine.record_event("combatPhaseStarted", None, None, json!({}));
    assert_eq!(status(&engine, "wall", "blockedThisCombat"), Some(false));
    // The earlier block is still a fact of the opponent's last turn.
    assert_eq!(
        status(&engine, "wall", "blockedSinceControllerLastTurnEnded"),
        Some(true),
        "player 1 took no earlier turn: the window is the whole game"
    );
}

#[test]
fn a_departed_trigger_subject_shares_its_last_known_characteristics() {
    // Faces of the Past: `a creature that shares a creature type with it`
    // after `whenever a creature dies` reads the departed creature as it
    // last existed (CR 608.2h), here a token that ceased to exist.
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        permanent("faces", "Enchantment", "player-0"),
        permanent("scout", "Creature \u{2014} Elf Scout", "player-0"),
        permanent("goblin", "Creature \u{2014} Goblin", "player-0"),
    ];
    engine.record_event(
        "permanentLeftBattlefield",
        Some("player-0".to_string()),
        Some("elf-token".to_string()),
        json!({
            "destination": "graveyard",
            "typeLine": "Token Creature \u{2014} Elf Warrior",
            "wasCreature": true,
            "owner": "player-0",
            "lastKnownState": { "colors": ["G"] },
        }),
    );
    let faces = engine.state.players[0].battlefield[0].clone();
    let mut source = stack_source(faces, "player-0");
    source.ability_kind = Some("triggeredAbility".to_string());
    source
        .decisions
        .insert("triggeringPermanentId".to_string(), json!("elf-token"));
    let atom = json!({
        "kind": "sharesCharacteristic",
        "characteristic": "creatureType",
        "object": { "kind": "triggeringPermanent" },
    });
    let prepared = engine
        .prepare_object_relation(&atom, &source, &BTreeMap::new(), &BTreeMap::new())
        .expect("the departure record is the subject's last known information");
    assert!(relation_holds(&engine, &prepared, "scout"), "Elf in common");
    assert!(!relation_holds(&engine, &prepared, "goblin"));
    // Without a departure record the anchor has no last known information.
    let mut unrecorded = source.clone();
    unrecorded
        .decisions
        .insert("triggeringPermanentId".to_string(), json!("ghost"));
    assert!(
        engine
            .prepare_object_relation(&atom, &unrecorded, &BTreeMap::new(), &BTreeMap::new())
            .is_err()
    );
}
