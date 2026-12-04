//! Runtime proofs of batch 19 cast/play and static permissions: a
//! once-each-turn alternative mana cost consumed then refused, a cast-frame
//! cost increase carried only by the frame's own casts, a loyalty limit
//! extended to twice each turn, and an instant-timing equip allowance.
use super::*;

fn self_ref() -> Value {
    json!({ "kind": "self" })
}

fn controller() -> Value {
    json!({ "kind": "controllerOf", "object": self_ref() })
}

fn battlefield_static(modifier: Value) -> Value {
    json!({
        "kind": "staticAbility",
        "source": self_ref(),
        "activeWhile": { "kind": "inZone", "object": self_ref(), "zone": { "kind": "battlefield" } },
        "modifiers": [modifier],
    })
}

fn permanent(id: &str, type_line: &str, rules: Vec<Value>, owner: &str) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.rules = rules;
    let mut instance = test_instance(id, definition, owner);
    instance.summoning_sick = false;
    instance
}

#[test]
fn once_each_turn_alternative_mana_cost_is_consumed_then_refused() {
    let mut engine = test_engine(2);
    // `Once each turn, you may pay {0} rather than pay the mana cost for a
    // colorless spell you cast from your hand.`: no turn restriction.
    let monolith = battlefield_static(json!({
        "kind": "castingPermission", "players": controller(), "sourceZone": "hand",
        "where": Value::Null, "withoutPayingManaCost": true, "asThoughFlash": false,
        "alternativeManaCost": "{0}", "onceEachTurn": true,
    }));
    assert!(rule_is_executable(&monolith));
    engine.state.players[0].battlefield = vec![permanent(
        "monolith",
        "Artifact",
        vec![monolith],
        "player-0",
    )];
    let first = test_instance("first", test_definition("first", "Artifact"), "player-0");
    let second = test_instance("second", test_definition("second", "Artifact"), "player-0");
    engine.state.players[0].hand = vec![first.clone(), second.clone()];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    // `Once each turn` is not `during each of your turns`.
    engine.state.active_player = 1;
    assert!(
        engine
            .battlefield_casting_permission("player-0", &first, "hand")
            .is_some(),
        "the permission is usable during another player's turn"
    );
    engine.state.active_player = 0;
    assert!(
        engine
            .battlefield_casting_permission("player-0", &first, "hand")
            .is_some()
    );
    engine.record_event(
        "spellCast",
        Some("player-0".to_string()),
        Some("first".to_string()),
        json!({ "decisions": { "staticCastingPermissionSource": "monolith" } }),
    );
    assert!(
        engine
            .battlefield_casting_permission("player-0", &second, "hand")
            .is_none(),
        "the source's permission was used this turn"
    );
}

#[test]
fn cast_frame_cost_increase_applies_only_to_the_frames_casts() {
    let mut engine = test_engine(2);
    let increase = json!({ "manaCost": "{2}", "casters": "any" });
    assert!(GameEngine::cast_frame_cost_increase_supported(&increase));
    assert!(!GameEngine::cast_frame_cost_increase_supported(
        &json!({ "manaCost": "{X}", "casters": "any" })
    ));
    // `A spell cast by an opponent this way`: never the frame's controller.
    let opponents = json!({ "manaCost": "{2}", "casters": "opponents" });
    assert_eq!(
        GameEngine::cast_frame_cost_increase_for(&opponents, "player-0", "player-0"),
        None
    );
    assert_eq!(
        GameEngine::cast_frame_cost_increase_for(&opponents, "player-1", "player-0"),
        Some("{2}".to_string())
    );
    // The resolving cast installs its increase for the cards it offers.
    let offered = test_instance("offered", test_definition("offered", "Sorcery"), "player-0");
    let other = test_instance("other", test_definition("other", "Sorcery"), "player-0");
    engine.state.permissions.push(json!({
        "kind": GameEngine::RESOLUTION_CAST_COST_INCREASE,
        "cardInstanceId": "offered",
        "playerId": "player-0",
        "sourceStackId": "stack-1",
        "manaCost": "{1}",
    }));
    let mut offered_decisions = BTreeMap::new();
    engine.record_resolution_cast_cost_increase(&offered, "player-0", &mut offered_decisions);
    let mut other_decisions = BTreeMap::new();
    engine.record_resolution_cast_cost_increase(&other, "player-0", &mut other_decisions);
    assert_eq!(
        GameEngine::cast_frame_cost_increases(&offered_decisions),
        vec!["{1}".to_string()]
    );
    assert!(GameEngine::cast_frame_cost_increases(&other_decisions).is_empty());
    // CR 601.2f: the increase joins the total cost of that cast only.
    let mut spell = test_definition("spell", "Sorcery");
    spell.mana_cost = "{1}{U}".to_string();
    let with_frame = engine
        .checked_casting_mana_costs(&spell, "player-0", &offered_decisions, None)
        .expect("the cost query is supported");
    let without_frame = engine
        .checked_casting_mana_costs(&spell, "player-0", &other_decisions, None)
        .expect("the cost query is supported");
    assert_eq!(without_frame, vec!["{1}{U}".to_string()]);
    assert_eq!(with_frame, vec!["{1}{U}".to_string(), "{1}".to_string()]);
}

