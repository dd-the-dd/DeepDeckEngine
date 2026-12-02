//! Real Oracle text -> primitive IR -> engine behavior for batch 14's action
//! result domains and countables (CR 608.2c, 603.12, 607.2a): a producer's
//! measured amount restated across `If you do`, a restated result of an
//! optional reveal, a restated draw, and the linked-exile count of a static
//! ability. Helpers are local so the module also runs on its own.
use super::*;

fn definition(id: &str, type_line: &str) -> CardDefinition {
    let creature = type_line.contains("Creature");
    CardDefinition {
        id: id.to_string(),
        is_commander: false,
        is_game_piece: false,
        is_sideboard: false,
        is_token: false,
        mana_cost: "{0}".to_string(),
        name: id.to_string(),
        power: creature.then(|| "2".to_string()),
        rules: Vec::new(),
        toughness: creature.then(|| "2".to_string()),
        type_line: type_line.to_string(),
    }
}

fn instance(id: &str, player: usize, definition: CardDefinition) -> CardInstance {
    let mut card = card_instance(&format!("player-{player}"), &definition, 0);
    card.instance_id = id.to_string();
    card.summoning_sick = false;
    card
}

fn engine() -> GameEngine {
    let filler = definition("filler", "Basic Land - Plains");
    let mut engine = GameEngine::new(
        GameSetup {
            opening_hand_size: 7,
            players: (0..2)
                .map(|index| PlayerDeck {
                    cards: vec![filler.clone(); 12],
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                })
                .collect(),
            starting_player: 0,
        },
        31,
    )
    .expect("test setup is valid");
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    for player in &mut engine.state.players {
        player.battlefield.clear();
        player.graveyard.clear();
        player.exile.clear();
    }
    engine
}

fn admit(engine: &mut GameEngine) {
    for index in 0..engine.state.players.len() {
        let mut cards = std::mem::take(&mut engine.state.players[index].battlefield);
        for card in &mut cards {
            if GameEngine::tracked_zone_identity(card).is_none() {
                engine
                    .assign_new_object_incarnation(card)
                    .expect("admit test object");
            }
        }
        engine.state.players[index].battlefield = cards;
    }
}

/// Every canonical, executable rule the parser emits for `text`.
fn compile_all(type_line: &str, text: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: "Result Probe".to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .name("action-result-domains-parser".to_string())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(
        parsed.status, "canonical",
        "{text}: {:#?}",
        parsed.abilities
    );
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{text}: {rule:#}"))
        .collect()
}

fn compile(type_line: &str, text: &str) -> Value {
    compile_all(type_line, text)
        .pop()
        .expect("one canonical rule")
}

/// Accepts every resolution choice for the players in `accepting` (the last
/// option: perform, pay, reveal), declines for every other player, and
/// picks `amount` (clamped to the offered bounds) for every chosen number.
struct Chooser {
    accepting: Vec<&'static str>,
    amount: i32,
}

impl DecisionProvider for Chooser {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(if self.accepting.contains(&request.player_id.as_str()) {
            request.options.len().saturating_sub(1)
        } else {
            0
        })
    }

    fn choose_number(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        let (minimum, maximum) = decision_number_bounds(request)
            .ok_or_else(|| EngineError::new("a number selection was expected"))?;
        Ok(self.amount.clamp(minimum, maximum))
    }
}

fn resolve(engine: &mut GameEngine, rule: &Value, provider: &mut Chooser) {
    let stack_object = StackObject {
        id: "stack:action-result-probe".to_string(),
        controller: "player-0".to_string(),
        card: instance("result-source", 0, definition("result-source", "Sorcery")),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    admit(engine);
    engine
        .execute_effects(
            &rule["effects"],
            &stack_object,
            &mut BTreeMap::new(),
            &mut stack_object.decisions.clone(),
            provider,
        )
        .expect("the program resolves");
}

#[test]
fn paying_n_life_then_draws_n_cards() {
    // Necrodominance's outcome: the body's `that many` is the paid amount.
    let rule = compile(
        "Sorcery",
        "You may pay any amount of life. If you do, draw that many cards.",
    );
    let mut engine = engine();
    let life = engine.state.players[0].life;
    let hand = engine.state.players[0].hand.len();
    resolve(
        &mut engine,
        &rule,
        &mut Chooser {
            accepting: vec!["player-0"],
            amount: 3,
        },
    );
    assert_eq!(engine.state.players[0].life, life - 3, "{rule:#}");
    assert_eq!(engine.state.players[0].hand.len(), hand + 3, "{rule:#}");
}

#[test]
fn an_optional_discard_restates_how_many_cards_were_discarded() {
    let rule = compile(
        "Sorcery",
        "You may discard up to two cards. If you do, draw that many cards.",
    );
    let mut engine = engine();
    let hand = engine.state.players[0].hand.len();
    let graveyard = engine.state.players[0].graveyard.len();
    resolve(
        &mut engine,
        &rule,
        &mut Chooser {
            accepting: vec!["player-0"],
            amount: 2,
        },
    );
    let discarded = engine.state.players[0].graveyard.len() - graveyard;
    assert!(discarded <= 2, "{rule:#}");
    // Every discarded card is replaced by one drawn card.
    assert_eq!(engine.state.players[0].hand.len(), hand, "{rule:#}");
}

fn top_card(engine: &mut GameEngine, id: &str, type_line: &str) {
    engine.state.players[0]
        .library
        .push(instance(id, 0, definition(id, type_line)));
}

const OPTIONAL_REVEAL: &str = "Look at the top card of your library. You may reveal that card. If an instant or sorcery card is revealed this way, draw a card.";

#[test]
fn a_revealed_instant_satisfies_the_restated_result() {
    let rule = compile("Sorcery", OPTIONAL_REVEAL);
    let mut engine = engine();
    top_card(&mut engine, "top-instant", "Instant");
    let hand = engine.state.players[0].hand.len();
    resolve(
        &mut engine,
        &rule,
        &mut Chooser {
            accepting: vec!["player-0"],
            amount: 0,
        },
    );
    assert_eq!(engine.state.players[0].hand.len(), hand + 1, "{rule:#}");
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "top-instant"),
        "the draw drew the revealed instant: {rule:#}"
    );
}

