//! Runtime proofs of batch 29's two antecedent capabilities, end to end from
//! the Oracle text:
//!
//! - a `one or more` death event records every member of the simultaneous
//!   event as the trigger's object set, with the members' last known
//!   characteristics (CR 603.2c, 603.10a, 608.2h): `the total power of
//!   those creatures` reads the creatures as they last existed;
//! - a definite superlative (`destroy the creature with the least power`)
//!   is a resolution choice of exactly one permanent ranked within its own
//!   head, and the tie rider makes the ability controller choose among the
//!   tied candidates (CR 608.2d); the destroyed creature can't be
//!   regenerated (CR 701.19c).
//!
//! The parser side is pinned by the parser fixture
//! `batch-set-superlative-antecedents-batch29.json`.
use super::*;

use crate::engine::references::EVENT_OBJECT_SET_DECISION;

fn parsed_rules(name: &str, type_line: &str, text: &str) -> Vec<Value> {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(String::new()),
        oracle_text: Some(text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{text}: {:?}", parsed.abilities);
    parsed
        .abilities
        .iter()
        .map(|ability| {
            let rule = ability.rule.clone().expect("canonical rule");
            assert!(rule_is_executable(&rule), "{text}: {rule}");
            rule
        })
        .collect()
}

fn creature(id: &str, power: i32, toughness: i32, owner: &str) -> CardInstance {
    let mut definition = test_definition(id, "Creature \u{2014} Bear");
    definition.power = Some(power.to_string());
    definition.toughness = Some(toughness.to_string());
    test_instance(id, definition, owner)
}

fn object(id: &str, type_line: &str, rules: Vec<Value>, owner: &str) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.rules = rules;
    test_instance(id, definition, owner)
}

fn admit(engine: &mut GameEngine) {
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
}

const SKULLSPORE: &str = "This spell costs {X} less to cast, where X is the greatest power among creatures you control.\nWhenever one or more nontoken creatures you control die, create a green Fungus Dinosaur creature token with base power and toughness each equal to the total power of those creatures.\n{2}, {T}: Double target creature's power until end of turn.";

fn skullspore_engine() -> GameEngine {
    let rules = parsed_rules("The Skullspore Nexus", "Legendary Artifact", SKULLSPORE);
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        object("nexus", "Legendary Artifact", rules, "player-0"),
        creature("three", 3, 3, "player-0"),
        creature("four", 4, 4, "player-0"),
    ];
    admit(&mut engine);
    engine
}

fn pending_nexus_triggers(engine: &GameEngine) -> Vec<&StackObject> {
    engine
        .state
        .stack
        .iter()
        .filter(|object| object.card.instance_id == "nexus")
        .collect()
}

#[test]
fn creatures_that_die_together_are_one_recorded_set_read_with_last_known_power() {
    let mut engine = skullspore_engine();
    // One instruction destroying both is one event (CR 603.2c).
    let scope = engine.begin_event_batch();
    engine
        .move_permanent_to_graveyard("three", "destroyed")
        .expect("three dies");
    engine
        .move_permanent_to_graveyard("four", "destroyed")
        .expect("four dies");
    engine.end_event_batch(scope);
    let triggers = pending_nexus_triggers(&engine);
    assert_eq!(triggers.len(), 1, "one trigger for the simultaneous deaths");
    assert_eq!(
        triggers[0].decisions[EVENT_OBJECT_SET_DECISION],
        json!(["three", "four"]),
        "the later member joins the pending trigger's set"
    );
    engine
        .resolve_top_stack(&mut RandomAi::seeded(29))
        .expect("the batch trigger resolves");
    let token = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.definition.is_token)
        .expect("a Fungus Dinosaur token");
    // 3 + 4, read from the recorded last known powers (CR 608.2h).
    assert_eq!(engine.current_power(token), 7);
    assert_eq!(engine.current_toughness(token), 7);
}

#[test]
fn last_known_power_is_the_power_the_creature_died_with() {
    // A pumped creature is read with its battlefield power, not the printed
    // power of the card it became in the graveyard (CR 400.7, 608.2h).
    let mut engine = skullspore_engine();
    let index = engine.state.players[0]
        .battlefield
        .iter()
        .position(|card| card.instance_id == "three")
        .expect("three");
    engine.state.players[0].battlefield[index]
        .counters
        .insert("+1/+1".to_string(), 2);
    let scope = engine.begin_event_batch();
    engine
        .move_permanent_to_graveyard("three", "destroyed")
        .expect("three dies");
    engine
        .move_permanent_to_graveyard("four", "destroyed")
        .expect("four dies");
    engine.end_event_batch(scope);
    let trigger = pending_nexus_triggers(&engine)[0].clone();
    let total = engine.runtime_numeric_aggregate(
        &json!({"kind":"aggregateObjects","function":"total","property":"power",
            "objects":{"kind":"decisionResult","decisionId":EVENT_OBJECT_SET_DECISION}}),
        &trigger,
        &BTreeMap::new(),
        &trigger.decisions,
    );
    assert_eq!(total, Some(Some(9)));
}

