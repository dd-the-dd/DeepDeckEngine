//! Runtime proof of the turn an extra-turn action creates (CR 500.7) and of
//! Cleave (CR 702.148), compiled from Alchemist's Gambit: the program binds
//! the extra turn it creates; `During that turn, damage can't be prevented`
//! applies during that turn only, and `At the beginning of that turn's end
//! step, you lose the game` waits for that turn's end step. Cast for its
//! cleave cost, the bracketed delayed trigger is removed.
use super::*;

const ORACLE: &str = "Cleave {4}{U}{U}{R} (You may cast this spell for its cleave cost. If you do, remove the words in square brackets.)\nTake an extra turn after this one. During that turn, damage can't be prevented. [At the beginning of that turn's end step, you lose the game.]\nExile Alchemist's Gambit.";

fn gambit_definition() -> CardDefinition {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Alchemist's Gambit".to_string(),
        type_line: "Sorcery".to_string(),
        mana_cost: Some("{1}{R}{R}".to_string()),
        oracle_text: Some(ORACLE.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical");
    let mut definition = test_definition("alchemists-gambit", "Sorcery");
    definition.name = "Alchemist's Gambit".to_string();
    definition.mana_cost = "{1}{R}{R}".to_string();
    definition.rules = parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("native ability emits a rule"))
        .collect();
    assert!(definition.rules.iter().all(rule_is_executable));
    definition
}

fn mana(symbols: &[&str]) -> Vec<FloatingMana> {
    symbols
        .iter()
        .map(|symbol| FloatingMana {
            symbol: (*symbol).to_string(),
            spend_restriction: None,
        })
        .collect()
}

/// Casts Gambit on turn 1 (normally or for its cleave cost) and resolves it.
fn cast_gambit(cleave: bool) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.players[0].mana_pool = if cleave {
        mana(&["C", "C", "C", "C", "U", "U", "R"])
    } else {
        mana(&["C", "R", "R"])
    };
    engine.state.players[0].hand = vec![test_instance(
        "alchemists-gambit",
        gambit_definition(),
        "player-0",
    )];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("alchemists-gambit")
                && action.decisions.get("useAlternativeCost") == Some(&Value::Bool(cleave))
        })
        .expect("the casting method is legal");
    if cleave {
        assert_eq!(
            cast.decisions.get("alternativeCostMode"),
            Some(&Value::String("cleave".to_string()))
        );
    }
    engine
        .apply_priority_action(&cast, &mut RandomAi::seeded(31501))
        .expect("cast Alchemist's Gambit");
    engine
        .resolve_top_stack(&mut RandomAi::seeded(31502))
        .expect("resolve Alchemist's Gambit");
    engine
}

fn damage_cant_be_prevented(engine: &GameEngine) -> bool {
    engine.has_ecc_static_ability("damageCannotBePrevented", None)
}

/// Ends the current turn and starts the next one in turn order.
fn begin_next_turn(engine: &mut GameEngine) {
    engine
        .pass_to_next_turn(&mut EmeritusDecisionProvider)
        .unwrap();
}

#[test]
fn normal_cast_loses_at_the_end_step_of_the_created_turn_only() {
    let mut engine = cast_gambit(false);
    // The rules wait for the created turn: none applies on this turn.
    assert!(!damage_cant_be_prevented(&engine));
    assert_eq!(
        engine.fire_delayed_step_triggers("endStep"),
        0,
        "this turn's end step is not the created turn's"
    );
    assert!(!engine.state.players[0].has_lost);

    begin_next_turn(&mut engine);
    assert_eq!(
        engine.state.active_player, 0,
        "the extra turn is taken next"
    );
    assert!(damage_cant_be_prevented(&engine));

    engine
        .run_next_turn(&mut RandomAi::seeded(31503), 10)
        .expect("the extra turn runs");
    assert!(
        engine.state.players[0].has_lost,
        "the controller loses at the end step of the created turn"
    );
}

#[test]
fn cleave_cast_takes_the_extra_turn_without_losing() {
    let mut engine = cast_gambit(true);
    assert!(!damage_cant_be_prevented(&engine));

    begin_next_turn(&mut engine);
    assert_eq!(
        engine.state.active_player, 0,
        "the extra turn is taken next"
    );
    assert!(damage_cant_be_prevented(&engine));

    engine
        .run_next_turn(&mut RandomAi::seeded(31504), 10)
        .expect("the extra turn runs");
    assert!(
        !engine.state.players[0].has_lost,
        "the cleaved spell has no delayed loss"
    );
    // The turn after the created turn: the window has ended.
    assert_eq!(engine.state.active_player, 1);
    assert!(!damage_cant_be_prevented(&engine));
}

const FIERCE_RETRIBUTION: &str = "Cleave {5}{W} (You may cast this spell for its cleave cost. If you do, remove the words in square brackets.)\nDestroy target [attacking] creature.";

/// The castings of Fierce Retribution legal against one non-attacking
/// opponent creature: the bracketed `attacking` restricts only the normal
/// reading's target (CR 702.148a).
fn fierce_retribution_casts() -> Vec<LegalAction> {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Fierce Retribution".to_string(),
        type_line: "Instant".to_string(),
        mana_cost: Some("{1}{W}".to_string()),
        oracle_text: Some(FIERCE_RETRIBUTION.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical");
    let mut definition = test_definition("fierce-retribution", "Instant");
    definition.mana_cost = "{1}{W}".to_string();
    definition.rules = parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("native ability emits a rule"))
        .collect();
    assert!(definition.rules.iter().all(rule_is_executable));
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.players[0].mana_pool = mana(&["C", "C", "C", "C", "C", "W"]);
    engine.state.players[0].hand =
        vec![test_instance("fierce-retribution", definition, "player-0")];
    engine.state.players[1].battlefield = vec![test_instance(
        "opponent-creature",
        test_definition("opponent-creature", "Creature"),
        "player-1",
    )];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("fierce-retribution")
        })
        .collect()
}

#[test]
fn cleave_removes_the_bracketed_target_restriction() {
    let casts = fierce_retribution_casts();
    assert!(
        casts
            .iter()
            .all(|action| action.decisions.get("useAlternativeCost") == Some(&Value::Bool(true))),
        "the normal reading needs an attacking creature"
    );
    assert!(casts.iter().any(|action| {
        action.targets.get("targetPermanent:cleave")
            == Some(&TargetRef::Permanent {
                instance_id: "opponent-creature".to_string(),
            })
    }));
}
