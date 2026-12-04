//! Real Oracle text -> primitive IR -> engine behavior for condition
//! predicates over the objects a trigger binds (batch 25):
//! - a source zone disjunction `if NAME is in your graveyard or on the
//!   battlefield` declares both zones of function (CR 113.6) and stays the
//!   intervening `if` (CR 603.4): the card triggers from either zone only;
//! - `if you cast it [from your hand]` and `if it was cast` read the cast
//!   record the permanent an entry event observed keeps (CR 601.2a), at
//!   trigger time and on resolution.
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

fn triggered_rule(rules: &[Value]) -> Value {
    rules
        .iter()
        .find(|rule| rule["kind"] == "triggeredAbility")
        .cloned()
        .expect("a triggered ability")
}

fn admit(engine: &mut GameEngine) {
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
}

fn resolve_stack(engine: &mut GameEngine) {
    let mut guard = 0;
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(&mut EmeritusDecisionProvider)
            .expect("the stack resolves");
        guard += 1;
        assert!(guard < 32, "the stack terminates");
    }
}

const FIREMANE_ANGEL: &str = "Flying, first strike\nAt the beginning of your upkeep, if Firemane Angel is in your graveyard or on the battlefield, you may gain 1 life.\n{6}{R}{R}{W}{W}: Return this card from your graveyard to the battlefield. Activate only during your upkeep.";

/// The real card: the guard declares the graveyard-or-battlefield zone of
/// function and stays the rechecked condition over the source.
#[test]
fn firemane_angel_declares_the_graveyard_or_battlefield_zone_of_function() {
    let rules = parsed_rules(
        "Firemane Angel",
        "Creature — Angel",
        "{3}{R}{W}{W}",
        FIREMANE_ANGEL,
    );
    let rule = triggered_rule(&rules);
    assert_eq!(rule["triggerZone"], "graveyardOrBattlefield", "{rule:#}");
    assert_eq!(rule["condition"]["kind"], "objectInZone", "{rule:#}");
    assert_eq!(
        rule["condition"]["zones"],
        json!(["graveyard", "battlefield"]),
        "{rule:#}"
    );
}

#[derive(Clone, Copy, Debug)]
enum Zone {
    Battlefield,
    Graveyard,
    Hand,
    Exile,
}

/// The life player 0 gains at its upkeep with the probe in `zone`. The probe
/// states the real guard with a mandatory life gain, so no optional choice
/// decides the outcome.
fn upkeep_life_gain(zone: Zone) -> i64 {
    let oracle = "At the beginning of your upkeep, if Probe Angel is in your graveyard or on the battlefield, you gain 1 life.";
    let mut definition = test_definition("probe-angel", "Creature - Angel");
    definition.name = "Probe Angel".to_string();
    definition.mana_cost = "{3}{R}{W}{W}".to_string();
    definition.rules = parsed_rules("Probe Angel", "Creature — Angel", "{3}{R}{W}{W}", oracle);
    assert_eq!(
        triggered_rule(&definition.rules)["triggerZone"],
        "graveyardOrBattlefield"
    );
    let source = test_instance("probe-angel", definition, "player-0");
    let mut engine = test_engine(2);
    engine.state.step = GameStep::Upkeep;
    engine.state.active_player = 0;
    for player in &mut engine.state.players {
        player.hand.clear();
        player.graveyard.clear();
        player.battlefield.clear();
        player.exile.clear();
        player.command_zone.clear();
    }
    let player = &mut engine.state.players[0];
    match zone {
        Zone::Battlefield => player.battlefield.push(source),
        Zone::Graveyard => player.graveyard.push(source),
        Zone::Hand => player.hand.push(source),
        Zone::Exile => player.exile.push(source),
    }
    admit(&mut engine);
    let life = i64::from(engine.state.players[0].life);
    engine.enqueue_step_triggers("upkeep");
    resolve_stack(&mut engine);
    i64::from(engine.state.players[0].life) - life
}

/// The upkeep trigger functions from the graveyard and from the
/// battlefield, never from a hand or exile (CR 113.6).
#[test]
fn a_graveyard_or_battlefield_guard_triggers_from_both_zones_only() {
    assert_eq!(upkeep_life_gain(Zone::Graveyard), 1);
    assert_eq!(upkeep_life_gain(Zone::Battlefield), 1);
    assert_eq!(upkeep_life_gain(Zone::Hand), 0);
    assert_eq!(upkeep_life_gain(Zone::Exile), 0);
}

/// How a creature entering the battlefield was put there.
#[derive(Clone, Copy, Debug)]
enum EntryRecord {
    CastFromHand,
    CastFromElsewhere,
    NotCast,
}

fn entering_creature(
    instance_id: &str,
    controller: &str,
    power: &str,
    toughness: &str,
    record: EntryRecord,
) -> CardInstance {
    let mut definition = test_definition(instance_id, "Creature - Bear");
    definition.power = Some(power.to_string());
    definition.toughness = Some(toughness.to_string());
    let mut entering = test_instance(instance_id, definition, controller);
    let (cast, from_hand) = match record {
        EntryRecord::CastFromHand => (true, true),
        EntryRecord::CastFromElsewhere => (true, false),
        EntryRecord::NotCast => (false, false),
    };
    entering.flags.insert("wasCast".to_string(), cast);
    entering
        .flags
        .insert("wasCastFromHand".to_string(), from_hand);
    entering
}

