//! Real Oracle text -> primitive IR -> engine behavior for the batch-20
//! referenced-object condition atoms:
//! - the universal over a battlefield query (`if all lands on the
//!   battlefield are Islands`, CR 109.2) is `count(QUERY and not PREDICATE)
//!   <= 0`, so one non-Island land falsifies it and no land holds vacuously;
//! - the intervening `if NAME is suspended` (CR 702.62b, 113.6) declares
//!   exile as the trigger's zone of function and reads the card's suspended
//!   state (suspend and a time counter);
//! - a postposed `if it's a permanent card with mana value 3 or less` in a
//!   `you may` body reads the revealed card the enclosing program focused,
//!   the typed card alternative of the pronoun (CR 608.2c, 400.7). Matter
//!   Reshaper's trailing `Otherwise` over that body stays a known gap
//!   (`sequence.conditional.otherwise`).
use super::*;

fn parsed_rules(card_name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: card_name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(
        parsed.status, "canonical",
        "{oracle}: {:#?}",
        parsed.abilities
    );
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

fn card(
    instance_id: &str,
    name: &str,
    type_line: &str,
    mana_cost: &str,
    oracle: &str,
) -> CardInstance {
    let mut definition = test_definition(instance_id, type_line);
    definition.name = name.to_string();
    definition.mana_cost = mana_cost.to_string();
    definition.rules = parsed_rules(name, type_line, mana_cost, oracle);
    test_instance(instance_id, definition, "player-0")
}

fn plain(instance_id: &str, type_line: &str, mana_cost: &str, owner: &str) -> CardInstance {
    let mut definition = test_definition(instance_id, type_line);
    if !mana_cost.is_empty() {
        definition.mana_cost = mana_cost.to_string();
    }
    test_instance(instance_id, definition, owner)
}

fn empty_engine(step: GameStep) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.step = step;
    engine.state.active_player = 0;
    for player in &mut engine.state.players {
        player.hand.clear();
        player.library.clear();
        player.graveyard.clear();
        player.battlefield.clear();
        player.exile.clear();
        player.command_zone.clear();
    }
    engine
}

fn admit(engine: &mut GameEngine) {
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
}

fn resolve_stack(engine: &mut GameEngine, provider: &mut dyn DecisionProvider) {
    let mut guard = 0;
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(provider)
            .expect("the stack resolves");
        guard += 1;
        assert!(guard < 32, "the stack terminates");
    }
}

fn triggered_rule(source: &CardInstance) -> Value {
    source
        .definition
        .rules
        .iter()
        .find(|rule| rule["kind"] == "triggeredAbility")
        .cloned()
        .expect("a triggered ability")
}

/// Accepts every optional resolution choice (`You may ...`): the accepting
/// option precedes the decline, which the runtime appends last.
struct AcceptOptionalDecisionProvider;

impl DecisionProvider for AcceptOptionalDecisionProvider {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        match request.kind {
            // Accept the optional action: the option that is not `Decline`.
            DecisionKind::ResolutionChoice if !request.options.is_empty() => Ok(request
                .options
                .iter()
                .position(|option| !option.label.contains("Decline"))
                .unwrap_or(0)),
            _ => EmeritusDecisionProvider.choose(state, request),
        }
    }
}

