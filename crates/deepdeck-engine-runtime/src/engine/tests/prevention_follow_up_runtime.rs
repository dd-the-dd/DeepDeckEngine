//! `prevent that damage and remove that many +1/+1 counters from it` (CR
//! 615.5, 615.12) and `It escapes with N counters on it instead` (CR
//! 702.138c), compiled from real Oracle sentences and run on the engine.
use super::*;

const THAT_MANY: &str = "If damage would be dealt to this creature while it has a +1/+1 counter on it, prevent that damage and remove that many +1/+1 counters from it.";
const ONE: &str = "If damage would be dealt to this creature, prevent that damage. Remove a +1/+1 counter from this creature.";
const FOR_EACH: &str = "If damage would be dealt to this creature, prevent that damage. Put a -1/-1 counter on this creature for each 1 damage prevented this way.";

fn rules(text: &str) -> Vec<Value> {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Warded Beast".to_string(),
        type_line: "Creature \u{2014} Beast".to_string(),
        mana_cost: Some("{2}{G}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("every ability has a rule"))
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

fn creature(id: &str, owner: &str, size: &str) -> CardInstance {
    let mut definition = test_definition(id, "Creature - Beast");
    definition.power = Some(size.to_string());
    definition.toughness = Some(size.to_string());
    let mut instance = test_instance(id, definition, owner);
    instance.summoning_sick = false;
    instance
}

fn warded(text: &str, counters: i32) -> CardInstance {
    let mut beast = creature("beast", "player-0", "10");
    beast.definition.rules = rules(text);
    if counters > 0 {
        beast.counters.insert("+1/+1".to_string(), counters);
    }
    beast
}

fn engine_with(beast: CardInstance, others: Vec<CardInstance>) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![beast];
    engine.state.players[1].battlefield = others;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

fn beast(engine: &GameEngine) -> &CardInstance {
    let (player, index) = engine
        .permanent_position("beast")
        .expect("the beast is on the battlefield");
    &engine.state.players[player].battlefield[index]
}

fn counters(engine: &GameEngine, kind: &str) -> i32 {
    beast(engine).counters.get(kind).copied().unwrap_or(0)
}

/// One instruction of an opposing source dealing `amount` to the beast.
fn damage(engine: &mut GameEngine, amount: i32, cant_be_prevented: bool) {
    let mut effect = json!({
        "kind": "dealDamage",
        "source": { "kind": "self" },
        "recipient": { "kind": "chosenTarget", "id": "target" },
        "amount": { "kind": "integer", "value": amount },
    });
    if cant_be_prevented {
        effect["cantBePrevented"] = json!(true);
    }
    let spell = StackObject {
        id: "stack:burn".to_string(),
        controller: "player-1".to_string(),
        card: test_instance("burn", test_definition("burn", "Instant"), "player-1"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "target".to_string(),
            TargetRef::Permanent {
                instance_id: "beast".to_string(),
            },
        )]),
    };
    execute_effects_at_resolution_start(
        engine,
        &json!([effect]),
        &spell,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the damage instruction resolves");
}

#[test]
fn that_many_counters_leave_with_the_prevented_damage() {
    let mut engine = engine_with(warded(THAT_MANY, 6), Vec::new());
    damage(&mut engine, 4, false);
    assert_eq!(counters(&engine, "+1/+1"), 2);
    assert_eq!(beast(&engine).damage_marked, 0);
    // The whole event is prevented although fewer counters are left.
    damage(&mut engine, 5, false);
    assert_eq!(counters(&engine, "+1/+1"), 0);
    assert_eq!(beast(&engine).damage_marked, 0);
    // Without a counter the damage is dealt.
    damage(&mut engine, 3, false);
    assert_eq!(beast(&engine).damage_marked, 3);
}

#[test]
fn a_fixed_removal_reads_no_amount() {
    let mut engine = engine_with(warded(ONE, 2), Vec::new());
    damage(&mut engine, 7, false);
    assert_eq!(counters(&engine, "+1/+1"), 1);
    assert_eq!(beast(&engine).damage_marked, 0);
}

#[test]
fn damage_that_cant_be_prevented_is_dealt_and_still_removes_the_counters() {
    // CR 615.12: the prevention applies, prevents nothing, and its
    // instructions happen; `damage prevented this way` is zero.
    let mut engine = engine_with(warded(THAT_MANY, 6), Vec::new());
    damage(&mut engine, 4, true);
    assert_eq!(beast(&engine).damage_marked, 4);
    assert_eq!(counters(&engine, "+1/+1"), 2);

    let mut engine = engine_with(warded(FOR_EACH, 0), Vec::new());
    damage(&mut engine, 4, true);
    assert_eq!(beast(&engine).damage_marked, 4);
    assert_eq!(counters(&engine, "-1/-1"), 0);
    let mut engine = engine_with(warded(FOR_EACH, 0), Vec::new());
    damage(&mut engine, 4, false);
    assert_eq!(beast(&engine).damage_marked, 0);
    assert_eq!(counters(&engine, "-1/-1"), 4);
}

/// Damage of several blockers is one simultaneous event (CR 510.2): all of
/// it is prevented while the counter is there, then the total is removed, or
/// one counter for the whole event when the instruction states one.
#[test]
fn simultaneous_combat_damage_is_one_event() {
    for (text, expected) in [(THAT_MANY, 1), (ONE, 5)] {
        let mut attacker = warded(text, 6);
        attacker.flags.insert("attacking".to_string(), true);
        let mut engine = engine_with(
            attacker,
            vec![
                creature("first", "player-1", "2"),
                creature("second", "player-1", "3"),
            ],
        );
        let defender = TargetRef::Player {
            player_id: "player-1".to_string(),
        };
        engine.state.combat.attackers.push(DeclaredAttacker {
            attacker_id: "beast".to_string(),
            defender: defender.clone(),
            defending_player_id: "player-1".to_string(),
        });
        let attacks = BTreeMap::from([(
            "beast".to_string(),
            AttackAssignment {
                defender,
                defending_player_id: "player-1".to_string(),
            },
        )]);
        let blocks = BTreeMap::from([(
            "beast".to_string(),
            vec!["first".to_string(), "second".to_string()],
        )]);
        let assignments = engine
            .choose_combat_damage_assignments(
                &mut EmeritusDecisionProvider,
                &attacks,
                &blocks,
                CombatDamageStep::All,
            )
            .expect("combat damage is assigned");
        engine
            .resolve_combat_damage(&attacks, &blocks, &assignments)
            .expect("combat damage resolves");
        assert_eq!(beast(&engine).damage_marked, 0, "{text}");
        assert_eq!(counters(&engine, "+1/+1"), expected, "{text}");
    }
}

#[test]
fn an_escaped_permanent_enters_with_the_other_placement() {
    let entry = "This creature enters with six +1/+1 counters on it. It escapes with twelve +1/+1 counters on it instead.\nEscape\u{2014}{4}{B}{G}, Exile six other cards from your graveyard.";
    let escaped = super::super::cast_events::cast_choice_flag(&json!({
        "kind": "castChoiceMade",
        "spell": { "kind": "self" },
        "choice": "escape",
    }))
    .expect("an escape is recorded by a flag");
    for (from_graveyard, expected) in [(false, 6), (true, 12)] {
        let mut engine = test_engine(2);
        let mut entering = creature("beast", "player-0", "0");
        entering.definition.rules = rules(entry);
        if from_graveyard {
            entering.flags.insert(escaped.clone(), true);
        }
        engine
            .apply_enter_replacements_with_decisions(
                &mut entering,
                &mut EmeritusDecisionProvider,
                &BTreeMap::new(),
            )
            .expect("the entry replacement applies");
        assert_eq!(entering.counters.get("+1/+1"), Some(&expected));
    }
}
