//! `This ability triggers only twice each turn.` on an ability granted to
//! creatures (Nadu, Winged Wisdom): the limit counts the triggers of each
//! creature, for each instance of the ability it has (CR 113.2c), within the
//! turn.
use super::*;

const NADU: &str = "Flying\nCreatures you control have \"Whenever this creature becomes the target of a spell or ability, reveal the top card of your library. If it's a land card, put it onto the battlefield. Otherwise, put it into your hand. This ability triggers only twice each turn.\"";

fn nadu(id: &str) -> CardInstance {
    let request = OracleCardParseRequest {
        card_name: "Nadu, Winged Wisdom".to_string(),
        type_line: "Legendary Creature \u{2014} Bird Wizard".to_string(),
        mana_cost: Some("{1}{G}{U}".to_string()),
        oracle_text: Some(NADU.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .name("trigger-count-limit-parser".to_string())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("runtime parser thread starts")
        .join()
        .expect("runtime parser thread completes");
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.diagnostics);
    let mut definition = test_definition(id, "Legendary Creature \u{2014} Bird Wizard");
    definition.power = Some("3".to_string());
    definition.toughness = Some("4".to_string());
    definition.rules = parsed
        .abilities
        .iter()
        .map(|ability| ability.rule.clone().expect("canonical ability has a rule"))
        .collect();
    assert!(
        definition.rules.iter().all(rule_is_executable),
        "{:#?}",
        definition.rules
    );
    test_instance(id, definition, "player-0")
}

fn engine_with_nadus(count: usize) -> GameEngine {
    let mut engine = test_engine(2);
    let mut battlefield = (0..count)
        .map(|index| nadu(&format!("nadu-{index}")))
        .collect::<Vec<_>>();
    for id in ["bear", "elk"] {
        let mut definition = test_definition(id, "Creature");
        definition.power = Some("2".to_string());
        definition.toughness = Some("2".to_string());
        battlefield.push(test_instance(id, definition, "player-0"));
    }
    engine.state.players[0].battlefield = battlefield;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

/// A spell targets `creature`; returns how many abilities that puts on the
/// stack.
fn aim(engine: &mut GameEngine, creature: &str) -> usize {
    let targets = BTreeMap::from([(
        "targetPermanent".to_string(),
        TargetRef::Permanent {
            instance_id: creature.to_string(),
        },
    )]);
    engine.state.stack = vec![StackObject {
        id: "stack:aim".to_string(),
        controller: "player-0".to_string(),
        card: test_instance("aim", test_definition("aim", "Instant"), "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: targets.clone(),
    }];
    engine
        .enqueue_targeting_triggers("stack:aim", &targets)
        .expect("the targeting is published");
    engine
        .state
        .stack
        .iter()
        .filter(|object| object.ability_kind.as_deref() == Some("triggeredAbility"))
        .count()
}

#[test]
fn a_granted_ability_triggers_twice_each_turn_for_each_creature() {
    let mut engine = engine_with_nadus(1);
    assert_eq!([(); 3].map(|()| aim(&mut engine, "bear")), [1, 1, 0]);
    assert_eq!(
        [(); 3].map(|()| aim(&mut engine, "elk")),
        [1, 1, 0],
        "another creature has an ability of its own"
    );
    engine.state.turn_number += 1;
    assert_eq!([(); 3].map(|()| aim(&mut engine, "bear")), [1, 1, 0]);
}

#[test]
fn two_grantors_give_two_abilities_with_their_own_limits() {
    let mut engine = engine_with_nadus(2);
    assert_eq!([(); 3].map(|()| aim(&mut engine, "bear")), [2, 2, 0]);
}
