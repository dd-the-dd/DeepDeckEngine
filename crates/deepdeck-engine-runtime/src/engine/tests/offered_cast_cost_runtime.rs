use super::*;

fn parsed_rules(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> Vec<Value> {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{name} compiles");
    parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("each ability emits primitive IR"))
        .collect()
}

fn permanent(
    id: &str,
    name: &str,
    type_line: &str,
    mana_cost: &str,
    oracle: &str,
    owner: &str,
) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.name = name.to_string();
    definition.mana_cost = mana_cost.to_string();
    definition.rules = parsed_rules(name, type_line, mana_cost, oracle);
    test_instance(id, definition, owner)
}

fn hand_card(id: &str, type_line: &str, mana_cost: &str) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.mana_cost = mana_cost.to_string();
    if type_line == "Sorcery" {
        definition.rules = parsed_rules(id, type_line, mana_cost, "Draw a card.");
    }
    if type_line.starts_with("Creature") {
        definition.power = Some("2".to_string());
        definition.toughness = Some("2".to_string());
    }
    test_instance(id, definition, "player-0")
}

/// The cost a table shows for a playable card is the total cost (CR
/// 601.2f): Ruby Medallion's reduction for red spells and an opponent's
/// Thalia tax for noncreature spells both apply, and cancel out on a red
/// sorcery.
#[test]
fn an_offered_cast_reports_its_total_cost_after_taxes_and_reductions() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].battlefield = vec![permanent(
        "medallion",
        "Ruby Medallion",
        "Artifact",
        "{2}",
        "Red spells you cast cost {1} less to cast.",
        "player-0",
    )];
    engine.state.players[1].battlefield = vec![permanent(
        "thalia",
        "Thalia, Guardian of Thraben",
        "Legendary Creature \u{2014} Human Soldier",
        "{1}{W}",
        "First strike\nNoncreature spells cost {1} more to cast.",
        "player-1",
    )];
    engine.state.players[0].hand = vec![
        hand_card("red-sorcery", "Sorcery", "{2}{R}"),
        hand_card("red-bear", "Creature \u{2014} Bear", "{1}{R}"),
        hand_card("gadget", "Artifact", "{2}"),
    ];
    engine.state.players[0].mana_pool = (0..6)
        .map(|_| FloatingMana {
            symbol: "R".to_string(),
            spend_restriction: None,
        })
        .collect();
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");

    let actions = engine.legal_priority_actions(0);
    let cost = |card: &str| {
        let action = actions
            .iter()
            .find(|action| {
                action.kind == ActionKind::CastSpell
                    && action.card_instance_id.as_deref() == Some(card)
            })
            .unwrap_or_else(|| panic!("{card} can be cast"));
        engine.offered_cast_cost(action)
    };
    assert_eq!(cost("red-sorcery").as_deref(), Some("{2}{R}"));
    assert_eq!(cost("red-bear").as_deref(), Some("{R}"));
    assert_eq!(cost("gadget").as_deref(), Some("{3}"));
    let land = actions
        .iter()
        .find(|action| action.kind != ActionKind::CastSpell)
        .expect("a non-cast action is offered");
    assert_eq!(engine.offered_cast_cost(land), None);
}

#[test]
fn total_cost_components_combine_into_one_mana_cost() {
    let costs = |components: &[&str]| {
        super::super::casting_cost::combined_mana_cost(
            &components
                .iter()
                .map(|cost| cost.to_string())
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(costs(&["{1}{R}", "{1}"]), "{2}{R}");
    assert_eq!(costs(&["{R}", "{G}"]), "{R}{G}");
    assert_eq!(costs(&["{X}{R}"]), "{X}{R}");
    assert_eq!(costs(&[]), "{0}");
}
