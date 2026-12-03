//! Event object slots read the full object query (docs/oracle-event-model.md):
//! a damaged recipient's total in one simultaneous event (CR 120.3, 603.2c),
//! the ability's own object as a damage recipient, and the destination zone
//! of a battlefield departure (CR 603.10a).
use super::*;

fn parsed_rules(name: &str, type_line: &str, text: &str) -> Vec<Value> {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(String::new()),
        oracle_text: Some(text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{text}: {:?}", parsed.abilities);
    parsed
        .abilities
        .iter()
        .map(|ability| {
            let rule = ability.rule.clone().expect("canonical rule");
            assert!(rule_is_executable(&rule), "{text}: {rule}");
            rule
        })
        .collect()
}

fn object(id: &str, type_line: &str, rules: Vec<Value>, owner: &str) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.rules = rules;
    test_instance(id, definition, owner)
}

fn admit(engine: &mut GameEngine) {
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
}

fn stack_sources(engine: &GameEngine) -> Vec<String> {
    engine
        .state
        .stack
        .iter()
        .map(|object| object.card.instance_id.clone())
        .collect()
}

fn damage(engine: &mut GameEngine, target: &str, amount: i32, source: &str) {
    engine
        .deal_damage_amount_with_kind_and_origin(
            TargetRef::Permanent {
                instance_id: target.to_string(),
            },
            amount,
            source,
            false,
            QuantityOrigin::Effect,
            None,
        )
        .expect("damage resolves");
}

fn bystander_engine() -> GameEngine {
    let rules = parsed_rules(
        "Innocent Bystander",
        "Creature — Goblin Citizen",
        "Whenever this creature is dealt 3 or more damage, investigate. (Create a Clue token. It's an artifact with \"{2}, Sacrifice this token: Draw a card.\")",
    );
    let event = &rules[0]["event"];
    assert_eq!(event["kind"], "eventPattern", "{event}");
    assert_eq!(event["lemma"], "dealDamage");
    assert_eq!(event["recipient"]["kind"], "self");
    assert_eq!(event["amount"]["minimum"], 3);
    assert_eq!(event["amountScope"], "recipientEvent");
    let mut engine = test_engine(2);
    let mut bystander = object("bystander", "Creature — Goblin Citizen", rules, "player-0");
    bystander.definition.toughness = Some("20".to_string());
    engine.state.players[0].battlefield = vec![bystander];
    engine.state.players[1].battlefield = vec![
        object("shock", "Artifact", Vec::new(), "player-1"),
        object("spark", "Artifact", Vec::new(), "player-1"),
    ];
    admit(&mut engine);
    engine
}

#[test]
fn a_recipient_total_below_the_minimum_does_not_trigger() {
    let mut engine = bystander_engine();
    damage(&mut engine, "bystander", 2, "shock");
    assert!(engine.state.stack.is_empty(), "2 damage is below 3");
    damage(&mut engine, "bystander", 3, "shock");
    assert_eq!(stack_sources(&engine), ["bystander"]);
    let decisions = &engine.state.stack[0].decisions;
    assert_eq!(decisions["damageAmount"], 3);
    assert_eq!(decisions["triggeringPermanentId"], "bystander");
}

#[test]
fn a_recipient_total_sums_every_source_of_one_simultaneous_event() {
    let mut engine = bystander_engine();
    let scope = engine.begin_event_batch();
    damage(&mut engine, "bystander", 2, "shock");
    assert!(engine.state.stack.is_empty(), "the total is still 2");
    damage(&mut engine, "bystander", 1, "spark");
    assert_eq!(stack_sources(&engine), ["bystander"], "two sources reach 3");
    damage(&mut engine, "bystander", 2, "shock");
    assert_eq!(
        stack_sources(&engine),
        ["bystander"],
        "one trigger per recipient and event"
    );
    assert_eq!(engine.state.stack[0].decisions["damageAmount"], 5);
    engine.end_event_batch(scope);
    // A new event starts a new total.
    damage(&mut engine, "bystander", 2, "shock");
    assert_eq!(stack_sources(&engine), ["bystander"]);
}

#[test]
fn the_ability_s_own_object_is_a_damage_recipient() {
    // Nested Ghoul's event: any source, the source itself as recipient.
    let rules = parsed_rules(
        "Nested Ghoul",
        "Creature — Phyrexian Zombie Warrior",
        "Whenever a source deals damage to this creature, create a 2/2 black Phyrexian Zombie creature token.",
    );
    assert_eq!(rules[0]["event"]["recipient"]["kind"], "self");
    let mut engine = test_engine(2);
    let mut ghoul = object("ghoul", "Creature — Zombie", rules, "player-0");
    ghoul.definition.toughness = Some("20".to_string());
    engine.state.players[0].battlefield = vec![
        ghoul,
        object("bear", "Creature — Bear", Vec::new(), "player-0"),
    ];
    engine.state.players[1].battlefield = vec![object("shock", "Artifact", Vec::new(), "player-1")];
    admit(&mut engine);
    damage(&mut engine, "bear", 1, "shock");
    assert!(
        engine.state.stack.is_empty(),
        "another creature is a near miss"
    );
    damage(&mut engine, "ghoul", 1, "shock");
    assert_eq!(stack_sources(&engine), ["ghoul"]);
}

#[test]
fn an_exile_destination_departure_ignores_a_graveyard_destination() {
    let rules = parsed_rules(
        "Exile Probe",
        "Enchantment",
        "Whenever an artifact an opponent controls is put into exile from the battlefield, you gain 1 life.",
    );
    let event = &rules[0]["event"];
    assert_eq!(event["lemma"], "move", "{event}");
    assert_eq!(event["from"], "battlefield");
    assert_eq!(event["to"], "exile");
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        object("probe", "Enchantment", rules, "player-0"),
        object("own-relic", "Artifact", Vec::new(), "player-0"),
    ];
    engine.state.players[1].battlefield = vec![
        object("destroyed-relic", "Artifact", Vec::new(), "player-1"),
        object("exiled-relic", "Artifact", Vec::new(), "player-1"),
    ];
    admit(&mut engine);
    engine
        .move_permanent_to_graveyard("destroyed-relic", "destroyed")
        .expect("an artifact is destroyed");
    engine
        .exile_permanent("own-relic")
        .expect("the controller's artifact is exiled");
    assert!(engine.state.stack.is_empty(), "near misses do not trigger");
    engine
        .exile_permanent("exiled-relic")
        .expect("an opponent's artifact is exiled");
    assert_eq!(stack_sources(&engine), ["probe"]);
}
