//! Runtime proofs of the selector qualifiers and relations of batch 14: a
//! damage source named only by its controller (CR 120.1: any object), the
//! anchor `other` names before a collection related to a bound object (CR
//! 201.2), and the literal alternatives of one property (CR 202.3). Each real
//! card is parsed from its Oracle text and certified executable, then run; a
//! near miss shows the non-matching occurrence or the kept object.
use super::super::source_damage_observation::DamageRecipientRef;
use super::*;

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

fn with_rules(mut card: CardInstance, rules: Vec<Value>) -> CardInstance {
    card.definition.set_printed_rules(rules.clone());
    if let Some(printed) = card.printed_definition.as_mut() {
        printed.set_printed_rules(rules);
    }
    card
}

fn stack_source(card: CardInstance, controller: &str, kind: &str) -> StackObject {
    StackObject {
        id: format!("stack:{}", card.instance_id),
        controller: controller.to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some(kind.to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

/// A permanent whose name is `name` and whose instance is `id`.
fn named(id: &str, name: &str, type_line: &str, owner: &str) -> CardInstance {
    test_instance(id, test_definition(name, type_line), owner)
}

fn battlefield_ids(engine: &GameEngine, player: usize) -> Vec<String> {
    engine.state.players[player]
        .battlefield
        .iter()
        .map(|permanent| permanent.instance_id.clone())
        .collect()
}

#[test]
fn a_source_an_opponent_controls_is_any_object_that_player_controls() {
    // Retaliator Griffin: the source is any object (a spell here, never on
    // the battlefield), related to the observer by the controller the
    // damage record keeps (CR 120.1).
    let rules = parsed_rules(
        "Retaliator Griffin",
        "Creature \u{2014} Griffin",
        "Flying\nWhenever a source an opponent controls deals damage to you, you may put that many +1/+1 counters on this creature.",
    );
    let mut engine = test_engine(2);
    let griffin = with_rules(
        named(
            "griffin",
            "Retaliator Griffin",
            "Creature \u{2014} Griffin",
            "player-0",
        ),
        rules,
    );
    engine.state.players[0].battlefield = vec![griffin];
    engine.enqueue_source_damage_observers(
        "opponent-bolt",
        Some("player-1"),
        DamageRecipientRef::Player("player-0"),
        3,
        false,
    );
    assert_eq!(engine.state.stack.len(), 1, "an opponent's spell");
    assert_eq!(engine.state.stack[0].decisions["damageAmount"], 3);
    engine.state.stack.clear();
    // Near misses: the controller's own source, and an opponent's source
    // damaging another player.
    engine.enqueue_source_damage_observers(
        "own-shock",
        Some("player-0"),
        DamageRecipientRef::Player("player-0"),
        2,
        false,
    );
    engine.enqueue_source_damage_observers(
        "opponent-bolt",
        Some("player-1"),
        DamageRecipientRef::Player("player-1"),
        2,
        false,
    );
    assert!(engine.state.stack.is_empty());
}

#[test]
fn another_source_you_control_excludes_the_observer() {
    let rules = parsed_rules(
        "Talon of Pain",
        "Artifact",
        "Whenever a source you control other than this artifact deals damage to an opponent, put a charge counter on this artifact.",
    );
    let mut engine = test_engine(2);
    let talon = with_rules(
        named("talon", "Talon of Pain", "Artifact", "player-0"),
        rules,
    );
    engine.state.players[0].battlefield = vec![talon];
    engine.enqueue_source_damage_observers(
        "talon",
        Some("player-0"),
        DamageRecipientRef::Player("player-1"),
        1,
        false,
    );
    assert!(engine.state.stack.is_empty(), "the artifact itself");
    engine.enqueue_source_damage_observers(
        "own-shock",
        Some("player-0"),
        DamageRecipientRef::Player("player-1"),
        2,
        false,
    );
    assert_eq!(engine.state.stack.len(), 1, "another source you control");
}

#[test]
fn other_excludes_the_relation_anchor_not_the_source() {
    // `other` names the chosen creature: the same-named creatures are
    // destroyed, the anchor and a differently named creature stay.
    let rules = parsed_rules(
        "Probe Pulse",
        "Sorcery",
        "Choose target creature. Destroy each other creature with the same name as that creature.",
    );
    let mut engine = test_engine(2);
    engine.state.players[1].battlefield = vec![
        named(
            "anchor",
            "Llanowar Elves",
            "Creature \u{2014} Elf Druid",
            "player-1",
        ),
        named(
            "twin",
            "Llanowar Elves",
            "Creature \u{2014} Elf Druid",
            "player-1",
        ),
        named(
            "bear",
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            "player-1",
        ),
    ];
    engine.state.players[0].battlefield = vec![named(
        "own-twin",
        "Llanowar Elves",
        "Creature \u{2014} Elf Druid",
        "player-0",
    )];
    let mut source = stack_source(
        test_instance(
            "pulse",
            test_definition("Probe Pulse", "Sorcery"),
            "player-0",
        ),
        "player-0",
        "spellAbility",
    );
    source.targets.insert(
        "targetPermanent".to_string(),
        TargetRef::Permanent {
            instance_id: "anchor".to_string(),
        },
    );
    execute_effects_at_resolution_start(
        &mut engine,
        &rules[0]["effects"],
        &source,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the program resolves");
    assert_eq!(battlefield_ids(&engine, 1), vec!["anchor", "bear"]);
    assert!(battlefield_ids(&engine, 0).is_empty());
}

#[test]
fn echoing_ruin_destroys_the_target_and_every_same_named_artifact() {
    let rules = parsed_rules(
        "Echoing Ruin",
        "Sorcery",
        "Destroy target artifact and all other artifacts with the same name as that artifact.",
    );
    let mut engine = test_engine(2);
    engine.state.players[1].battlefield = vec![
        named(
            "thopter-a",
            "Ornithopter",
            "Artifact Creature \u{2014} Thopter",
            "player-1",
        ),
        named(
            "thopter-b",
            "Ornithopter",
            "Artifact Creature \u{2014} Thopter",
            "player-1",
        ),
        named("rock", "Mind Stone", "Artifact", "player-1"),
    ];
    let mut source = stack_source(
        test_instance(
            "ruin",
            test_definition("Echoing Ruin", "Sorcery"),
            "player-0",
        ),
        "player-0",
        "spellAbility",
    );
    source.targets.insert(
        "targetPermanent".to_string(),
        TargetRef::Permanent {
            instance_id: "thopter-a".to_string(),
        },
    );
    execute_effects_at_resolution_start(
        &mut engine,
        &rules[0]["effects"],
        &source,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the program resolves");
    assert_eq!(battlefield_ids(&engine, 1), vec!["rock"]);
}

#[test]
fn literal_alternatives_admit_each_listed_mana_value() {
    // Transit Mage's searched card: mana value 4 or 5, nothing between or
    // beyond (CR 202.3).
    let rules = parsed_rules(
        "Transit Mage",
        "Creature \u{2014} Human Wizard",
        "When this creature enters, you may search your library for an artifact card with mana value 4 or 5, reveal it, put it into your hand, then shuffle.",
    );
    let filter = &rules[0]["effects"][0]["effects"][0]["candidates"]["where"];
    assert!(card_filter_supported(filter), "{filter:#}");
    let artifact = |cost: &str| {
        let mut definition = test_definition("Probe Artifact", "Artifact");
        definition.mana_cost = cost.to_string();
        definition
    };
    assert!(matches_card_filter(&artifact("{4}"), filter));
    assert!(matches_card_filter(&artifact("{3}{U}{U}"), filter));
    assert!(!matches_card_filter(&artifact("{3}"), filter));
    assert!(!matches_card_filter(&artifact("{6}"), filter));
}
