//! Real Oracle text -> primitive IR -> engine behavior for zone-of-function
//! condition atoms (CR 113.6, 603.4) and one restated action outcome
//! (CR 608.2c):
//! - an intervening `if NAME is in the command zone` declares the command
//!   zone or battlefield as the trigger's zone of function and stays its
//!   condition: the card triggers from the command zone, not from the
//!   battlefield or a graveyard;
//! - `in the command zone or on the battlefield` triggers from both;
//! - `Activate only if this card is in your graveyard` is the ability's
//!   activation zone;
//! - `If a noncreature, nonland card was milled this way` counts the cards
//!   the mill put into the graveyard that satisfy the coordinated noun.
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

fn upkeep_engine() -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::Upkeep;
    engine.state.active_player = 0;
    for player in &mut engine.state.players {
        player.hand.clear();
        player.graveyard.clear();
        player.battlefield.clear();
        player.command_zone.clear();
    }
    engine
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

#[derive(Clone, Copy, Debug)]
enum Zone {
    Command,
    Battlefield,
    Graveyard,
}

/// The life gained by player 0 at its upkeep with `source` in `zone`.
fn upkeep_life_gain(source: &CardInstance, zone: Zone) -> i64 {
    let mut engine = upkeep_engine();
    let player = &mut engine.state.players[0];
    match zone {
        Zone::Command => player.command_zone.push(source.clone()),
        Zone::Battlefield => player.battlefield.push(source.clone()),
        Zone::Graveyard => player.graveyard.push(source.clone()),
    }
    admit(&mut engine);
    let life = i64::from(engine.state.players[0].life);
    engine.enqueue_step_triggers("upkeep");
    resolve_stack(&mut engine);
    i64::from(engine.state.players[0].life) - life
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

/// Oloro's command-zone guard: the trigger functions from the command zone
/// or the battlefield (the runtime observes the step from both) and its
/// intervening `if` keeps only the command zone.
#[test]
fn a_command_zone_guard_triggers_only_from_the_command_zone() {
    let ascetic = card(
        "probe-ascetic",
        "Probe Ascetic",
        "Legendary Creature - Giant Soldier",
        "{3}{W}{U}{B}",
        "At the beginning of your upkeep, if Probe Ascetic is in the command zone, you gain 2 life.",
    );
    let rule = triggered_rule(&ascetic);
    assert_eq!(rule["triggerZone"], "commandZoneOrBattlefield");
    assert_eq!(rule["condition"]["kind"], "objectInZone");
    assert_eq!(rule["condition"]["zones"], json!(["commandZone"]));
    assert_eq!(upkeep_life_gain(&ascetic, Zone::Command), 2);
    assert_eq!(upkeep_life_gain(&ascetic, Zone::Battlefield), 0);
    assert_eq!(upkeep_life_gain(&ascetic, Zone::Graveyard), 0);
}

/// Arahbo's eminence pair: both zones of the declaration trigger, a
/// graveyard does not.
#[test]
fn an_eminence_guard_triggers_from_the_command_zone_and_the_battlefield() {
    let warden = card(
        "probe-warden",
        "Probe Warden",
        "Legendary Creature - Cat Avatar",
        "{3}{G}{W}",
        "Eminence — At the beginning of your upkeep, if Probe Warden is in the command zone or on the battlefield, you gain 1 life.",
    );
    assert_eq!(
        triggered_rule(&warden)["triggerZone"],
        "commandZoneOrBattlefield"
    );
    assert_eq!(upkeep_life_gain(&warden, Zone::Command), 1);
    assert_eq!(upkeep_life_gain(&warden, Zone::Battlefield), 1);
    assert_eq!(upkeep_life_gain(&warden, Zone::Graveyard), 0);
}

/// Glory's restriction is the activated ability's zone of function.
#[test]
fn a_graveyard_activation_restriction_is_the_activation_zone() {
    let glory = card(
        "probe-glory",
        "Probe Glory",
        "Creature - Incarnation",
        "{3}{W}{W}",
        "Flying\n{2}{W}: Choose a color. Creatures you control gain protection from the chosen color until end of turn. Activate only if this card is in your graveyard.",
    );
    let rule = glory
        .definition
        .rules
        .iter()
        .find(|rule| rule["kind"] == "activatedAbility")
        .expect("an activated ability");
    assert_eq!(rule["activationZone"], "graveyard");
    assert!(crate::engine::support::activated_rule_usable_from_zone(
        rule,
        "graveyard"
    ));
    assert!(!crate::engine::support::activated_rule_usable_from_zone(
        rule,
        "battlefield"
    ));
}

fn library_card(instance_id: &str, type_line: &str) -> CardInstance {
    test_instance(
        instance_id,
        test_definition(instance_id, type_line),
        "player-0",
    )
}

/// `If a noncreature, nonland card was milled this way` (Old Rutstein's
/// coordinated noun): two instants milled satisfy it, two lands do not.
#[test]
fn a_coordinated_noun_restates_the_mill_result() {
    for (type_line, gained) in [("Instant", 3), ("Land - Forest", 0)] {
        let probe = card(
            "probe-mill",
            "Probe Sifting",
            "Sorcery",
            "{0}",
            "Mill two cards. If a noncreature, nonland card was milled this way, you gain 3 life.",
        );
        let mut engine = upkeep_engine();
        engine.state.step = GameStep::PrecombatMain;
        engine.state.players[0].library = (0..2)
            .map(|index| library_card(&format!("milled-{index}"), type_line))
            .collect();
        engine.state.players[0].hand = vec![probe];
        admit(&mut engine);
        let action = engine
            .legal_priority_actions(0)
            .into_iter()
            .find(|action| {
                action.kind == ActionKind::CastSpell
                    && action.card_instance_id.as_deref() == Some("probe-mill")
            })
            .expect("the probe can be cast");
        engine
            .apply_priority_action(&action, &mut CastSpellDecisionProvider)
            .expect("the spell is cast");
        let life = i64::from(engine.state.players[0].life);
        resolve_stack(&mut engine);
        assert_eq!(engine.state.players[0].graveyard.len(), 3, "{type_line}");
        assert_eq!(
            i64::from(engine.state.players[0].life) - life,
            gained,
            "{type_line}"
        );
    }
}
