//! Runtime proofs of the spell primitives of batch 3, lane A, each from the
//! production compiler's output:
//! - a remaining-cast quota counts only the spells cast after it was made
//!   (CR 101.2, 601.2i);
//! - an exile until a total mana value stops at the card that reaches it
//!   (CR 202.3, 608.2c);
//! - a counter put on `each of those creatures you don't control` skips the
//!   members the ability's controller controls (CR 109.4);
//! - demonstrate copies the spell for its caster and one opponent, or not at
//!   all (CR 702.144a);
//! - the total mana value of the other spells cast this turn is read from
//!   the cast records, whose X is the announced one (CR 202.3e).
use super::*;

struct PickOption {
    last: bool,
}

impl DecisionProvider for PickOption {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(if self.last {
            request.options.len().saturating_sub(1)
        } else {
            0
        })
    }
}

fn parsed_rules(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: None,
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
        .map(|ability| ability.rule.expect("canonical rule"))
        .collect::<Vec<_>>();
    assert!(rules.iter().all(rule_is_executable), "{rules:#?}");
    rules
}

fn resolving(id: &str, type_line: &str) -> StackObject {
    StackObject {
        id: format!("stack:{id}"),
        controller: "player-0".to_string(),
        card: test_instance(id, test_definition(id, type_line), "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn execute(engine: &mut GameEngine, effects: &Value, stack: &StackObject, last: bool) {
    execute_effects_at_resolution_start(
        engine,
        effects,
        stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut PickOption { last },
    )
    .unwrap_or_else(|error| panic!("the compiled program executes: {}", error.message()));
}

#[test]
fn a_remaining_cast_quota_ignores_the_spells_cast_before_it() {
    let rules = parsed_rules(
        "Quota Probe",
        "Sorcery",
        "{1}{R}",
        "You can cast only one more spell this turn.",
    );
    let mut engine = test_engine(2);
    let next = test_definition("next-spell", "Instant");
    for _ in 0..3 {
        engine.record_event("spellCast", Some("player-0".to_string()), None, json!({}));
    }
    assert!(!engine.remaining_cast_limit_reached("player-0", &next));
    execute(
        &mut engine,
        &rules[0]["effects"],
        &resolving("quota-probe", "Sorcery"),
        false,
    );
    assert!(!engine.remaining_cast_limit_reached("player-0", &next));
    // Another player's cast uses nothing up.
    engine.record_event("spellCast", Some("player-1".to_string()), None, json!({}));
    assert!(!engine.remaining_cast_limit_reached("player-0", &next));
    engine.record_event("spellCast", Some("player-0".to_string()), None, json!({}));
    assert!(engine.remaining_cast_limit_reached("player-0", &next));
    assert!(!engine.remaining_cast_limit_reached("player-1", &next));
}

#[test]
fn an_exile_until_a_total_mana_value_stops_at_the_card_that_reaches_it() {
    let rules = parsed_rules(
        "Total Probe",
        "Sorcery",
        "{1}{U}{U}",
        "Each opponent exiles cards from the top of their library until that player has exiled cards with total mana value 20 or greater.",
    );
    for (cost, exiled) in [("{5}", 4), ("{7}", 3), ("{1}", 12)] {
        let mut engine = test_engine(2);
        for player in &mut engine.state.players {
            for card in &mut player.library {
                card.definition.type_line = "Artifact".to_string();
                card.definition.mana_cost = cost.to_string();
            }
        }
        let own = engine.state.players[0].library.len();
        let theirs = engine.state.players[1].library.len();
        execute(
            &mut engine,
            &rules[0]["effects"],
            &resolving("total-probe", "Sorcery"),
            false,
        );
        let expected = exiled.min(theirs);
        assert_eq!(engine.state.players[1].exile.len(), expected, "{cost}");
        assert_eq!(engine.state.players[1].library.len(), theirs - expected);
        assert_eq!(engine.state.players[0].library.len(), own, "{cost}");
    }
}

#[test]
fn stun_counters_skip_the_targets_the_controller_controls() {
    let rules = parsed_rules(
        "Member Probe",
        "Sorcery",
        "{1}{U}",
        "Tap two target creatures. Put a stun counter on each of those creatures you don't control.",
    );
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    for (index, id) in ["own-bear", "their-bear"].into_iter().enumerate() {
        engine.state.players[index].battlefield = vec![test_instance(
            id,
            test_definition(id, "Creature"),
            &format!("player-{index}"),
        )];
    }
    let mut spell = test_definition("member-probe", "Sorcery");
    spell.rules = rules;
    spell.mana_cost = "{0}".to_string();
    engine.state.players[0]
        .hand
        .push(test_instance("member-probe", spell, "player-0"));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture admission");
    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| action.kind == ActionKind::CastSpell && action.targets.len() == 2)
        .expect("a cast declaring both creatures");
    let mut provider = PickOption { last: false };
    engine
        .apply_priority_action(&cast, &mut provider)
        .unwrap_or_else(|error| panic!("the spell is cast: {}", error.message()));
    engine
        .resolve_top_stack(&mut provider)
        .unwrap_or_else(|error| panic!("the spell resolves: {}", error.message()));
    let own = &engine.state.players[0].battlefield[0];
    let theirs = &engine.state.players[1].battlefield[0];
    assert!(own.tapped && theirs.tapped);
    assert_eq!(own.counters.get("stun").copied().unwrap_or(0), 0);
    assert_eq!(theirs.counters.get("stun").copied().unwrap_or(0), 1);
}

#[test]
fn demonstrate_copies_for_its_caster_and_an_opponent_or_for_nobody() {
    let rules = parsed_rules(
        "Demonstrate Probe",
        "Sorcery",
        "{4}{B}",
        "Demonstrate (When you cast this spell, you may copy it. If you do, choose an opponent to also copy it.)\nYou gain 2 life.",
    );
    let trigger = &rules[0];
    assert_eq!(trigger["kind"], "triggeredAbility");
    assert_eq!(trigger["event"]["sourceIsSelf"], true);
    let mut copy_controllers = Vec::new();
    for last in [false, true] {
        let mut engine = test_engine(2);
        let mut spell = resolving("demonstrated", "Sorcery");
        spell.card.definition.rules = vec![rules[1].clone()];
        engine.state.stack.push(spell.clone());
        let mut source = spell;
        source.id = "stack:demonstrate-trigger".to_string();
        source.ability_kind = Some("triggeredAbility".to_string());
        source
            .decisions
            .insert("triggeringStackId".to_string(), json!("stack:demonstrated"));
        execute(&mut engine, &trigger["effects"], &source, last);
        let mut controllers = engine
            .state
            .stack
            .iter()
            .filter(|object| object.id != "stack:demonstrated")
            .map(|object| object.controller.clone())
            .collect::<Vec<_>>();
        controllers.sort();
        copy_controllers.push(controllers);
    }
    // One answer accepts and the other declines, in either order.
    copy_controllers.sort();
    assert_eq!(
        copy_controllers,
        vec![
            Vec::<String>::new(),
            vec!["player-0".to_string(), "player-1".to_string()],
        ]
    );
}

#[test]
fn the_total_mana_value_of_other_cast_spells_reads_the_cast_records() {
    let rules = parsed_rules(
        "History Probe",
        "Sorcery",
        "{5}{R}",
        "History Probe deals damage to each creature your opponents control equal to the total mana value of other spells you've cast this turn.",
    );
    let amount = &rules[0]["effects"][0]["amount"];
    assert_eq!(amount["measure"], "manaValue");
    let mut engine = test_engine(2);
    let source = test_instance(
        "history-probe",
        test_definition("history-probe", "Sorcery"),
        "player-0",
    );
    for (player, id, mana_value) in [
        ("player-0", "first", 3),
        ("player-0", "second", 7),
        ("player-1", "theirs", 4),
        ("player-0", "history-probe", 6),
    ] {
        engine.record_event(
            "spellCast",
            Some(player.to_string()),
            Some(id.to_string()),
            json!({ "manaValue": mana_value }),
        );
    }
    assert_eq!(
        engine.event_history_count(amount, "player-0", Some(&source)),
        Some(10)
    );
    // Only a cast records a mana value.
    let mut drawn = amount.clone();
    drawn["event"] = json!("cardDrawn");
    assert!(!super::super::event_history::event_history_supported(
        &drawn
    ));
}
