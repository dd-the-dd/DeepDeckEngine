use super::*;

/// Grindstone's printed Oracle text: a restated mill result whose
/// threshold counts the largest group of milled cards sharing a color
/// (CR 105.2, 608.2c), read again by each repetition of the process.
const GRINDSTONE: &str = "{3}, {T}: Target player mills two cards. If two cards that share a color were milled this way, repeat this process.";

fn colored_card(id: &str, mana_cost: &str) -> CardInstance {
    let mut definition = test_definition(id, "Instant");
    definition.mana_cost = mana_cost.to_string();
    test_instance(id, definition, "player-1")
}

fn grindstone_rules() -> Vec<serde_json::Value> {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Grindstone".to_string(),
        type_line: "Artifact".to_string(),
        mana_cost: Some("{1}".to_string()),
        oracle_text: Some(GRINDSTONE.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical");
    let rules = parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("the ability emits primitive IR"))
        .collect::<Vec<_>>();
    assert_eq!(rules.len(), 1);
    let text = rules[0].to_string();
    assert!(text.contains("\"function\":\"mostCommon\""));
    assert!(text.contains("\"property\":\"colors\""));
    assert!(!text.contains("pendingActionResultObjects"));
    assert!(rules.iter().all(|rule| rule_is_executable(rule)));
    rules
}

/// Activates Grindstone targeting the opponent, whose library holds
/// `library` (in engine order), and resolves it.
fn grind(library: Vec<CardInstance>) -> GameEngine {
    let mut source = test_definition("grindstone", "Artifact");
    source.mana_cost = "{1}".to_string();
    source.rules = grindstone_rules();
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.players[0].mana_pool = (0..3)
        .map(|_| FloatingMana {
            symbol: "C".to_string(),
            spend_restriction: None,
        })
        .collect();
    engine.state.players[0].battlefield = vec![test_instance("grindstone", source, "player-0")];
    engine.state.players[1].library = library;
    engine.state.players[1].graveyard.clear();
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("grindstone")
                && action.targets.values().any(|target| {
                    *target
                        == TargetRef::Player {
                            player_id: "player-1".to_string(),
                        }
                })
        })
        .expect("Grindstone's activation targets the opponent");
    engine
        .apply_priority_action(&action, &mut RandomAi::seeded(5))
        .expect("the activation pays {3} and taps Grindstone");
    engine
        .resolve_top_stack(&mut RandomAi::seeded(6))
        .expect("the mill process resolves");
    engine
}

#[test]
fn grindstone_repeats_while_two_milled_cards_share_a_color() {
    // Symmetric, so either end may be the top of the library: two red
    // cards (repeat), then a blue and a green card (no shared color, stop).
    let engine = grind(vec![
        colored_card("red-a", "{R}"),
        colored_card("red-b", "{1}{R}"),
        colored_card("blue", "{U}"),
        colored_card("green", "{G}"),
        colored_card("red-c", "{2}{R}"),
        colored_card("red-d", "{R}{R}"),
    ]);
    assert_eq!(engine.state.players[1].graveyard.len(), 4);
    assert_eq!(engine.state.players[1].library.len(), 2);
}

#[test]
fn grindstone_stops_after_one_mill_without_a_shared_color() {
    // Colorless cards have no color to share (CR 105.2c): one mill only.
    let engine = grind(vec![
        colored_card("colorless-a", "{2}"),
        colored_card("colorless-b", "{3}"),
        colored_card("red-a", "{R}"),
        colored_card("red-b", "{R}"),
        colored_card("colorless-c", "{1}"),
        colored_card("colorless-d", "{4}"),
    ]);
    assert_eq!(engine.state.players[1].graveyard.len(), 2);
    assert_eq!(engine.state.players[1].library.len(), 4);
}
