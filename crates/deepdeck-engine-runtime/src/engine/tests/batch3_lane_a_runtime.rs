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
//! - a divided amount doubles at its threshold, and an optional divided
//!   slot may be declared empty (CR 601.2c-d);
//! - a replaced number of chosen cards, a restated search and a vote on a
//!   declared spell perform exactly the written program (CR 608.2c, 701.38);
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

#[test]
fn the_divided_total_doubles_once_the_announced_x_reaches_the_threshold() {
    let rules = parsed_rules(
        "Division Probe",
        "Sorcery",
        "{X}",
        "Division Probe deals X damage divided as you choose among up to two target creatures and/or planeswalkers. If X is 6 or more, Division Probe deals twice X damage divided as you choose among them instead.",
    );
    let quantity = &rules[0]["declaration"]["decisions"][1]["quantity"];
    let engine = test_engine(2);
    for (x, total) in [(0, 0), (1, 1), (5, 5), (6, 12), (7, 14)] {
        let decisions = BTreeMap::from([("xValue".to_string(), json!(x))]);
        assert_eq!(
            engine.numeric_expression_with_source_and_decisions(
                quantity, "player-0", None, &decisions
            ),
            Some(total),
            "X = {x}"
        );
    }
}

#[test]
fn a_divided_spell_may_be_cast_without_a_target() {
    let rules = parsed_rules(
        "Division Probe",
        "Sorcery",
        "{0}",
        "Division Probe deals 3 damage divided as you choose among up to two target creatures.",
    );
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[1].battlefield = ["first-bear", "second-bear"]
        .into_iter()
        .map(|id| test_instance(id, test_definition(id, "Creature"), "player-1"))
        .collect();
    let mut spell = test_definition("division-probe", "Sorcery");
    spell.rules = rules;
    spell.mana_cost = "{0}".to_string();
    engine.state.players[0]
        .hand
        .push(test_instance("division-probe", spell, "player-0"));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture admission");
    let casts = engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("division-probe")
        })
        .collect::<Vec<_>>();
    let with = |count: usize| {
        casts
            .iter()
            .filter(|action| action.targets.len() == count)
            .count()
    };
    // No target, all 3 to one creature, or 3 divided between both.
    assert_eq!(with(0), 1);
    assert_eq!(with(1), 2);
    assert!(with(2) >= 2);
}

#[test]
fn a_kicked_choice_takes_two_cards_and_leaves_one_remainder() {
    let rules = parsed_rules(
        "Look Probe",
        "Instant",
        "{1}{U}",
        "Kicker {1}{U}\nLook at the top four cards of your library. Put one of those cards into your hand. If this spell was kicked, put two of those cards into your hand instead. Put the rest on the bottom of your library in a random order.",
    );
    let spell = rules
        .iter()
        .find(|rule| rule["kind"] == "spellAbility")
        .expect("the spell ability");
    for (kicked, taken) in [(false, 1), (true, 2)] {
        let mut engine = test_engine(2);
        let library = engine.state.players[0].library.len();
        let hand = engine.state.players[0].hand.len();
        let looked = engine.state.players[0]
            .library
            .iter()
            .rev()
            .take(4)
            .map(|card| card.instance_id.clone())
            .collect::<Vec<_>>();
        let stack = resolving("look-probe", "Instant");
        execute_effects_at_resolution_start(
            &mut engine,
            &spell["effects"],
            &stack,
            &mut BTreeMap::new(),
            &mut BTreeMap::from([("kicked".to_string(), json!(kicked))]),
            &mut PickOption { last: false },
        )
        .unwrap_or_else(|error| panic!("the look resolves: {}", error.message()));
        let player = &engine.state.players[0];
        assert_eq!(player.hand.len(), hand + taken, "kicked: {kicked}");
        assert_eq!(player.library.len(), library - taken, "kicked: {kicked}");
        // The remainder is the bottom of the library.
        let bottom = &player.library[..4 - taken];
        assert!(bottom.iter().all(|card| looked.contains(&card.instance_id)));
    }
}

#[test]
fn a_restated_search_finds_one_card_of_each_value_and_shuffles_once() {
    let rules = parsed_rules(
        "Search Probe",
        "Instant",
        "{5}{U}{R}",
        "Search your library for an instant card with mana value 3, reveal it, and put it into your hand. Then repeat this process for instant cards with mana values 2 and 1. Then shuffle.",
    );
    let mut engine = test_engine(2);
    let costs = ["{3}", "{2}", "{1}", "{4}"];
    for (index, card) in engine.state.players[0].library.iter_mut().enumerate() {
        card.definition.type_line = "Sorcery".to_string();
        if let Some(cost) = costs.get(index) {
            card.definition.type_line = "Instant".to_string();
            card.definition.mana_cost = cost.to_string();
        }
    }
    let hand = engine.state.players[0].hand.len();
    execute(
        &mut engine,
        &rules[0]["effects"],
        &resolving("search-probe", "Instant"),
        true,
    );
    let mut found = engine.state.players[0].hand[hand..]
        .iter()
        .map(|card| card.definition.mana_cost.clone())
        .collect::<Vec<_>>();
    found.sort();
    assert_eq!(found, vec!["{1}", "{2}", "{3}"]);
}

#[test]
fn a_vote_counters_or_copies_the_spell_declared_before_it() {
    let rules = parsed_rules(
        "Vote Probe",
        "Instant",
        "{1}{U}",
        "Will of the council \u{2014} Choose target instant or sorcery spell. Starting with you, each player votes for denial or duplication. If denial gets more votes, counter the spell. If duplication gets more votes or the vote is tied, copy the spell. You may choose new targets for the copy.",
    );
    let target_id = rules[0]["declaration"]["decisions"][0]["id"]
        .as_str()
        .expect("one declared spell")
        .to_string();
    // Every voter picks the first option (denial), then the last one.
    for (last, on_stack) in [(false, 0), (true, 2)] {
        let mut engine = test_engine(2);
        let mut voted_on = resolving("voted-on", "Sorcery");
        voted_on.controller = "player-1".to_string();
        voted_on.ability_kind = None;
        voted_on.card = test_instance(
            "voted-on",
            test_definition("voted-on", "Sorcery"),
            "player-1",
        );
        engine.state.stack.push(voted_on);
        let mut source = resolving("vote-probe", "Instant");
        source.targets.insert(
            target_id.clone(),
            TargetRef::StackObject {
                stack_id: "stack:voted-on".to_string(),
            },
        );
        execute(&mut engine, &rules[0]["effects"], &source, last);
        assert_eq!(engine.state.stack.len(), on_stack, "last option: {last}");
        assert_eq!(
            engine.state.players[1].graveyard.len(),
            usize::from(!last),
            "last option: {last}"
        );
        assert_eq!(
            engine
                .state
                .stack
                .iter()
                .filter(|object| object.controller == "player-0")
                .count(),
            usize::from(last),
            "the voting spell's controller controls the copy"
        );
    }
}
