use super::*;

const CREEPING_RENAISSANCE_TEXT: &str = "Choose a permanent type. Return all cards of the chosen type from your graveyard to your hand.\nFlashback {5}{G}{G} (You may cast this card from your graveyard for its flashback cost. Then exile it.)";

const PERMANENT_TYPES: [&str; 6] = [
    "Artifact",
    "Battle",
    "Creature",
    "Enchantment",
    "Land",
    "Planeswalker",
];

fn creeping_renaissance() -> CardDefinition {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Creeping Renaissance".to_string(),
        type_line: "Sorcery".to_string(),
        mana_cost: Some("{3}{G}{G}".to_string()),
        oracle_text: Some(CREEPING_RENAISSANCE_TEXT.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical");
    let mut definition = test_definition("creeping-renaissance", "Sorcery");
    definition.name = "Creeping Renaissance".to_string();
    definition.mana_cost = "{3}{G}{G}".to_string();
    definition.rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .collect();
    assert!(definition.rules.iter().all(rule_is_executable));
    definition
}

fn has_type(card: &CardInstance, card_type: &str) -> bool {
    card.definition
        .type_line
        .split(|character: char| !character.is_alphabetic())
        .any(|word| word == card_type)
}

/// Creeping Renaissance: the card-zone query reads the permanent type
/// chosen on resolution (CR 205.2a). Whatever type is chosen, every
/// returned card has it, every card left behind lacks it, and the zone
/// query never returns cards of two different types alone.
#[test]
fn creeping_renaissance_returns_exactly_the_cards_of_the_chosen_type() {
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].mana_pool = floating_mana(&["C", "C", "C", "G", "G"]);
    engine.state.players[0].hand = vec![test_instance(
        "creeping-renaissance",
        creeping_renaissance(),
        "player-0",
    )];
    engine.state.players[0].graveyard = vec![
        test_instance("relic", test_definition("relic", "Artifact"), "player-0"),
        test_instance(
            "bear",
            test_definition("bear", "Creature - Bear"),
            "player-0",
        ),
        test_instance(
            "second-bear",
            test_definition("second-bear", "Creature - Bear"),
            "player-0",
        ),
        test_instance("ritual", test_definition("ritual", "Instant"), "player-0"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("creeping-renaissance")
        })
        .expect("Creeping Renaissance is castable from hand");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("the spell is cast");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the spell resolves");

    let returned = engine.state.players[0]
        .hand
        .iter()
        .filter(|card| card.instance_id != "creeping-renaissance")
        .collect::<Vec<_>>();
    let remaining = engine.state.players[0]
        .graveyard
        .iter()
        .filter(|card| card.instance_id != "creeping-renaissance")
        .collect::<Vec<_>>();
    // The instant is never a permanent type's card.
    assert!(remaining.iter().any(|card| card.instance_id == "ritual"));
    assert_eq!(returned.len() + remaining.len(), 4);
    let chosen = PERMANENT_TYPES
        .iter()
        .copied()
        .filter(|card_type| {
            returned.iter().all(|card| has_type(card, card_type))
                && remaining.iter().all(|card| !has_type(card, card_type))
        })
        .collect::<Vec<_>>();
    assert!(
        !chosen.is_empty(),
        "returned {:?} and kept {:?} differ by no permanent type",
        returned
            .iter()
            .map(|card| &card.instance_id)
            .collect::<Vec<_>>(),
        remaining
            .iter()
            .map(|card| &card.instance_id)
            .collect::<Vec<_>>()
    );
    // Both creatures move together when the creature type is chosen.
    let bears_returned = returned
        .iter()
        .filter(|card| card.instance_id.ends_with("bear"))
        .count();
    assert!(bears_returned == 0 || bears_returned == 2);
}
