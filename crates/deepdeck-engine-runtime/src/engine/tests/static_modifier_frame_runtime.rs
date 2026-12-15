//! One legal-priority computation collects the battlefield static modifiers
//! once and shares them (`statics::StaticModifierFrame`); every other read
//! (another engine, the layer-6 grant collection, after the frame) collects
//! its own.
use super::*;

fn engine_with_an_anthem() -> GameEngine {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Fervor".to_string(),
        type_line: "Enchantment".to_string(),
        mana_cost: Some("{2}{R}".to_string()),
        oracle_text: Some("Creatures you control have haste.".to_string()),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0].rule.clone().expect("the anthem parses");
    let mut definition = test_definition("fervor", "Enchantment");
    definition.rules = vec![rule];
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        test_instance("fervor", definition, "player-0"),
        test_instance(
            "bear",
            test_definition("bear", "Creature - Bear"),
            "player-0",
        ),
    ];
    engine
}

fn collected_while(read: impl FnOnce()) -> usize {
    let before = statics::static_modifier_collections();
    read();
    statics::static_modifier_collections() - before
}

#[test]
fn a_frame_collects_the_static_modifiers_once_for_its_engine() {
    let engine = engine_with_an_anthem();
    let unframed = engine.battlefield_static_modifiers();
    assert!(!unframed.is_empty(), "the board has a static modifier");

    let frame = statics::StaticModifierFrame::enter(&engine);
    let collections = collected_while(|| {
        assert_eq!(engine.battlefield_static_modifiers(), unframed);
        assert_eq!(engine.battlefield_static_modifiers(), unframed);
    });
    assert_eq!(collections, 1, "the second read is shared");

    // A projected world is another engine: it reads its own board.
    let mut projected = engine.clone();
    projected.state.players[0].battlefield.remove(0);
    assert!(projected.battlefield_static_modifiers().is_empty());

    // The layer-6 grant collection hides granted statics: never shared.
    engine.collecting_rule_grants.set(true);
    assert_eq!(
        collected_while(|| {
            engine.battlefield_static_modifiers();
        }),
        1
    );
    engine.collecting_rule_grants.set(false);

    drop(frame);
    assert_eq!(
        collected_while(|| {
            engine.battlefield_static_modifiers();
        }),
        1,
        "without a frame every read collects"
    );
}

#[test]
fn a_legal_priority_computation_reads_the_shared_list() {
    let engine = engine_with_an_anthem();
    let bear = engine.state.players[0].battlefield[1].clone();
    assert!(engine.permanent_has_effective_keyword(&bear, "haste"));
    let unframed = engine.try_legal_priority_actions(0).unwrap();

    // The computation installs its own frame; inside an outer frame of the
    // same engine it reads the list collected once.
    let _frame = statics::StaticModifierFrame::enter(&engine);
    engine.battlefield_static_modifiers();
    let mut framed = Vec::new();
    let collections = collected_while(|| {
        framed = engine.try_legal_priority_actions(0).unwrap();
    });
    assert_eq!(framed, unframed);
    assert!(engine.permanent_has_effective_keyword(&bear, "haste"));
    assert_eq!(collections, 0, "the board's list is never rebuilt");
}
