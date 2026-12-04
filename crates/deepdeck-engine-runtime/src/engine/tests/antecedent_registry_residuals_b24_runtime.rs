use super::*;

// The singular antecedent registry at runtime: a cast that targets the
// source names the source as the permanent antecedent of `it` (CR 115.1,
// 608.2c), and a possessed source subject changes that source's base
// characteristics in layer 7b (CR 613.4b).

const HEROIC_TEXT: &str = "Heroic \u{2014} Whenever you cast a spell that targets this creature, put a +1/+1 counter on it.";
const BASE_STATS_TEXT: &str =
    "{1}: This creature's base power and toughness become 4/2 until end of turn.";
const BASE_POWER_TEXT: &str = "{1}: Until end of turn, this creature's base power becomes 5.";

struct First;
impl DecisionProvider for First {
    fn choose(&mut self, _: &GameState, _: &EngineDecisionRequest) -> Result<usize, EngineError> {
        Ok(0)
    }
}

fn parsed_rule(name: &str, type_line: &str, text: &str) -> Value {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rule = parsed.abilities[0].rule.clone().expect("canonical rule");
    assert!(rule_is_executable(&rule), "{rule:#}");
    rule
}

fn creature(engine: &mut GameEngine, id: &str) -> CardInstance {
    let mut card = test_instance(
        id,
        test_definition(id, "Creature \u{2014} Soldier"),
        "player-0",
    );
    engine
        .assign_new_object_incarnation(&mut card)
        .expect("admit test object");
    card
}

/// Resolves every effect of `rule` in order with one shared binding and
/// decision environment, as the resolving ability does.
fn resolve_rule(engine: &mut GameEngine, source: CardInstance, rule: &Value, ability_kind: &str) {
    let stack_object = StackObject {
        id: "stack:ability".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some(ability_kind.to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let effects = rule["effects"].as_array().expect("rule effects");
    let mut bindings = BTreeMap::new();
    let mut decisions = BTreeMap::new();
    for (index, effect) in effects.iter().enumerate() {
        engine
            .execute_effect(
                effect,
                effects.get(index + 1),
                &stack_object,
                &mut bindings,
                &mut decisions,
                &mut First,
            )
            .expect("the ability resolves");
    }
}

fn counters(engine: &GameEngine, id: &str) -> u32 {
    let (player, index) = engine.permanent_position(id).expect("on the battlefield");
    engine.state.players[player].battlefield[index]
        .counters
        .get("+1/+1")
        .copied()
        .unwrap_or(0) as u32
}

fn power_toughness(engine: &GameEngine, id: &str) -> (i32, i32) {
    let (player, index) = engine.permanent_position(id).expect("on the battlefield");
    let permanent = &engine.state.players[player].battlefield[index];
    (
        engine.current_power(permanent),
        engine.current_toughness(permanent),
    )
}

#[test]
fn heroic_counter_goes_on_the_targeted_source_not_another_creature() {
    let rule = parsed_rule(
        "Fixture Heroic",
        "Creature \u{2014} Human Soldier",
        HEROIC_TEXT,
    );
    let text = rule.to_string();
    assert!(!text.contains("triggeringPermanent"), "{rule:#}");
    let mut engine = test_engine(2);
    let source = creature(&mut engine, "hero");
    let other = creature(&mut engine, "bystander");
    engine.state.players[0].battlefield = vec![source.clone(), other];
    resolve_rule(&mut engine, source, &rule, "triggeredAbility");
    assert_eq!(counters(&engine, "hero"), 1, "{rule:#}");
    assert_eq!(counters(&engine, "bystander"), 0, "{rule:#}");
}

#[test]
fn possessed_source_base_stats_set_layer_7b_until_end_of_turn() {
    let rule = parsed_rule(
        "Fixture Meditator",
        "Creature \u{2014} Elf",
        BASE_STATS_TEXT,
    );
    assert!(
        rule.to_string().contains("setBasePowerToughness"),
        "{rule:#}"
    );
    let mut engine = test_engine(2);
    let source = creature(&mut engine, "meditator");
    engine.state.players[0].battlefield = vec![source.clone()];
    assert_eq!(power_toughness(&engine, "meditator"), (2, 2));
    resolve_rule(&mut engine, source, &rule, "activatedAbility");
    assert_eq!(power_toughness(&engine, "meditator"), (4, 2), "{rule:#}");
}

#[test]
fn possessed_source_base_power_alone_keeps_the_printed_toughness() {
    let rule = parsed_rule(
        "Fixture Saucer",
        "Creature \u{2014} Construct",
        BASE_POWER_TEXT,
    );
    assert!(rule.to_string().contains("setPower"), "{rule:#}");
    let mut engine = test_engine(2);
    let source = creature(&mut engine, "saucer");
    engine.state.players[0].battlefield = vec![source.clone()];
    resolve_rule(&mut engine, source, &rule, "activatedAbility");
    assert_eq!(power_toughness(&engine, "saucer"), (5, 2), "{rule:#}");
}
