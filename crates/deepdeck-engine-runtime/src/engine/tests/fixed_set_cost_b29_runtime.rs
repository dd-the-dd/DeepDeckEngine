//! Runtime proofs of a fixed-set additional cost (CR 601.2b, 601.2h): the
//! set (`sacrifice all creatures you control`, `discard your hand`) is
//! evaluated when the cost is paid, with nothing announced, and a spell
//! effect restating it (`the total power of the sacrificed creatures`, `the
//! number of cards discarded this way`) reads the paid set as last known
//! information (CR 608.2h). Every rule is parsed from its Oracle text,
//! certified executable, then cast through the legal priority actions.
use super::*;

struct FirstOption;

impl DecisionProvider for FirstOption {
    fn choose(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(0)
    }
}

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

const SOULBLAST: &str = "As an additional cost to cast this spell, sacrifice all creatures you control.\nSoulblast deals damage to any target equal to the total power of the sacrificed creatures.";
const KAERVEKS_SPITE: &str = "As an additional cost to cast this spell, sacrifice all permanents you control and discard your hand.\nTarget player loses 5 life.";
/// A combination of supported concepts no printed card uses: a discarded
/// whole hand counted by the spell's draw.
const HAND_RECYCLING: &str = "As an additional cost to cast this spell, discard your hand.\nDraw cards equal to the number of cards discarded this way plus one.";

fn creature(id: &str, power: &str) -> CardInstance {
    let mut definition = test_definition(id, "Creature - Giant");
    definition.power = Some(power.to_string());
    let mut card = test_instance(id, definition, "player-0");
    card.controller = "player-0".to_string();
    card
}

fn land(id: &str) -> CardInstance {
    let mut card = test_instance(id, test_definition(id, "Basic Land - Mountain"), "player-0");
    card.controller = "player-0".to_string();
    card
}

/// `player-0` in its main phase with priority, the spell under test as its
/// whole hand plus `extra_hand` other cards, and `battlefield`.
fn engine_with_spell(
    name: &str,
    type_line: &str,
    text: &str,
    battlefield: Vec<CardInstance>,
    extra_hand: usize,
) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    let mut definition = test_definition("spell-under-test", type_line);
    definition.name = name.to_string();
    definition.rules = parsed_rules(name, type_line, text);
    let mut hand = vec![test_instance("spell-under-test", definition, "player-0")];
    hand.extend((0..extra_hand).map(|index| {
        let id = format!("hand-card-{index}");
        test_instance(&id, test_definition(&id, "Sorcery"), "player-0")
    }));
    engine.state.players[0].hand = hand;
    engine.state.players[0].battlefield = battlefield;
    engine.state.players[1].hand.clear();
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

/// Casts the spell under test (targeting `player-1` when it targets) and
/// resolves it.
fn cast_and_resolve(engine: &mut GameEngine) {
    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("spell-under-test")
                && action.targets.values().all(|target| {
                    matches!(target, TargetRef::Player { player_id } if player_id == "player-1")
                })
        })
        .expect("the spell is castable with its fixed-set cost");
    engine
        .apply_priority_action(&cast, &mut FirstOption)
        .expect("the spell is cast");
    let stack = engine
        .state
        .stack
        .last()
        .expect("the spell is on the stack");
    assert_eq!(stack.card.instance_id, "spell-under-test");
    engine
        .resolve_top_stack(&mut FirstOption)
        .expect("the spell resolves");
}

fn graveyard_ids(engine: &GameEngine) -> Vec<String> {
    engine.state.players[0]
        .graveyard
        .iter()
        .map(|card| card.instance_id.clone())
        .collect()
}

#[test]
fn soulblast_deals_the_last_known_total_power_of_the_sacrificed_creatures() {
    // The giant's +1/+1 counter is gone once it is in the graveyard: only
    // its last known power (5) gives 2 + 5 = 7 (its printed total is 6).
    let mut giant = creature("giant", "4");
    giant.counters.insert("+1/+1".to_string(), 1);
    let mut engine = engine_with_spell(
        "Soulblast",
        "Instant",
        SOULBLAST,
        vec![creature("bear", "2"), giant, land("mountain")],
        0,
    );
    cast_and_resolve(&mut engine);
    assert_eq!(engine.state.players[1].life, 13);
    let graveyard = graveyard_ids(&engine);
    assert!(graveyard.contains(&"bear".to_string()));
    assert!(graveyard.contains(&"giant".to_string()));
    // Only creatures pay the cost.
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "mountain")
    );
}

#[test]
fn soulblast_without_creatures_is_cast_for_an_empty_set_and_deals_zero() {
    let mut engine =
        engine_with_spell("Soulblast", "Instant", SOULBLAST, vec![land("mountain")], 0);
    cast_and_resolve(&mut engine);
    assert_eq!(engine.state.players[1].life, 20);
    assert_eq!(engine.state.players[0].battlefield.len(), 1);
}

#[test]
fn kaerveks_spite_pays_every_permanent_and_its_whole_hand() {
    let mut engine = engine_with_spell(
        "Kaervek's Spite",
        "Instant",
        KAERVEKS_SPITE,
        vec![creature("bear", "2"), land("swamp")],
        2,
    );
    cast_and_resolve(&mut engine);
    assert_eq!(engine.state.players[1].life, 15);
    assert!(engine.state.players[0].battlefield.is_empty());
    assert!(engine.state.players[0].hand.is_empty());
    let graveyard = graveyard_ids(&engine);
    for id in ["bear", "swamp", "hand-card-0", "hand-card-1"] {
        assert!(graveyard.contains(&id.to_string()), "{id} paid the cost");
    }
}

#[test]
fn a_discarded_hand_is_counted_by_the_spells_draw() {
    let mut engine = engine_with_spell("Hand Recycling", "Sorcery", HAND_RECYCLING, Vec::new(), 3);
    cast_and_resolve(&mut engine);
    // Three discarded cards plus one: four new cards, none of the old ones.
    let hand = &engine.state.players[0].hand;
    assert_eq!(hand.len(), 4);
    assert!(
        hand.iter()
            .all(|card| !card.instance_id.starts_with("hand-card-"))
    );
}

#[test]
fn an_empty_hand_pays_the_discard_and_draws_one() {
    let mut engine = engine_with_spell("Hand Recycling", "Sorcery", HAND_RECYCLING, Vec::new(), 0);
    cast_and_resolve(&mut engine);
    assert_eq!(engine.state.players[0].hand.len(), 1);
}
