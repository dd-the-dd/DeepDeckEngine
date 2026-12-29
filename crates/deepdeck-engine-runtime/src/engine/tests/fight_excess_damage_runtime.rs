//! The excess damage a fight deals to its second fighter (CR 120.4a, 701.14)
//! read by a later instruction, compiled from real Oracle sentences.
use super::*;

const FIGHT: &str = "Target creature you control fights target creature an opponent controls. If the creature the opponent controls is dealt excess damage this way, add that much {R}.";

fn creature(id: &str, owner: &str, power: i32, toughness: i32) -> CardInstance {
    let mut definition = test_definition(id, "Creature - Test");
    definition.power = Some(power.to_string());
    definition.toughness = Some(toughness.to_string());
    test_instance(id, definition, owner)
}

fn rules(type_line: &str, text: &str) -> Vec<Value> {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Trial by Flame".to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{1}{R}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("every ability has a rule"))
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

/// The red mana player 0 gets from the fight of `mine` and `theirs`.
fn red_mana(mine: CardInstance, theirs: CardInstance) -> usize {
    let rule = rules("Instant", FIGHT).remove(0);
    let declared = rule["declaration"]["decisions"]
        .as_array()
        .expect("two targets");
    let targets = declared
        .iter()
        .zip(["mine", "theirs"])
        .map(|(decision, instance_id)| {
            (
                decision["id"].as_str().expect("a target id").to_string(),
                TargetRef::Permanent {
                    instance_id: instance_id.to_string(),
                },
            )
        })
        .collect();
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![mine];
    engine.state.players[1].battlefield = vec![theirs];
    engine.state.players[0].mana_pool.clear();
    let spell = StackObject {
        id: "stack:trial".to_string(),
        controller: "player-0".to_string(),
        card: test_instance("trial", test_definition("trial", "Instant"), "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets,
    };
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &spell,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the fight resolves");
    engine.state.players[0].mana_pool.len()
}

#[test]
fn the_excess_is_the_damage_beyond_lethal() {
    assert_eq!(
        red_mana(
            creature("mine", "player-0", 5, 5),
            creature("theirs", "player-1", 1, 2)
        ),
        3
    );
    // Exactly lethal, and the excess dealt to the other fighter, add none.
    assert_eq!(
        red_mana(
            creature("mine", "player-0", 2, 1),
            creature("theirs", "player-1", 6, 2)
        ),
        0
    );
}

#[test]
fn marked_damage_and_deathtouch_lower_the_lethal_amount() {
    let mut damaged = creature("theirs", "player-1", 1, 4);
    damaged.damage_marked = 3;
    assert_eq!(red_mana(creature("mine", "player-0", 3, 3), damaged), 2);

    let mut deadly = creature("mine", "player-0", 3, 3);
    deadly.definition.rules = rules("Creature \u{2014} Snake", "Deathtouch");
    assert_eq!(red_mana(deadly, creature("theirs", "player-1", 1, 6)), 2);
}

#[test]
fn prevented_damage_is_not_excess() {
    let mut warded = creature("theirs", "player-1", 1, 1);
    warded.definition.rules = rules(
        "Creature \u{2014} Spirit",
        "If damage would be dealt to this creature, prevent that damage.",
    );
    assert_eq!(red_mana(creature("mine", "player-0", 5, 5), warded), 0);
}