#[test]
fn a_declined_reveal_or_a_land_reveals_no_instant() {
    let rule = compile("Sorcery", OPTIONAL_REVEAL);
    // Declined: nothing is revealed, so nothing is drawn.
    let mut engine = engine();
    top_card(&mut engine, "top-instant", "Instant");
    let hand = engine.state.players[0].hand.len();
    resolve(
        &mut engine,
        &rule,
        &mut Chooser {
            accepting: Vec::new(),
            amount: 0,
        },
    );
    assert_eq!(engine.state.players[0].hand.len(), hand, "{rule:#}");
    // Revealed, but a land: the restated noun keeps no card.
    let mut engine = self::engine();
    top_card(&mut engine, "top-land", "Basic Land - Island");
    let hand = engine.state.players[0].hand.len();
    resolve(
        &mut engine,
        &rule,
        &mut Chooser {
            accepting: vec!["player-0"],
            amount: 0,
        },
    );
    assert_eq!(engine.state.players[0].hand.len(), hand, "{rule:#}");
}

#[test]
fn a_discard_for_each_card_drawn_this_way_reads_the_draw() {
    let rule = compile(
        "Sorcery",
        "Draw two cards, then discard a card for each card drawn this way.",
    );
    let mut engine = engine();
    let hand = engine.state.players[0].hand.len();
    let graveyard = engine.state.players[0].graveyard.len();
    resolve(
        &mut engine,
        &rule,
        &mut Chooser {
            accepting: vec!["player-0"],
            amount: 0,
        },
    );
    assert_eq!(engine.state.players[0].hand.len(), hand, "{rule:#}");
    assert_eq!(
        engine.state.players[0].graveyard.len(),
        graveyard + 2,
        "{rule:#}"
    );
}

#[test]
fn a_linked_exile_count_follows_the_cards_still_exiled_with_the_source() {
    // Lumbering Battlement's static count with a linked exiling ability on
    // the same face (CR 607.2a).
    let rules = compile_all(
        "Creature — Construct",
        "{T}: Exile target card from a graveyard.\nThis creature gets +1/+1 for each card exiled with it.",
    );
    assert!(
        rules
            .iter()
            .any(|rule| rule.to_string().contains("\"cardsExiledWithSource\"")),
        "{rules:#?}"
    );
    let mut engine = engine();
    let mut source_definition = definition("battlement", "Creature — Construct");
    source_definition.rules = rules.clone();
    engine.state.players[0]
        .battlefield
        .push(instance("battlement", 0, source_definition));
    admit(&mut engine);
    let source = engine.state.players[0].battlefield[0].clone();
    assert_eq!(engine.static_power_toughness_bonus(&source), (0, 0));
    // Two cards exiled with the source, one exiled by something else.
    for id in ["linked-a", "linked-b", "unlinked"] {
        engine.state.players[1]
            .exile
            .push(instance(id, 1, definition(id, "Creature — Bear")));
    }
    for id in ["linked-a", "linked-b"] {
        engine.state.rule_modifiers.push(json!({
            "kind": "exiledWithSource",
            "sourceCardInstanceId": "battlement",
            "cardInstanceId": id,
            "returnWhenSourceLeaves": false,
        }));
    }
    assert_eq!(engine.static_power_toughness_bonus(&source), (2, 2));
    // A linked card that left exile is no longer exiled with the source.
    let leaving = engine.state.players[1]
        .exile
        .iter()
        .position(|card| card.instance_id == "linked-a")
        .expect("the linked card is in exile");
    let card = engine.state.players[1].exile.remove(leaving);
    engine.state.players[1].graveyard.push(card);
    assert_eq!(engine.static_power_toughness_bonus(&source), (1, 1));
}

#[test]
fn a_discarded_hand_is_the_restated_set_of_discarded_cards() {
    // Malfegor's and Pyretic Charge's producer: `discard your hand` records
    // the cards it discarded, which a later count restates.
    let rule = compile(
        "Sorcery",
        "Discard your hand. You gain 1 life for each card discarded this way.",
    );
    let mut engine = engine();
    let hand = engine.state.players[0].hand.len() as i32;
    let life = engine.state.players[0].life;
    resolve(
        &mut engine,
        &rule,
        &mut Chooser {
            accepting: vec!["player-0"],
            amount: 0,
        },
    );
    assert!(engine.state.players[0].hand.is_empty(), "{rule:#}");
    assert_eq!(engine.state.players[0].life, life + hand, "{rule:#}");
}
