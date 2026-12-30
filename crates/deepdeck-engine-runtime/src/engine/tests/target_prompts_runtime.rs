//! Glaring Aegis: the Aura may enchant any creature, its trigger may tap
//! only a creature an opponent controls, and the view says which is which.
use super::*;
use crate::engine::target_prompts::{candidates_phrase, quantity_phrase};

const GLARING_AEGIS_TEXT: &str = "Enchant creature\nWhen this Aura enters, tap target creature an opponent controls.\nEnchanted creature gets +1/+3.";

fn glaring_aegis() -> CardDefinition {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Glaring Aegis".to_string(),
        type_line: "Enchantment — Aura".to_string(),
        mana_cost: Some("{W}".to_string()),
        oracle_text: Some(GLARING_AEGIS_TEXT.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical");
    let mut definition = test_definition("glaring-aegis", "Enchantment — Aura");
    definition.name = "Glaring Aegis".to_string();
    definition.mana_cost = "{W}".to_string();
    definition.rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .collect();
    assert!(definition.rules.iter().all(rule_is_executable));
    definition
}

/// Answers every decision with its first option and keeps the trigger's
/// target decision with the state it was asked in.
#[derive(Default)]
struct TriggerTargetRecorder {
    requests: Vec<(GameState, EngineDecisionRequest)>,
}

impl DecisionProvider for TriggerTargetRecorder {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.id.starts_with("triggerTargets:") {
            self.requests.push((state.clone(), request.clone()));
        }
        Ok(0)
    }
}

fn permanent_id(target: Option<&TargetRef>) -> Option<&str> {
    match target? {
        TargetRef::Permanent { instance_id } => Some(instance_id.as_str()),
        _ => None,
    }
}

#[test]
fn glaring_aegis_enchants_any_creature_and_taps_only_an_opponents() {
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].hand = vec![test_instance("aegis", glaring_aegis(), "player-0")];
    engine.state.players[0].battlefield = vec![
        test_instance(
            "plains",
            test_definition("plains", "Basic Land - Plains"),
            "player-0",
        ),
        test_instance(
            "own-bear",
            test_definition("own-bear", "Creature - Bear"),
            "player-0",
        ),
    ];
    engine.state.players[1].battlefield = vec![test_instance(
        "opposing-dragon",
        test_definition("opposing-dragon", "Creature - Dragon"),
        "player-1",
    )];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");

    // Casting: the Aura may enchant a creature of either player.
    let casts = engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("aegis")
        })
        .collect::<Vec<_>>();
    let mut enchantable = casts
        .iter()
        .filter_map(|action| permanent_id(action.targets.get("enchantTarget")))
        .collect::<Vec<_>>();
    enchantable.sort_unstable();
    assert_eq!(enchantable, vec!["opposing-dragon", "own-bear"]);
    let priority = EngineDecisionRequest {
        decided_by_player_id: None,
        id: "priority".to_string(),
        kind: DecisionKind::Priority,
        player_id: "player-0".to_string(),
        source_card: None,
        source_card_instance_id: None,
        choice: None,
        options: casts.clone(),
    };
    let prompts = GameEngine::offered_target_prompts(&engine.state, &priority);
    for cast in &casts {
        assert_eq!(
            prompts[&cast.id],
            BTreeMap::from([(
                "enchantTarget".to_string(),
                "Enchant: choose a creature".to_string()
            )])
        );
    }

    // Enchanting its own creature, the trigger may tap only the opponent's.
    let cast = casts
        .into_iter()
        .find(|action| permanent_id(action.targets.get("enchantTarget")) == Some("own-bear"))
        .expect("Glaring Aegis can enchant its controller's creature");
    let mut provider = TriggerTargetRecorder::default();
    engine
        .apply_priority_action(&cast, &mut provider)
        .expect("Glaring Aegis is cast");
    engine
        .resolve_top_stack(&mut provider)
        .expect("Glaring Aegis resolves");
    engine
        .commit_pending_triggered_targets(&mut provider)
        .expect("the trigger's target is chosen");
    let (state, request) = provider
        .requests
        .first()
        .expect("the trigger's target is chosen");
    let tappable = request
        .options
        .iter()
        .map(|action| permanent_id(action.targets.get("targetPermanent")))
        .collect::<Vec<_>>();
    assert_eq!(tappable, vec![Some("opposing-dragon")]);
    let prompts = GameEngine::offered_target_prompts(state, request);
    assert_eq!(
        prompts[&request.options[0].id],
        BTreeMap::from([(
            "targetPermanent".to_string(),
            "Tap: choose a creature an opponent controls".to_string()
        )])
    );
}

