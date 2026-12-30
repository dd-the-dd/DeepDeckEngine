//! Runtime proofs of the batch 13 engine lane: canonical corpus rules that
//! the runtime refused although their primitives exist. Each real card is
//! parsed from its Oracle text, certified executable, then run through the
//! shared primitive; a generalized sibling reuses the same path and a near
//! miss still refuses explicitly.
//!
//! - Spell target candidates: `spell with mana value X` reads the number
//!   announced earlier in the declaration (CR 601.2b-c, 202.3e), and the
//!   definition atoms `permanent spell` / `spell with {X} in its mana cost`.
//! - Created triggers (CR 603.7) observing a land tapped for mana, a
//!   permanent becoming tapped, a creature dealt damage and a departure.
//! - The entering object an entry trigger observed, as a fight, attach or
//!   created-trigger operand (CR 400.7).
//! - Characteristic shares in card collections (`cards with the same name
//!   as that land`, CR 201.2) and relation filters in permanent choices.
//! - Level and station bands gating mana abilities (CR 711.2, 722.2).
//! - Zero-mode modal declarations (CR 700.2).
use super::super::source_damage_observation::DamageRecipientRef;
use super::*;

fn parse_card(
    name: &str,
    type_line: &str,
    mana_cost: &str,
    oracle: &str,
    layout: &str,
) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some(layout.to_string()),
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
        .flat_map(|rule| crate::oracle::keyword_expansion_rules(&rule))
        .inspect(|rule| assert!(rule_is_executable(rule), "{name}: {rule:#}"))
        .collect()
}

