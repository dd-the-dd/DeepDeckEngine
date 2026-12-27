//! Real Oracle text -> primitive IR -> engine behavior for batch 48 statics:
//! a resolution color choice that also offers colorless (CR 105.2c, 608.2d),
//! a boast allowance limited to its controller's turns (CR 702.142c, 606.3),
//! a land-play prohibition scoped to one zone (CR 305.1, 400.1) and a land
//! mana replacement that applies only from a minimum production (CR 106.8).
use super::*;

fn parsed_rules(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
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
        .collect()
}

/// The first value of `kind` anywhere in `value`, depth first.
fn find_kind<'a>(value: &'a Value, kind: &str) -> Option<&'a Value> {
    if value["kind"].as_str() == Some(kind) {
        return Some(value);
    }
    match value {
        Value::Object(fields) => fields.values().find_map(|child| find_kind(child, kind)),
        Value::Array(items) => items.iter().find_map(|child| find_kind(child, kind)),
        _ => None,
    }
}

fn permanent(id: &str, type_line: &str, rules: Vec<Value>, owner: &str) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.rules = rules;
    let mut instance = test_instance(id, definition, owner);
    instance.summoning_sick = false;
    instance
}

#[test]
fn colorless_or_a_chosen_color_offers_colorless_and_reads_it_as_no_color() {
    let rules = parsed_rules(
        "Giver of Runes",
        "Creature \u{2014} Kor Cleric",
        "{W}",
        "{T}: Another target creature you control gains protection from colorless or from the color of your choice until end of turn.",
    );
    assert!(rule_is_executable(&rules[0]), "{:#}", rules[0]);
    let choice = find_kind(&rules[0], "chooseColor").expect("the grant chooses a color");
    assert_eq!(choice["includeColorless"], json!(true));
    let grant = find_kind(&rules[0], "grantAbility").expect("the protection grant");
    let engine = test_engine(2);
    // `colorless` reads as the shared color-count predicate: no color.
    let colorless = BTreeMap::from([(
        choice["id"].as_str().expect("decision id").to_string(),
        json!(["colorless"]),
    )]);
    let read = engine.materialize_resolution_choices(grant, &colorless);
    let rendered = read.to_string();
    assert!(rendered.contains("colorCountOf"), "{rendered}");
    assert!(!rendered.contains("chosenColor"), "{rendered}");
    // A color keeps the ordinary color predicate.
    let red = BTreeMap::from([(
        choice["id"].as_str().expect("decision id").to_string(),
        json!(["red"]),
    )]);
    let read = engine.materialize_resolution_choices(grant, &red);
    let rendered = read.to_string();
    assert!(rendered.contains("\"colorContains\""), "{rendered}");
    assert!(!rendered.contains("colorCountOf"), "{rendered}");
}

fn boast_rule() -> Value {
    json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "abilityClass": "boast",
        "costs": [{ "kind": "payMana", "manaCost": "{1}" }],
        "effects": [],
        "activationLimit": { "kind": "oncePerTurn", "id": "boastAbility" },
    })
}

/// Records one boast activation as the apply path does: the first use, then
/// the next extra use an allowance grants.
fn record_boast_use(engine: &mut GameEngine) {
    let rule = boast_rule();
    let flag = format!("boastAbility:turn:{}", engine.state.turn_number);
    let boaster = engine.state.players[0].battlefield[0].clone();
    let flag = if boaster.flags.get(&flag) == Some(&true) {
        engine
            .next_additional_activation_flag(&boaster, &rule, &flag)
            .unwrap_or(flag)
    } else {
        flag
    };
    engine.state.players[0].battlefield[0]
        .flags
        .insert(flag, true);
}

#[test]
fn boast_twice_holds_only_during_its_controllers_turns() {
    let rules = parsed_rules(
        "Probe Storyteller",
        "Legendary Creature \u{2014} God",
        "{2}{R}",
        "Creatures you control can boast twice during each of your turns rather than once.",
    );
    assert!(rule_is_executable(&rules[0]), "{:#}", rules[0]);
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        permanent(
            "boaster",
            "Creature \u{2014} Human Warrior",
            vec![boast_rule()],
            "player-0",
        ),
        permanent(
            "storyteller",
            "Legendary Creature \u{2014} God",
            rules,
            "player-0",
        ),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let rule = boast_rule();
    engine.state.active_player = 0;
    record_boast_use(&mut engine);
    let boaster = engine.state.players[0].battlefield[0].clone();
    assert!(
        !engine.activation_limit_reached(&boaster, &rule, 0),
        "a second boast during its controller's turn"
    );
    // On another player's turn the allowance does not apply.
    engine.state.active_player = 1;
    assert!(
        engine.activation_limit_reached(&boaster, &rule, 0),
        "once only outside its controller's turns"
    );
    engine.state.active_player = 0;
    record_boast_use(&mut engine);
    let boaster = engine.state.players[0].battlefield[0].clone();
    assert!(
        engine.activation_limit_reached(&boaster, &rule, 0),
        "twice, not three times"
    );
}

#[test]
fn a_zone_scoped_land_play_prohibition_forbids_only_that_zone() {
    let rules = parsed_rules(
        "Probe Grave Lock",
        "Enchantment",
        "{1}{W}",
        "Your opponents can't play land cards from graveyards.",
    );
    assert!(rule_is_executable(&rules[0]), "{:#}", rules[0]);
    let modifier = find_kind(&rules[0], "prohibitPlayerAction").expect("the prohibition");
    assert_eq!(modifier["sourceZones"], json!(["graveyard"]));
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield =
        vec![permanent("grave-lock", "Enchantment", rules, "player-0")];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    assert!(engine.land_play_from_zone_prohibited("player-1", "graveyard"));
    assert!(!engine.land_play_from_zone_prohibited("player-1", "hand"));
    assert!(
        !engine.land_play_from_zone_prohibited("player-0", "graveyard"),
        "only the opponents"
    );
    // The scoped prohibition is not a prohibition of every land play.
    assert!(!engine.player_action_prohibited("player-1", "playLand"));
}

#[test]
fn a_trivial_minimum_production_is_refused() {
    let rules = parsed_rules(
        "Probe Damping Field",
        "Artifact",
        "{2}",
        "If a land is tapped for two or more mana, it produces {C} instead of any other type and amount.",
    );
    assert!(rule_is_executable(&rules[0]), "{:#}", rules[0]);
    // A minimum of one mana changes nothing: the validator refuses it.
    let mut trivial = rules[0].clone();
    trivial["modifiers"][0]["minimumAmount"] = json!(1);
    assert!(!rule_is_executable(&trivial));
}
