use super::*;

/// A spell definition compiled from its Oracle text: every rule must be
/// canonical and executable, so the runtime proof starts at the parser.
fn compiled_spell(
    id: &str,
    name: &str,
    type_line: &str,
    mana_cost: &str,
    text: &str,
) -> CardDefinition {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{name} should compile");
    let mut definition = test_definition(id, type_line);
    definition.name = name.to_string();
    definition.mana_cost = mana_cost.to_string();
    definition.rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .collect();
    assert!(definition.rules.iter().all(rule_is_executable));
    definition
}

fn colored_card(id: &str, mana_cost: &str) -> CardInstance {
    let mut definition = test_definition(id, "Sorcery");
    definition.mana_cost = mana_cost.to_string();
    test_instance(id, definition, "player-0")
}

fn main_phase_engine(mana: &[&str]) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].mana_pool = floating_mana(mana);
    // A 2/5 survives the damage the spells deal, so the marked damage is read.
    let mut creature = test_definition("opposing-creature", "Creature - Test");
    creature.toughness = Some("5".to_string());
    engine.state.players[1].battlefield =
        vec![test_instance("opposing-creature", creature, "player-1")];
    engine
}

fn casting_actions(engine: &GameEngine, spell_id: &str) -> Vec<LegalAction> {
    engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some(spell_id)
        })
        .collect()
}

fn declared(
    actions: &[LegalAction],
) -> Vec<(&BTreeMap<String, Value>, &BTreeMap<String, TargetRef>)> {
    actions
        .iter()
        .map(|action| (&action.decisions, &action.targets))
        .collect()
}

fn in_zone(cards: &[CardInstance], id: &str) -> bool {
    cards.iter().any(|card| card.instance_id == id)
}

const MARCH_TEXT: &str = "As an additional cost to cast this spell, you may exile any number of black cards from your hand. This spell costs {2} less to cast for each card exiled this way.\nMarch of Wretched Sorrow deals X damage to target creature or planeswalker and you gain X life.";

