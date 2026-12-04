//! Runtime proofs of the batch-20 numeric readers: a cast record's spell
//! power (`that spell's power`, CR 208.1), the quantity a preposed
//! threshold condition measured (`if one or more creatures died this turn,
//! ... that many`), and a bound player's life (`half that player's life
//! total, rounded down`, CR 107.1a, 119.1).
use super::*;

fn parse_rule(card_name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> Value {
    let request = OracleCardParseRequest {
        card_name: card_name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: None,
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .name("numeric-genitive-b20-runtime-parser".to_string())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("runtime parser thread starts")
        .join()
        .expect("runtime parser thread completes");
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rule = parsed
        .abilities
        .last()
        .and_then(|ability| ability.rule.clone())
        .expect("the ability compiles to primitive IR");
    assert!(rule_is_executable(&rule), "{rule:#}");
    rule
}

fn collect_nodes<'a>(
    value: &'a Value,
    matches: &impl Fn(&Value) -> bool,
    out: &mut Vec<&'a Value>,
) {
    if matches(value) {
        out.push(value);
    }
    match value {
        Value::Array(items) => items
            .iter()
            .for_each(|item| collect_nodes(item, matches, out)),
        Value::Object(fields) => fields
            .values()
            .for_each(|field| collect_nodes(field, matches, out)),
        _ => {}
    }
}

fn nodes_of_kind<'a>(rule: &'a Value, kind: &str) -> Vec<&'a Value> {
    let mut out = Vec::new();
    collect_nodes(rule, &|node| node["kind"].as_str() == Some(kind), &mut out);
    out
}

fn reading_stack_object(decisions: BTreeMap<String, Value>) -> StackObject {
    StackObject {
        id: "stack:numeric-b20".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "numeric-b20-source",
            test_definition("numeric-b20-source", "Enchantment"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions,
        targets: BTreeMap::new(),
    }
}

/// `you gain life equal to that spell's power`: the amount is the power the
/// cast record wrote for the triggering spell, not the source's power.
#[test]
fn that_spells_power_reads_the_cast_record() {
    let rule = parse_rule(
        "Genitive Probe B",
        "Enchantment",
        "{2}{G}",
        "Whenever you cast a creature spell, you gain life equal to that spell's power.",
    );
    let mut readers = Vec::new();
    collect_nodes(
        &rule,
        &|node| {
            node["kind"].as_str() == Some("decisionResult")
                && node["decisionId"].as_str() == Some("triggeringSpellPower")
        },
        &mut readers,
    );
    let reader = readers
        .first()
        .copied()
        .cloned()
        .expect("the amount reads the cast record's spell power");
    let mut engine = test_engine(2);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let stack_object = reading_stack_object(BTreeMap::from([(
        "triggeringSpellPower".to_string(),
        Value::from(5),
    )]));
    assert_eq!(
        engine.runtime_numeric_expression(
            &reader,
            &stack_object,
            &BTreeMap::new(),
            &stack_object.decisions,
        ),
        Some(5)
    );
}

/// `if one or more creatures died this turn, draw that many cards`: the
/// quantity re-reads the exact measure the intervening condition compared,
/// so it is evaluated by the same history count at resolution.
#[test]
fn that_many_after_a_threshold_reads_the_condition_measure() {
    let rule = parse_rule(
        "Threshold Probe A",
        "Enchantment",
        "{2}{B}",
        "At the beginning of your end step, if one or more creatures died this turn, draw that many cards.",
    );
    let counts = nodes_of_kind(&rule, "countEventsThisTurn");
    assert!(
        counts.len() >= 2,
        "condition and quantity both count: {rule:#}"
    );
    assert!(
        counts.windows(2).all(|pair| pair[0] == pair[1]),
        "the quantity is the condition's own measure: {rule:#}"
    );
}

/// Heartless Hidetsugu: each player is dealt half their own life total,
/// rounded down; the amount is a bound player's life fact under a division
/// with the stated rounding.
#[test]
fn half_that_players_life_total_is_a_rounded_bound_life_fact() {
    let rule = parse_rule(
        "Heartless Hidetsugu",
        "Legendary Creature - Ogre Shaman",
        "{3}{R}{R}",
        "{T}: Heartless Hidetsugu deals damage to each player equal to half that player's life total, rounded down.",
    );
    assert!(
        nodes_of_kind(&rule, "divide").iter().any(|node| {
            node["round"].as_str() == Some("down")
                && node["left"]["kind"].as_str() == Some("lifeTotal")
        }),
        "half the bound player's life total, rounded down: {rule:#}"
    );
}

/// Rusting Golem's characteristic-defining ability reads the fade counters
/// on the creature itself (CR 604.3): `it` is the ability's own object.
#[test]
fn a_characteristic_defining_amount_reads_counters_on_its_own_object() {
    let rule = parse_rule(
        "Rusting Golem",
        "Artifact Creature - Golem",
        "{4}",
        "Fading 5 (This creature enters with five fade counters on it. At the beginning of your upkeep, remove a fade counter from it. If you can't, sacrifice it.)\nRusting Golem's power and toughness are each equal to the number of fade counters on it.",
    );
    let counts = nodes_of_kind(&rule, "countCounters");
    assert!(
        counts
            .iter()
            .any(|node| node["object"]["kind"].as_str() == Some("self")),
        "the counters are counted on the source itself: {rule:#}"
    );
}
