//! Spell cost frames (CR 601.2f): real Oracle text -> IR -> total cost.
//! Spell-population increases with the caster-turn exception, the total-cost
//! floor after reductions, target-of-target reductions, event-history
//! reduction amounts and X declared by the pitched card's mana value.
use super::*;

fn parsed_definition(id: &str, type_line: &str, mana_cost: &str, oracle: &str) -> CardDefinition {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: id.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let mut definition = test_definition(id, type_line);
    definition.mana_cost = mana_cost.to_string();
    definition.rules = parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("canonical rule"))
        .collect();
    assert!(definition.rules.iter().all(rule_is_executable));
    definition
}

fn spell(id: &str, mana_cost: &str) -> CardDefinition {
    let mut definition = test_definition(id, "Sorcery");
    definition.mana_cost = mana_cost.to_string();
    definition
}

/// The mana value of a determined total cost.
fn total(costs: &[String]) -> i32 {
    costs
        .iter()
        .flat_map(|cost| cost.split('}'))
        .filter_map(|symbol| symbol.strip_prefix('{'))
        .map(|symbol| symbol.parse::<i32>().unwrap_or(1))
        .sum()
}

const DEFENSE_GRID: &str = "Each spell costs {3} more to cast except during its controller's turn.";
const TRINISPHERE: &str = "As long as this artifact is untapped, each spell that would cost less than three mana to cast costs three mana to cast. (Additional mana in the cost may be paid with any color of mana or colorless mana. For example, a spell that would cost {1}{B} to cast costs {2}{B} to cast instead.)";

#[test]
fn defense_grid_taxes_spells_only_outside_their_controllers_turn() {
    let grid = parsed_definition("defense-grid", "Artifact", "{2}", DEFENSE_GRID);
    let mut engine = test_engine(2);
    engine.state.players[1].battlefield = vec![test_instance("defense-grid", grid, "player-1")];
    let probe = spell("probe", "{1}");
    // Player 0's own turn: no tax; the opponent casting on it pays {3}.
    let active = engine.state.players[engine.state.active_player].id.clone();
    let other = engine
        .state
        .players
        .iter()
        .find(|player| player.id != active)
        .expect("two players")
        .id
        .clone();
    assert_eq!(
        total(&engine.casting_mana_costs(&probe, &active, &BTreeMap::new())),
        1
    );
    assert_eq!(
        total(&engine.casting_mana_costs(&probe, &other, &BTreeMap::new())),
        4
    );
}

#[test]
fn trinisphere_raises_cheap_and_reduced_spells_to_three_while_untapped() {
    let trinisphere = parsed_definition("trinisphere", "Artifact", "{3}", TRINISPHERE);
    let mut engine = test_engine(2);
    engine.state.players[1].battlefield =
        vec![test_instance("trinisphere", trinisphere, "player-1")];
    let one = spell("one-drop", "{1}");
    assert_eq!(
        total(&engine.casting_mana_costs(&one, "player-0", &BTreeMap::new())),
        3
    );
    // A spell above the floor is unchanged.
    let five = spell("five-drop", "{5}");
    assert_eq!(
        total(&engine.casting_mana_costs(&five, "player-0", &BTreeMap::new())),
        5
    );
    // CR 601.2f: the floor applies after the reduction ({5} - {4} -> 3).
    let mut reduced = spell("reduced", "{5}");
    reduced.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "stackOrCast" }
        },
        "modifiers": [{
            "kind": "reduceOwnGenericCastingCost",
            "amount": { "kind": "integer", "value": 4 }
        }]
    })];
    assert_eq!(
        total(&engine.casting_mana_costs(&reduced, "player-0", &BTreeMap::new())),
        3
    );
    // The leading gate: a tapped Trinisphere applies no floor.
    engine.state.players[1].battlefield[0].tapped = true;
    assert_eq!(
        total(&engine.casting_mana_costs(&one, "player-0", &BTreeMap::new())),
        1
    );
}

