//! Real Oracle text -> primitive IR -> engine behavior for declared stack
//! objects as clause subjects: `Target spell or permanent becomes blue`
//! changes the spell's colors while it is on the stack (CR 105.3) and the
//! permanent it becomes starts from its printed colors (CR 400.7);
//! `Target spell can't be countered [this turn]` protects that stack object
//! (CR 701.6); a coordinated `becomes black and can't be countered this
//! turn` composes both predicates over one declared target; and
//! `Sacrifice this creature and it deals 3 damage` reads the sacrificed
//! source as it last existed (CR 608.2h).
use super::*;

fn compiled(name: &str, type_line: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{1}{U}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .name("stack-object-subjects-parser".to_string())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(
        parsed.status, "canonical",
        "{oracle}: {:?}",
        parsed.diagnostics
    );
    let rules = parsed
        .abilities
        .iter()
        .map(|ability| ability.rule.clone().expect("canonical ability has a rule"))
        .collect::<Vec<_>>();
    assert!(rules.iter().all(rule_is_executable), "{oracle}: {rules:?}");
    rules
}

fn first_target_id(rule: &Value) -> String {
    rule["declaration"]["decisions"][0]["id"]
        .as_str()
        .expect("the rule declares one target")
        .to_string()
}

/// An opponent's red creature spell waiting on the stack.
fn red_creature_spell() -> StackObject {
    let mut definition = test_definition("red-bear", "Creature - Bear");
    definition.mana_cost = "{R}".to_string();
    definition.power = Some("2".to_string());
    definition.toughness = Some("2".to_string());
    StackObject {
        id: "stack:red-bear".to_string(),
        controller: "player-1".to_string(),
        card: test_instance("red-bear", definition, "player-1"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn stack_target() -> TargetRef {
    TargetRef::StackObject {
        stack_id: "stack:red-bear".to_string(),
    }
}

/// Resolves `rule` from `card` with its first declaration bound to `target`.
fn resolve_from(
    engine: &mut GameEngine,
    card: CardInstance,
    ability_kind: &str,
    rule: &Value,
    target: TargetRef,
) {
    let mut targets = BTreeMap::new();
    targets.insert(first_target_id(rule), target);
    let stack_object = StackObject {
        id: "stack:resolving".to_string(),
        controller: "player-0".to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some(ability_kind.to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets,
    };
    execute_effects_at_resolution_start(
        engine,
        &rule["effects"],
        &stack_object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the parsed program resolves");
}

fn instant_card(id: &str) -> CardInstance {
    test_instance(id, test_definition(id, "Instant"), "player-0")
}

fn event_count(engine: &GameEngine, kind: &str) -> usize {
    engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == kind)
        .count()
}

fn colors(symbols: &[&str]) -> BTreeSet<String> {
    symbols.iter().map(|symbol| symbol.to_string()).collect()
}

#[test]
fn a_declared_spell_becomes_blue_on_the_stack_and_its_permanent_is_a_new_object() {
    let rules = compiled(
        "Thoughtlace",
        "Instant",
        "Target spell or permanent becomes blue. (Mana symbols on that permanent remain unchanged.)",
    );
    let rule = &rules[0];
    assert_eq!(rule["effects"][0]["kind"], "setColors");
    let mut engine = test_engine(2);
    engine.state.stack.push(red_creature_spell());
    // The declaration admits the spell on the stack.
    let candidates = &rule["declaration"]["decisions"][0]["candidates"];
    let legal = engine
        .selection_candidates_in_context("player-0", candidates, &BTreeMap::new(), true)
        .expect("spell-or-permanent candidates are supported");
    assert!(legal.contains(&stack_target()), "{legal:?}");

    resolve_from(
        &mut engine,
        instant_card("thoughtlace"),
        "spellAbility",
        rule,
        stack_target(),
    );
    assert_eq!(
        card_color_symbols(&engine.state.stack[0].card.definition),
        colors(&["U"])
    );
    assert_eq!(event_count(&engine, "colorsSet"), 1);

    // CR 400.7: the resolved permanent doesn't keep the spell's new color.
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the creature spell resolves");
    let (player_index, card_index) = engine
        .permanent_position("red-bear")
        .expect("the creature entered the battlefield");
    assert_eq!(
        card_color_symbols(&engine.state.players[player_index].battlefield[card_index].definition),
        colors(&["R"])
    );
}

#[test]
fn a_declared_spell_cant_be_countered_while_it_is_on_the_stack() {
    let rules = compiled(
        "Vexing Shusher",
        "Creature - Goblin Shaman",
        "This spell can't be countered.\n{R/G}: Target spell can't be countered.",
    );
    let rule = &rules[1];
    assert_eq!(rule["effects"][0]["kind"], "preventStackObjectCountering");
    let mut engine = test_engine(2);
    engine.state.stack.push(red_creature_spell());
    let mut shusher_definition = test_definition("vexing-shusher", "Creature - Goblin Shaman");
    shusher_definition.rules = rules.clone();
    let shusher = test_instance("vexing-shusher", shusher_definition, "player-0");
    resolve_from(
        &mut engine,
        shusher,
        "activatedAbility",
        rule,
        stack_target(),
    );
    assert!(engine.state.stack[0].cant_be_countered);
    engine
        .counter_stack_object("stack:red-bear", "counter", "player-0", false)
        .expect("the counter attempt completes");
    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(event_count(&engine, "counterPrevented"), 1);
}

#[test]
fn a_coordinated_color_change_and_turn_counter_prohibition_share_one_target() {
    // A previously unused combination of the two stack-object predicates.
    let rules = compiled(
        "Recolor Shield Probe",
        "Instant",
        "Target spell or permanent becomes black and can't be countered this turn.",
    );
    let rule = &rules[0];
    assert_eq!(rule["effects"][0]["kind"], "setColors");
    assert_eq!(rule["effects"][1]["kind"], "preventStackObjectCountering");
    assert_eq!(
        rule["effects"][1]["duration"]["kind"],
        "untilEndOfCurrentTurn"
    );
    let mut engine = test_engine(2);
    engine.state.stack.push(red_creature_spell());
    resolve_from(
        &mut engine,
        instant_card("recolor-shield"),
        "spellAbility",
        rule,
        stack_target(),
    );
    assert_eq!(
        card_color_symbols(&engine.state.stack[0].card.definition),
        colors(&["B"])
    );
    // The turn-bounded prohibition is a rule modifier, not the object's flag.
    assert!(!engine.state.stack[0].cant_be_countered);
    engine
        .counter_stack_object("stack:red-bear", "counter", "player-0", false)
        .expect("the counter attempt completes");
    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(event_count(&engine, "counterPrevented"), 1);
}

#[test]
fn a_sacrificed_source_deals_the_coordinated_damage() {
    let rules = compiled(
        "Fuse Probe",
        "Creature - Goblin",
        "{R}: Sacrifice this creature and it deals 3 damage to target player or planeswalker.",
    );
    let rule = &rules[0];
    assert_eq!(rule["effects"][0]["kind"], "sacrificePermanent");
    assert_eq!(rule["effects"][1]["kind"], "dealDamage");
    let mut engine = test_engine(2);
    let mut definition = test_definition("fuse", "Creature - Goblin");
    definition.power = Some("1".to_string());
    definition.toughness = Some("1".to_string());
    definition.rules = rules.clone();
    let mut fuse = test_instance("fuse", definition, "player-0");
    fuse.summoning_sick = false;
    engine.state.players[0].battlefield = vec![fuse.clone()];
    let opponent_life = engine.state.players[1].life;
    resolve_from(
        &mut engine,
        fuse,
        "activatedAbility",
        rule,
        TargetRef::Player {
            player_id: "player-1".to_string(),
        },
    );
    assert!(engine.permanent_position("fuse").is_none());
    assert_eq!(engine.state.players[1].life, opponent_life - 3);
}