#[test]
fn quantities_read_as_english() {
    assert_eq!(quantity_phrase("creature", 1, 1), "a creature");
    assert_eq!(quantity_phrase("artifact", 1, 1), "an artifact");
    assert_eq!(
        quantity_phrase("creature you control", 0, 1),
        "up to one creature you control"
    );
    assert_eq!(
        quantity_phrase("creature an opponent controls", 2, 2),
        "2 creatures an opponent controls"
    );
    assert_eq!(quantity_phrase("player", 0, 3), "up to 3 players");
}

#[test]
fn candidates_name_their_controller() {
    let candidates = json!({
        "kind": "permanents",
        "where": {"kind": "cardTypeContains", "value": "Creature"},
        "controller": {"kind": "opponentsOf", "player": {"kind": "controllerOf", "object": {"kind": "self"}}},
    });
    assert_eq!(
        candidates_phrase(&candidates),
        "creature an opponent controls"
    );
    assert_eq!(
        candidates_phrase(&json!({"kind": "permanents"})),
        "permanent"
    );
}

fn compiled(id: &str, name: &str, type_line: &str, mana_cost: &str, text: &str) -> CardDefinition {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{name}");
    let mut definition = test_definition(id, type_line);
    definition.name = name.to_string();
    definition.mana_cost = mana_cost.to_string();
    definition.rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .collect();
    definition
}

/// Banishing Knack gives Izzet Staticaster a second `{T}:` ability: each
/// is its own action, labeled with what it does and that it was
/// gained, and prompted with what its target is for.
#[test]
fn a_granted_tap_ability_is_a_distinct_labeled_action() {
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::PrecombatMain;
    let staticaster = compiled(
        "staticaster",
        "Izzet Staticaster",
        "Creature — Human Wizard",
        "{1}{U}{R}",
        "Flash\nHaste\n{T}: Izzet Staticaster deals 1 damage to target creature and each other creature with the same name as that permanent.",
    );
    let knack = compiled(
        "knack",
        "Banishing Knack",
        "Instant",
        "{U}",
        "Until end of turn, target creature gains \"{T}: Return target nonland permanent to its owner's hand.\"",
    );
    engine.state.players[0].hand = vec![test_instance("knack", knack, "player-0")];
    engine.state.players[0].battlefield = vec![
        test_instance(
            "island",
            test_definition("island", "Basic Land - Island"),
            "player-0",
        ),
        test_instance("staticaster", staticaster, "player-0"),
    ];
    engine.state.players[1].battlefield = vec![test_instance(
        "opposing-bear",
        test_definition("opposing-bear", "Creature - Bear"),
        "player-1",
    )];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let knack_cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && permanent_id(action.targets.get("targetPermanent")) == Some("staticaster")
        })
        .expect("Banishing Knack can target Izzet Staticaster");
    let mut provider = TriggerTargetRecorder::default();
    engine
        .apply_priority_action(&knack_cast, &mut provider)
        .expect("Banishing Knack is cast");
    engine
        .resolve_top_stack(&mut provider)
        .expect("Banishing Knack resolves");

    let activations = engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("staticaster")
        })
        .collect::<Vec<_>>();
    let printed = activations
        .iter()
        .filter(|action| action.decisions["abilityRuleIndex"] == 2)
        .collect::<Vec<_>>();
    let granted = activations
        .iter()
        .filter(|action| action.decisions["abilityRuleIndex"] == 3)
        .collect::<Vec<_>>();
    assert!(!printed.is_empty(), "{activations:#?}");
    assert!(!granted.is_empty(), "{activations:#?}");
    assert!(
        printed
            .iter()
            .all(|action| action.label == "Activate Izzet Staticaster: Deal damage")
    );
    assert!(
        granted
            .iter()
            .all(|action| action.label == "Activate Izzet Staticaster: Return to hand (gained)")
    );
    assert_eq!(printed.len() + granted.len(), activations.len());
    let request = EngineDecisionRequest {
        decided_by_player_id: None,
        id: "priority".to_string(),
        kind: DecisionKind::Priority,
        player_id: "player-0".to_string(),
        source_card: None,
        source_card_instance_id: None,
        choice: None,
        options: activations.clone(),
    };
    let prompts = GameEngine::offered_target_prompts(&engine.state, &request);
    for action in &printed {
        assert_eq!(
            prompts[&action.id]["targetPermanent"],
            "Deal damage: choose a creature"
        );
    }
    for action in &granted {
        assert_eq!(
            prompts[&action.id]["targetPermanent"],
            "Return to hand: choose a nonland permanent"
        );
    }
}
