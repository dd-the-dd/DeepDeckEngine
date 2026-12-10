//! Real Oracle text -> primitive IR -> engine behavior for the cast-history
//! conditions: a spell's cast ordinal over the turn or the game (CR 601.2i),
//! the countered-spell history with the counterer's controller (CR 701.6)
//! and a temporary spell-set counter prohibition a resolving spell creates
//! (CR 611.2a).
use super::*;

fn parse_rules(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .collect::<Vec<_>>();
    for rule in &rules {
        assert!(rule_is_executable(rule), "{rule:#}");
    }
    rules
}

fn record_cast(engine: &mut GameEngine, stack_id: &str, player: &str, type_line: &str) {
    engine.record_event(
        "spellCast",
        Some(player.to_string()),
        Some(format!("card:{stack_id}")),
        json!({ "stackId": stack_id, "typeLine": type_line }),
    );
}

fn spell_on_stack(id: &str, controller: &str, type_line: &str) -> StackObject {
    StackObject {
        id: id.to_string(),
        controller: controller.to_string(),
        card: test_instance(
            &format!("card:{id}"),
            test_definition(&format!("card:{id}"), type_line),
            controller,
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

#[test]
fn once_upon_a_time_is_free_only_as_its_casters_first_spell_of_the_game() {
    let rules = parse_rules(
        "Once Upon a Time",
        "Instant",
        "{1}{G}",
        "If this spell is the first spell you've cast this game, you may cast it without paying its mana cost.\nLook at the top five cards of your library. You may reveal a creature or land card from among them and put the revealed card into your hand. Put the rest on the bottom of your library in a random order.",
    );
    let condition = rules[0]["ability"]["condition"].clone();
    assert_eq!(condition["kind"], "spellCastOrdinal", "{condition:#}");
    assert!(condition_supported(&condition));
    let mut engine = test_engine(2);
    // The spell being cast has no record yet: it takes the next position.
    let free = |engine: &GameEngine| {
        engine.condition_value_with_source(&condition, "player-0", &BTreeMap::new(), None)
    };
    assert!(free(&engine), "no spell cast yet this game");
    record_cast(&mut engine, "stack:opponent", "player-1", "Sorcery");
    assert!(free(&engine), "another player's spell is not the caster's");
    record_cast(&mut engine, "stack:first", "player-0", "Instant");
    assert!(!free(&engine), "a second spell of the caster");
    engine.state.turn_number += 1;
    assert!(!free(&engine), "the game period survives the turn boundary");
}

#[test]
fn a_resolving_spells_game_ordinal_reads_every_earlier_turn() {
    let mut engine = test_engine(2);
    record_cast(&mut engine, "stack:old", "player-0", "Sorcery");
    engine.state.turn_number += 1;
    record_cast(&mut engine, "stack:contact", "player-0", "Sorcery");
    let stack = spell_on_stack("stack:contact", "player-0", "Sorcery");
    engine.state.stack.push(stack.clone());
    let first_of_game = json!({
        "kind": "spellCastOrdinal",
        "spell": { "kind": "self" },
        "ordinal": 1,
        "period": "game",
    });
    let first_of_turn = json!({
        "kind": "spellCastOrdinal",
        "spell": { "kind": "self" },
        "ordinal": 1,
    });
    assert!(condition_supported(&first_of_game));
    let holds = |engine: &GameEngine, condition: &Value| {
        engine.runtime_condition_value(condition, &stack, &BTreeMap::new(), &stack.decisions)
    };
    assert!(
        !holds(&engine, &first_of_game),
        "a spell from an earlier turn"
    );
    assert!(
        holds(&engine, &first_of_turn),
        "the first spell of this turn"
    );
}

#[test]
fn summoning_trap_is_enabled_only_after_an_opponent_counters_your_creature_spell() {
    let rules = parse_rules(
        "Summoning Trap",
        "Instant \u{2014} Trap",
        "{4}{G}{G}",
        "If a creature spell you cast this turn was countered by a spell or ability an opponent controlled, you may pay {0} rather than pay this spell's mana cost.\nLook at the top seven cards of your library. You may put a creature card from among them onto the battlefield. Put the rest on the bottom of your library in any order.",
    );
    let condition = rules[0]["ability"]["condition"].clone();
    assert!(condition_supported(&condition), "{condition:#}");
    let mut engine = test_engine(2);
    let source = test_instance(
        "summoning-trap",
        test_definition("summoning-trap", "Instant - Trap"),
        "player-0",
    );
    let countered = |engine: &mut GameEngine, caster: &str, counterer: &str, type_line: &str| {
        engine.record_event(
            "spellCountered",
            Some(counterer.to_string()),
            Some("card:countered".to_string()),
            json!({
                "casterId": caster,
                "counterSourceControllerId": counterer,
                "typeLine": type_line,
            }),
        );
    };
    let enabled = |engine: &GameEngine| {
        engine.condition_value_with_source(&condition, "player-0", &BTreeMap::new(), Some(&source))
    };
    assert!(!enabled(&engine), "nothing was countered");
    countered(&mut engine, "player-0", "player-0", "Creature - Bear");
    assert!(!enabled(&engine), "countered by its own caster");
    countered(&mut engine, "player-0", "player-1", "Sorcery");
    assert!(!enabled(&engine), "not a creature spell");
    countered(&mut engine, "player-1", "player-1", "Creature - Bear");
    assert!(!enabled(&engine), "another caster's creature spell");
    countered(&mut engine, "player-0", "player-1", "Creature - Bear");
    assert!(enabled(&engine));
    engine.state.turn_number += 1;
    assert!(!enabled(&engine), "the history is this turn's");
}

#[test]
fn a_temporary_spell_set_counter_prohibition_protects_spells_already_on_the_stack() {
    let rules = parse_rules(
        "Probe Veil",
        "Instant",
        "{G}",
        "Draw a card if an opponent has cast a blue or black spell this turn. Spells you control can't be countered this turn. You and permanents you control gain hexproof until end of turn.",
    );
    let rule = rules[0].clone();
    let mut engine = test_engine(2);
    let mine = spell_on_stack("stack:mine", "player-0", "Creature - Bear");
    let theirs = spell_on_stack("stack:theirs", "player-1", "Creature - Bear");
    engine.state.stack.push(mine.clone());
    engine.state.stack.push(theirs.clone());
    assert!(!engine.stack_object_cant_be_countered(&mine));
    let mut definition = test_definition("probe-veil", "Instant");
    definition.rules = vec![rule.clone()];
    let veil = StackObject {
        id: "stack:veil".to_string(),
        controller: "player-0".to_string(),
        card: test_instance("probe-veil", definition, "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let hand = engine.state.players[0].hand.len();
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &veil,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the effect resolves");
    assert_eq!(
        engine.state.players[0].hand.len(),
        hand,
        "no opponent cast a blue or black spell"
    );
    assert!(engine.stack_object_cant_be_countered(&mine));
    assert!(!engine.stack_object_cant_be_countered(&theirs));
}
