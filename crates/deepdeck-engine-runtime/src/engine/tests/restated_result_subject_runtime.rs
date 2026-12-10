//! Real Oracle text -> restated-result subject IR -> engine behavior (CR
//! 608.2c, 611.2c): `Creatures dealt damage this way PREDICATE` is an
//! ordinary permanent operand (the producer's recorded objects filtered by
//! the noun), so any shared predicate applies to it. `can't be blocked` was
//! never written for this subject: the combination needs no frame of its own.
use super::*;

fn parsed_spell(instance_id: &str, oracle: &str) -> CardInstance {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Scorch".to_string(),
        type_line: "Sorcery".to_string(),
        mana_cost: Some("{0}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{oracle}");
    let mut definition = test_definition(instance_id, "Sorcery");
    definition.rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect();
    test_instance(instance_id, definition, "player-0")
}

fn creature(instance_id: &str, owner: &str) -> CardInstance {
    let mut definition = test_definition(instance_id, "Creature — Bear");
    definition.toughness = Some("3".to_string());
    test_instance(instance_id, definition, owner)
}

fn has_keyword(engine: &GameEngine, instance_id: &str, keyword: &str) -> bool {
    let (player, index) = engine
        .permanent_position(instance_id)
        .expect("the permanent is on the battlefield");
    let permanent = engine.state.players[player].battlefield[index].clone();
    engine.permanent_has_keyword(&permanent, keyword)
}

fn cast_at(engine: &mut GameEngine, spell: &str, target: &str) {
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some(spell)
                && action.targets.values().any(|chosen| {
                    matches!(chosen, TargetRef::Permanent { instance_id } if instance_id == target)
                })
        })
        .expect("the spell can be cast at the creature");
    engine
        .apply_priority_action(&cast, &mut EmeritusDecisionProvider)
        .expect("the spell is cast");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the spell resolves");
}

#[test]
fn a_damaged_creature_gains_an_unwritten_combination_of_the_shared_combat_clause() {
    let mut engine = test_engine(2);
    engine.state.players[0].hand = vec![parsed_spell(
        "scorch",
        "Test Scorch deals 1 damage to target creature. Creatures dealt damage this way can't be blocked this turn.",
    )];
    engine.state.players[0].battlefield = vec![creature("damaged", "player-0")];
    // Near-miss: a creature the action did not deal damage to.
    engine.state.players[1].battlefield = vec![creature("bystander", "player-1")];
    cast_at(&mut engine, "scorch", "damaged");
    assert!(has_keyword(&engine, "damaged", "cantBeBlocked"));
    assert!(!has_keyword(&engine, "bystander", "cantBeBlocked"));
}

#[test]
fn a_damaged_creature_cant_block_while_an_undamaged_one_can() {
    let mut engine = test_engine(2);
    engine.state.players[0].hand = vec![parsed_spell(
        "scorch",
        "Test Scorch deals 1 damage to target creature. A creature dealt damage this way can't block this turn.",
    )];
    engine.state.players[1].battlefield = vec![
        creature("damaged", "player-1"),
        creature("bystander", "player-1"),
    ];
    cast_at(&mut engine, "scorch", "damaged");
    assert!(has_keyword(&engine, "damaged", "cantBlock"));
    assert!(!has_keyword(&engine, "bystander", "cantBlock"));
}