#[test]
fn not_of_this_world_is_reduced_only_for_a_spell_targeting_a_big_creature() {
    let definition = parsed_definition(
        "not-of-this-world",
        "Kindred Instant \u{2014} Eldrazi",
        "{7}",
        "Counter target spell or ability that targets a permanent you control.\nThis spell costs {7} less to cast if it targets a spell or ability that targets a creature you control with power 7 or greater.",
    );
    for (power, expected) in [("7", 7), ("6", 0)] {
        let mut engine = test_engine(2);
        let mut creature = test_definition("titan", "Creature \u{2014} Eldrazi");
        creature.power = Some(power.to_string());
        creature.toughness = Some(power.to_string());
        engine.state.players[0].battlefield = vec![test_instance("titan", creature, "player-0")];
        engine.state.stack.push(StackObject {
            id: "stack:removal".to_string(),
            controller: "player-1".to_string(),
            card: test_instance("removal", spell("removal", "{1}"), "player-1"),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            // A cast spell carries no ability kind (CR 112.1a; the casting
            // action pushes `None`), which `isSpell` reads.
            ability_kind: None,
            ability_rule: None,
            decisions: BTreeMap::new(),
            targets: BTreeMap::from([(
                "target-0".to_string(),
                TargetRef::Permanent {
                    instance_id: "titan".to_string(),
                },
            )]),
        });
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        let targets = BTreeMap::from([(
            "target-0".to_string(),
            TargetRef::StackObject {
                stack_id: "stack:removal".to_string(),
            },
        )]);
        assert_eq!(
            engine.own_targeting_casting_cost_reduction(&definition, "player-0", &targets),
            expected,
            "power {power}"
        );
        // Near-miss: no chosen target, no reduction.
        assert_eq!(
            engine.own_targeting_casting_cost_reduction(&definition, "player-0", &BTreeMap::new()),
            0
        );
    }
}

#[test]
fn blood_for_the_blood_god_counts_the_creatures_that_died_this_turn() {
    let definition = parsed_definition(
        "Blood for the Blood God!",
        "Instant",
        "{8}{B}{B}{R}",
        "This spell costs {1} less to cast for each creature that died this turn.\nDiscard your hand, then draw eight cards. Blood for the Blood God! deals 8 damage to each opponent. Exile Blood for the Blood God!",
    );
    let mut engine = test_engine(2);
    assert_eq!(
        total(&engine.casting_mana_costs(&definition, "player-0", &BTreeMap::new())),
        11
    );
    for (id, player) in [
        ("bear", "player-0"),
        ("elf", "player-1"),
        ("ogre", "player-1"),
    ] {
        engine.record_event(
            "permanentDied",
            Some(player.to_string()),
            Some(id.to_string()),
            json!({ "typeLine": "Creature \u{2014} Bear", "wasCreature": true }),
        );
    }
    // A noncreature death does not count.
    engine.record_event(
        "permanentDied",
        Some("player-1".to_string()),
        Some("relic".to_string()),
        json!({ "typeLine": "Artifact", "wasCreature": false }),
    );
    assert_eq!(
        total(&engine.casting_mana_costs(&definition, "player-0", &BTreeMap::new())),
        8
    );
}

#[test]
fn blazing_shoal_declares_x_from_the_pitched_cards_mana_value() {
    let definition = parsed_definition(
        "blazing-shoal",
        "Instant \u{2014} Arcane",
        "{X}{R}{R}",
        "You may exile a red card with mana value X from your hand rather than pay this spell's mana cost.\nTarget creature gets +X/+0 until end of turn.",
    );
    let alternative = definition
        .rules
        .iter()
        .find(|rule| rule["ability"]["kind"] == "alternativeCost")
        .map(|rule| rule["ability"].clone())
        .expect("the pitch alternative cost");
    let mut engine = test_engine(2);
    let mut red = test_definition("red-four", "Creature \u{2014} Dragon");
    red.mana_cost = "{2}{R}{R}".to_string();
    let mut blue = test_definition("blue-two", "Instant");
    blue.mana_cost = "{1}{U}".to_string();
    engine.state.players[0].hand = vec![
        test_instance("red-four", red, "player-0"),
        test_instance("blue-two", blue, "player-0"),
    ];
    let choices = engine.alternative_exile_choices(&alternative, "player-0");
    assert_eq!(
        choices,
        vec![Some(casting_cost::AlternativeExileChoice {
            cards: vec!["red-four".to_string()],
            x_value: Some(4),
        })]
    );
    // X is the pitched card's mana value and nothing else.
    let mut decisions = BTreeMap::new();
    decisions.insert("useAlternativeCost".to_string(), json!(true));
    choices[0]
        .as_ref()
        .expect("a choice")
        .record(&mut decisions);
    assert_eq!(decisions["xValue"], json!(4));
    assert_eq!(decisions["alternativeExileCard"], json!("red-four"));
    // The declared X must equal the recorded mana value.
    assert!(engine.declared_x_is_legal_for_selected_casting_cost(
        &definition,
        "player-0",
        &decisions
    ));
    decisions.insert("xValue".to_string(), json!(3));
    assert!(!engine.declared_x_is_legal_for_selected_casting_cost(
        &definition,
        "player-0",
        &decisions
    ));
}