/// `At the beginning of your upkeep, if all lands on the battlefield are
/// Islands, you gain 2 life.`: every land of both players is an Island, one
/// Forest falsifies the universal, and no land at all holds vacuously.
#[test]
fn all_lands_on_the_battlefield_are_islands_is_a_universal_over_the_query() {
    let tide = card(
        "probe-tide",
        "Probe Tide",
        "Enchantment",
        "{1}{U}",
        "At the beginning of your upkeep, if all lands on the battlefield are Islands, you gain 2 life.",
    );
    let condition = &triggered_rule(&tide)["condition"];
    assert_eq!(condition["kind"], "compare", "{condition:#}");
    assert_eq!(
        condition["left"]["kind"], "countPermanents",
        "{condition:#}"
    );
    assert_eq!(condition["right"]["value"], 0, "{condition:#}");

    let life_gain = |lands: &[(&str, &str, &str)]| {
        let mut engine = empty_engine(GameStep::Upkeep);
        engine.state.players[0].battlefield.push(tide.clone());
        for (id, type_line, owner) in lands {
            let index = usize::from(*owner == "player-1");
            engine.state.players[index]
                .battlefield
                .push(plain(id, type_line, "", owner));
        }
        admit(&mut engine);
        let life = i64::from(engine.state.players[0].life);
        engine.enqueue_step_triggers("upkeep");
        resolve_stack(&mut engine, &mut EmeritusDecisionProvider);
        i64::from(engine.state.players[0].life) - life
    };
    let islands = [
        ("island-a", "Basic Land \u{2014} Island", "player-0"),
        ("island-b", "Basic Land \u{2014} Island", "player-1"),
    ];
    assert_eq!(life_gain(&islands), 2, "every land is an Island");
    let mixed = [
        islands[0],
        islands[1],
        ("forest", "Basic Land \u{2014} Forest", "player-1"),
    ];
    assert_eq!(life_gain(&mixed), 0, "one Forest falsifies the universal");
    assert_eq!(life_gain(&[]), 2, "no land holds vacuously");
}

/// `if Probe Sleeper is suspended` (Nihilith's guard): the trigger functions
/// from exile and holds only while the card is suspended, i.e. it has a
/// time counter; a suspended card without time counters and the same card
/// on the battlefield do not gain life.
#[test]
fn a_suspended_guard_functions_from_exile_and_reads_the_suspended_state() {
    let sleeper = card(
        "probe-sleeper",
        "Probe Sleeper",
        "Creature \u{2014} Horror",
        "{3}{B}",
        "At the beginning of your upkeep, if Probe Sleeper is suspended, you gain 1 life.",
    );
    let rule = triggered_rule(&sleeper);
    assert_eq!(rule["triggerZone"], "exile", "{rule:#}");
    assert_eq!(rule["condition"]["kind"], "sourceIsSuspended", "{rule:#}");

    let life_gain = |time_counters: i32, exiled: bool| {
        let mut engine = empty_engine(GameStep::Upkeep);
        let mut source = sleeper.clone();
        source.flags.insert("suspended".to_string(), true);
        if time_counters > 0 {
            source.counters.insert("time".to_string(), time_counters);
        }
        if exiled {
            engine.state.players[0].exile.push(source);
        } else {
            engine.state.players[0].battlefield.push(source);
        }
        admit(&mut engine);
        let life = i64::from(engine.state.players[0].life);
        engine.enqueue_step_triggers("upkeep");
        resolve_stack(&mut engine, &mut EmeritusDecisionProvider);
        i64::from(engine.state.players[0].life) - life
    };
    assert_eq!(life_gain(3, true), 1, "suspended in exile");
    assert_eq!(life_gain(0, true), 0, "exiled without a time counter");
    assert_eq!(life_gain(3, false), 0, "a permanent is not suspended");
}

