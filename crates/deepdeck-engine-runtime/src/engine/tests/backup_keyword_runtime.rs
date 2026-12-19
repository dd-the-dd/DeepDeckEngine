//! Real Oracle text -> primitive IR -> engine behavior for Backup (CR
//! 702.165a): the entry trigger puts its counters on the chosen creature;
//! another creature also gains the abilities printed below the backup
//! ability until end of turn, and loses them at cleanup. The backup creature
//! itself gets the counters only.
use super::*;

const MAULER: &str = "Backup 2 (When this creature enters, put two +1/+1 counters on target creature. If that's another creature, it gains the following abilities until end of turn.)\nMenace\nWhenever this creature attacks, you gain 1 life.";

fn backup_creature() -> CardInstance {
    let mut definition = test_definition("backup-mauler", "Creature — Nightmare");
    definition.name = "Backup Mauler".to_string();
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Backup Mauler".to_string(),
        type_line: "Creature — Nightmare".to_string(),
        mana_cost: Some("{3}{B}".to_string()),
        oracle_text: Some(MAULER.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    // The keyword expansion is played as the rules of its definition.
    definition.rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .flat_map(|rule| crate::oracle::keyword_expansion_rules(&rule))
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect();
    test_instance("backup-mauler", definition, "player-0")
}

fn ally() -> CardInstance {
    test_instance(
        "ally-bear",
        test_definition("ally-bear", "Creature — Bear"),
        "player-0",
    )
}

fn granted_rules(engine: &GameEngine, id: &str) -> Vec<Value> {
    let (player, index) = engine
        .permanent_position(id)
        .expect("permanent on battlefield");
    engine.state.players[player].battlefield[index]
        .definition
        .rules
        .iter()
        .filter(|rule| rule.get("temporaryUntilTurn").is_some())
        .cloned()
        .collect()
}

fn plus_one_counters(engine: &GameEngine, id: &str) -> i32 {
    let (player, index) = engine
        .permanent_position(id)
        .expect("permanent on battlefield");
    engine.state.players[player].battlefield[index]
        .counters
        .get("+1/+1")
        .copied()
        .unwrap_or(0)
}

fn has_keyword(engine: &GameEngine, id: &str, keyword: &str) -> bool {
    let (player, index) = engine
        .permanent_position(id)
        .expect("permanent on battlefield");
    let permanent = engine.state.players[player].battlefield[index].clone();
    engine.permanent_has_keyword(&permanent, keyword)
}

/// Puts the backup creature's entry trigger on the stack with `target` as
/// its one target, then resolves it.
fn resolve_backup_onto(target: &str) -> GameEngine {
    let mut engine = test_engine(2);
    for player in &mut engine.state.players {
        player.battlefield.clear();
    }
    engine.state.players[0].battlefield = vec![backup_creature(), ally()];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let entering = engine.state.players[0].battlefield[0].clone();
    engine.enqueue_enter_battlefield_triggers(&entering);
    assert_eq!(engine.state.stack.len(), 1, "the backup trigger");
    let mut trigger = engine.state.stack.pop().expect("the backup trigger");
    // The trigger declares its one target as it is put on the stack (CR
    // 603.3d); the fixture makes that choice.
    let rule = trigger.ability_rule.clone().expect("the trigger's rule");
    let decisions = rule["declaration"]["decisions"]
        .as_array()
        .expect("the trigger declares its target");
    assert_eq!(decisions.len(), 1, "one target creature: {rule:#}");
    let slot = decisions[0]["id"].as_str().expect("the target slot");
    trigger.targets.insert(
        slot.to_string(),
        TargetRef::Permanent {
            instance_id: target.to_string(),
        },
    );
    engine.state.stack.push(trigger);
    designate_fixture_stack_targets(&mut engine);
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the backup trigger resolves");
    engine
}

#[test]
fn backup_onto_another_creature_grants_the_abilities_below_until_cleanup() {
    let mut engine = resolve_backup_onto("ally-bear");
    assert_eq!(plus_one_counters(&engine, "ally-bear"), 2);
    assert_eq!(plus_one_counters(&engine, "backup-mauler"), 0);
    let granted = granted_rules(&engine, "ally-bear");
    assert_eq!(
        granted.iter().map(value_kind).collect::<Vec<_>>(),
        [Some("keywordAbility"), Some("triggeredAbility")],
        "{granted:#?}"
    );
    assert!(has_keyword(&engine, "ally-bear", "menace"));

    // The granted trigger is the ally's own: it attacks, its controller
    // gains life through the ordinary event publisher.
    let life = engine.state.players[0].life;
    engine.enqueue_declared_attacker_triggers(&["ally-bear".to_string()]);
    assert_eq!(engine.state.stack.len(), 1);
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the granted trigger resolves");
    assert_eq!(engine.state.players[0].life, life + 1);

    engine
        .cleanup(&mut EmeritusDecisionProvider)
        .expect("end-of-turn cleanup succeeds");
    assert!(granted_rules(&engine, "ally-bear").is_empty());
    assert!(!has_keyword(&engine, "ally-bear", "menace"));
    assert_eq!(plus_one_counters(&engine, "ally-bear"), 2);
    engine.enqueue_declared_attacker_triggers(&["ally-bear".to_string()]);
    assert!(engine.state.stack.is_empty());
}

#[test]
fn backup_onto_itself_puts_the_counters_only() {
    let engine = resolve_backup_onto("backup-mauler");
    assert_eq!(plus_one_counters(&engine, "backup-mauler"), 2);
    assert_eq!(plus_one_counters(&engine, "ally-bear"), 0);
    assert!(granted_rules(&engine, "backup-mauler").is_empty());
    assert!(granted_rules(&engine, "ally-bear").is_empty());
    assert!(!has_keyword(&engine, "ally-bear", "menace"));
}
