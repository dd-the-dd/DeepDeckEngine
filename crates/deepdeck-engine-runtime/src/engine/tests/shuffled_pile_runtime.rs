//! Runtime proof of a pile exiled face down, shuffled and put back on top
//! of the library, compiled from Triumph of Saint Katherine: the whole pile
//! or nothing moves.
use super::*;

const ORACLE: &str = "Lifelink\nPraesidium Protectiva \u{2014} When this creature is put into your graveyard from the battlefield, exile it and the top six cards of your library in a face-down pile. If you do, shuffle that pile and put it back on top of your library.";

fn pile_rule() -> Value {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Triumph of Saint Katherine".to_string(),
        type_line: "Creature \u{2014} Human Warrior".to_string(),
        mana_cost: Some("{4}{W}".to_string()),
        oracle_text: Some(ORACLE.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical");
    let rule = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .find(|rule| rule["kind"] == "triggeredAbility")
        .expect("the triggered ability is read");
    assert!(rule_is_executable(&rule), "{rule:#}");
    rule
}

/// Resolves the trigger with `library_size` cards in the library and the
/// source in the graveyard or gone from it.
fn resolve(library_size: usize, source_in_graveyard: bool) -> GameEngine {
    let rule = pile_rule();
    let source = test_instance(
        "triumph",
        test_definition("triumph", "Creature - Human Warrior"),
        "player-0",
    );
    let mut engine = test_engine(2);
    engine.state.players[0].library = (0..library_size)
        .map(|index| {
            test_instance(
                &format!("card-{index}"),
                test_definition("card", "Instant"),
                "player-0",
            )
        })
        .collect();
    if source_in_graveyard {
        engine.state.players[0].graveyard.push(source.clone());
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let stack_object = StackObject {
        id: "stack:triumph".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine
        .execute_effects(
            &rule["effects"],
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the program resolves");
    engine
}

fn ids(cards: &[CardInstance]) -> Vec<String> {
    cards.iter().map(|card| card.instance_id.clone()).collect()
}

#[test]
fn the_pile_goes_back_on_top_of_the_library() {
    let engine = resolve(10, true);
    let player = &engine.state.players[0];
    assert!(player.graveyard.is_empty() && player.exile.is_empty());
    let library = ids(&player.library);
    // The library is kept bottom first: its four other cards don't move.
    assert_eq!(library[..4], ["card-0", "card-1", "card-2", "card-3"]);
    let pile = library[4..].iter().cloned().collect::<BTreeSet<_>>();
    let expected = (4..10)
        .map(|index| format!("card-{index}"))
        .chain(["triumph".to_string()])
        .collect::<BTreeSet<_>>();
    assert_eq!(pile, expected);
    assert!(
        player
            .library
            .iter()
            .all(|card| card.flags.get("faceDown") != Some(&true))
    );
    assert_eq!(
        engine
            .state
            .events
            .iter()
            .filter(|event| event.kind == "cardExiled")
            .count(),
        7
    );
}

/// Fewer than six cards, or the source gone from the graveyard: no card is
/// exiled and nothing moves.
#[test]
fn an_incomplete_pile_moves_nothing() {
    for (library_size, source_in_graveyard) in [(5, true), (10, false)] {
        let engine = resolve(library_size, source_in_graveyard);
        let player = &engine.state.players[0];
        assert_eq!(player.library.len(), library_size);
        assert_eq!(player.graveyard.len(), usize::from(source_in_graveyard));
        assert!(player.exile.is_empty());
        let expected = (0..library_size)
            .map(|index| format!("card-{index}"))
            .collect::<Vec<_>>();
        assert_eq!(ids(&player.library), expected);
    }
}
