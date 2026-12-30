//! Keyword definitions compiled from the catalog's CR text and executed
//! through shared runtime primitives: Devour (CR 702.82a) and Amplify (CR
//! 702.38a) as a counted entry action, Encore (CR 702.141a) as token copies
//! with an attack requirement, and Training (CR 702.149a) as an attack
//! batch with a filtered companion.
use super::*;

/// Chooses the first option: the largest selection of a counted entry
/// choice (selections are offered from the most objects down to none).
struct FirstOption;
impl DecisionProvider for FirstOption {
    fn choose(&mut self, _: &GameState, _: &EngineDecisionRequest) -> Result<usize, EngineError> {
        Ok(0)
    }
}

/// Chooses the last option: no object for a counted entry choice.
struct LastOption;
impl DecisionProvider for LastOption {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(request.options.len().saturating_sub(1))
    }
}

/// Puts every selected card onto the battlefield (resolution selections
/// are offered from the fewest objects up), then reveals as many cards as
/// an entry choice offers (its selections run from the most objects down).
struct DeployAllRevealMost;
impl DecisionProvider for DeployAllRevealMost {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(if request.kind == DecisionKind::ReplacementChoice {
            0
        } else {
            request.options.len().saturating_sub(1)
        })
    }
}

fn compiled_rules(name: &str, type_line: &str, oracle: &str) -> Vec<Value> {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{3}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(
        parsed.status, "canonical",
        "{oracle}: {:?}",
        parsed.diagnostics
    );
    parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("canonical ability has a rule"))
        // A template keyword's playable rules are its flattened expansion.
        .flat_map(|rule| crate::oracle::keyword_expansion_rules(&rule))
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule}"))
        .collect()
}

fn compiled_card(id: &str, type_line: &str, oracle: &str) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    // The printed type line uses an em dash; the runtime fixture's type
    // line uses the runtime's ASCII separator.
    definition.rules = compiled_rules(id, &type_line.replace(" - ", " \u{2014} "), oracle);
    test_instance(id, definition, "player-0")
}

fn creature_on_battlefield(engine: &mut GameEngine, id: &str, type_line: &str, power: &str) {
    let mut definition = test_definition(id, type_line);
    definition.power = Some(power.to_string());
    engine.state.players[0]
        .battlefield
        .push(test_instance(id, definition, "player-0"));
}

const DEVOUR_1: &str = "Devour 1 (As this creature enters, you may sacrifice any number of creatures. It enters with that many +1/+1 counters on it.)";
const DEVOUR_2: &str = "Devour 2 (As this creature enters, you may sacrifice any number of creatures. It enters with twice that many +1/+1 counters on it.)";