fn parsed_rules(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> Vec<Value> {
    parse_card(name, type_line, mana_cost, oracle, "normal")
}

/// The first effect of `kind` anywhere in the rules (nested programs too).
fn find_effect(rules: &[Value], kind: &str) -> Value {
    fn visit(value: &Value, kind: &str) -> Option<Value> {
        match value {
            Value::Object(map) => {
                if map.get("kind").and_then(Value::as_str) == Some(kind) {
                    return Some(value.clone());
                }
                map.values().find_map(|child| visit(child, kind))
            }
            Value::Array(items) => items.iter().find_map(|child| visit(child, kind)),
            _ => None,
        }
    }
    rules
        .iter()
        .find_map(|rule| visit(rule, kind))
        .unwrap_or_else(|| panic!("an effect of kind {kind}"))
}

/// The candidates of the first declared target slot of the rules.
fn first_target_candidates(rules: &[Value]) -> Value {
    rules
        .iter()
        .flat_map(|rule| {
            rule["declaration"]["decisions"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .find(|decision| value_kind(decision) == Some("chooseTargets"))
        .expect("a declared target")["candidates"]
        .clone()
}

fn stack_source(card: CardInstance, controller: &str, kind: &str) -> StackObject {
    StackObject {
        id: format!("stack:{}", card.instance_id),
        controller: controller.to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some(kind.to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

/// A spell on the stack: no ability kind and no ability rule.
fn spell_on_stack(id: &str, type_line: &str, mana_cost: &str, controller: &str) -> StackObject {
    let mut definition = test_definition(id, type_line);
    definition.mana_cost = mana_cost.to_string();
    StackObject {
        id: format!("stack:{id}"),
        controller: controller.to_string(),
        card: test_instance(id, definition, controller),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn creature(id: &str, owner: &str, power: i32, toughness: i32) -> CardInstance {
    let mut definition = test_definition(id, "Creature \u{2014} Bear");
    definition.power = Some(power.to_string());
    definition.toughness = Some(toughness.to_string());
    test_instance(id, definition, owner)
}

fn land(id: &str, owner: &str, type_line: &str) -> CardInstance {
    test_instance(id, test_definition(id, type_line), owner)
}

fn run_effect(engine: &mut GameEngine, effect: &Value, stack_object: &StackObject) {
    assert!(effect_supported(effect), "{effect}");
    engine
        .execute_effect(
            effect,
            None,
            stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the primitive resolves");
}

fn install(engine: &mut GameEngine, effect: &Value, source: &CardInstance, controller: &str) {
    run_effect(
        engine,
        effect,
        &stack_source(source.clone(), controller, "spellAbility"),
    );
}

fn stack_ids(targets: &[TargetRef]) -> Vec<String> {
    let mut ids = targets
        .iter()
        .filter_map(|target| match target {
            TargetRef::StackObject { stack_id } => Some(stack_id.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    ids.sort();
    ids
}

fn top_trigger_effect(engine: &GameEngine) -> (StackObject, Value) {
    let trigger = engine.state.stack.last().expect("a trigger").clone();
    let effect = trigger.ability_rule.as_ref().expect("a rule")["effects"][0].clone();
    (trigger, effect)
}

// ---------------------------------------------------------------------------
// Spell target candidates (CR 601.2b-c, 202.3e)
// ---------------------------------------------------------------------------

#[test]
fn spell_blast_targets_only_a_spell_whose_mana_value_is_the_announced_x() {
    let rules = parsed_rules(
        "Spell Blast",
        "Instant",
        "{X}{U}",
        "Counter target spell with mana value X. (For example, if that spell's mana cost is {3}{U}{U}, X is 5.)",
    );
    let candidates = first_target_candidates(&rules);
    let mut engine = test_engine(2);
    let two = spell_on_stack("two", "Instant", "{1}{U}", "player-1");
    let three = spell_on_stack("three", "Sorcery", "{2}{R}", "player-1");
    // CR 202.3e: {X}{R} cast with X = 2 has mana value 3 on the stack.
    let mut fireball = spell_on_stack("fireball", "Sorcery", "{X}{R}", "player-1");
    fireball.decisions.insert("xValue".to_string(), json!(2));
    engine.state.stack = vec![two, three, fireball];
    let with_x = |x: i64| {
        engine
            .selection_candidates_in_context(
                "player-0",
                &candidates,
                &BTreeMap::from([("xValue".to_string(), json!(x))]),
                true,
            )
            .map(|targets| stack_ids(&targets))
    };
    assert_eq!(
        with_x(3),
        Some(vec![
            "stack:fireball".to_string(),
            "stack:three".to_string()
        ])
    );
    assert_eq!(with_x(2), Some(vec!["stack:two".to_string()]));
    assert_eq!(with_x(9), Some(Vec::new()));
    // No announced X: no spell has an unknown mana value.
    assert_eq!(
        engine
            .selection_candidates_in_context("player-0", &candidates, &BTreeMap::new(), true)
            .map(|targets| stack_ids(&targets)),
        Some(Vec::new())
    );
}

#[test]
fn league_guildmage_copies_only_its_own_instant_or_sorcery_with_mana_value_x() {
    // Generalized sibling: an explicit X chosen by the activation, with a
    // controller relation and a card-type alternative beside the number.
    let rules = parsed_rules(
        "League Guildmage",
        "Creature \u{2014} Human Wizard",
        "{U}{R}",
        "{3}{U}, {T}: Draw a card.\n{X}{R}, {T}: Copy target instant or sorcery spell you control with mana value X. You may choose new targets for the copy.",
    );
    let candidates = first_target_candidates(&rules);
    let mut engine = test_engine(2);
    engine.state.stack = vec![
        spell_on_stack("mine", "Instant", "{1}{U}", "player-0"),
        spell_on_stack("theirs", "Instant", "{1}{U}", "player-1"),
        spell_on_stack("bear", "Creature \u{2014} Bear", "{1}{G}", "player-0"),
    ];
    let targets = engine
        .selection_candidates_in_context(
            "player-0",
            &candidates,
            &BTreeMap::from([("xValue".to_string(), json!(2))]),
            true,
        )
        .expect("spell candidates");
    assert_eq!(stack_ids(&targets), vec!["stack:mine".to_string()]);
    for (name, type_line, mana_cost, oracle) in [
        (
            "Spell Burst",
            "Instant",
            "{X}{U}",
            "Buyback {3} (You may pay an additional {3} as you cast this spell. If you do, put this card into your hand as it resolves.)\nCounter target spell with mana value X.",
        ),
        (
            "Resonance Technician",
            "Creature \u{2014} Weird Detective",
            "{3}{U/R}{U/R}",
            "Flying\nWhen this creature enters, you may discard a card. If you do, investigate twice.\n{T}, Tap X untapped artifacts you control: Copy target instant or sorcery spell you control with mana value X. You may choose new targets for the copy.",
        ),
    ] {
        parsed_rules(name, type_line, mana_cost, oracle);
    }
}

#[test]
fn a_permanent_spell_and_an_x_spell_are_definition_atoms_of_a_spell_target() {
    let rules = parsed_rules(
        "Lithoform Engine",
        "Legendary Artifact",
        "{4}",
        "{2}, {T}: Copy target activated or triggered ability you control. You may choose new targets for the copy.\n{3}, {T}: Copy target instant or sorcery spell you control. You may choose new targets for the copy.\n{4}, {T}: Copy target permanent spell you control. (The copy becomes a token.)",
    );
    let permanent_spell = rules
        .iter()
        .flat_map(|rule| {
            rule["declaration"]["decisions"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .map(|decision| decision["candidates"].clone())
        .find(|candidates| candidates["where"]["kind"] == "isPermanentCard")
        .expect("the permanent spell slot");
    let mut engine = test_engine(2);
    engine.state.stack = vec![
        spell_on_stack("my-bear", "Creature \u{2014} Bear", "{1}{G}", "player-0"),
        spell_on_stack("my-shock", "Instant", "{R}", "player-0"),
        spell_on_stack("their-bear", "Creature \u{2014} Bear", "{1}{G}", "player-1"),
    ];
    let targets = engine
        .selection_candidates_in_context("player-0", &permanent_spell, &BTreeMap::new(), true)
        .expect("spell candidates");
    assert_eq!(stack_ids(&targets), vec!["stack:my-bear".to_string()]);

    // Sibling: `spell with {X} in its mana cost` (Frontline Medic).
    let medic = parsed_rules(
        "Frontline Medic",
        "Creature \u{2014} Human Cleric",
        "{2}{W}",
        "Battalion \u{2014} Whenever this creature and at least two other creatures attack, creatures you control gain indestructible until end of turn.\nSacrifice this creature: Counter target spell with {X} in its mana cost unless its controller pays {3}.",
    );
    let x_spell = first_target_candidates(&medic);
    engine.state.stack = vec![
        spell_on_stack("fireball", "Sorcery", "{X}{R}", "player-1"),
        spell_on_stack("shock", "Instant", "{R}", "player-1"),
    ];
    let targets = engine
        .selection_candidates_in_context("player-0", &x_spell, &BTreeMap::new(), true)
        .expect("spell candidates");
    assert_eq!(stack_ids(&targets), vec!["stack:fireball".to_string()]);
    parsed_rules(
        "Myojin of Cryptic Dreams",
        "Legendary Creature \u{2014} Spirit",
        "{5}{U}{U}{U}",
        "Myojin of Cryptic Dreams enters with an indestructible counter on it if you cast it from your hand.\nRemove an indestructible counter from Myojin of Cryptic Dreams: Copy target permanent spell you control three times. (The copies become tokens.)",
    );
}

#[test]
fn a_spell_comparison_without_an_announced_number_stays_refused() {
    use super::super::object_predicate_eval::spell_candidate_filter_supported;
    // A decision with no id, a property other than mana value, and a
    // definition atom outside the listed spell atoms.
    for filter in [
        json!({ "kind": "compare", "left": { "kind": "manaValueOf", "object": { "kind": "candidate" } },
                "operator": "==", "right": { "kind": "decisionResult" } }),
        json!({ "kind": "compare", "left": { "kind": "powerOf", "object": { "kind": "candidate" } },
                "operator": "==", "right": { "kind": "decisionResult", "decisionId": "xValue" } }),
        json!({ "kind": "isToken" }),
    ] {
        assert!(!spell_candidate_filter_supported(&filter), "{filter}");
    }
    assert!(spell_candidate_filter_supported(
        &json!({ "kind": "isPermanentCard" })
    ));
}

// ---------------------------------------------------------------------------
// Created triggers (CR 603.7)
// ---------------------------------------------------------------------------

#[test]
fn high_tide_adds_blue_to_the_player_who_tapped_an_island_only() {
    let rules = parsed_rules(
        "High Tide",
        "Instant",
        "{U}",
        "Until end of turn, whenever a player taps an Island for mana, that player adds an additional {U}.",
    );
    let installer = find_effect(&rules, "installCreatedTrigger");
    let mut engine = test_engine(2);
    let tide = test_instance(
        "high-tide",
        test_definition("high-tide", "Instant"),
        "player-0",
    );
    install(&mut engine, &installer, &tide, "player-0");

    // Another land type triggers nothing.
    let swamp = land("their-swamp", "player-1", "Basic Land \u{2014} Swamp");
    engine.state.players[1].battlefield.push(swamp.clone());
    engine.enqueue_mana_ability_activated_triggers(&swamp, &["B".to_string()], true);
    assert!(engine.state.stack.is_empty(), "a Swamp is not an Island");

    // An opponent's Island: the opponent gets the additional {U}.
    let island = land("their-island", "player-1", "Basic Land \u{2014} Island");
    engine.state.players[1].battlefield.push(island.clone());
    engine.state.active_player = 1;
    engine.state.priority_player = Some(1);
    engine.state.step = GameStep::PrecombatMain;
    let tap = engine
        .legal_priority_actions(1)
        .into_iter()
        .find(|action| action.card_instance_id.as_deref() == Some("their-island"))
        .expect("the Island is tapped for mana");
    engine
        .apply_priority_action(&tap, &mut EmeritusDecisionProvider)
        .expect("the Island is tapped");
    // CR 605.4a: at once, never on the stack.
    assert!(engine.state.stack.is_empty());
    let blue = |engine: &GameEngine, index: usize| {
        engine.state.players[index]
            .mana_pool
            .iter()
            .filter(|mana| mana.symbol == "U")
            .count()
    };
    assert_eq!(blue(&engine, 1), 2, "that player adds the {{U}}");
    assert_eq!(blue(&engine, 0), 0, "the caster adds nothing");
}

#[test]
fn bubbling_muck_reuses_the_tapped_for_mana_site_for_swamps() {
    let rules = parsed_rules(
        "Bubbling Muck",
        "Sorcery",
        "{B}",
        "Until end of turn, whenever a player taps a Swamp for mana, that player adds an additional {B}.",
    );
    let installer = find_effect(&rules, "installCreatedTrigger");
    let mut engine = test_engine(2);
    let muck = test_instance("muck", test_definition("muck", "Sorcery"), "player-0");
    install(&mut engine, &installer, &muck, "player-0");
    let swamp = land("my-swamp", "player-0", "Basic Land \u{2014} Swamp");
    engine.state.players[0].battlefield.push(swamp.clone());
    let outputs = |engine: &GameEngine| {
        engine
            .try_checked_mana_activation_plan(&swamp, None, true, true)
            .expect("a plan")
            .into_activation_choices()
            .into_iter()
            .map(|choice| choice.symbols.len())
            .collect::<Vec<_>>()
    };
    assert_eq!(outputs(&engine), [2]);
    // The created rule lasts until end of turn (CR 514.2).
    engine.state.turn_number += 1;
    assert_eq!(outputs(&engine), [1], "the created trigger expired");
}

#[test]
fn dont_move_destroys_each_creature_that_becomes_tapped_but_not_a_land() {
    let rules = parsed_rules(
        "Don't Move",
        "Sorcery",
        "{3}{W}{W}",
        "Destroy all tapped creatures. Until your next turn, whenever a creature becomes tapped, destroy it.",
    );
    let installer = find_effect(&rules, "installCreatedTrigger");
    let mut engine = test_engine(2);
    let spell = test_instance(
        "dont-move",
        test_definition("dont-move", "Sorcery"),
        "player-0",
    );
    install(&mut engine, &installer, &spell, "player-0");
    let forest = land("forest", "player-1", "Basic Land \u{2014} Forest");
    engine.state.players[1].battlefield.push(forest.clone());
    engine.publish_observed_permanent_tapped(&forest);
    assert!(engine.state.stack.is_empty(), "a land is not a creature");
    let bear = creature("bear", "player-1", 2, 2);
    engine.state.players[1].battlefield.push(bear.clone());
    engine.publish_observed_permanent_tapped(&bear);
    assert_eq!(engine.state.stack.len(), 1);
    let (trigger, effect) = top_trigger_effect(&engine);
    assert_eq!(value_kind(&effect), Some("destroyPermanent"));
    assert_eq!(trigger.decisions["triggeringPermanentId"], "bear");
}

#[test]
fn shriveling_rot_and_green_dragon_destroy_a_creature_dealt_damage() {
    let rot = parsed_rules(
        "Shriveling Rot",
        "Instant",
        "{2}{B}{B}",
        "Choose one \u{2014}\n\u{2022} Until end of turn, whenever a creature is dealt damage, destroy it.\n\u{2022} Until end of turn, whenever a creature dies, that creature's controller loses life equal to its toughness.\nEntwine {2}{B} (Choose both if you pay the entwine cost.)",
    );
    let installer = find_effect(&rot, "installCreatedTrigger");
    let mut engine = test_engine(2);
    let spell = test_instance("rot", test_definition("rot", "Instant"), "player-0");
    install(&mut engine, &installer, &spell, "player-0");
    let mine = creature("mine", "player-0", 2, 2);
    engine.state.players[0].battlefield.push(mine.clone());
    engine.enqueue_source_damage_observers(
        "shock",
        Some("player-1"),
        DamageRecipientRef::Permanent(&mine),
        2,
        false,
    );
    assert_eq!(engine.state.stack.len(), 1, "any creature dealt damage");
    let (trigger, effect) = top_trigger_effect(&engine);
    assert_eq!(value_kind(&effect), Some("destroyPermanent"));
    assert_eq!(trigger.decisions["triggeringPermanentId"], "mine");

    // Sibling: the recipient's controller relation (an opponent's creature).
    let dragon = parsed_rules(
        "Green Dragon",
        "Creature \u{2014} Dragon",
        "{4}{G}{G}",
        "Flying\nPoison Breath \u{2014} When this creature enters, until end of turn, whenever a creature an opponent controls is dealt damage, destroy it.",
    );
    let installer = find_effect(&dragon, "installCreatedTrigger");
    let mut engine = test_engine(2);
    let green_dragon = creature("green-dragon", "player-0", 4, 4);
    engine.state.players[0]
        .battlefield
        .push(green_dragon.clone());
    install(&mut engine, &installer, &green_dragon, "player-0");
    let mine = creature("mine", "player-0", 2, 2);
    let theirs = creature("theirs", "player-1", 2, 2);
    engine.state.players[0].battlefield.push(mine.clone());
    engine.state.players[1].battlefield.push(theirs.clone());
    engine.enqueue_source_damage_observers(
        "shock",
        Some("player-1"),
        DamageRecipientRef::Permanent(&mine),
        2,
        false,
    );
    assert!(
        engine.state.stack.is_empty(),
        "its controller's own creature"
    );
    engine.enqueue_source_damage_observers(
        "shock",
        Some("player-0"),
        DamageRecipientRef::Permanent(&theirs),
        0,
        false,
    );
    assert!(engine.state.stack.is_empty(), "zero damage is not dealt");
    engine.enqueue_source_damage_observers(
        "shock",
        Some("player-0"),
        DamageRecipientRef::Permanent(&theirs),
        3,
        false,
    );
    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(
        engine.state.stack[0].decisions["triggeringPermanentId"],
        "theirs"
    );
}

#[test]
fn war_barge_destroys_the_captured_creature_when_it_leaves_this_turn() {
    let rules = parsed_rules(
        "War Barge",
        "Artifact",
        "{4}",
        "{3}: Target creature gains islandwalk until end of turn. When this artifact leaves the battlefield this turn, destroy that creature. A creature destroyed this way can't be regenerated. (A creature with islandwalk can't be blocked as long as defending player controls an Island.)",
    );
    let installer = find_effect(&rules, "installCreatedTrigger");
    let mut engine = test_engine(2);
    let barge = test_instance("barge", test_definition("barge", "Artifact"), "player-0");
    let bear = creature("bear", "player-1", 2, 2);
    let other = test_instance("other", test_definition("other", "Artifact"), "player-0");
    engine.state.players[0].battlefield = vec![barge.clone(), other.clone()];
    engine.state.players[1].battlefield = vec![bear];
    let mut source = stack_source(barge.clone(), "player-0", "activatedAbility");
    source.targets.insert(
        "targetPermanent".to_string(),
        TargetRef::Permanent {
            instance_id: "bear".to_string(),
        },
    );
    run_effect(&mut engine, &installer, &source);
    // Another permanent leaving does not trigger it.
    engine.enqueue_permanent_left_triggers_with_sources(&other, "graveyard", &[], None);
    assert!(engine.state.stack.is_empty(), "another permanent left");
    engine.enqueue_permanent_left_triggers_with_sources(&barge, "graveyard", &[], None);
    assert_eq!(engine.state.stack.len(), 1);
    let (_, effect) = top_trigger_effect(&engine);
    assert_eq!(value_kind(&effect), Some("destroyPermanent"));
    // One-shot (CR 603.7c): the created trigger left with its occurrence.
    engine.state.stack.clear();
    engine.enqueue_permanent_left_triggers_with_sources(&barge, "graveyard", &[], None);
    assert!(engine.state.stack.is_empty());
}

#[test]
fn a_created_trigger_event_without_a_publication_site_stays_refused() {
    // A created `becomes untapped` observer with an unknown object field,
    // and a departure of a written zone pair no site publishes.
    let refused = json!({
        "kind": "installCreatedTrigger",
        "controller": { "kind": "controllerOf", "object": { "kind": "self" } },
        "duration": { "kind": "untilEndOfCurrentTurn" },
        "oneShot": false,
        "event": {
            "kind": "permanentTapped",
            "object": { "kind": "permanents", "where": { "kind": "cardTypeContains", "value": "Creature" }, "extra": true },
        },
        "effects": [{ "kind": "destroyPermanent", "permanent": { "kind": "triggeringPermanent" } }],
    });
    assert!(!effect_supported(&refused));
    let mut aggregated = refused.clone();
    aggregated["event"] = json!({ "kind": "eventPattern", "lemma": "dealDamage" });
    assert!(
        !effect_supported(&aggregated),
        "an unsourced whole-event pattern"
    );
}

// ---------------------------------------------------------------------------
// The observed entering object (CR 400.7, 603.6a)
// ---------------------------------------------------------------------------

#[test]
fn the_observed_entering_object_is_a_fight_attach_and_created_trigger_operand() {
    for (name, type_line, mana_cost, oracle) in [
        (
            "Gruul Ragebeast",
            "Creature \u{2014} Beast",
            "{5}{R}{G}",
            "Whenever this creature or another creature you control enters, that creature fights target creature an opponent controls.",
        ),
        (
            "Sigarda's Aid",
            "Enchantment",
            "{W}",
            "You may cast Aura and Equipment spells as though they had flash.\nWhenever an Equipment you control enters, you may attach it to target creature you control.",
        ),
    ] {
        parsed_rules(name, type_line, mana_cost, oracle);
    }
    let rules = parsed_rules(
        "Theoretical Duplication",
        "Instant",
        "{2}{U}",
        "Whenever a nontoken creature an opponent controls enters this turn, create a token that's a copy of that creature.",
    );
    let installer = find_effect(&rules, "installCreatedTrigger");
    let mut engine = test_engine(2);
    let spell = test_instance(
        "duplication",
        test_definition("duplication", "Instant"),
        "player-0",
    );
    install(&mut engine, &installer, &spell, "player-0");
    let theirs = creature("their-bear", "player-1", 2, 2);
    engine.state.players[1].battlefield.push(theirs.clone());
    engine.enqueue_enter_battlefield_triggers(&theirs);
    assert_eq!(engine.state.stack.len(), 1);
    let (_, effect) = top_trigger_effect(&engine);
    assert_eq!(value_kind(&effect), Some("createTokens"));

    // Near miss: an observed object with another field is no reference.
    assert!(!target_reference_supported(&json!({
        "kind": "observedEventObject",
        "event": "permanentEntered",
        "incarnation": 1,
    })));
}

// ---------------------------------------------------------------------------
// Characteristic shares in card collections (CR 201.2, 205.3)
// ---------------------------------------------------------------------------

/// Resolves a collection from the resolution-start snapshot (CR 608.2b): the
/// fixture is admitted, its targets designated, then the collection is read.
fn collection_at_resolution_start(
    engine: &mut GameEngine,
    expression: &Value,
    source: &StackObject,
) -> Vec<String> {
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let mut source = source.clone();
    designate_fixture_targets(engine, &mut source);
    let context = engine.target_numeric_context(&source);
    let mut found = engine
        .with_target_numeric_context(context, |engine| {
            engine.resolve_runtime_object_ids_checked(
                expression,
                &source,
                &BTreeMap::new(),
                &BTreeMap::new(),
            )
        })
        .expect("the collection is read");
    found.sort();
    found
}

fn named(id: &str, name: &str, type_line: &str, owner: &str) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.name = name.to_string();
    test_instance(id, definition, owner)
}

#[test]
fn crumble_to_dust_searches_graveyard_hand_and_library_for_the_lands_name() {
    let rules = parsed_rules(
        "Crumble to Dust",
        "Sorcery",
        "{3}{R}",
        "Devoid (This card has no color.)\nExile target nonbasic land. Search its controller's graveyard, hand, and library for any number of cards with the same name as that land and exile them. Then that player shuffles.",
    );
    let choice = find_effect(&rules, "chooseCards");
    let mut engine = test_engine(2);
    let target = named("target-mine", "Mutavault", "Land", "player-1");
    engine.state.players[1].battlefield = vec![target];
    engine.state.players[1].graveyard = vec![
        named("grave-copy", "Mutavault", "Land", "player-1"),
        named("grave-other", "Bojuka Bog", "Land", "player-1"),
    ];
    engine.state.players[1].hand = vec![named("hand-copy", "Mutavault", "Land", "player-1")];
    engine.state.players[1]
        .library
        .push(named("library-copy", "Mutavault", "Land", "player-1"));
    let mut source = stack_source(
        test_instance("crumble", test_definition("crumble", "Sorcery"), "player-0"),
        "player-0",
        "spellAbility",
    );
    source.ability_kind = None;
    source.targets.insert(
        "targetPermanent".to_string(),
        TargetRef::Permanent {
            instance_id: "target-mine".to_string(),
        },
    );
    let found = collection_at_resolution_start(&mut engine, &choice["from"], &source);
    assert_eq!(
        found,
        vec![
            "grave-copy".to_string(),
            "hand-copy".to_string(),
            "library-copy".to_string()
        ]
    );
}

#[test]
fn counterlash_reads_the_card_types_of_the_targeted_spell() {
    // Sibling: the anchor is a spell, read as its card on the stack.
    let rules = parsed_rules(
        "Counterlash",
        "Instant",
        "{4}{U}{U}",
        "Counter target spell. You may cast a spell that shares a card type with it from your hand without paying its mana cost.",
    );
    let cast = find_effect(&rules, "castAnyNumber");
    let mut engine = test_engine(2);
    engine.state.stack = vec![spell_on_stack("their-shock", "Instant", "{R}", "player-1")];
    engine.state.players[0].hand = vec![
        named("my-instant", "Opt", "Instant", "player-0"),
        named(
            "my-bear",
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            "player-0",
        ),
    ];
    let mut source = stack_source(
        test_instance(
            "counterlash",
            test_definition("counterlash", "Instant"),
            "player-0",
        ),
        "player-0",
        "spellAbility",
    );
    source.ability_kind = None;
    source.targets.insert(
        "targetSpell".to_string(),
        TargetRef::StackObject {
            stack_id: "stack:their-shock".to_string(),
        },
    );
    let found = collection_at_resolution_start(&mut engine, &cast["cards"], &source);
    assert_eq!(found, vec!["my-instant".to_string()]);
}

#[test]
fn prepared_card_atoms_complete_the_cohort_of_card_collection_readers() {
    // Every reader of a prepared card collection: a bound choice's `where`
    // (Radagast, Conjurer's Mantle), a filter over bound cards (Hour of
    // Glory, Velomachus's mana value read against its power), a zone search
    // (Pick the Brain), a reveal-until predicate (Reality Scramble) and a
    // battlefield relation in a bound choice (Labyrinth Raptor).
    for (name, type_line, mana_cost, oracle) in [
        (
            "Radagast the Brown",
            "Legendary Creature \u{2014} Avatar Wizard",
            "{2}{G}{G}",
            "Whenever Radagast or another nontoken creature you control enters, look at the top X cards of your library, where X is that creature's mana value. You may reveal a creature card that doesn't share a creature type with a creature you control from among those cards and put it into your hand. Put the rest on the bottom of your library in a random order.",
        ),
        (
            "Conjurer's Mantle",
            "Artifact \u{2014} Equipment",
            "{1}{W}",
            "Equipped creature gets +1/+1 and has vigilance.\nWhenever equipped creature attacks, look at the top six cards of your library. You may reveal a card that shares a creature type with that creature from among them and put it into your hand. Put the rest on the bottom of your library in a random order.\nEquip {1}",
        ),
        (
            "Hour of Glory",
            "Instant",
            "{3}{B}",
            "Exile target creature. If that creature was a God, its controller reveals their hand and exiles all cards from it with the same name as that creature.",
        ),
        (
            "Velomachus Lorehold",
            "Legendary Creature \u{2014} Elder Dragon",
            "{5}{R}{W}",
            "Flying, vigilance, haste\nWhenever Velomachus Lorehold attacks, look at the top seven cards of your library. You may cast an instant or sorcery spell with mana value less than or equal to Velomachus Lorehold's power from among them without paying its mana cost. Put the rest on the bottom of your library in a random order.",
        ),
        (
            "Pick the Brain",
            "Sorcery",
            "{2}{B}",
            "Target opponent reveals their hand. You choose a nonland card from it and exile that card.\nDelirium \u{2014} If there are four or more card types among cards in your graveyard, search that player's graveyard, hand, and library for any number of cards with the same name as the exiled card, exile those cards, then that player shuffles.",
        ),
        (
            "Reality Scramble",
            "Sorcery",
            "{2}{R}{R}",
            "Put target permanent you own on the bottom of your library. Reveal cards from the top of your library until you reveal a card that shares a card type with that permanent. Put that card onto the battlefield and the rest on the bottom of your library in a random order.\nRetrace (You may cast this card from your graveyard by discarding a land card in addition to paying its other costs.)",
        ),
        (
            "Labyrinth Raptor",
            "Creature \u{2014} Nightmare Dinosaur",
            "{B}{R}",
            "Menace\nWhenever a creature you control with menace becomes blocked, defending player sacrifices a creature of their choice that's blocking it.\n{B}{R}: Creatures you control with menace get +1/+0 until end of turn.",
        ),
    ] {
        parsed_rules(name, type_line, mana_cost, oracle);
    }
}

#[test]
fn relation_and_population_readers_complete_the_battlefield_cohort() {
    // A permanent-state observed tap (Mine Layer), a related binding
    // (Brine Hag), a related sacrifice (Papalymo Totolymo) and a counter
    // collection scoped by `you don't control` (Liliana's Influence).
    for (name, type_line, mana_cost, oracle) in [
        (
            "Mine Layer",
            "Creature \u{2014} Dwarf",
            "{3}{R}",
            "{1}{R}, {T}: Put a mine counter on target land.\nWhenever a land with a mine counter on it becomes tapped, destroy it.\nWhen this creature leaves the battlefield, remove all mine counters from all lands.",
        ),
        (
            "Brine Hag",
            "Creature \u{2014} Hag",
            "{2}{U}{U}",
            "When this creature dies, the base power and toughness of each creature that dealt damage to it this turn become 0/2. (This effect lasts indefinitely.)",
        ),
        (
            "Papalymo Totolymo",
            "Legendary Creature \u{2014} Dwarf Wizard",
            "{W}{B}",
            "Whenever you cast a noncreature spell, Papalymo Totolymo deals 1 damage to each opponent and you gain 1 life.\n{4}, {T}, Sacrifice Papalymo Totolymo: Each opponent who lost life this turn sacrifices a creature with the greatest power among creatures they control.",
        ),
    ] {
        parsed_rules(name, type_line, mana_cost, oracle);
    }
    let rules = parsed_rules(
        "Liliana's Influence",
        "Sorcery",
        "{4}{B}{B}",
        "Put a -1/-1 counter on each creature you don't control. You may search your library and/or graveyard for a card named Liliana, Death Wielder, reveal it, and put it into your hand. If you search your library this way, shuffle.",
    );
    let counters = find_effect(&rules, "putCounters");
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![creature("mine", "player-0", 2, 2)];
    engine.state.players[1].battlefield = vec![creature("theirs", "player-1", 2, 2)];
    let source = stack_source(
        test_instance(
            "influence",
            test_definition("influence", "Sorcery"),
            "player-0",
        ),
        "player-0",
        "spellAbility",
    );
    run_effect(&mut engine, &counters, &source);
    let minus = |engine: &GameEngine, player: usize| {
        engine.state.players[player].battlefield[0]
            .counters
            .get("-1/-1")
            .copied()
            .unwrap_or(0)
    };
    assert_eq!(
        minus(&engine, 1),
        1,
        "a creature its controller doesn't control"
    );
    assert_eq!(minus(&engine, 0), 0, "its controller's own creature");

    // Near miss: a complement of a population is no singular anchor.
    let mut refused = counters.clone();
    refused["permanent"]["player"] = json!({
        "kind": "playersExcept",
        "player": { "kind": "eachPlayer" },
    });
    assert!(!effect_supported(&refused));
}

#[test]
fn a_battlefield_relation_in_a_card_zone_query_stays_refused() {
    // `attachedTo` reads an attachment that a card in a zone has not.
    assert!(!object_expression_supported(&json!({
        "kind": "cardsInZone",
        "zone": { "kind": "graveyard", "player": { "kind": "controllerOf", "object": { "kind": "self" } } },
        "where": { "kind": "attachedTo", "object": { "kind": "self" } },
    })));
    // A share whose characteristic the relation evaluator does not list.
    assert!(!object_expression_supported(&json!({
        "kind": "cardsInZone",
        "zone": { "kind": "graveyard", "player": { "kind": "controllerOf", "object": { "kind": "self" } } },
        "where": { "kind": "sharesCharacteristic", "characteristic": "power", "object": { "kind": "self" } },
    })));
}

// ---------------------------------------------------------------------------
// Relation filters in permanent choices
// ---------------------------------------------------------------------------

#[test]
fn end_of_the_hunt_offers_only_the_greatest_mana_value_of_the_target_opponent() {
    let rules = parsed_rules(
        "End of the Hunt",
        "Sorcery",
        "{1}{B}",
        "Target opponent exiles a creature or planeswalker they control with the greatest mana value among creatures and planeswalkers they control.",
    );
    let choice = find_effect(&rules, "choosePermanents");
    let mut engine = test_engine(2);
    let mut small = creature("small", "player-1", 1, 1);
    small.definition.mana_cost = "{1}".to_string();
    let mut big = creature("big", "player-1", 5, 5);
    big.definition.mana_cost = "{4}{B}".to_string();
    let mut mine = creature("mine", "player-0", 7, 7);
    mine.definition.mana_cost = "{7}".to_string();
    engine.state.players[1].battlefield = vec![small, big];
    engine.state.players[0].battlefield = vec![mine];
    let mut source = stack_source(
        test_instance("hunt", test_definition("hunt", "Sorcery"), "player-0"),
        "player-0",
        "spellAbility",
    );
    source.ability_kind = None;
    source.targets.insert(
        "targetPlayer".to_string(),
        TargetRef::Player {
            player_id: "player-1".to_string(),
        },
    );
    let mut decisions = BTreeMap::new();
    assert!(effect_supported(&choice), "{choice}");
    execute_effects_at_resolution_start(
        &mut engine,
        &json!([choice.clone()]),
        &source,
        &mut BTreeMap::new(),
        &mut decisions,
        &mut EmeritusDecisionProvider,
    )
    .expect("the choice resolves");
    let chosen = decisions
        .get(choice["id"].as_str().expect("an id"))
        .expect("the choice is recorded")
        .to_string();
    assert!(chosen.contains("big"), "{chosen}");
    assert!(
        !chosen.contains("small") && !chosen.contains("mine"),
        "{chosen}"
    );
    for (name, type_line, mana_cost, oracle) in [
        (
            "Blot Out",
            "Instant",
            "{2}{B}",
            "Target opponent exiles a creature or planeswalker they control with the greatest mana value among creatures and planeswalkers they control.",
        ),
        (
            "Cloudstone Curio",
            "Artifact",
            "{3}",
            "Whenever a nonartifact permanent you control enters, you may return another permanent you control that shares a permanent type with it to its owner's hand.",
        ),
    ] {
        parsed_rules(name, type_line, mana_cost, oracle);
    }
}

// ---------------------------------------------------------------------------
// Bands gating mana abilities (CR 711.2, 722.2)
// ---------------------------------------------------------------------------

#[test]
fn joraga_treespeakers_level_band_opens_its_mana_ability() {
    let rules = parse_card(
        "Joraga Treespeaker",
        "Creature \u{2014} Elf Druid",
        "{G}",
        "Level up {1}{G} ({1}{G}: Put a level counter on this. Level up only as a sorcery.)\nLEVEL 1-4\n1/2\n{T}: Add {G}{G}.\nLEVEL 5+\n1/4\nElves you control have \"{T}: Add {G}{G}.\"",
        "leveler",
    );
    let gated = rules
        .iter()
        .find(|rule| value_kind(rule) == Some("manaAbility") && rule.get("bandGate").is_some())
        .expect("the gated mana ability")
        .clone();
    assert_eq!(gated["bandGate"]["counter"], "level");
    let produces_two_green = |level: i32| {
        let mut definition = test_definition("joraga", "Creature \u{2014} Elf Druid");
        definition.rules = vec![gated.clone()];
        let mut joraga = test_instance("joraga", definition, "player-0");
        if level > 0 {
            joraga.counters.insert("level".to_string(), level);
        }
        joraga.summoning_sick = false;
        let mut engine = test_engine(2);
        engine.state.players[0].battlefield = vec![joraga];
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        let joraga = engine.state.players[0].battlefield[0].clone();
        engine
            .try_checked_mana_activation_plan(&joraga, None, true, true)
            .expect("the plan is checked")
            .into_activation_choices()
            .iter()
            .any(|choice| choice.symbols == vec!["G".to_string(), "G".to_string()])
    };
    assert!(!produces_two_green(0), "level 0: the band is closed");
    assert!(produces_two_green(1));
    assert!(produces_two_green(4));
    assert!(!produces_two_green(5), "LEVEL 1-4 closes at five");

    // Siblings: station bands on charge counters.
    for (name, type_line, mana_cost, oracle, layout) in [
        (
            "Evendo, Waking Haven",
            "Land \u{2014} Planet",
            "",
            "This land enters tapped.\n{T}: Add {G}.\nStation (Tap another creature you control: Put charge counters equal to its power on this Planet. Station only as a sorcery.)\n12+ | {G}, {T}: Add {G} for each creature you control.",
            "normal",
        ),
        (
            "Uthros, Titanic Godcore",
            "Land \u{2014} Planet",
            "",
            "This land enters tapped.\n{T}: Add {U}.\nStation (Tap another creature you control: Put charge counters equal to its power on this Planet. Station only as a sorcery.)\n12+ | {U}, {T}: Add {U} for each artifact you control.",
            "normal",
        ),
    ] {
        let rules = parse_card(name, type_line, mana_cost, oracle, layout);
        assert!(
            rules
                .iter()
                .any(|rule| value_kind(rule) == Some("manaAbility")
                    && rule["bandGate"]["counter"] == "charge"
                    && rule["bandGate"]["minimum"] == 12),
            "{name}: {rules:#?}"
        );
    }
    // Near miss: a gated rule kind the runtime does not consult.
    assert!(!rule_is_executable(&json!({
        "kind": "spellAbility",
        "bandGate": { "kind": "counterRange", "counter": "level", "minimum": 1 },
        "effects": [{ "kind": "drawCards", "count": { "kind": "integer", "value": 1 },
                      "player": { "kind": "controllerOf", "object": { "kind": "self" } } }],
    })));
}

// ---------------------------------------------------------------------------
// Zero-mode modal declarations (CR 700.2)
// ---------------------------------------------------------------------------

#[test]
fn a_modal_declaration_may_allow_zero_modes_but_not_zero_maximum() {
    let draw = json!({ "kind": "drawCards", "count": { "kind": "integer", "value": 1 },
                       "player": { "kind": "controllerOf", "object": { "kind": "self" } } });
    let modal = |minimum: i64, maximum: i64| {
        json!({
            "kind": "spellAbility",
            "declaration": { "kind": "castingDeclaration", "decisions": [{
                "kind": "chooseModes", "id": "modes", "minimum": minimum, "maximum": maximum,
                "options": ["first", "second"],
            }] },
            "effects": [draw.clone()],
        })
    };
    assert!(rule_is_executable(&modal(0, 1)), "choose up to one");
    assert!(rule_is_executable(&modal(0, 2)), "choose any number");
    assert!(!rule_is_executable(&modal(0, 0)), "no mode can be chosen");
    assert!(!rule_is_executable(&modal(-1, 1)));
}
