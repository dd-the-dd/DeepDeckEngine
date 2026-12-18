use super::*;

const ORACLE: &str = "As an additional cost to cast this spell, blight X. X can't be greater than the greatest toughness among creatures you control. (Put X -1/-1 counters on a creature you control.)\nSoul Immolation deals X damage to each opponent and each creature they control.";

/// Soul Immolation: X is announced while casting, bounded by the greatest
/// toughness among the caster's creatures, paid as X -1/-1 counters on one
/// of them, and read again by the damage effect.
#[test]
fn announced_x_blight_is_bounded_paid_as_counters_and_read_by_the_spell() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Soul Immolation".to_string(),
        type_line: "Sorcery".to_string(),
        mana_cost: Some("{3}{R}{R}".to_string()),
        oracle_text: Some(ORACLE.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical");
    let rules = parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("each ability emits primitive IR"))
        .collect::<Vec<_>>();
    assert!(rules.iter().all(|rule| rule_is_executable(rule)));

    let mut spell_definition = test_definition("soul-immolation", "Sorcery");
    spell_definition.mana_cost = "{3}{R}{R}".to_string();
    spell_definition.rules = rules;
    let creature = |id: &str, power: &str, toughness: &str| {
        let mut definition = test_definition(id, "Creature");
        definition.power = Some(power.to_string());
        definition.toughness = Some(toughness.to_string());
        definition
    };

    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.players[0].mana_pool = (0..5)
        .map(|_| FloatingMana {
            symbol: "R".to_string(),
            spend_restriction: None,
        })
        .collect();
    engine.state.players[0].hand = vec![test_instance(
        "soul-immolation-instance",
        spell_definition,
        "player-0",
    )];
    engine.state.players[0].battlefield = vec![test_instance(
        "tall-creature",
        creature("tall-creature", "1", "4"),
        "player-0",
    )];
    engine.state.players[1].battlefield = vec![test_instance(
        "opposing-creature",
        creature("opposing-creature", "3", "3"),
        "player-1",
    )];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");

    let casts = engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("soul-immolation-instance")
        })
        .collect::<Vec<_>>();
    let announced = casts
        .iter()
        .filter_map(|action| action.decisions.get("xValue").and_then(Value::as_i64))
        .collect::<BTreeSet<_>>();
    assert_eq!(
        announced.iter().max(),
        Some(&4),
        "X is bounded by the greatest toughness among the caster's creatures"
    );
    let action = casts
        .into_iter()
        .find(|action| {
            action.decisions.get("xValue") == Some(&json!(3))
                && action.targets.get("blightCost1")
                    == Some(&TargetRef::Permanent {
                        instance_id: "tall-creature".to_string(),
                    })
        })
        .expect("a cast announcing X = 3 blights the tall creature");

    engine
        .apply_priority_action(&action, &mut RandomAi::seeded(21))
        .expect("the announced-X Blight declaration casts the spell");
    assert_eq!(engine.state.players[0].battlefield[0].counters["-1/-1"], 3);

    engine
        .resolve_top_stack(&mut RandomAi::seeded(22))
        .expect("Soul Immolation resolves");
    assert_eq!(engine.state.players[1].life, 17);
    assert_eq!(engine.state.players[0].life, 20);
    assert!(engine.state.players[1].battlefield.is_empty());
    assert_eq!(engine.state.players[0].battlefield.len(), 1);
}
