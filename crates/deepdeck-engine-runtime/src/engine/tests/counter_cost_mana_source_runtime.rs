use super::*;

const SANDSTONE_NEEDLE: &str = "This land enters tapped with two depletion counters on it.\n{T}, Remove a depletion counter from this land: Add {R}{R}. If there are no depletion counters on this land, sacrifice it.";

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
    let rules = parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("each ability emits primitive IR"))
        .collect::<Vec<_>>();
    assert!(rules.iter().all(|rule| rule_is_executable(rule)));
    rules
}

fn needle(id: &str, depletion: i32) -> CardInstance {
    let mut definition = test_definition("sandstone-needle", "Land");
    definition.name = "Sandstone Needle".to_string();
    definition.rules = parsed_rules("Sandstone Needle", "Land", "", SANDSTONE_NEEDLE);
    let mut instance = test_instance(id, definition, "player-0");
    instance.counters.insert("depletion".to_string(), depletion);
    instance
}

/// A mana ability whose cost also removes a counter (Sandstone Needle,
/// CR 605.1a) is a usable source: with it as the only source, the spell it
/// pays for is offered, and casting it pays with that ability.
#[test]
fn a_counter_cost_mana_ability_pays_for_an_offered_spell() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].battlefield = vec![needle("needle", 2)];
    let mut spell = test_definition("red-bear", "Creature \u{2014} Bear");
    spell.mana_cost = "{1}{R}".to_string();
    spell.power = Some("2".to_string());
    spell.toughness = Some("2".to_string());
    engine.state.players[0].hand = vec![test_instance("red-bear", spell, "player-0")];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");

    let actions = engine.legal_priority_actions(0);
    assert!(
        actions
            .iter()
            .any(|action| action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("needle")),
        "the counter-cost mana ability is offered: {:?}",
        actions
            .iter()
            .map(|a| (&a.kind, &a.label))
            .collect::<Vec<_>>()
    );
    let cast = actions
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("red-bear")
        })
        .unwrap_or_else(|| {
            panic!(
                "the spell the needle pays for is offered; needle IR: {}",
                serde_json::to_string(&engine.state.players[0].battlefield[0].definition.rules)
                    .unwrap()
            )
        });
    engine
        .apply_priority_action(&cast, &mut RandomAi::seeded(5))
        .expect("cast the spell with the needle's mana");
    let needle = &engine.state.players[0].battlefield[0];
    assert!(needle.tapped);
    assert_eq!(needle.counters.get("depletion"), Some(&1));
}

/// Near miss: a counter-cost mana ability whose followup the player may
/// want to choose (drawing a card) is not a forced drawback, so automatic
/// payment does not activate it on its own.
#[test]
fn a_counter_cost_mana_ability_with_a_chosen_followup_stays_explicit() {
    let mut definition = test_definition("drawing-needle", "Land");
    definition.rules = parsed_rules(
        "Drawing Needle",
        "Land",
        "",
        "This land enters tapped with two depletion counters on it.\n{T}, Remove a depletion counter from this land: Add {R}{R}. Draw a card.",
    );
    let mut source = test_instance("needle", definition, "player-0");
    source.counters.insert("depletion".to_string(), 2);
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].battlefield = vec![source];
    let mut spell = test_definition("red-bear", "Creature \u{2014} Bear");
    spell.mana_cost = "{1}{R}".to_string();
    engine.state.players[0].hand = vec![test_instance("red-bear", spell, "player-0")];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");

    let actions = engine.legal_priority_actions(0);
    assert!(actions.iter().any(|action| {
        action.kind == ActionKind::ActivateAbility
            && action.card_instance_id.as_deref() == Some("needle")
    }));
    assert!(!actions.iter().any(|action| {
        action.kind == ActionKind::CastSpell
            && action.card_instance_id.as_deref() == Some("red-bear")
    }));
}
