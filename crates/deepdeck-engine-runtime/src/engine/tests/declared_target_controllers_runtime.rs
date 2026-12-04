use super::*;

const MUTINY_TEXT: &str = "Target creature an opponent controls deals damage equal to its power to another target creature that player controls.";

fn mutiny() -> CardDefinition {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Mutiny".to_string(),
        type_line: "Sorcery".to_string(),
        mana_cost: Some("{R}".to_string()),
        oracle_text: Some(MUTINY_TEXT.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical");
    let mut definition = test_definition("mutiny", "Sorcery");
    definition.name = "Mutiny".to_string();
    definition.mana_cost = "{R}".to_string();
    definition.rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .collect();
    assert!(definition.rules.iter().all(rule_is_executable));
    definition
}

fn creature(id: &str, owner: &str) -> CardInstance {
    test_instance(id, test_definition(id, "Creature - Test"), owner)
}

fn permanent_id(target: Option<&TargetRef>) -> Option<&str> {
    match target? {
        TargetRef::Permanent { instance_id } => Some(instance_id.as_str()),
        _ => None,
    }
}

fn controller_of<'a>(engine: &'a GameEngine, id: &str) -> &'a str {
    engine
        .state
        .players
        .iter()
        .flat_map(|player| player.battlefield.iter())
        .find(|card| card.instance_id == id)
        .map(|card| card.controller.as_str())
        .expect("a permanent of the fixture")
}

/// Mutiny: the second target is chosen after the first and must be
/// controlled by the first target's controller (CR 601.2c). With two
/// opponents, no declaration pairs creatures of different players, and the
/// caster's own creature is never the second target.
#[test]
fn mutiny_second_target_is_controlled_by_the_first_targets_controller() {
    let mut engine = test_engine(3);
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].mana_pool = floating_mana(&["R"]);
    engine.state.players[0].hand = vec![test_instance("mutiny", mutiny(), "player-0")];
    engine.state.players[0].battlefield = vec![creature("own-creature", "player-0")];
    engine.state.players[1].battlefield = vec![
        creature("first-opponent-a", "player-1"),
        creature("first-opponent-b", "player-1"),
    ];
    engine.state.players[2].battlefield = vec![creature("second-opponent", "player-2")];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");

    let actions = engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("mutiny")
        })
        .collect::<Vec<_>>();
    let pairs = actions
        .iter()
        .map(|action| {
            (
                permanent_id(action.targets.get("targetPermanent1")).expect("first target"),
                permanent_id(action.targets.get("targetPermanent2")).expect("second target"),
            )
        })
        .collect::<Vec<_>>();
    assert!(!pairs.is_empty());
    for (first, second) in &pairs {
        assert_ne!(first, second);
        assert_eq!(
            controller_of(&engine, first),
            controller_of(&engine, second)
        );
        assert_ne!(*first, "own-creature");
    }
    // The lone creature of the second opponent has no partner.
    assert!(pairs.iter().all(|(first, _)| *first != "second-opponent"));
    assert!(pairs.contains(&("first-opponent-a", "first-opponent-b")));

    let action = actions
        .iter()
        .find(|action| {
            permanent_id(action.targets.get("targetPermanent1")) == Some("first-opponent-a")
        })
        .cloned()
        .expect("first-opponent-a can be the first target");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("Mutiny is cast");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("Mutiny resolves");
    // Two damage (the first target's power): marked on the 2/2, or the
    // 2/2 already died to it.
    let marked = engine.state.players[1]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "first-opponent-b")
        .map(|card| card.damage_marked);
    let died = engine.state.players[1]
        .graveyard
        .iter()
        .any(|card| card.instance_id == "first-opponent-b");
    assert!(marked == Some(2) || (marked.is_none() && died));
}
