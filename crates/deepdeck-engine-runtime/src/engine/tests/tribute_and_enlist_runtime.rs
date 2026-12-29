//! Runtime proofs of tribute (CR 702.104) and enlist (CR 702.154), from the
//! rules real Oracle text parses to.
use super::parsed_card_support::{Wanted, parsed_rules, permanent, put_permanent};
use super::*;

fn snake_of_the_golden_grove() -> CardInstance {
    let mut definition = test_definition("snake", "Creature \u{2014} Snake");
    definition.rules = parsed_rules(
        "Snake of the Golden Grove",
        "Creature \u{2014} Snake",
        "{4}{G}",
        "Tribute 3 (As this creature enters, an opponent of your choice may put three +1/+1 counters on it.)\nWhen this creature enters, if tribute wasn't paid, you gain 4 life.",
    );
    test_instance("snake", definition, "player-0")
}

/// Answers every request with the option at the wanted index and keeps who
/// was asked.
struct Asked {
    answers: Vec<usize>,
    players: Vec<String>,
}

impl DecisionProvider for Asked {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.players.push(request.player_id.clone());
        Ok(self.answers.remove(0))
    }
}

fn tribute_condition_holds(engine: &GameEngine, card: &CardInstance) -> bool {
    let trigger = card
        .definition
        .rules
        .iter()
        .find(|rule| value_kind(rule) == Some("triggeredAbility"))
        .expect("the entry trigger is parsed");
    engine.condition_value_with_source(
        &trigger["condition"],
        "player-0",
        &BTreeMap::new(),
        Some(card),
    )
}

#[test]
fn a_paid_tribute_adds_the_counters_and_silences_the_trigger() {
    let mut engine = test_engine(2);
    let mut snake = snake_of_the_golden_grove();
    let mut provider = Asked {
        answers: vec![0, 0],
        players: Vec::new(),
    };
    engine
        .apply_tribute_entry(&mut snake, &mut provider)
        .expect("tribute applies");
    assert_eq!(snake.counters.get("+1/+1").copied(), Some(3));
    // The controller chooses the opponent; that opponent chooses to pay.
    assert_eq!(provider.players, ["player-0", "player-1"]);
    assert!(!tribute_condition_holds(&engine, &snake));
}

#[test]
fn an_unpaid_tribute_leaves_no_counter_and_lets_the_trigger_happen() {
    let mut engine = test_engine(2);
    let mut snake = snake_of_the_golden_grove();
    let mut provider = Asked {
        answers: vec![0, 1],
        players: Vec::new(),
    };
    engine
        .apply_tribute_entry(&mut snake, &mut provider)
        .expect("tribute applies");
    assert_eq!(snake.counters.get("+1/+1").copied().unwrap_or(0), 0);
    assert!(tribute_condition_holds(&engine, &snake));
}

#[test]
fn a_tribute_paid_for_an_earlier_object_is_forgotten() {
    let mut engine = test_engine(2);
    let mut snake = snake_of_the_golden_grove();
    snake.flags.insert("tributePaid".to_string(), true);
    let mut provider = Asked {
        answers: vec![0, 1],
        players: Vec::new(),
    };
    engine
        .apply_tribute_entry(&mut snake, &mut provider)
        .expect("tribute applies");
    assert!(tribute_condition_holds(&engine, &snake));
}

const ENLIST: &str = "Enlist (As this creature attacks, you may tap a nonattacking creature you control without summoning sickness. When you do, add its power to this creature's until end of turn.)";

fn enlist_board() -> GameEngine {
    let mut engine = test_engine(2);
    let rules = parsed_rules(
        "Barkweave Crusher",
        "Creature \u{2014} Elemental Warrior",
        "{2}{G}",
        ENLIST,
    );
    put_permanent(
        &mut engine,
        0,
        "crusher",
        "Creature \u{2014} Elemental",
        rules,
    );
    for id in ["helper", "tapped", "sick", "second"] {
        put_permanent(&mut engine, 0, id, "Creature \u{2014} Bear", Vec::new());
    }
    put_permanent(
        &mut engine,
        1,
        "theirs",
        "Creature \u{2014} Bear",
        Vec::new(),
    );
    for card in &mut engine.state.players[0].battlefield {
        card.definition.power = Some("3".to_string());
        card.definition.toughness = Some("3".to_string());
        card.tapped = card.instance_id == "tapped";
        card.summoning_sick = card.instance_id == "sick";
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine.state.active_player = 0;
    engine
}

fn enlisted_by(actions: &[LegalAction], attacker: &str) -> BTreeSet<String> {
    actions
        .iter()
        .filter(|action| action.attacker_id.as_deref() == Some(attacker))
        .filter_map(|action| action.decisions.get(enlist::ENLIST_AS_ATTACKS))
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

#[test]
fn enlist_offers_only_ready_nonattacking_creatures_of_the_attacker_s_controller() {
    let engine = enlist_board();
    let actions = engine.legal_attacker_actions(&BTreeSet::new());
    assert_eq!(
        enlisted_by(&actions, "crusher"),
        BTreeSet::from(["helper".to_string(), "second".to_string()])
    );
    assert!(enlisted_by(&actions, "helper").is_empty());
    // A creature already declared as an attacker can't be enlisted.
    let actions = engine.legal_attacker_actions(&BTreeSet::from(["helper".to_string()]));
    assert_eq!(
        enlisted_by(&actions, "crusher"),
        BTreeSet::from(["second".to_string()])
    );
}

#[test]
fn enlisting_taps_the_creature_and_adds_its_power() {
    let mut engine = enlist_board();
    let action = engine
        .legal_attacker_actions(&BTreeSet::new())
        .into_iter()
        .find(|action| {
            action
                .decisions
                .get(enlist::ENLIST_AS_ATTACKS)
                .and_then(Value::as_str)
                == Some("helper")
        })
        .expect("the helper can be enlisted");
    let mut tapped = Vec::new();
    engine
        .apply_attacker_declaration(
            &action,
            &mut BTreeSet::new(),
            &mut BTreeMap::new(),
            &mut tapped,
            &mut Wanted::default(),
        )
        .expect("the enlisting attacker is declared");
    assert!(permanent(&engine, "helper").expect("helper stays").tapped);
    assert!(tapped.iter().any(|card| card.instance_id == "helper"));
    engine.enqueue_exert_reflexive_triggers();
    assert_eq!(engine.state.stack.len(), 1, "the linked ability triggered");
    engine
        .resolve_top_stack(&mut Wanted::default())
        .expect("the linked ability resolves");
    let crusher = permanent(&engine, "crusher")
        .expect("crusher stays")
        .clone();
    assert_eq!(engine.current_power(&crusher), 6);
    assert_eq!(engine.current_toughness(&crusher), 3);
}

#[test]
fn an_attack_without_the_option_enlists_nothing() {
    let mut engine = enlist_board();
    let action = engine
        .legal_attacker_actions(&BTreeSet::new())
        .into_iter()
        .find(|action| {
            action.attacker_id.as_deref() == Some("crusher")
                && !action.decisions.contains_key(enlist::ENLIST_AS_ATTACKS)
        })
        .expect("the plain attack stays legal");
    engine
        .apply_attacker_declaration(
            &action,
            &mut BTreeSet::new(),
            &mut BTreeMap::new(),
            &mut Vec::new(),
            &mut Wanted::default(),
        )
        .expect("the attacker is declared");
    engine.enqueue_exert_reflexive_triggers();
    assert!(engine.state.stack.is_empty());
    assert!(!permanent(&engine, "helper").expect("helper stays").tapped);
}
