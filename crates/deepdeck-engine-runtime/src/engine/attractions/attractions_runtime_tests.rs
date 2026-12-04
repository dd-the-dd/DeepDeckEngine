//! Runtime proofs of the Attraction domain (CR 701.51, 701.52, 702.159,
//! 718): the deck built from the deck list, opening, rolling to visit with
//! the lit numbers of each Attraction only, claiming the prize, and a
//! ticket-counter activation cost (CR 107.17). The real-card rows compile
//! the printed Oracle text and execute the compiled rules.
use super::*;
use crate::oracle::{OracleCardParseRequest, parse_oracle_card};

/// Takes the first offered option of every decision.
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

fn definition(id: &str, type_line: &str) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        name: id.to_string(),
        type_line: type_line.to_string(),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        mana_cost: "{0}".to_string(),
        power: None,
        toughness: None,
        rules: Vec::new(),
    }
}

fn instance(id: &str, definition: CardDefinition, controller: &str) -> CardInstance {
    let mut card = card_instance(controller, &definition, 0);
    card.instance_id = id.to_string();
    card.controller = controller.to_string();
    card
}

fn controller() -> Value {
    json!({ "kind": "controllerOf", "object": { "kind": "self" } })
}

fn gain_life(amount: i64) -> Value {
    json!({
        "kind": "gainLife",
        "player": controller(),
        "amount": { "kind": "integer", "value": amount },
    })
}

fn visit_rule(effects: Value) -> Value {
    json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "attractionVisited", "attraction": { "kind": "self" } },
        "effects": effects,
    })
}

fn player_event_observer(kind: &str) -> Value {
    json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": kind, "player": controller() },
        "effects": [gain_life(1)],
    })
}

/// An Attraction with one printing's lights and a visit gaining 1 life.
fn attraction(id: &str, lights: &[i64]) -> CardDefinition {
    let mut card = definition(id, "Artifact \u{2014} Attraction");
    card.rules.push(visit_rule(json!([gain_life(1)])));
    attach_attraction_lights(&mut card, lights).expect("valid lights");
    card
}

/// Player 0's deck list holds `attractions` beside twelve basic lands.
fn engine_with_attractions(attractions: Vec<CardDefinition>) -> GameEngine {
    let filler = definition("filler", "Basic Land \u{2014} Plains");
    GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|index| {
                    let mut cards = vec![filler.clone(); 12];
                    if index == 0 {
                        cards.extend(attractions.iter().cloned());
                    }
                    PlayerDeck {
                        id: format!("player-{index}"),
                        name: format!("Player {index}"),
                        starting_life: 20,
                        cards,
                    }
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        718,
    )
    .expect("attraction test setup is valid")
}

