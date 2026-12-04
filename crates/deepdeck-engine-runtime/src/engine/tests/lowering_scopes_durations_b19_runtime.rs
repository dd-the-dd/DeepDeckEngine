//! Real Oracle text -> primitive IR -> engine behavior for the scopes and
//! durations of batch 19: an `until your next turn` characteristic change
//! ends as its controller's next turn begins (CR 611.2a), an additive color
//! change keeps the object's own colors in layer 5 (CR 105.3, 613.1e), an
//! effect removes counters from a declared object or each member of a query
//! up to the number it has (CR 609.3), and a doubled counter count is read
//! per member of the collection (CR 701.10e).
use super::*;

fn parsed_rules(name: &str, type_line: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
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
    assert_eq!(parsed.status, "canonical", "{oracle}");
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

/// The one rule whose IR mentions `marker`.
fn rule_with(rules: &[Value], marker: &str) -> Value {
    rules
        .iter()
        .find(|rule| rule.to_string().contains(marker))
        .cloned()
        .unwrap_or_else(|| panic!("a rule mentioning {marker} in {rules:#?}"))
}

fn place(
    engine: &mut GameEngine,
    player: usize,
    id: &str,
    type_line: &str,
    mana_cost: &str,
) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.mana_cost = mana_cost.to_string();
    let instance = test_instance(id, definition, &format!("player-{player}"));
    engine.state.players[player]
        .battlefield
        .push(instance.clone());
    instance
}

fn live(engine: &GameEngine, id: &str) -> CardInstance {
    engine
        .state
        .players
        .iter()
        .flat_map(|player| player.battlefield.iter())
        .find(|permanent| permanent.instance_id == id)
        .cloned()
        .expect("permanent on the battlefield")
}

fn set_counters(engine: &mut GameEngine, id: &str, counter: &str, count: i32) {
    let (player, index) = engine.permanent_position(id).expect("permanent");
    engine.state.players[player].battlefield[index]
        .counters
        .insert(counter.to_string(), count);
}

fn counters(engine: &GameEngine, id: &str, counter: &str) -> i32 {
    live(engine, id).counters.get(counter).copied().unwrap_or(0)
}

fn colors(engine: &GameEngine, id: &str) -> Vec<String> {
    engine
        .permanent_color_symbols(&live(engine, id))
        .into_iter()
        .collect()
}

fn has_type(engine: &GameEngine, id: &str, card_type: &str) -> bool {
    engine.permanent_has_card_type(&live(engine, id), card_type)
}

fn has_subtype(engine: &GameEngine, id: &str, subtype: &str) -> bool {
    engine.permanent_matches_effective_filter(
        &live(engine, id),
        &json!({ "kind": "subtypeContains", "value": subtype }),
    )
}