fn devour_entry(oracle: &str, provider: &mut dyn DecisionProvider) -> (GameEngine, CardInstance) {
    let mut engine = test_engine(2);
    creature_on_battlefield(&mut engine, "devoured-a", "Creature - Goblin", "1");
    creature_on_battlefield(&mut engine, "devoured-b", "Creature - Elf", "1");
    // A noncreature permanent is not a candidate of `any number of creatures`.
    engine.state.players[0].battlefield.push(test_instance(
        "kept-artifact",
        test_definition("kept-artifact", "Artifact"),
        "player-0",
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let mut devourer = compiled_card("devourer", "Creature - Wurm", oracle);
    engine
        .apply_enter_replacements_allowing_replaced_entry(&mut devourer, provider)
        .expect("the counted entry applies");
    (engine, devourer)
}

#[test]
fn devour_sacrifices_the_chosen_creatures_and_counts_them() {
    let (engine, devourer) = devour_entry(DEVOUR_1, &mut FirstOption);
    assert_eq!(devourer.counters.get("+1/+1"), Some(&2));
    let battlefield = &engine.state.players[0].battlefield;
    assert!(
        battlefield
            .iter()
            .all(|permanent| !permanent.instance_id.starts_with("devoured"))
    );
    assert!(
        battlefield
            .iter()
            .any(|permanent| permanent.instance_id == "kept-artifact")
    );
    assert_eq!(
        engine.state.players[0]
            .graveyard
            .iter()
            .filter(|card| card.instance_id.starts_with("devoured"))
            .count(),
        2
    );
}

#[test]
fn devour_n_multiplies_the_count_of_creatures_sacrificed_this_way() {
    let (_, devourer) = devour_entry(DEVOUR_2, &mut FirstOption);
    assert_eq!(devourer.counters.get("+1/+1"), Some(&4));
}

/// Answers a card selection with these cards.
struct TheseCards(Vec<String>);
impl DecisionProvider for TheseCards {
    fn choose(&mut self, _: &GameState, _: &EngineDecisionRequest) -> Result<usize, EngineError> {
        panic!("the set is asked for");
    }

    fn choose_card_instance_ids(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        assert!(request.options.len() <= 64);
        assert_eq!(request.kind, DecisionKind::ReplacementChoice);
        Ok(self.0.clone())
    }
}

/// Fourteen creatures make 16,384 sets: the player names one, or picks one
/// of the options given beside the question, all of them or none included.
#[test]
fn devour_asks_for_the_creatures_when_there_are_thousands_of_sets() {
    let entry = |provider: &mut dyn DecisionProvider| {
        let mut engine = test_engine(2);
        for index in 0..14 {
            creature_on_battlefield(&mut engine, &format!("c{index}"), "Creature - Goblin", "1");
        }
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        let mut devourer = compiled_card("devourer", "Creature - Wurm", DEVOUR_2);
        engine
            .apply_enter_replacements_allowing_replaced_entry(&mut devourer, provider)
            .expect("the counted entry applies");
        (
            devourer.counters.get("+1/+1").copied().unwrap_or(0),
            engine.state.players[0].battlefield.len(),
        )
    };
    let named = ["c1", "c4", "c13"].map(ToString::to_string).to_vec();
    assert_eq!(entry(&mut TheseCards(named)), (6, 11));
    assert_eq!(entry(&mut FirstOption), (28, 0));
    assert_eq!(entry(&mut LastOption), (0, 14));
}

#[test]
fn declining_devour_sacrifices_nothing_and_adds_no_counter() {
    let (engine, devourer) = devour_entry(DEVOUR_2, &mut LastOption);
    assert_eq!(devourer.counters.get("+1/+1").copied().unwrap_or(0), 0);
    assert_eq!(engine.state.players[0].battlefield.len(), 3);
}

#[test]
fn amplify_reveals_hand_cards_that_share_a_creature_type_and_keeps_them() {
    let mut engine = test_engine(2);
    let beast = test_instance(
        "revealed-beast",
        test_definition("revealed-beast", "Creature - Beast"),
        "player-0",
    );
    let elf = test_instance(
        "unrevealed-elf",
        test_definition("unrevealed-elf", "Creature - Elf"),
        "player-0",
    );
    engine.state.players[0].hand.push(beast);
    engine.state.players[0].hand.push(elf);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let mut crawler = compiled_card(
        "amplifier",
        "Creature - Beast",
        "Amplify 2 (As this creature enters, put two +1/+1 counters on it for each Beast card you reveal in your hand.)",
    );
    engine
        .apply_enter_replacements_allowing_replaced_entry(&mut crawler, &mut FirstOption)
        .expect("the counted entry applies");
    // Only the Beast shares a creature type with the entering card.
    assert_eq!(crawler.counters.get("+1/+1"), Some(&2));
    let hand = &engine.state.players[0].hand;
    assert!(hand.iter().any(|card| card.instance_id == "revealed-beast"));
    assert!(engine.state.events.iter().any(|event| {
        event.kind == "cardsRevealed" && event.detail["cardIds"] == json!(["revealed-beast"])
    }));
}

#[test]
fn amplify_never_reveals_a_card_entering_at_the_same_time() {
    // CR 702.38a: both Beasts are put onto the battlefield by one effect;
    // the second is still held in hand while the first one's entry choice
    // is made, but it is entering at the same time and is no candidate.
    let mut engine = test_engine(2);
    let amplifier = compiled_card(
        "amplifier",
        "Creature - Beast",
        "Amplify 2 (As this creature enters, put two +1/+1 counters on it for each Beast card you reveal in your hand.)",
    );
    // Only the two Beasts are in hand: one selection puts both onto the
    // battlefield.
    engine.state.players[0].hand.clear();
    engine.state.players[0].hand.push(amplifier);
    engine.state.players[0].hand.push(test_instance(
        "entering-beast",
        test_definition("entering-beast", "Creature - Beast"),
        "player-0",
    ));
    let executor = test_instance(
        "executor",
        test_definition("executor", "Sorcery"),
        "player-0",
    );
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let effect = json!({
        "kind": "putCardsFromHandOntoBattlefield",
        "player": { "kind": "abilityController" },
        "where": { "kind": "cardTypeContains", "value": "Creature" },
    });
    let stack_object = StackObject {
        id: "stack:executor".to_string(),
        controller: "player-0".to_string(),
        card: executor,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine
        .execute_effect(
            &effect,
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut DeployAllRevealMost,
        )
        .expect("the hand deployment resolves");
    let battlefield = &engine.state.players[0].battlefield;
    let amplifier = battlefield
        .iter()
        .find(|permanent| permanent.instance_id == "amplifier")
        .expect("the amplifier entered");
    assert!(
        battlefield
            .iter()
            .any(|permanent| permanent.instance_id == "entering-beast")
    );
    assert_eq!(amplifier.counters.get("+1/+1").copied().unwrap_or(0), 0);
    assert!(
        !engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "cardsRevealed")
    );
    assert!(engine.simultaneous_entry_frame.is_empty());
}

#[test]
fn devour_can_sacrifice_a_creature_its_controller_gained_from_an_opponent() {
    let mut engine = test_engine(2);
    let mut stolen_definition = test_definition("stolen", "Creature - Goblin");
    stolen_definition.power = Some("1".to_string());
    let mut stolen = test_instance("stolen", stolen_definition, "player-1");
    stolen.controller = "player-0".to_string();
    engine.state.players[1].battlefield.push(stolen);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let mut devourer = compiled_card("devourer", "Creature - Wurm", DEVOUR_1);
    engine
        .apply_enter_replacements_allowing_replaced_entry(&mut devourer, &mut FirstOption)
        .expect("the counted entry applies");
    assert_eq!(devourer.counters.get("+1/+1"), Some(&1));
    assert!(engine.permanent_position("stolen").is_none());
}

#[test]
fn encore_tokens_must_attack_the_opponent_they_were_created_for() {
    let mut engine = test_engine(3);
    let pilferer = compiled_card(
        "encore-source",
        "Creature - Goblin Pirate",
        "Encore {3}{R} ({3}{R}, Exile this card from your graveyard: For each opponent, create a token copy that attacks that opponent this turn if able. They gain haste. Sacrifice them at the beginning of the next end step. Activate only as a sorcery.)",
    );
    let rule = pilferer
        .definition
        .printed_rules()
        .iter()
        .find(|rule| value_kind(rule) == Some("activatedAbility"))
        .cloned()
        .expect("encore compiles to an activated ability");
    let stack_object = StackObject {
        id: "stack:encore".to_string(),
        controller: "player-0".to_string(),
        card: pilferer.clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &stack_object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut FirstOption,
    )
    .expect("the encore effects resolve");
    let tokens = engine.state.players[0]
        .battlefield
        .iter()
        .filter(|permanent| permanent.definition.is_token)
        .map(|permanent| permanent.instance_id.clone())
        .collect::<Vec<_>>();
    assert_eq!(tokens.len(), 2, "one token per opponent");
    let mut defenders = engine
        .state
        .rule_modifiers
        .iter()
        .filter(|modifier| value_kind(modifier) == Some("combatRequirement"))
        .filter(|modifier| {
            modifier["creatureId"]
                .as_str()
                .is_some_and(|id| tokens.iter().any(|token| token == id))
        })
        .filter_map(|modifier| modifier["defenderPlayerId"].as_str().map(str::to_string))
        .collect::<Vec<_>>();
    defenders.sort();
    assert_eq!(
        defenders,
        vec!["player-1".to_string(), "player-2".to_string()]
    );
}

#[test]
fn training_triggers_only_with_a_greater_power_attacking_companion() {
    let mut engine = test_engine(2);
    let trainee = compiled_card(
        "trainee",
        "Creature - Human Knight",
        "Training (Whenever this creature attacks with another creature with greater power, put a +1/+1 counter on this creature.)",
    );
    let event = trainee
        .definition
        .printed_rules()
        .iter()
        .find(|rule| value_kind(rule) == Some("triggeredAbility"))
        .map(|rule| rule["event"].clone())
        .expect("training compiles to a triggered ability");
    engine.state.players[0].battlefield.push(trainee);
    creature_on_battlefield(&mut engine, "bigger", "Creature - Giant", "3");
    creature_on_battlefield(&mut engine, "smaller", "Creature - Rat", "1");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let source = engine.state.players[0].battlefield[0].clone();
    let observed = |attackers: &[&str]| {
        let attackers = attackers
            .iter()
            .map(|id| id.to_string())
            .collect::<Vec<_>>();
        engine.attack_batch_observed(&event, &source, &attackers)
    };
    assert!(observed(&["trainee", "bigger"]));
    assert!(!observed(&["trainee", "smaller"]));
    // The source itself must attack (CR 702.149a).
    assert!(!observed(&["bigger"]));
}