/// The life player 0 gains when a creature with `record`, controlled by
/// `controller`, enters while the observer with `oracle` is on player 0's
/// battlefield; `published` is whether the trigger was put on the stack.
fn entry_life_gain(oracle: &str, controller: &str, record: EntryRecord) -> (bool, i64) {
    let mut definition = test_definition("probe-observer", "Enchantment");
    definition.name = "Probe Observer".to_string();
    definition.rules = parsed_rules("Probe Observer", "Enchantment", "{1}{G}", oracle);
    let observer = test_instance("probe-observer", definition, "player-0");
    let mut engine = test_engine(2);
    for player in &mut engine.state.players {
        player.battlefield.clear();
    }
    engine.state.players[0].battlefield.push(observer);
    let entering = entering_creature("entering-bear", controller, "2", "2", record);
    let index = usize::from(controller == "player-1");
    engine.state.players[index]
        .battlefield
        .push(entering.clone());
    admit(&mut engine);
    engine.enqueue_enter_battlefield_triggers(&entering);
    let published = !engine.state.stack.is_empty();
    let life = i64::from(engine.state.players[0].life);
    resolve_stack(&mut engine);
    (published, i64::from(engine.state.players[0].life) - life)
}

/// `if you cast it from your hand`: the entering creature's own record and
/// its controller, the player who cast it (CR 608.3a).
#[test]
fn you_cast_it_from_your_hand_reads_the_entering_permanents_record() {
    let oracle = "Whenever a creature enters, if you cast it from your hand, you gain 1 life.";
    let rule = triggered_rule(&parsed_rules(
        "Probe Observer",
        "Enchantment",
        "{1}{G}",
        oracle,
    ));
    assert!(
        rule["condition"].to_string().contains("objectWasCast"),
        "{rule:#}"
    );
    assert_eq!(
        entry_life_gain(oracle, "player-0", EntryRecord::CastFromHand),
        (true, 1)
    );
    assert_eq!(
        entry_life_gain(oracle, "player-0", EntryRecord::CastFromElsewhere),
        (false, 0)
    );
    assert_eq!(
        entry_life_gain(oracle, "player-0", EntryRecord::NotCast),
        (false, 0)
    );
    // An opponent cast it: not `you`.
    assert_eq!(
        entry_life_gain(oracle, "player-1", EntryRecord::CastFromHand),
        (false, 0)
    );
}

/// `if it was cast` names no caster; `if it wasn't cast` is its negation.
#[test]
fn it_was_cast_reads_the_record_whoever_cast_it() {
    let cast = "Whenever a creature enters, if it was cast, you gain 1 life.";
    assert_eq!(
        entry_life_gain(cast, "player-1", EntryRecord::CastFromElsewhere),
        (true, 1)
    );
    assert_eq!(
        entry_life_gain(cast, "player-0", EntryRecord::NotCast),
        (false, 0)
    );
    let uncast = "Whenever a creature enters, if it wasn't cast, you gain 1 life.";
    assert_eq!(
        entry_life_gain(uncast, "player-0", EntryRecord::NotCast),
        (true, 1)
    );
    assert_eq!(
        entry_life_gain(uncast, "player-0", EntryRecord::CastFromHand),
        (false, 0)
    );
}

const WILD_PAIR: &str = "Whenever a creature enters, if you cast it from your hand, you may search your library for a creature card with the same total power and toughness, put it onto the battlefield, then shuffle.";

/// Wild Pair: the trigger exists only for a creature cast from its
/// controller's hand, and its search finds only a creature card whose total
/// power and toughness equals the entering creature's (1/3 -> total 4).
#[test]
fn wild_pair_searches_for_the_entering_creatures_total_only_after_a_hand_cast() {
    for (record, expected_trigger) in [
        (EntryRecord::CastFromHand, true),
        (EntryRecord::CastFromElsewhere, false),
        (EntryRecord::NotCast, false),
    ] {
        let mut definition = test_definition("wild-pair", "Enchantment");
        definition.name = "Wild Pair".to_string();
        definition.mana_cost = "{4}{G}{G}".to_string();
        definition.rules = parsed_rules("Wild Pair", "Enchantment", "{4}{G}{G}", WILD_PAIR);
        let mut engine = test_engine(2);
        for player in &mut engine.state.players {
            player.battlefield.clear();
        }
        engine.state.players[0].battlefield.push(test_instance(
            "wild-pair",
            definition,
            "player-0",
        ));
        let library_creature = |id: &str, power: &str, toughness: &str| {
            let mut definition = test_definition(id, "Creature - Beast");
            definition.power = Some(power.to_string());
            definition.toughness = Some(toughness.to_string());
            test_instance(id, definition, "player-0")
        };
        engine.state.players[0].library = vec![
            library_creature("same-total", "2", "2"),
            library_creature("other-total", "2", "3"),
        ];
        let entering = entering_creature("entering-wall", "player-0", "1", "3", record);
        engine.state.players[0].battlefield.push(entering.clone());
        admit(&mut engine);
        engine.enqueue_enter_battlefield_triggers(&entering);
        assert_eq!(
            !engine.state.stack.is_empty(),
            expected_trigger,
            "{record:?}"
        );
        resolve_stack(&mut engine);
        let battlefield = &engine.state.players[0].battlefield;
        assert!(
            !battlefield
                .iter()
                .any(|card| card.instance_id == "other-total"),
            "{record:?}: a creature card of another total is never found"
        );
        if !expected_trigger {
            assert_eq!(engine.state.players[0].library.len(), 2, "{record:?}");
        }
    }
}
