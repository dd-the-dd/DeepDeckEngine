//! Condition language over antecedent objects and recorded events: the
//! last-known counters of a departed event object (CR 603.10a, 603.4) and
//! the passive event history of the ability's own source (CR 120.1, 122.1).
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

#[test]
fn a_departed_event_object_is_read_with_its_last_known_counters() {
    // Angelic Sleuth's shape: the intervening `if it had counters on it`
    // reads the departed permanent as it last existed (CR 603.10a), both
    // when the trigger is put on the stack and on resolution (CR 603.4).
    let rules = parsed_rules(
        "Counter Sleuth",
        "Creature — Angel",
        "Whenever another permanent you control leaves the battlefield, if it had counters on it, you gain 2 life.",
    );
    assert_eq!(rules[0]["condition"]["kind"], "objectMatchesFilter");
    assert_eq!(
        rules[0]["condition"]["object"]["kind"],
        "triggeringPermanent"
    );
    let mut engine = test_engine(2);
    let mut marked = object("marked", "Creature — Bear", Vec::new(), "player-0");
    marked.counters.insert("+1/+1".to_string(), 1);
    engine.state.players[0].battlefield = vec![
        object("sleuth", "Creature — Angel", rules, "player-0"),
        marked,
        object("plain", "Creature — Bear", Vec::new(), "player-0"),
    ];
    admit(&mut engine);
    engine
        .exile_permanent("plain")
        .expect("the plain bear leaves");
    assert!(
        stack_sources(&engine).is_empty(),
        "a permanent without counters does not trigger"
    );
    engine
        .exile_permanent("marked")
        .expect("the marked bear leaves");
    assert_eq!(stack_sources(&engine), ["sleuth"]);
    let decisions = &engine.state.stack[0].decisions;
    assert_eq!(decisions["triggeringPermanentId"], "marked");
    assert_eq!(decisions["triggeringPermanentCounters"]["+1/+1"], 1);
    assert_eq!(decisions["triggeringPermanentWasCreature"], true);
}

#[test]
fn the_damage_dealt_to_the_source_this_turn_is_a_threshold() {
    // Rushing-Tide Zubera's shape: the amount of damage the source was
    // dealt this turn, not damage it dealt to a player.
    let rules = parsed_rules(
        "Threshold Zubera",
        "Creature — Zubera Spirit",
        "When this creature dies, if 4 or more damage was dealt to it this turn, you gain 3 life.",
    );
    let count = &rules[0]["condition"]["left"];
    assert_eq!(count["kind"], "countEventsThisTurn");
    assert_eq!(count["event"], "damageDealt");
    assert_eq!(count["object"]["kind"], "self");
    assert_eq!(count["measure"], "amount");
    assert_eq!(rules[0]["condition"]["right"]["value"], 4);

    let setup = |dealt: &[i64]| {
        let mut engine = test_engine(2);
        engine.state.players[0].battlefield = vec![object(
            "zubera",
            "Creature — Zubera Spirit",
            rules.clone(),
            "player-0",
        )];
        admit(&mut engine);
        // Damage the source dealt to a player is another record.
        engine.record_event(
            "damageDealt",
            Some("player-1".to_string()),
            None,
            json!({ "amount": 5, "combat": true, "source": "zubera" }),
        );
        for amount in dealt {
            engine.record_event(
                "damageDealt",
                None,
                Some("zubera".to_string()),
                json!({ "amount": amount, "combat": false, "source": "other" }),
            );
        }
        engine
            .move_permanent_to_graveyard("zubera", "destroyed")
            .expect("the source dies");
        stack_sources(&engine)
    };
    assert!(setup(&[2, 1]).is_empty(), "3 damage is below the threshold");
    assert_eq!(setup(&[2, 2]), ["zubera"]);
}

#[test]
fn a_counter_put_on_the_source_this_turn_is_read_from_the_placement_record() {
    let rules = parsed_rules(
        "Counter Captain",
        "Creature — Human Warrior",
        "At the beginning of your end step, if a counter was put on this creature this turn, draw a card.",
    );
    let condition = rules[0]["condition"].clone();
    assert_eq!(condition["left"]["event"], "countersPlaced");
    assert_eq!(condition["left"]["object"]["kind"], "self");
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        object("captain", "Creature — Human Warrior", rules, "player-0"),
        object("other", "Creature — Bear", Vec::new(), "player-0"),
    ];
    admit(&mut engine);
    let holds = |engine: &GameEngine| {
        let source = engine.state.players[0].battlefield[0].clone();
        engine.condition_value_with_source(&condition, "player-0", &BTreeMap::new(), Some(&source))
    };
    engine.record_event(
        "countersPlaced",
        Some("player-0".to_string()),
        Some("other".to_string()),
        json!({ "counter": "+1/+1", "count": 1, "placedByPlayerId": "player-0" }),
    );
    assert!(
        !holds(&engine),
        "a counter on another permanent does not count"
    );
    engine.record_event(
        "countersPlaced",
        Some("player-0".to_string()),
        Some("captain".to_string()),
        json!({ "counter": "+1/+1", "count": 1, "placedByPlayerId": "player-0" }),
    );
    assert!(holds(&engine));
}

#[test]
fn a_token_that_left_is_read_as_it_last_existed() {
    // The token has ceased to exist when the trigger resolves (CR 111.7):
    // whether it was attacking is read from its last-known record (CR
    // 603.10a), however it left.
    let rules = parsed_rules(
        "Token Mourner",
        "Creature — Orc Warrior",
        "Whenever a creature token you control leaves the battlefield, draw a card if it was attacking. Otherwise, each opponent loses 1 life.",
    );
    for (attacking, exiled) in [(true, false), (true, true), (false, false), (false, true)] {
        let mut engine = test_engine(2);
        let mut definition = test_definition("warrior", "Token Creature — Warrior");
        definition.is_token = true;
        let mut token = test_instance("warrior", definition, "player-0");
        if attacking {
            token.flags.insert("attacking".to_string(), true);
        }
        engine.state.players[0].battlefield = vec![
            object(
                "mourner",
                "Creature — Orc Warrior",
                rules.clone(),
                "player-0",
            ),
            token,
        ];
        admit(&mut engine);
        let hand = engine.state.players[0].hand.len();
        if exiled {
            engine.exile_permanent("warrior").expect("it is exiled");
        } else {
            engine
                .move_permanent_to_graveyard("warrior", "sacrificed")
                .expect("it is sacrificed");
        }
        assert_eq!(stack_sources(&engine), ["mourner"]);
        engine
            .resolve_top_stack(&mut RandomAi::seeded(7))
            .expect("the trigger resolves");
        let drawn = engine.state.players[0].hand.len() - hand;
        let lost = 20 - engine.state.players[1].life;
        assert_eq!(
            (drawn, lost),
            if attacking { (1, 0) } else { (0, 1) },
            "attacking: {attacking}, exiled: {exiled}"
        );
    }
}
