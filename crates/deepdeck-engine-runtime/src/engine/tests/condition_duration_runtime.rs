//! Real Oracle text -> primitive IR -> engine behavior for effects bounded
//! by a watched source state (CR 611.2b): `for as long as this artifact
//! remains tapped`, `for as long as you control this creature`. The
//! duration is the ordinary duration of the power/toughness change or the
//! keyword grant; `engine/condition_durations.rs` ends it.
use super::*;

fn parsed_rules(name: &str, type_line: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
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

fn permanent(id: &str, type_line: &str, owner: &str, rules: Vec<Value>) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.rules = rules;
    let mut card = test_instance(id, definition, owner);
    card.summoning_sick = false;
    card
}

fn targeted_stack(card: &CardInstance, rule: &Value, target: &str) -> StackObject {
    let target_id = rule["declaration"]["decisions"][0]["id"]
        .as_str()
        .expect("a declared target")
        .to_string();
    let mut targets = BTreeMap::new();
    targets.insert(
        target_id,
        TargetRef::Permanent {
            instance_id: target.to_string(),
        },
    );
    StackObject {
        id: format!("stack:{}", card.instance_id),
        controller: card.controller.clone(),
        card: card.clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets,
    }
}

fn resolve(engine: &mut GameEngine, rule: &Value, stack: &StackObject) {
    execute_effects_at_resolution_start(
        engine,
        &rule["effects"],
        stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the effect resolves");
}

fn set_tapped(engine: &mut GameEngine, instance_id: &str, tapped: bool) {
    let (player, index) = engine
        .permanent_position(instance_id)
        .expect("the permanent is on the battlefield");
    engine.state.players[player].battlefield[index].tapped = tapped;
}

fn power_toughness(engine: &GameEngine, instance_id: &str) -> (i32, i32) {
    let statistics = GameEngine::effective_power_toughness(&engine.state);
    let entry = statistics
        .get(instance_id)
        .expect("the creature has effective statistics");
    (entry.current_power, entry.current_toughness)
}

fn has_keyword(engine: &GameEngine, instance_id: &str, keyword: &str) -> bool {
    let (player, index) = engine
        .permanent_position(instance_id)
        .expect("the permanent is on the battlefield");
    let permanent = engine.state.players[player].battlefield[index].clone();
    engine.permanent_has_keyword(&permanent, keyword)
}

#[test]
fn a_stat_change_lasts_while_its_source_remains_tapped() {
    // Flowstone Armor (CR 611.2b): the change ends when the artifact
    // untaps, and tapping it again does not restore an ended effect.
    let rules = parsed_rules(
        "Flowstone Armor",
        "Artifact",
        "{3}, {T}: Target creature gets +1/-1 for as long as this artifact remains tapped.",
    );
    let activated = rules[0].clone();
    assert_eq!(
        activated["effects"][0]["duration"]["kind"], "whileSourceTapped",
        "{activated:#}"
    );
    let mut engine = test_engine(2);
    let armor = permanent("armor", "Artifact", "player-0", rules);
    engine.state.players[0].battlefield = vec![
        armor.clone(),
        permanent("bear", "Creature - Bear", "player-0", Vec::new()),
    ];
    set_tapped(&mut engine, "armor", true);
    let stack = targeted_stack(&armor, &activated, "bear");
    resolve(&mut engine, &activated, &stack);
    assert_eq!(power_toughness(&engine, "bear"), (3, 1));
    set_tapped(&mut engine, "armor", false);
    assert_eq!(
        power_toughness(&engine, "bear"),
        (2, 2),
        "the change ends as the source untaps"
    );
    engine.refresh_control_effects();
    set_tapped(&mut engine, "armor", true);
    assert_eq!(
        power_toughness(&engine, "bear"),
        (2, 2),
        "an ended effect does not resume"
    );
}

#[test]
fn a_watched_effect_never_starts_when_its_state_does_not_hold() {
    // CR 611.2b: the source untapped before resolution, so the change
    // does nothing.
    let rules = parsed_rules(
        "Spirit Shield",
        "Artifact",
        "{2}, {T}: Target creature gets +0/+2 for as long as this artifact remains tapped.",
    );
    let activated = rules[0].clone();
    let mut engine = test_engine(2);
    let shield = permanent("shield", "Artifact", "player-0", rules);
    engine.state.players[0].battlefield = vec![
        shield.clone(),
        permanent("bear", "Creature - Bear", "player-0", Vec::new()),
    ];
    let stack = targeted_stack(&shield, &activated, "bear");
    resolve(&mut engine, &activated, &stack);
    assert_eq!(power_toughness(&engine, "bear"), (2, 2));
    assert!(
        !engine
            .state
            .rule_modifiers
            .iter()
            .any(|modifier| modifier.get("watch").is_some()),
        "no watched modifier was created"
    );
}

#[test]
fn a_keyword_grant_lasts_while_its_source_is_controlled() {
    // Unused combination of supported concepts: an activated keyword
    // grant bounded by control of its source (CR 611.2b, 613.1f).
    let rules = parsed_rules(
        "Probe Warden",
        "Creature \u{2014} Human Soldier",
        "{T}: Target creature gains flying for as long as you control this creature.",
    );
    let activated = rules[0].clone();
    let mut engine = test_engine(2);
    let warden = permanent("warden", "Creature - Human Soldier", "player-0", rules);
    engine.state.players[0].battlefield = vec![
        warden.clone(),
        permanent("bear", "Creature - Bear", "player-0", Vec::new()),
    ];
    let stack = targeted_stack(&warden, &activated, "bear");
    resolve(&mut engine, &activated, &stack);
    assert!(has_keyword(&engine, "bear", "flying"));
    let (player, index) = engine.permanent_position("warden").expect("warden");
    engine.state.players[player].battlefield[index].controller = "player-1".to_string();
    assert!(
        !has_keyword(&engine, "bear", "flying"),
        "the grant ends when control of the source changes"
    );
    engine.refresh_control_effects();
    let (player, index) = engine.permanent_position("warden").expect("warden");
    engine.state.players[player].battlefield[index].controller = "player-0".to_string();
    assert!(!has_keyword(&engine, "bear", "flying"));
}

fn controller_of(engine: &GameEngine, instance_id: &str) -> String {
    let (player, index) = engine
        .permanent_position(instance_id)
        .expect("the permanent is on the battlefield");
    engine.state.players[player].battlefield[index]
        .controller
        .clone()
}

/// The control change of Helm of Possession (CR 611.2b): `for as long as you
/// control SOURCE and SOURCE remains tapped` is one conjoined window
/// (`whileAll`). It never starts unless both states hold, and it ends the
/// first time either lapses: here control of the still-tapped source.
#[test]
fn a_control_change_ends_when_either_conjoined_source_state_lapses() {
    let rules = parsed_rules(
        "Probe Helm",
        "Artifact",
        "{T}: Gain control of target creature for as long as you control this artifact and this artifact remains tapped.",
    );
    let activated = rules[0].clone();
    assert_eq!(
        activated["effects"][0]["duration"]["kind"], "whileAll",
        "{activated:#}"
    );
    let setup = |tapped: bool| {
        let mut engine = test_engine(2);
        let helm = permanent("helm", "Artifact", "player-0", rules.clone());
        engine.state.players[0].battlefield = vec![helm.clone()];
        engine.state.players[1].battlefield =
            vec![permanent("bear", "Creature - Bear", "player-1", Vec::new())];
        set_tapped(&mut engine, "helm", tapped);
        let stack = targeted_stack(&helm, &activated, "bear");
        resolve(&mut engine, &activated, &stack);
        engine
    };
    let untapped = setup(false);
    assert_eq!(
        controller_of(&untapped, "bear"),
        "player-1",
        "the window never starts while the source is untapped"
    );
    let mut engine = setup(true);
    assert_eq!(controller_of(&engine, "bear"), "player-0");
    engine.refresh_control_effects();
    assert_eq!(
        controller_of(&engine, "bear"),
        "player-0",
        "both states still hold"
    );
    let (player, index) = engine.permanent_position("helm").expect("helm");
    engine.state.players[player].battlefield[index].controller = "player-1".to_string();
    engine.refresh_control_effects();
    assert_eq!(
        controller_of(&engine, "bear"),
        "player-1",
        "the change ends when control of the tapped source changes"
    );
}

/// One engine with an activated ability parsed from `oracle` on player 0's
/// `source`, and a 2/2 `bear`; the effect resolves at `step` of turn 3,
/// player 0's turn.
fn resolve_turn_window(oracle: &str, step: GameStep) -> GameEngine {
    resolve_turn_window_in(test_engine(2), oracle, step)
}

/// `resolve_turn_window` on `engine`, keeping its recorded events.
fn resolve_turn_window_in(mut engine: GameEngine, oracle: &str, step: GameStep) -> GameEngine {
    let rules = parsed_rules("Window Probe", "Artifact", oracle);
    let activated = rules[0].clone();
    let source = permanent("source", "Artifact", "player-0", rules);
    engine.state.players[0].battlefield = vec![
        source.clone(),
        permanent("bear", "Creature - Bear", "player-0", Vec::new()),
    ];
    engine.state.active_player = 0;
    engine.state.turn_number = 3;
    engine.state.step = step;
    let stack = targeted_stack(&source, &activated, "bear");
    resolve(&mut engine, &activated, &stack);
    engine
}

#[test]
fn a_stat_change_until_end_of_combat_ends_with_the_combat_phase() {
    // Murk Dwellers' window on an activated change (CR 511.3): it lasts
    // through combat damage and ends as the combat phase ends, even though
    // its source never leaves.
    let mut engine = resolve_turn_window(
        "{1}: Target creature gets +2/+0 until end of combat.",
        GameStep::DeclareAttackers,
    );
    assert_eq!(power_toughness(&engine, "bear"), (4, 2));
    engine.state.step = GameStep::CombatDamage;
    assert_eq!(power_toughness(&engine, "bear"), (4, 2));
    engine.state.step = GameStep::PostcombatMain;
    assert_eq!(
        power_toughness(&engine, "bear"),
        (2, 2),
        "the change ends with the combat phase"
    );
    engine.expire_watched_durations();
    assert!(
        !engine
            .state
            .rule_modifiers
            .iter()
            .any(|modifier| modifier.get("watch").is_some()),
        "the ended change is removed at the state check"
    );
}

#[test]
fn a_this_combat_grant_made_after_combat_lasts_until_the_turn_ends() {
    // `this combat` after this turn's combat ended has no combat left to
    // end in: the grant holds through the end step and ends with the turn.
    let mut engine = resolve_turn_window(
        "{1}: Target creature gains flying this combat.",
        GameStep::PostcombatMain,
    );
    assert!(has_keyword(&engine, "bear", "flying"));
    engine.state.step = GameStep::EndStep;
    assert!(has_keyword(&engine, "bear", "flying"));
    engine.state.turn_number = 4;
    engine.state.active_player = 1;
    engine.state.step = GameStep::BeginningOfCombat;
    assert!(
        !has_keyword(&engine, "bear", "flying"),
        "the grant does not reach a later turn's combat"
    );
}

#[test]
fn an_end_of_combat_window_ends_before_an_additional_combat_phase() {
    // CR 500.8, 511.3: an additional combat phase that directly follows the
    // first is a new combat phase. A grant made during the first ends with
    // it; a grant made after the first combat lasts into the next combat
    // phase that begins and ends with that one.
    let mut engine = test_engine(2);
    engine.state.turn_number = 3;
    engine.record_event("combatPhaseStarted", None, None, json!({}));
    let mut during = resolve_turn_window_in(
        engine,
        "{1}: Target creature gains flying until end of combat.",
        GameStep::CombatDamage,
    );
    assert!(has_keyword(&during, "bear", "flying"));
    during.state.step = GameStep::BeginningOfCombat;
    during.record_event("combatPhaseStarted", None, None, json!({}));
    assert!(
        !has_keyword(&during, "bear", "flying"),
        "the grant does not survive into the additional combat phase"
    );

    let mut engine = test_engine(2);
    engine.state.turn_number = 3;
    engine.record_event("combatPhaseStarted", None, None, json!({}));
    let mut after = resolve_turn_window_in(
        engine,
        "{1}: Target creature gains flying this combat.",
        GameStep::PostcombatMain,
    );
    assert!(has_keyword(&after, "bear", "flying"));
    after.state.step = GameStep::BeginningOfCombat;
    after.record_event("combatPhaseStarted", None, None, json!({}));
    after.state.step = GameStep::CombatDamage;
    assert!(
        has_keyword(&after, "bear", "flying"),
        "the grant lasts through the next combat phase"
    );
    after.state.step = GameStep::PostcombatMain;
    assert!(
        !has_keyword(&after, "bear", "flying"),
        "the grant ends with that combat phase"
    );
}

#[test]
fn a_keyword_grant_until_your_next_upkeep_survives_the_untap_step() {
    // Erhnam Djinn's window (CR 503.1): the grant lasts through the
    // opponent's turn and the untap step of its controller's next turn, and
    // ends as that upkeep begins.
    let mut engine = resolve_turn_window(
        "{1}: Target creature gains forestwalk until your next upkeep.",
        GameStep::PrecombatMain,
    );
    assert!(has_keyword(&engine, "bear", "forestwalk"));
    engine.state.turn_number = 4;
    engine.state.active_player = 1;
    engine.state.step = GameStep::Upkeep;
    assert!(
        has_keyword(&engine, "bear", "forestwalk"),
        "another player's upkeep does not end it"
    );
    engine.state.turn_number = 5;
    engine.state.active_player = 0;
    engine.state.step = GameStep::Untap;
    assert!(has_keyword(&engine, "bear", "forestwalk"));
    engine.state.step = GameStep::Upkeep;
    assert!(
        !has_keyword(&engine, "bear", "forestwalk"),
        "the grant ends as its controller's next upkeep begins"
    );
}