fn stack_object(id: &str, card: CardInstance) -> StackObject {
    StackObject {
        id: id.to_string(),
        controller: card.controller.clone(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn execute(engine: &mut GameEngine, effects: Value, object: &StackObject) {
    engine
        .execute_effects(
            &effects,
            object,
            &mut BTreeMap::new(),
            &mut object.decisions.clone(),
            &mut FirstOption,
        )
        .expect("the Attraction primitives resolve");
}

fn stacked_sources(engine: &GameEngine) -> Vec<String> {
    engine
        .state
        .stack
        .iter()
        .map(|object| object.card.instance_id.clone())
        .collect()
}

fn battlefield_ids(engine: &GameEngine, player: usize) -> Vec<String> {
    engine.state.players[player]
        .battlefield
        .iter()
        .map(|card| card.instance_id.clone())
        .collect()
}

fn compile(name: &str, type_line: &str, oracle_text: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(oracle_text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .name("attraction-runtime-parser".to_string())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    parsed
        .abilities
        .iter()
        .map(|ability| ability.rule.clone().expect("canonical rule"))
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

/// CR 718.2: Attractions form a shuffled supplementary deck, never part of
/// the library; lights are validated printing data (CR 718.1).
#[test]
fn attraction_cards_form_the_attraction_deck_and_not_the_library() {
    let engine = engine_with_attractions(vec![
        attraction("kiddie-coaster", &[2, 5, 6]),
        attraction("information-booth", &[2, 6]),
    ]);
    assert_eq!(engine.attraction_deck("player-0").len(), 2);
    assert!(engine.attraction_deck("player-1").is_empty());
    assert!(
        engine.state.players[0]
            .library
            .iter()
            .all(|card| !is_attraction_card(&card.definition))
    );
    assert_eq!(engine.state.players[0].library.len(), 12);

    let mut not_attraction = definition("artifact", "Artifact");
    assert!(attach_attraction_lights(&mut not_attraction, &[1]).is_err());
    let mut invalid = definition("bad-lights", "Artifact \u{2014} Attraction");
    assert!(attach_attraction_lights(&mut invalid, &[]).is_err());
    assert!(attach_attraction_lights(&mut invalid, &[7]).is_err());
    assert!(attach_attraction_lights(&mut invalid, &[2, 2]).is_err());
    assert!(attraction_lights(&invalid).is_none());
}

/// CR 701.51b-c: opening moves the top card of the opener's Attraction deck
/// onto the battlefield under their control and triggers `whenever you
/// open an Attraction`; an empty deck opens nothing.
#[test]
fn opening_puts_the_top_attraction_onto_the_battlefield_and_triggers() {
    let mut engine = engine_with_attractions(vec![attraction("only-attraction", &[1])]);
    let mut watcher = definition("open-watcher", "Creature \u{2014} Human Gamer");
    watcher.rules = vec![player_event_observer("attractionOpened")];
    assert!(watcher.rules.iter().all(rule_is_executable));
    engine.state.players[0].battlefield = vec![instance("open-watcher", watcher, "player-0")];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let open = json!([{
        "kind": "openAttractions",
        "player": controller(),
        "count": { "kind": "integer", "value": 2 },
    }]);
    assert!(open.as_array().unwrap().iter().all(effect_supported));
    let spell = instance(
        "open-spell",
        definition("open-spell", "Sorcery"),
        "player-0",
    );
    execute(&mut engine, open, &stack_object("stack:open", spell));

    assert!(engine.attraction_deck("player-0").is_empty());
    let opened = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| is_attraction_card(&card.definition))
        .expect("the opened Attraction is on the battlefield");
    assert_eq!(opened.controller, "player-0");
    let opened_events = engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "attractionOpened")
        .count();
    assert_eq!(opened_events, 1, "two requested, one card left to open");
    assert_eq!(stacked_sources(&engine), vec!["open-watcher".to_string()]);
}

/// CR 701.52a, 702.159a: one d6 roll; only Attractions with that number lit
/// up are visited and trigger their visit abilities. The roll is also a die
/// roll (CR 706) and a `roll to visit` event.
#[test]
fn rolling_to_visit_triggers_only_attractions_with_the_rolled_number_lit() {
    let mut engine =
        engine_with_attractions(vec![attraction("lit", &[1]), attraction("unlit", &[1])]);
    engine
        .open_attractions("player-0", 2)
        .expect("both Attractions open");
    // The seeded roll is read ahead from a copy of the engine's generator.
    let result = engine.clone().roll_one_die(6);
    let other = i64::from(result % 6 + 1);
    for card in &mut engine.state.players[0].battlefield {
        match card.instance_id.as_str() {
            id if id.contains(":lit:") => {
                attach_attraction_lights(&mut card.definition, &[i64::from(result)])
                    .expect("lit set");
            }
            id if id.contains(":unlit:") => {
                attach_attraction_lights(&mut card.definition, &[other]).expect("unlit set");
            }
            _ => {}
        }
    }
    let mut roll_watcher = definition("roll-watcher", "Artifact");
    roll_watcher.rules = vec![player_event_observer("attractionsVisitRolled")];
    let mut visit_watcher = definition("visit-watcher", "Enchantment \u{2014} Aura");
    visit_watcher.rules = vec![player_event_observer("attractionVisited")];
    engine.state.players[0]
        .battlefield
        .push(instance("roll-watcher", roll_watcher, "player-0"));
    engine.state.players[0]
        .battlefield
        .push(instance("visit-watcher", visit_watcher, "player-0"));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine.state.stack.clear();

    let rolled = engine
        .roll_to_visit_attractions("player-0", None)
        .expect("the roll resolves");
    assert_eq!(rolled, result);
    let stacked = stacked_sources(&engine);
    assert!(stacked.iter().any(|id| id.contains(":lit:")), "{stacked:?}");
    assert!(
        !stacked.iter().any(|id| id.contains(":unlit:")),
        "{stacked:?}"
    );
    assert_eq!(stacked.iter().filter(|id| *id == "roll-watcher").count(), 1);
    assert_eq!(
        stacked.iter().filter(|id| *id == "visit-watcher").count(),
        1
    );
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| { event.kind == "dieRolled" && event.detail["result"] == json!(result) })
    );
}

/// CR 505.5: the turn-based roll happens only when the active player
/// controls an Attraction.
#[test]
fn the_turn_based_roll_needs_a_controlled_attraction() {
    let mut engine = engine_with_attractions(vec![attraction("all-lit", &[1, 2, 3, 4, 5, 6])]);
    engine
        .roll_to_visit_turn_based_action()
        .expect("no roll without Attractions");
    assert!(
        !engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "dieRolled")
    );

    engine
        .open_attractions("player-0", 1)
        .expect("the Attraction opens");
    engine.state.stack.clear();
    engine
        .roll_to_visit_turn_based_action()
        .expect("the turn-based roll resolves");
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "dieRolled")
    );
    assert!(
        stacked_sources(&engine)
            .iter()
            .any(|id| id.contains(":all-lit:"))
    );
}