fn loyalty_rule() -> Value {
    json!({
        "kind": "activatedAbility",
        "costs": [{ "kind": "payLoyalty", "amount": 1 }],
        "effects": [],
        "activationCondition": { "kind": "sorceryTiming" },
        "activationLimit": { "kind": "oncePerTurn", "id": "loyaltyAbility" },
    })
}

fn loyalty_engine(allowance: Option<Value>) -> GameEngine {
    let mut engine = test_engine(2);
    let walker = permanent(
        "walker",
        "Legendary Planeswalker \u{2014} Test",
        vec![loyalty_rule()],
        "player-0",
    );
    let mut battlefield = vec![walker];
    if let Some(allowance) = allowance {
        let rule = battlefield_static(allowance);
        assert!(rule_is_executable(&rule));
        battlefield.push(permanent("oath", "Enchantment", vec![rule], "player-0"));
    }
    engine.state.players[0].battlefield = battlefield;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

/// Records one activation of the walker's loyalty ability as the apply path
/// does: the first use, then the next extra use an allowance grants.
fn record_loyalty_use(engine: &mut GameEngine) {
    let rule = loyalty_rule();
    let flag = format!("loyaltyAbility:turn:{}", engine.state.turn_number);
    let walker = engine.state.players[0].battlefield[0].clone();
    let flag = if walker.flags.get(&flag) == Some(&true) {
        engine
            .next_additional_activation_flag(&walker, &rule, &flag)
            .unwrap_or(flag)
    } else {
        flag
    };
    engine.state.players[0].battlefield[0]
        .flags
        .insert(flag, true);
}

#[test]
fn loyalty_abilities_twice_each_turn_allow_exactly_one_more_use() {
    let allowance = json!({
        "kind": "additionalActivationsEachTurn",
        "abilities": { "excludesManaAbilities": true, "class": "loyalty" },
        "amount": 1,
    });
    let mut engine = loyalty_engine(Some(allowance));
    let rule = loyalty_rule();
    let walker = engine.state.players[0].battlefield[0].clone();
    assert!(!engine.activation_limit_reached(&walker, &rule, 0));
    record_loyalty_use(&mut engine);
    let walker = engine.state.players[0].battlefield[0].clone();
    assert!(
        !engine.activation_limit_reached(&walker, &rule, 0),
        "the allowance grants a second activation this turn"
    );
    record_loyalty_use(&mut engine);
    let walker = engine.state.players[0].battlefield[0].clone();
    assert!(
        engine.activation_limit_reached(&walker, &rule, 0),
        "twice each turn, not three times"
    );
    // A new turn starts a new count.
    engine.state.turn_number += 1;
    assert!(!engine.activation_limit_reached(&walker, &rule, 0));
}

#[test]
fn loyalty_abilities_without_an_allowance_stay_once_each_turn() {
    let mut engine = loyalty_engine(None);
    let rule = loyalty_rule();
    record_loyalty_use(&mut engine);
    let walker = engine.state.players[0].battlefield[0].clone();
    assert!(engine.activation_limit_reached(&walker, &rule, 0));
    assert_eq!(
        engine.next_additional_activation_flag(&walker, &rule, "loyaltyAbility:turn:1"),
        None
    );
}

#[test]
fn equip_instant_timing_allowance_belongs_to_its_controller_and_class() {
    let mut engine = test_engine(2);
    let shikari = battlefield_static(json!({
        "kind": "activateAsThoughInstant",
        "abilities": { "excludesManaAbilities": true, "class": "equip" },
    }));
    assert!(rule_is_executable(&shikari));
    engine.state.players[0].battlefield = vec![
        permanent(
            "shikari",
            "Creature \u{2014} Cat Soldier",
            vec![shikari],
            "player-0",
        ),
        permanent(
            "sword",
            "Artifact \u{2014} Equipment",
            Vec::new(),
            "player-0",
        ),
    ];
    engine.state.players[1].battlefield = vec![permanent(
        "axe",
        "Artifact \u{2014} Equipment",
        Vec::new(),
        "player-1",
    )];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let sword = engine.state.players[0].battlefield[1].clone();
    let axe = engine.state.players[1].battlefield[0].clone();
    assert!(engine.activation_instant_timing_allowed(&sword, Some("equip"), "player-0"));
    assert!(
        !engine.activation_instant_timing_allowed(&sword, Some("loyalty"), "player-0"),
        "only the named class"
    );
    assert!(
        !engine.activation_instant_timing_allowed(&axe, Some("equip"), "player-1"),
        "only the allowance's controller"
    );
    // A loyalty rule's sorcery timing is waived only by a loyalty allowance.
    assert!(!engine.rule_sorcery_timing_waived(&sword, &loyalty_rule(), "player-0"));
}