/// Resolves `rule` from `source`, the first declared target (if any) being
/// the permanent `target`.
fn resolve(engine: &mut GameEngine, rule: &Value, source: &CardInstance, target: Option<&str>) {
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let mut targets = BTreeMap::new();
    if let Some(target) = target {
        let id = rule["declaration"]["decisions"][0]["id"]
            .as_str()
            .expect("a declared target")
            .to_string();
        targets.insert(
            id,
            TargetRef::Permanent {
                instance_id: target.to_string(),
            },
        );
    }
    let mut stack = StackObject {
        id: "stack:lowering-scopes-durations".to_string(),
        controller: "player-0".to_string(),
        card: source.clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some(rule["kind"].as_str().unwrap_or("spellAbility").to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets,
    };
    designate_fixture_targets(engine, &mut stack);
    execute_effects_at_resolution_start(
        engine,
        &rule["effects"],
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the program resolves");
}

/// Begins the next turn of `player` (CR 500.1): the turn number advances
/// before the untap step, as the turn loop does.
fn begin_turn_of(engine: &mut GameEngine, player: usize) {
    engine.state.turn_number += 1;
    engine.state.active_player = player;
    engine
        .start_turn(&mut EmeritusDecisionProvider)
        .expect("the turn begins");
}

/// Real card (Wrenn and Realmbreaker): the animated land stays a 3/3
/// Elemental creature through cleanup and the opponent's turn, and every
/// layer of the change ends as its controller's next turn begins.
#[test]
fn until_your_next_turn_animation_ends_as_the_controllers_next_turn_begins() {
    let rules = parsed_rules(
        "Wrenn and Realmbreaker",
        "Legendary Planeswalker \u{2014} Wrenn",
        "Lands you control have \"{T}: Add one mana of any color.\"\n+1: Up to one target land you control becomes a 3/3 Elemental creature with vigilance, hexproof, and haste until your next turn. It's still a land.\n\u{2212}2: Mill three cards. You may put a permanent card from among the milled cards into your hand.\n\u{2212}7: You get an emblem with \"You may play lands and cast permanent spells from your graveyard.\"",
    );
    let rule = rule_with(&rules, "untilNextTurn");
    let mut engine = test_engine(2);
    let wrenn = place(
        &mut engine,
        0,
        "wrenn",
        "Legendary Planeswalker - Wrenn",
        "{1}{G}{G}",
    );
    place(&mut engine, 0, "forest", "Basic Land - Forest", "");
    resolve(&mut engine, &rule, &wrenn, Some("forest"));

    let animated = |engine: &GameEngine| {
        has_type(engine, "forest", "Creature")
            && has_type(engine, "forest", "Land")
            && has_subtype(engine, "forest", "Elemental")
    };
    assert!(animated(&engine));
    let forest = live(&engine, "forest");
    assert_eq!(
        (
            engine.current_power(&forest),
            engine.current_toughness(&forest)
        ),
        (3, 3)
    );
    engine
        .cleanup(&mut EmeritusDecisionProvider)
        .expect("cleanup");
    assert!(
        animated(&engine),
        "the change outlasts the turn it began in"
    );
    begin_turn_of(&mut engine, 1);
    assert!(
        animated(&engine),
        "the opponent's turn is not the next turn"
    );
    begin_turn_of(&mut engine, 0);
    assert!(!has_type(&engine, "forest", "Creature"));
    assert!(has_type(&engine, "forest", "Land"));
    assert!(!has_subtype(&engine, "forest", "Elemental"));
    assert!(!engine.permanent_has_effective_keyword(&live(&engine, "forest"), "haste"));
}

/// Sibling: an additive color change keeps the creature's own colors in
/// layer 5 and, with `until your next turn`, ends with the subtype it added.
#[test]
fn additive_colors_keep_the_objects_own_colors_until_the_next_turn() {
    let rules = parsed_rules(
        "Additive Color Sibling",
        "Sorcery",
        "Until your next turn, target creature becomes a black Zombie in addition to its other colors and types.",
    );
    let rule = rule_with(&rules, "addColors");
    let mut engine = test_engine(2);
    let source = place(&mut engine, 0, "source", "Enchantment", "{2}");
    place(&mut engine, 1, "bear", "Creature - Bear", "{1}{G}");
    assert_eq!(colors(&engine, "bear"), ["G"]);
    resolve(&mut engine, &rule, &source, Some("bear"));
    assert_eq!(colors(&engine, "bear"), ["B", "G"]);
    assert!(has_subtype(&engine, "bear", "Zombie"));
    assert!(has_subtype(&engine, "bear", "Bear"));
    begin_turn_of(&mut engine, 1);
    assert_eq!(colors(&engine, "bear"), ["B", "G"]);
    begin_turn_of(&mut engine, 0);
    assert_eq!(colors(&engine, "bear"), ["G"]);
    assert!(!has_subtype(&engine, "bear", "Zombie"));
}

/// Real card (Rise from the Grave) composes the additive color change with
/// an indefinite duration: the parsed program is executable as a whole.
#[test]
fn rise_from_the_grave_lowers_an_additive_color_change() {
    let rules = parsed_rules(
        "Rise from the Grave",
        "Sorcery",
        "Put target creature card from a graveyard onto the battlefield under your control. That creature is a black Zombie in addition to its other colors and types.",
    );
    let rule = rule_with(&rules, "addColors");
    assert!(!rule.to_string().contains("\"setColors\""), "{rule:#}");
}

/// Real card (Chainbreaker) and sibling: an effect removes counters from a
/// declared object other than its source, as many as it has up to the
/// stated number (CR 609.3).
#[test]
fn counters_are_removed_from_a_declared_object_up_to_the_number_it_has() {
    let rules = parsed_rules(
        "Chainbreaker",
        "Artifact Creature \u{2014} Scarecrow",
        "This creature enters with two -1/-1 counters on it.\n{3}, {T}: Remove a -1/-1 counter from target creature.",
    );
    let rule = rule_with(&rules, "removeCounters");
    let mut engine = test_engine(2);
    let chainbreaker = place(
        &mut engine,
        0,
        "chainbreaker",
        "Artifact Creature - Scarecrow",
        "{2}",
    );
    place(&mut engine, 1, "shrunk", "Creature - Bear", "{1}{G}");
    set_counters(&mut engine, "shrunk", "-1/-1", 2);
    resolve(&mut engine, &rule, &chainbreaker, Some("shrunk"));
    assert_eq!(counters(&engine, "shrunk", "-1/-1"), 1);
    assert_eq!(counters(&engine, "chainbreaker", "-1/-1"), 0);

    let rules = parsed_rules(
        "Counter Removal Sibling",
        "Instant",
        "Remove two +1/+1 counters from target creature.",
    );
    let rule = rule_with(&rules, "removeCounters");
    let source = place(&mut engine, 0, "source", "Enchantment", "{2}");
    place(&mut engine, 1, "grown", "Creature - Bear", "{1}{G}");
    set_counters(&mut engine, "grown", "+1/+1", 1);
    resolve(&mut engine, &rule, &source, Some("grown"));
    assert_eq!(
        counters(&engine, "grown", "+1/+1"),
        0,
        "the one counter it had"
    );
}

/// Real mode (Pestilent Haze): each member of the query loses the stated
/// number of counters or all it has (CR 609.3).
#[test]
fn counters_are_removed_from_each_member_of_a_query() {
    let rules = parsed_rules(
        "Pestilent Haze Mode",
        "Sorcery",
        "Remove two loyalty counters from each planeswalker.",
    );
    let rule = rule_with(&rules, "removeCounters");
    let mut engine = test_engine(2);
    let source = place(&mut engine, 0, "source", "Enchantment", "{2}");
    place(
        &mut engine,
        0,
        "own-walker",
        "Legendary Planeswalker - Wrenn",
        "{3}",
    );
    place(
        &mut engine,
        1,
        "their-walker",
        "Legendary Planeswalker - Jace",
        "{3}",
    );
    place(&mut engine, 1, "bear", "Creature - Bear", "{1}{G}");
    set_counters(&mut engine, "own-walker", "loyalty", 5);
    set_counters(&mut engine, "their-walker", "loyalty", 1);
    set_counters(&mut engine, "bear", "loyalty", 3);
    resolve(&mut engine, &rule, &source, None);
    assert_eq!(counters(&engine, "own-walker", "loyalty"), 3);
    assert_eq!(counters(&engine, "their-walker", "loyalty"), 0);
    assert_eq!(
        counters(&engine, "bear", "loyalty"),
        3,
        "not a planeswalker"
    );
}

/// Real card (Kalonian Hydra) and sibling: each member's own count is
/// doubled (CR 701.10e); a permanent outside the query keeps its counters.
#[test]
fn doubling_reads_each_members_own_counter_count() {
    let hydra = parsed_rules(
        "Kalonian Hydra",
        "Creature \u{2014} Hydra",
        "Trample\nThis creature enters with four +1/+1 counters on it.\nWhenever this creature attacks, double the number of +1/+1 counters on each creature you control.",
    );
    let hydra_rule = rule_with(&hydra, "counterCountOf");
    let mut engine = test_engine(2);
    let source = place(&mut engine, 0, "hydra", "Creature - Hydra", "{3}{G}{G}");
    place(&mut engine, 0, "bear", "Creature - Bear", "{1}{G}");
    place(&mut engine, 1, "rival", "Creature - Bear", "{1}{G}");
    set_counters(&mut engine, "hydra", "+1/+1", 4);
    set_counters(&mut engine, "bear", "+1/+1", 1);
    set_counters(&mut engine, "rival", "+1/+1", 3);
    resolve(&mut engine, &hydra_rule, &source, None);
    assert_eq!(counters(&engine, "hydra", "+1/+1"), 8);
    assert_eq!(counters(&engine, "bear", "+1/+1"), 2);
    assert_eq!(counters(&engine, "rival", "+1/+1"), 3);

    let sibling = parsed_rules(
        "Doubling Sibling",
        "Sorcery",
        "Double the number of -1/-1 counters on each creature your opponents control.",
    );
    let rule = rule_with(&sibling, "counterCountOf");
    set_counters(&mut engine, "rival", "-1/-1", 2);
    set_counters(&mut engine, "bear", "-1/-1", 1);
    resolve(&mut engine, &rule, &source, None);
    assert_eq!(counters(&engine, "rival", "-1/-1"), 4);
    assert_eq!(counters(&engine, "bear", "-1/-1"), 1);
}
