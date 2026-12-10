//! Real Oracle text -> cast-history IR -> engine behavior for `another
//! spell named ~ this game` (CR 400.7, 601.2i): the spell's own cast record
//! is excluded, not every record of the physical card. A card cast earlier,
//! put into its library and drawn again is a new object, so its first cast
//! counts.
use super::*;

const APPROACH: &str = "Approach of the Second Sun";
const ORACLE: &str = "If this spell was cast from your hand and you've cast another spell named Approach of the Second Sun this game, you win the game. Otherwise, put Approach of the Second Sun into its owner's library seventh from the top and you gain 7 life.";

fn named_sorcery(instance_id: &str, name: &str, oracle: &str) -> CardInstance {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: "Sorcery".to_string(),
        mana_cost: Some("{0}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{oracle}");
    let mut definition = test_definition(instance_id, "Sorcery");
    definition.name = name.to_string();
    definition.rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect();
    test_instance(instance_id, definition, "player-0")
}

fn cast_and_resolve(engine: &mut GameEngine, instance_id: &str) {
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some(instance_id)
        })
        .expect("the spell can be cast from hand");
    engine
        .apply_priority_action(&cast, &mut EmeritusDecisionProvider)
        .expect("the spell is cast");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the spell resolves");
}

#[test]
fn a_recast_card_counts_its_earlier_object_but_not_its_own_cast() {
    let mut engine = test_engine(2);
    engine.state.players[0].hand = vec![
        named_sorcery("other", "Other Sorcery", "You gain 1 life."),
        named_sorcery("approach", APPROACH, ORACLE),
    ];
    // Near-miss: a spell with another name is no earlier Approach.
    cast_and_resolve(&mut engine, "other");
    cast_and_resolve(&mut engine, "approach");
    assert_eq!(engine.state.players[0].life, 28, "the otherwise branch");
    assert!(
        !engine.state.players[1].has_lost,
        "its own cast is excluded"
    );
    let player = &engine.state.players[0];
    assert!(
        player
            .library
            .iter()
            .any(|card| card.instance_id == "approach"),
        "library {:?} graveyard {:?} exile {:?} hand {:?} stack {:?}",
        player
            .library
            .iter()
            .map(|c| &c.instance_id)
            .collect::<Vec<_>>(),
        player
            .graveyard
            .iter()
            .map(|c| &c.instance_id)
            .collect::<Vec<_>>(),
        player
            .exile
            .iter()
            .map(|c| &c.instance_id)
            .collect::<Vec<_>>(),
        player
            .hand
            .iter()
            .map(|c| &c.instance_id)
            .collect::<Vec<_>>(),
        engine.state.stack.len(),
    );

    // CR 608.2n: seventh from the top of a five-card library is its bottom.
    assert_eq!(
        engine.state.players[0]
            .library
            .first()
            .map(|card| card.instance_id.as_str()),
        Some("approach")
    );
    // Drawing it makes a new object; its earlier cast is another spell.
    let library_size = engine.state.players[0].library.len();
    engine
        .draw_cards("player-0", library_size)
        .expect("the library is drawn");
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "approach")
    );
    cast_and_resolve(&mut engine, "approach");
    assert!(engine.state.players[1].has_lost, "the controller wins");
    assert_eq!(engine.state.players[0].life, 28, "no otherwise branch");
}
