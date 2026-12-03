//! Runtime proofs of the selector qualifiers and relations of batch 14: a
//! damage source named only by its controller (CR 120.1: any object), the
//! anchor `other` names before a collection related to a bound object (CR
//! 201.2), the literal alternatives of one property (CR 202.3), the parity
//! of a mana value, the abilities an object has (CR 113.1, 605.1), and a
//! combat restriction whose threshold is an amount relative to the source's
//! controller (CR 611.3a). Each real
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

/// A creature of `owner` with the given power and mana cost.
fn creature(id: &str, owner: &str, power: &str, mana_cost: &str) -> CardInstance {
    let mut definition = test_definition(id, "Creature \u{2014} Beast");
    definition.power = Some(power.to_string());
    definition.mana_cost = mana_cost.to_string();
    test_instance(id, definition, owner)
}

fn hand_of(count: usize, owner: &str) -> Vec<CardInstance> {
    (0..count)
        .map(|index| {
            test_instance(
                &format!("{owner}-hand-{index}"),
                test_definition("Hand Card", "Instant"),
                owner,
            )
        })
        .collect()
}

fn has_keyword(engine: &GameEngine, player: usize, index: usize, keyword: &str) -> bool {
    let permanent = engine.state.players[player].battlefield[index].clone();
    engine.permanent_has_keyword(&permanent, keyword)
}

#[test]
fn ensnaring_bridge_attack_restriction_tracks_hand_size() {
    // The threshold is the number of cards in the source controller's hand,
    // read each time the restriction is checked (CR 611.3a).
    let rules = parsed_rules(
        "Ensnaring Bridge",
        "Artifact",
        "Creatures with power greater than the number of cards in your hand can't attack.",
    );
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![with_rules(
        named("bridge", "Ensnaring Bridge", "Artifact", "player-0"),
        rules,
    )];
    engine.state.players[1].battlefield = vec![
        creature("big", "player-1", "3", "{3}"),
        creature("small", "player-1", "2", "{2}"),
    ];
    engine.state.players[0].hand = hand_of(2, "player-0");
    assert!(has_keyword(&engine, 1, 0, "cantAttack"), "3 > 2 cards");
    assert!(!has_keyword(&engine, 1, 1, "cantAttack"), "2 is not > 2");
    engine.state.players[0].hand = hand_of(3, "player-0");
    assert!(!has_keyword(&engine, 1, 0, "cantAttack"), "3 is not > 3");
    // The opponent's hand is not the source controller's hand.
    engine.state.players[0].hand.clear();
    engine.state.players[1].hand = hand_of(7, "player-1");
    assert!(has_keyword(&engine, 1, 1, "cantAttack"), "2 > 0 cards");
}

#[test]
fn void_winnower_reads_the_parity_of_the_mana_value() {
    // Zero is even (CR 202.3); only the opponents are restricted.
    let rules = parsed_rules(
        "Void Winnower",
        "Creature \u{2014} Eldrazi",
        "Your opponents can't cast spells with even mana values. (Zero is even.)\nYour opponents can't block with creatures with even mana values.",
    );
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        with_rules(creature("winnower", "player-0", "11", "{9}"), rules),
        creature("own-even", "player-0", "2", "{2}"),
    ];
    engine.state.players[1].battlefield = vec![
        creature("even", "player-1", "2", "{1}{G}"),
        creature("odd", "player-1", "2", "{2}{G}"),
        creature("zero", "player-1", "0", "{0}"),
    ];
    let mut even_spell = test_definition("Even Spell", "Sorcery");
    even_spell.mana_cost = "{1}{R}".to_string();
    let mut odd_spell = test_definition("Odd Spell", "Sorcery");
    odd_spell.mana_cost = "{R}".to_string();
    assert!(engine.static_card_cast_prohibited("player-1", &even_spell));
    assert!(!engine.static_card_cast_prohibited("player-1", &odd_spell));
    assert!(!engine.static_card_cast_prohibited("player-0", &even_spell));
    assert!(has_keyword(&engine, 1, 0, "cantBlock"));
    assert!(!has_keyword(&engine, 1, 1, "cantBlock"));
    assert!(has_keyword(&engine, 1, 2, "cantBlock"), "zero is even");
    assert!(
        !has_keyword(&engine, 0, 1, "cantBlock"),
        "the controller's own"
    );
}

#[test]
fn ability_presence_reads_the_abilities_an_object_has() {
    // `with no abilities` (CR 113.1) and `with a mana ability` (CR 605.1):
    // a printed keyword is an ability, an activated mana ability is a mana
    // ability, a vanilla creature has none.
    let no_abilities = parsed_rules(
        "Probe Professor",
        "Creature \u{2014} Elder Dragon",
        "Creatures you control with no abilities get +1/+1.",
    );
    let mana_ability = parsed_rules(
        "Probe Boss",
        "Creature \u{2014} Goblin",
        "Each creature you control with a mana ability gets +2/+2.",
    );
    let flying = parsed_rules("Probe Flyer", "Creature \u{2014} Bird", "Flying");
    let elf = parsed_rules("Probe Elf", "Creature \u{2014} Elf", "{T}: Add {G}.");
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        with_rules(creature("professor", "player-0", "2", "{2}"), no_abilities),
        with_rules(creature("boss", "player-0", "2", "{2}"), mana_ability),
        creature("vanilla", "player-0", "2", "{2}"),
        with_rules(creature("flyer", "player-0", "2", "{2}"), flying),
        with_rules(creature("elf", "player-0", "2", "{2}"), elf),
    ];
    engine.state.players[1].battlefield = vec![creature("theirs", "player-1", "2", "{2}")];
    let power = |engine: &GameEngine, player: usize, index: usize| {
        let permanent = engine.state.players[player].battlefield[index].clone();
        engine.current_power(&permanent)
    };
    assert_eq!(
        power(&engine, 0, 2),
        3,
        "the vanilla creature has no abilities"
    );
    assert_eq!(power(&engine, 0, 3), 2, "flying is an ability");
    assert_eq!(
        power(&engine, 0, 4),
        4,
        "the elf's mana ability is an ability"
    );
    assert_eq!(power(&engine, 1, 0), 2, "another player's creature");
}