/// Matter Reshaper's first two sentences: the revealed card goes onto the
/// battlefield when it is a permanent card with mana value 3 or less (the
/// accepted `may`); a five-mana creature card or an instant card stays.
#[test]
fn revealed_card_enters_only_when_it_is_a_small_permanent_card() {
    let oracle = "When this creature dies, reveal the top card of your library. You may put that card onto the battlefield if it's a permanent card with mana value 3 or less.";
    let reshaper = card(
        "matter-reshaper",
        "Matter Reshaper",
        "Creature \u{2014} Eldrazi",
        "{2}{C}",
        oracle,
    );
    let destination = |type_line: &str, mana_cost: &str| {
        let mut engine = empty_engine(GameStep::PrecombatMain);
        engine.state.players[0].battlefield.push(reshaper.clone());
        engine.state.players[0]
            .library
            .push(plain("revealed", type_line, mana_cost, "player-0"));
        admit(&mut engine);
        engine
            .move_permanent_to_graveyard("matter-reshaper", "destroyed")
            .expect("the creature dies");
        resolve_stack(&mut engine, &mut AcceptOptionalDecisionProvider);
        let player = &engine.state.players[0];
        let on_battlefield = player
            .battlefield
            .iter()
            .any(|card| card.instance_id == "revealed");
        let in_hand = player
            .hand
            .iter()
            .any(|card| card.instance_id == "revealed");
        (on_battlefield, in_hand)
    };
    assert_eq!(
        destination("Creature \u{2014} Bear", "{1}{G}"),
        (true, false),
        "a two-mana permanent card enters"
    );
    assert_eq!(
        destination("Creature \u{2014} Giant", "{4}{R}"),
        (false, false),
        "a five-mana permanent card stays"
    );
    assert_eq!(
        destination("Instant", "{U}"),
        (false, false),
        "a nonpermanent card stays"
    );
}

/// Declines every optional resolution choice (`may ...`).
struct DeclineOptionalDecisionProvider;

impl DecisionProvider for DeclineOptionalDecisionProvider {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        match request.kind {
            DecisionKind::ResolutionChoice if !request.options.is_empty() => Ok(request
                .options
                .iter()
                .position(|option| option.label.contains("Decline"))
                .unwrap_or(request.options.len() - 1)),
            _ => EmeritusDecisionProvider.choose(state, request),
        }
    }
}

/// Curse of the Cabal: `that player may sacrifice a permanent of their
/// choice. If the player does, put two time counters on this card.` The
/// trigger functions in exile (CR 113.6k), so the counters go on the exiled
/// card: accepting leaves it with two more time counters than declining,
/// and costs the permanent.
#[test]
fn a_suspended_card_gets_its_time_counters_in_exile() {
    let curse = card(
        "probe-curse",
        "Curse of the Cabal",
        "Sorcery",
        "{9}{B}",
        "Target player sacrifices half the permanents they control of their choice, rounded down.\nSuspend 2\u{2014}{2}{B}{B} (Rather than cast this card from your hand, you may pay {2}{B}{B} and exile it with two time counters on it. At the beginning of your upkeep, remove a time counter. When the last is removed, you may cast it without paying its mana cost.)\nAt the beginning of each player's upkeep, if this card is suspended, that player may sacrifice a permanent of their choice. If the player does, put two time counters on this card.",
    );
    let upkeep = |provider: &mut dyn DecisionProvider| {
        let mut engine = empty_engine(GameStep::Upkeep);
        let mut source = curse.clone();
        source.flags.insert("suspended".to_string(), true);
        source.counters.insert("time".to_string(), 5);
        engine.state.players[0].exile.push(source);
        engine.state.players[0]
            .battlefield
            .push(plain("offering", "Artifact", "{1}", "player-0"));
        admit(&mut engine);
        engine.enqueue_step_triggers("upkeep");
        resolve_stack(&mut engine, provider);
        let time = engine.state.players[0]
            .exile
            .iter()
            .find(|card| card.instance_id == "probe-curse")
            .and_then(|card| card.counters.get("time").copied())
            .unwrap_or(0);
        (time, engine.state.players[0].battlefield.len())
    };
    let (accepted, accepted_permanents) = upkeep(&mut AcceptOptionalDecisionProvider);
    let (declined, declined_permanents) = upkeep(&mut DeclineOptionalDecisionProvider);
    assert_eq!(accepted, declined + 2, "two more time counters in exile");
    assert_eq!(accepted_permanents, 0, "the permanent was sacrificed");
    assert_eq!(declined_permanents, 1, "nothing was sacrificed");
}
