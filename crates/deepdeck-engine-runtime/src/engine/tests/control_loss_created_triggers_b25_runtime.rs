//! Created control-loss triggers (CR 603.7c, 603.2): `When you lose control
//! of the creature, tap it.` The created trigger follows the object it
//! captured, triggers when its controller loses control of that object
//! (every control change goes through `change_permanent_controller`), and
//! with no stated duration triggers only once.
use super::*;

fn creature(id: &str, owner: &str) -> CardInstance {
    test_instance(id, test_definition(id, "Creature"), owner)
}

fn ray_of_command() -> Value {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Ray of Command".to_string(),
        type_line: "Instant".to_string(),
        mana_cost: Some("{3}{U}".to_string()),
        oracle_text: Some(
            "Untap target creature an opponent controls and gain control of it until end of turn. That creature gains haste until end of turn. When you lose control of the creature, tap it."
                .to_string(),
        ),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rule = parsed.abilities[0].rule.clone().expect("a canonical rule");
    assert!(rule_is_executable(&rule), "{rule:#}");
    rule
}

/// The created trigger's install action and the declared target it follows.
fn control_loss_install(rule: &Value) -> (Value, String) {
    let install = rule["effects"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|effect| value_kind(effect) == Some("installCreatedTrigger"))
        .cloned()
        .unwrap_or_else(|| panic!("a created trigger: {rule:#}"));
    assert_eq!(install["event"]["kind"], "controlLost", "{install:#}");
    assert_eq!(install["oneShot"], true, "{install:#}");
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

/// An opponent's creature on the battlefield; player-0 will install the
/// created trigger over it.
fn stolen_creature_engine() -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.players[1].battlefield = vec![creature("borrowed", "player-1")];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

fn install(engine: &mut GameEngine, rule: &Value) {
    let (install, target) = control_loss_install(rule);
    let stack = StackObject {
        id: "stack:ray-of-command".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "ray-of-command",
            test_definition("ray-of-command", "Instant"),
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
                instance_id: "borrowed".to_string(),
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

fn borrowed_is_tapped(engine: &GameEngine) -> bool {
    let (player, index) = engine
        .permanent_position("borrowed")
        .expect("the followed creature is on the battlefield");
    engine.state.players[player].battlefield[index].tapped
}

/// Ray of Command: losing control triggers once and taps the creature;
/// regaining and losing control again does not trigger a second time.
#[test]
fn ray_of_command_taps_the_creature_once_when_control_is_lost() {
    let rule = ray_of_command();
    let mut engine = stolen_creature_engine();
    engine
        .change_permanent_controller("borrowed", "player-0")
        .expect("player-0 gains control");
    assert!(
        engine.state.stack.is_empty(),
        "nothing is created before the install"
    );
    install(&mut engine, &rule);

    engine
        .change_permanent_controller("borrowed", "player-1")
        .expect("control returns to its owner");
    assert_eq!(engine.state.stack.len(), 1, "the control loss triggers");
    engine
        .resolve_top_stack(&mut RandomAi::seeded(7))
        .expect("the created trigger resolves");
    assert!(borrowed_is_tapped(&engine), "tap it");

    engine
        .change_permanent_controller("borrowed", "player-0")
        .expect("player-0 gains control again");
    engine
        .change_permanent_controller("borrowed", "player-1")
        .expect("control is lost again");
    assert!(
        engine.state.stack.is_empty(),
        "a created trigger without a stated duration triggers once"
    );
}

/// Near-miss runtime: gaining control of the followed object, or another
/// player losing control of it, is not `you lose control`.
#[test]
fn gaining_control_does_not_trigger_a_control_loss() {
    let rule = ray_of_command();
    let mut engine = stolen_creature_engine();
    install(&mut engine, &rule);

    engine
        .change_permanent_controller("borrowed", "player-0")
        .expect("player-0 gains control");
    assert!(
        engine.state.stack.is_empty(),
        "the opponent lost control, not the trigger's controller"
    );
    assert!(!borrowed_is_tapped(&engine));
}

fn ogre_geargrabber() -> Value {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Ogre Geargrabber".to_string(),
        type_line: "Creature — Ogre Warrior".to_string(),
        mana_cost: Some("{4}{R}{R}".to_string()),
        oracle_text: Some(
            "Whenever this creature attacks, gain control of target Equipment an opponent controls until end of turn. Attach it to this creature. When you lose control of that Equipment, unattach it."
                .to_string(),
        ),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rule = parsed.abilities[0].rule.clone().expect("a canonical rule");
    assert!(rule_is_executable(&rule), "{rule:#}");
    rule
}

/// Ogre Geargrabber: `When you lose control of that Equipment, unattach it.`
/// `it` is the Equipment whose control was lost, not the Ogre the earlier
/// sentence attached it to: losing control unattaches the Equipment and
/// leaves the Ogre on the battlefield.
#[test]
fn geargrabber_unattaches_the_equipment_it_lost_control_of() {
    let rule = ogre_geargrabber();
    let mut engine = test_engine(2);
    let mut ogre = creature("ogre", "player-0");
    ogre.controller = "player-0".to_string();
    let mut equipment = test_instance(
        "equip",
        test_definition("equip", "Artifact \u{2014} Equipment"),
        "player-1",
    );
    equipment.controller = "player-1".to_string();
    engine.state.players[0].battlefield = vec![ogre.clone()];
    engine.state.players[1].battlefield = vec![equipment];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let target = rule["declaration"]["decisions"][0]["id"]
        .as_str()
        .expect("the declared Equipment target")
        .to_string();
    let stack = StackObject {
        id: "stack:geargrabber".to_string(),
        controller: "player-0".to_string(),
        card: ogre,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            target,
            TargetRef::Permanent {
                instance_id: "equip".to_string(),
            },
        )]),
    };
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut RandomAi::seeded(7),
    )
    .expect("the attack trigger resolves");
    let attached_to = |engine: &GameEngine| {
        let (player, index) = engine
            .permanent_position("equip")
            .expect("on the battlefield");
        engine.state.players[player].battlefield[index]
            .attached_to
            .clone()
    };
    assert_eq!(attached_to(&engine).as_deref(), Some("ogre"));
    engine
        .change_permanent_controller("equip", "player-1")
        .expect("control returns to its owner");
    assert_eq!(engine.state.stack.len(), 1, "the control loss triggers");
    engine
        .resolve_top_stack(&mut RandomAi::seeded(7))
        .expect("the created trigger resolves");
    assert_eq!(attached_to(&engine), None, "unattach it: the Equipment");
    assert!(engine.permanent_position("ogre").is_some());
}