#[test]
fn deaths_in_separate_events_trigger_separately_with_one_member_each() {
    let mut engine = skullspore_engine();
    engine
        .move_permanent_to_graveyard("three", "destroyed")
        .expect("three dies");
    engine
        .move_permanent_to_graveyard("four", "destroyed")
        .expect("four dies");
    let sets = pending_nexus_triggers(&engine)
        .iter()
        .map(|trigger| trigger.decisions[EVENT_OBJECT_SET_DECISION].clone())
        .collect::<Vec<_>>();
    assert_eq!(sets, vec![json!(["three"]), json!(["four"])]);
}

/// Chooses `wanted` in every card selection and records who was asked to
/// choose among which candidates.
struct ChooseCard {
    wanted: &'static str,
    asked: Vec<(String, Vec<String>)>,
}

impl DecisionProvider for ChooseCard {
    fn choose(&mut self, _: &GameState, _: &EngineDecisionRequest) -> Result<usize, EngineError> {
        Ok(0)
    }

    fn choose_card_instance_ids(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        let Some(DecisionChoice::CardSelection {
            candidate_card_instance_ids,
            ..
        }) = &request.choice
        else {
            return Err(EngineError::new("a card selection"));
        };
        self.asked.push((
            request.player_id.clone(),
            candidate_card_instance_ids.clone(),
        ));
        Ok(vec![self.wanted.to_string()])
    }
}

const DROP_OF_HONEY: &str = "At the beginning of your upkeep, destroy the creature with the least power. It can't be regenerated. If two or more creatures are tied for least power, you choose one of them.\nWhen there are no creatures on the battlefield, sacrifice this enchantment.";

#[test]
fn a_definite_superlative_tie_is_chosen_by_the_controller_and_destroys_one() {
    let rules = parsed_rules("Drop of Honey", "Enchantment", DROP_OF_HONEY);
    let upkeep = rules
        .iter()
        .find(|rule| rule["effects"].to_string().contains("choosePermanents"))
        .expect("the upkeep destruction")
        .clone();
    let effects = upkeep["effects"].as_array().expect("effects");
    assert_eq!(effects[0]["kind"], "choosePermanents");
    assert_eq!(
        effects[0]["candidates"]["extremum"],
        json!({"property":"power","direction":"least"})
    );
    assert_eq!(effects[1]["kind"], "destroyPermanent");
    assert_eq!(effects[1]["cannotRegenerate"], json!(true));

    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        object("honey", "Enchantment", rules.clone(), "player-0"),
        creature("mine", 1, 1, "player-0"),
        creature("big", 3, 3, "player-0"),
    ];
    engine.state.players[1].battlefield = vec![creature("theirs", 1, 4, "player-1")];
    admit(&mut engine);
    let honey = engine.state.players[0].battlefield[0].clone();
    engine.state.stack.push(StackObject {
        id: "honey-upkeep".to_string(),
        controller: "player-0".to_string(),
        card: honey,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(upkeep),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });
    let mut provider = ChooseCard {
        wanted: "theirs",
        asked: Vec::new(),
    };
    engine
        .resolve_top_stack(&mut provider)
        .expect("the upkeep trigger resolves");
    // The controller chose among exactly the tied least-power creatures.
    assert_eq!(provider.asked.len(), 1);
    assert_eq!(provider.asked[0].0, "player-0");
    let mut candidates = provider.asked[0].1.clone();
    candidates.sort();
    assert_eq!(candidates, vec!["mine".to_string(), "theirs".to_string()]);
    // Exactly the chosen one was destroyed.
    assert!(
        engine.state.players[1]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "theirs")
    );
    let survivors = engine
        .state
        .players
        .iter()
        .flat_map(|player| player.battlefield.iter())
        .map(|card| card.instance_id.as_str())
        .collect::<Vec<_>>();
    assert!(survivors.contains(&"mine") && survivors.contains(&"big"));
}

#[test]
fn a_definite_superlative_without_a_tie_destroys_the_unique_extreme() {
    let rules = parsed_rules("Drop of Honey", "Enchantment", DROP_OF_HONEY);
    let upkeep = rules
        .iter()
        .find(|rule| rule["effects"].to_string().contains("choosePermanents"))
        .expect("the upkeep destruction")
        .clone();
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        object("honey", "Enchantment", rules.clone(), "player-0"),
        creature("big", 3, 3, "player-0"),
    ];
    engine.state.players[1].battlefield = vec![creature("small", 2, 2, "player-1")];
    admit(&mut engine);
    let honey = engine.state.players[0].battlefield[0].clone();
    engine.state.stack.push(StackObject {
        id: "honey-upkeep".to_string(),
        controller: "player-0".to_string(),
        card: honey,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(upkeep),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });
    let mut provider = ChooseCard {
        wanted: "small",
        asked: Vec::new(),
    };
    engine
        .resolve_top_stack(&mut provider)
        .expect("the upkeep trigger resolves");
    if let Some((_, candidates)) = provider.asked.first() {
        assert_eq!(candidates, &vec!["small".to_string()]);
    }
    assert!(
        engine.state.players[1]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "small")
    );
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "big")
    );
}
