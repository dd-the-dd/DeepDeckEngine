//! Batch 13 condition atoms compiled from real Oracle shapes run on the
//! engine conditions they lower to: the quantified state atom
//! (`two or more creatures are blocking it`, CR 509.1) is a related
//! permanent count anchored on the source, re-read continuously; the
//! definite genitive `the card's mana value` (CR 608.2c) reads the one card
//! an earlier action of the same program moved.
use super::*;

fn compiled(name: &str, type_line: &str, oracle: &str, power: Option<&str>) -> CardDefinition {
    let compilation = compile_playable_card(PlayableCardInput {
        id: name.to_ascii_lowercase().replace(' ', "-"),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: power.map(str::to_string),
        toughness: power.map(str::to_string),
        oracle: OracleCardParseRequest {
            card_name: name.to_string(),
            type_line: type_line.to_string(),
            mana_cost: Some("{1}{U}".to_string()),
            oracle_text: Some(oracle.to_string()),
            layout: Some("normal".to_string()),
            faces: Vec::new(),
        },
    })
    .expect("the card compiles");
    assert_eq!(
        compilation.engine_status, "executable",
        "{name}: {:#?}",
        compilation.parser_result.diagnostics
    );
    compilation.card
}

fn creature(id: &str, mana_cost: &str, controller: &str) -> CardInstance {
    let mut definition = test_definition(id, "Creature \u{2014} Bear");
    definition.mana_cost = mana_cost.to_string();
    definition.power = Some("2".to_string());
    definition.toughness = Some("2".to_string());
    test_instance(id, definition, controller)
}

fn source_power(engine: &GameEngine, id: &str) -> i32 {
    GameEngine::effective_power_toughness(&engine.state)[id].current_power
}

/// `This creature gets -2/-0 as long as two or more creatures are blocking
/// it.` (Rampaging Cyclops): the count of creatures blocking the source is
/// re-read on every query; one blocker leaves the creature unchanged, a
/// second one applies the modifier, and the end of the blocks removes it.
#[cfg(any(not(feature = "ci-test-partition"), feature = "ci-unit-tests-3"))]
#[test]
fn quantified_blockers_of_the_source_toggle_its_static_modifier() {
    let cyclops = compiled(
        "Rampaging Cyclops",
        "Creature \u{2014} Cyclops",
        "This creature gets -2/-0 as long as two or more creatures are blocking it.",
        Some("4"),
    );
    let mut engine = test_engine(2);
    let mut source = test_instance("cyclops", cyclops, "player-0");
    source.flags.insert("attacking".to_string(), true);
    engine.state.players[0].battlefield.push(source);
    for id in ["blocker-a", "blocker-b"] {
        let mut blocker = creature(id, "{1}", "player-1");
        blocker.flags.insert("blocking".to_string(), true);
        engine.state.players[1].battlefield.push(blocker);
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    assert_eq!(source_power(&engine, "cyclops"), 4, "no blocks yet");

    engine.state.combat.blockers.push(DeclaredBlocker {
        attacker_id: "cyclops".to_string(),
        blocker_id: "blocker-a".to_string(),
    });
    assert_eq!(
        source_power(&engine, "cyclops"),
        4,
        "one blocker is not two"
    );

    engine.state.combat.blockers.push(DeclaredBlocker {
        attacker_id: "cyclops".to_string(),
        blocker_id: "blocker-b".to_string(),
    });
    assert_eq!(
        source_power(&engine, "cyclops"),
        2,
        "two blockers apply -2/-0"
    );

    engine.state.combat.blockers.clear();
    assert_eq!(source_power(&engine, "cyclops"), 4, "nothing is latched");
}

/// `Exile the top card of your library. If the card's mana value is 2 or
/// less, you gain 2 life.`: the definite genitive names the exiled card,
/// read where the exile put it.
#[cfg(any(not(feature = "ci-test-partition"), feature = "ci-unit-tests-3"))]
#[test]
fn definite_genitive_reads_the_card_the_program_exiled() {
    let spell = compiled(
        "Genitive Probe",
        "Sorcery",
        "Exile the top card of your library. If the card's mana value is 2 or less, you gain 2 life.",
        None,
    );
    for (top_cost, gained) in [("{1}", 2), ("{4}", 0)] {
        let mut engine = test_engine(2);
        engine.state.step = GameStep::PrecombatMain;
        engine.state.active_player = 0;
        engine.state.players[0].mana_pool = ["C", "U"]
            .into_iter()
            .map(|symbol| FloatingMana {
                symbol: symbol.to_string(),
                spend_restriction: None,
            })
            .collect();
        engine.state.players[0].hand = vec![test_instance("spell", spell.clone(), "player-0")];
        engine.state.players[0].library = vec![creature("top-card", top_cost, "player-0")];
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        let life = engine.state.players[0].life;
        let cast = engine
            .legal_priority_actions(0)
            .into_iter()
            .find(|action| {
                action.kind == ActionKind::CastSpell
                    && action.card_instance_id.as_deref() == Some("spell")
            })
            .expect("the spell can be cast");
        engine
            .apply_priority_action(&cast, &mut RandomAi::seeded(5))
            .expect("cast the spell");
        engine
            .resolve_top_stack(&mut RandomAi::seeded(6))
            .expect("resolve the spell");
        assert!(
            engine.state.players[0]
                .exile
                .iter()
                .any(|card| card.instance_id == "top-card"),
            "the top card is exiled"
        );
        assert_eq!(
            engine.state.players[0].life - life,
            gained,
            "top card cost {top_cost}"
        );
    }
}