/// March of Wretched Sorrow: the caster announces how many black cards it
/// exiles from its hand (CR 601.2b) and the total cost is reduced by {2}
/// per exiled card when it is determined (CR 601.2f). With X = 2 and one
/// exiled card, {B} alone pays the spell.
#[test]
fn march_exiles_the_announced_cards_and_reduces_its_cost() {
    let spell = compiled_spell(
        "march",
        "March of Wretched Sorrow",
        "Instant",
        "{X}{B}",
        MARCH_TEXT,
    );
    let mut engine = main_phase_engine(&["B"]);
    engine.state.players[0].hand = vec![
        test_instance("march", spell, "player-0"),
        colored_card("black-payment", "{1}{B}"),
        colored_card("red-card", "{1}{R}"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");

    let actions = casting_actions(&engine, "march");
    // The red card is never a candidate: only black cards pay the cost.
    assert!(actions.iter().all(|action| {
        action.targets.values().all(|target| {
            !matches!(target, TargetRef::Card { instance_id } if instance_id == "red-card")
        })
    }));
    // Without an exiled card, {B} pays only X = 0.
    assert!(actions.iter().all(|action| {
        action.decisions.get("additionalCostChosenAmount") != Some(&Value::from(0))
            || action.decisions.get("xValue") == Some(&Value::from(0))
    }));
    let action = actions
        .iter()
        .find(|action| {
            action.decisions.get("additionalCostChosenAmount") == Some(&Value::from(1))
                && action.decisions.get("xValue") == Some(&Value::from(2))
                && action.targets.values().any(|target| {
                    matches!(target, TargetRef::Card { instance_id } if instance_id == "black-payment")
                })
                && action.targets.values().any(|target| {
                    matches!(target, TargetRef::Permanent { instance_id } if instance_id == "opposing-creature")
                })
        })
        .cloned()
        .unwrap_or_else(|| panic!("X = 2 with one exiled card: {:?}", declared(&actions)));

    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("one exiled black card pays {2} of the spell");
    assert!(engine.state.players[0].mana_pool.is_empty());
    assert!(in_zone(&engine.state.players[0].exile, "black-payment"));
    assert!(in_zone(&engine.state.players[0].hand, "red-card"));

    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the spell resolves with X = 2");
    assert_eq!(engine.state.players[0].life, 22);
}

/// Sonic Burst: the discard is random and happens while the cost is paid,
/// after the spell is on the stack (CR 601.2a, 701.9b). With no other card
/// in hand the cast is not offered (CR 118.3).
#[test]
fn sonic_burst_discards_a_random_card_and_needs_one() {
    let spell = || {
        compiled_spell(
            "sonic-burst",
            "Sonic Burst",
            "Instant",
            "{1}{R}",
            "As an additional cost to cast this spell, discard a card at random.\nSonic Burst deals 4 damage to any target.",
        )
    };

    let mut empty = main_phase_engine(&["C", "R"]);
    empty.state.players[0].hand = vec![test_instance("sonic-burst", spell(), "player-0")];
    empty
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    assert!(casting_actions(&empty, "sonic-burst").is_empty());

    let mut engine = main_phase_engine(&["C", "R"]);
    engine.state.players[0].hand = vec![
        test_instance("sonic-burst", spell(), "player-0"),
        colored_card("only-card", "{1}"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let actions = casting_actions(&engine, "sonic-burst");
    // The discarded card is never declared: it is selected at random.
    assert!(actions.iter().all(|action| {
        action.targets.values().all(|target| {
            !matches!(target, TargetRef::Card { instance_id } if instance_id == "only-card")
        })
    }));
    let action = actions
        .first()
        .cloned()
        .expect("one card in hand pays the random discard");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("the random discard is paid");
    assert!(engine.state.players[0].hand.is_empty());
    assert!(in_zone(&engine.state.players[0].graveyard, "only-card"));
    assert!(engine.state.events.iter().any(|event| {
        event.kind == "cardDiscarded" && event.card_instance_id.as_deref() == Some("only-card")
    }));
    assert!(
        engine
            .state
            .stack
            .iter()
            .any(|object| object.card.instance_id == "sonic-burst")
    );
}

/// Harvest Pyre has no {X} in its mana cost: its additional cost announces
/// X (CR 601.2b) and exiles exactly X cards from the graveyard, and its
/// effect reads the same X.
#[test]
fn harvest_pyre_exiles_x_graveyard_cards_for_x_damage() {
    let spell = compiled_spell(
        "harvest-pyre",
        "Harvest Pyre",
        "Instant",
        "{1}{R}",
        "As an additional cost to cast this spell, exile X cards from your graveyard.\nHarvest Pyre deals X damage to target creature.",
    );
    let mut engine = main_phase_engine(&["C", "R"]);
    engine.state.players[0].hand = vec![test_instance("harvest-pyre", spell, "player-0")];
    engine.state.players[0].graveyard = vec![
        colored_card("grave-a", "{1}"),
        colored_card("grave-b", "{1}"),
        colored_card("grave-c", "{1}"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");

    let actions = casting_actions(&engine, "harvest-pyre");
    // X never exceeds the graveyard: three cards bound the announcement.
    assert!(actions.iter().all(|action| {
        action
            .decisions
            .get("xValue")
            .and_then(Value::as_i64)
            .is_some_and(|x| (0..=3).contains(&x))
    }));
    let action = actions
        .iter()
        .find(|action| {
            action.decisions.get("xValue") == Some(&Value::from(2))
                && action.targets.values().any(|target| {
                    matches!(target, TargetRef::Permanent { instance_id } if instance_id == "opposing-creature")
                })
        })
        .cloned()
        .unwrap_or_else(|| panic!("X = 2 should be declared: {:?}", declared(&actions)));
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("two graveyard cards pay the cost");
    assert_eq!(engine.state.players[0].graveyard.len(), 1);
    assert_eq!(
        engine.state.players[0]
            .exile
            .iter()
            .filter(|card| card.instance_id.starts_with("grave-"))
            .count(),
        2
    );
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("two damage resolves");
    assert!(
        engine.state.players[1]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "opposing-creature" && card.damage_marked == 2)
    );
}
