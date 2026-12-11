//! Runtime proofs of the coordinated `you and OBJECTS gain hexproof from
//! QUALITIES` grant (CR 702.11d, 115.4): the parsed program gives the
//! controller a player keyword grant and the controller's permanents a
//! temporary object grant that share one duration. A spell of a named
//! quality an opponent controls can't target either; a spell of another
//! quality, or the controller's own, still can; cleanup ends both halves.
//! Each rule is parsed from its Oracle text and certified executable first.
use super::*;

fn parsed_rules(name: &str, type_line: &str, text: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(String::new()),
        oracle_text: Some(text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(parsed.status, "canonical", "{text}: {:?}", parsed.abilities);
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{text}: {rule:#}"))
        .collect()
}

const VEIL_OF_SUMMER: &str = "Draw a card if an opponent has cast a blue or black spell this turn. Spells you control can't be countered this turn. You and permanents you control gain hexproof from blue and from black until end of turn. (You and they can't be the targets of blue or black spells or abilities your opponents control.)";

/// A one-target spell of `mana_cost` whose target slot reads `candidates`.
fn targeted_spell(id: &str, mana_cost: &str, candidates: Value) -> CardDefinition {
    let mut spell = test_definition(id, "Instant");
    spell.mana_cost = mana_cost.to_string();
    spell.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "kind": "chooseTargets",
                "id": "target",
                "minimum": 1,
                "maximum": 1,
                "candidates": candidates,
            }],
        },
        "effects": [],
    })];
    spell
}

fn creature_spell(id: &str, mana_cost: &str) -> CardDefinition {
    targeted_spell(
        id,
        mana_cost,
        json!({
            "kind": "permanents",
            "where": { "kind": "cardTypeContains", "value": "Creature" },
        }),
    )
}

fn player_spell(id: &str, mana_cost: &str) -> CardDefinition {
    targeted_spell(id, mana_cost, json!({ "kind": "players" }))
}

fn declaration_count(engine: &GameEngine, spell: &CardDefinition, caster: &str) -> usize {
    engine
        .declarations_for_card(spell, caster)
        .expect("spell declarations evaluate")
        .len()
}

/// Player 0 controls one creature and has resolved Veil of Summer's parsed
/// program.
fn engine_after_veil() -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield.push(test_instance(
        "protected-creature",
        test_definition("protected-creature", "Creature"),
        "player-0",
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let rules = parsed_rules("Veil of Summer", "Instant", VEIL_OF_SUMMER);
    let effects = Value::Array(
        rules[0]["effects"]
            .as_array()
            .expect("the spell has effects")
            .clone(),
    );
    let mut veil = test_definition("veil", "Instant");
    veil.rules = rules;
    let stack_object = StackObject {
        id: "stack:veil".to_string(),
        controller: "player-0".to_string(),
        card: test_instance("veil", veil, "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine
        .execute_effects(
            &effects,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("Veil of Summer's program resolves");
    engine
}

#[test]
fn opponent_blue_spells_cannot_target_the_controller_or_its_permanents() {
    let engine = engine_after_veil();
    // CR 702.11d: the opponent's blue spell has no legal creature target
    // (the only creature is protected) and only itself as a player target.
    assert_eq!(
        declaration_count(&engine, &creature_spell("blue-kill", "{U}"), "player-1"),
        0
    );
    assert_eq!(
        declaration_count(&engine, &player_spell("blue-mind", "{U}"), "player-1"),
        1
    );
    assert_eq!(
        declaration_count(&engine, &creature_spell("black-kill", "{B}"), "player-1"),
        0
    );
    // A red spell is not of a named quality: both targets stay legal.
    assert_eq!(
        declaration_count(&engine, &creature_spell("red-kill", "{R}"), "player-1"),
        1
    );
    assert_eq!(
        declaration_count(&engine, &player_spell("red-mind", "{R}"), "player-1"),
        2
    );
    // CR 702.11d: hexproof from a quality binds only opponents' sources.
    assert_eq!(
        declaration_count(&engine, &creature_spell("own-blue-kill", "{U}"), "player-0"),
        1
    );
    assert_eq!(
        declaration_count(&engine, &player_spell("own-blue-mind", "{U}"), "player-0"),
        2
    );
}

#[test]
fn the_coordinated_quality_grant_ends_at_cleanup() {
    let mut engine = engine_after_veil();
    engine
        .cleanup(&mut EmeritusDecisionProvider)
        .expect("cleanup completes");
    assert_eq!(
        declaration_count(&engine, &creature_spell("blue-kill", "{U}"), "player-1"),
        1
    );
    assert_eq!(
        declaration_count(&engine, &player_spell("blue-mind", "{U}"), "player-1"),
        2
    );
}

/// The unused combination: a single quality, creatures only, a new
/// sentence through the same shared readers and runtime checks.
#[test]
fn you_and_creatures_gain_hexproof_from_red_binds_red_spells_only() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield.push(test_instance(
        "protected-creature",
        test_definition("protected-creature", "Creature"),
        "player-0",
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let text = "You and creatures you control gain hexproof from red until end of turn.";
    let rules = parsed_rules("Coordinated quality grant source", "Instant", text);
    let effects = Value::Array(rules[0]["effects"].as_array().expect("effects").clone());
    let mut source = test_definition("grant-source", "Instant");
    source.rules = rules;
    let stack_object = StackObject {
        id: "stack:grant-source".to_string(),
        controller: "player-0".to_string(),
        card: test_instance("grant-source", source, "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine
        .execute_effects(
            &effects,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the coordinated grant resolves");
    assert_eq!(
        declaration_count(&engine, &creature_spell("red-kill", "{R}"), "player-1"),
        0
    );
    assert_eq!(
        declaration_count(&engine, &player_spell("red-mind", "{R}"), "player-1"),
        1
    );
    assert_eq!(
        declaration_count(&engine, &creature_spell("blue-kill", "{U}"), "player-1"),
        1
    );
}