/// CR 702.159b: `claim the prize` performs the source Attraction's Prize
/// actions inside the resolving visit ability and is one claim event; a
/// source without a Prize paragraph refuses.
#[test]
fn claiming_the_prize_performs_the_prize_actions_of_the_source() {
    let mut engine = engine_with_attractions(Vec::new());
    let mut booth = attraction("prize-booth", &[3]);
    booth.rules.push(json!({
        "kind": "attractionPrize",
        "source": { "kind": "self" },
        "effects": [gain_life(3)],
    }));
    assert!(booth.rules.iter().all(rule_is_executable));
    let mut gamer = definition("prize-watcher", "Legendary Creature \u{2014} Human Gamer");
    gamer.rules = vec![player_event_observer("attractionPrizeClaimed")];
    engine.state.players[0].battlefield = vec![
        instance("prize-booth", booth, "player-0"),
        instance("prize-watcher", gamer, "player-0"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let claim = json!([{ "kind": "claimAttractionPrize", "attraction": { "kind": "self" } }]);
    let source = engine.state.players[0].battlefield[0].clone();
    execute(
        &mut engine,
        claim.clone(),
        &stack_object("stack:visit", source),
    );
    assert_eq!(engine.state.players[0].life, 23);
    assert_eq!(stacked_sources(&engine), vec!["prize-watcher".to_string()]);

    let plain = instance(
        "plain-attraction",
        attraction("plain-attraction", &[4]),
        "player-0",
    );
    let refused = engine.execute_effects(
        &claim,
        &stack_object("stack:plain", plain),
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut FirstOption,
    );
    assert!(refused.is_err());
}

/// CR 107.17, 118.3: `{TK}` is one ticket counter; a ticket-counter cost is
/// the shared player-counter payment, refused when unaffordable.
#[test]
fn ticket_counters_pay_an_activation_cost() {
    let mut engine = engine_with_attractions(Vec::new());
    let rule = json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [{
            "kind": "payPlayerCounters",
            "player": controller(),
            "counter": "ticket",
            "count": { "kind": "integer", "value": 2 },
        }],
        "effects": [],
    });
    let mut source = definition("ticket-source", "Artifact");
    source.rules = vec![rule.clone()];
    engine.state.players[0].battlefield = vec![instance("ticket-source", source, "player-0")];
    engine.state.players[0]
        .counters
        .insert("ticket".to_string(), 1);
    assert!(!engine.activated_nonmana_costs_are_payable(
        &rule,
        "player-0",
        "ticket-source",
        &BTreeMap::new(),
    ));
    engine.state.players[0]
        .counters
        .insert("ticket".to_string(), 3);
    let action = LegalAction {
        id: "activate:ticket-source".to_string(),
        kind: ActionKind::ActivateAbility,
        player_id: "player-0".to_string(),
        label: "Activate ticket ability".to_string(),
        card_instance_id: Some("ticket-source".to_string()),
        payment_sources: Vec::new(),
        decisions: BTreeMap::from([("activatedLifePayment".to_string(), Value::from(0))]),
        targets: BTreeMap::new(),
        target_order: Vec::new(),
        attacker_id: None,
        blocker_id: None,
    };
    let payment = engine
        .prepare_activated_cost_payment(&action, &rule)
        .expect("three tickets pay a two-ticket cost");
    let committed = engine
        .commit_activated_cost_payment(&payment)
        .expect("the ticket payment commits");
    engine.publish_activated_cost_payment(committed);
    assert_eq!(engine.state.players[0].counters.get("ticket"), Some(&1));
}

/// Real cards: Information Booth's visit (CR 702.159a), Line Cutter's roll
/// to visit, The Most Dangerous Gamer's open / opened / prize-claimed
/// triggers and Ticket Turbotubes' `you get {TK}` compile to executable
/// rules of this domain.
#[test]
fn real_attraction_cards_compile_to_executable_rules() {
    let booth = compile(
        "Information Booth",
        "Artifact \u{2014} Attraction",
        "Visit \u{2014} Draw a card.",
    );
    assert_eq!(booth[0]["event"]["kind"], "attractionVisited");
    let cutter = compile(
        "Line Cutter",
        "Creature \u{2014} Human Rogue Guest",
        "When this creature enters, roll to visit your Attractions.",
    );
    assert_eq!(cutter[0]["effects"][0]["kind"], "rollToVisitAttractions");
    let gamer = compile(
        "The Most Dangerous Gamer",
        "Legendary Creature \u{2014} Human Gamer Guest",
        "Deathtouch\nWhenever The Most Dangerous Gamer enters or attacks, open an Attraction.\nWhenever you open an Attraction, put a +1/+1 counter on The Most Dangerous Gamer.\nWhenever you claim the prize of an Attraction, destroy target permanent.",
    );
    assert_eq!(gamer[2]["event"]["kind"], "attractionOpened");
    assert_eq!(gamer[3]["event"]["kind"], "attractionPrizeClaimed");
    let tubes = compile(
        "Ticket Turbotubes",
        "Artifact",
        "{T}: Add one mana of any color.\n{3}, {T}: You get {TK} (a ticket counter).",
    );
    assert_eq!(tubes[1]["effects"][0]["counter"], "ticket");
}
