//! Runtime proofs of the batch 14 engine lane: canonical corpus rules that
//! the runtime refused although their primitives exist. Each real card is
//! parsed from its Oracle text, certified executable, then run through the
//! shared primitive; a near miss still refuses explicitly.
//!
//! - Action-result readers (`the number of cards revealed this way`, `the
//!   amount of excess damage dealt this way`, CR 608.2c, 120.4a): the
//!   deferred reader is bound to its producing action in the instruction
//!   list.
//! - A characteristic share with the source's linked exile in a casting
//!   cost reduction (CR 601.2f, 607.2a).
//! - A choice of cards bounded by a number computed at resolution (CR
//!   608.2c).
//! - A target an opponent chooses for an activated ability (CR 115.1,
//!   602.2b).
//! - Cards whose remaining gap is a parser producer keep their typed
//!   `engine.gap.*` state.
use super::*;
use crate::oracle::OracleCardParseResult;

const LESSON: &str = "Instant \u{2014} Lesson";

fn parse(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> OracleCardParseResult {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes")
}

/// The canonical rules of a real card, each certified executable.
fn certified_rules(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> Vec<Value> {
    let parsed = parse(name, type_line, mana_cost, oracle);
    assert_eq!(
        parsed.status, "canonical",
        "{name}: {:#?}",
        parsed.abilities
    );
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{name}: {rule:#}"))
        .collect()
}

/// Every parser state the card's diagnostics name.
fn diagnostic_states(parsed: &OracleCardParseResult) -> Vec<String> {
    parsed
        .diagnostics
        .iter()
        .chain(
            parsed
                .abilities
                .iter()
                .flat_map(|ability| ability.diagnostics.iter()),
        )
        .filter_map(|diagnostic| diagnostic.state.clone())
        .collect()
}

fn rule_of_kind<'a>(rules: &'a [Value], kind: &str) -> &'a Value {
    rules
        .iter()
        .find(|rule| value_kind(rule) == Some(kind))
        .unwrap_or_else(|| panic!("a rule of kind {kind}"))
}

fn declared_target_ids(rule: &Value) -> Vec<String> {
    rule["declaration"]["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|decision| value_kind(decision) == Some("chooseTargets"))
        .filter_map(|decision| decision["id"].as_str().map(str::to_string))
        .collect()
}

fn spell_stack_object(card: CardInstance, rule: &Value) -> StackObject {
    StackObject {
        id: format!("stack:{}", card.instance_id),
        controller: "player-0".to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: rule["kind"].as_str().map(str::to_string),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn has_pending_reader(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            matches!(
                map.get("kind").and_then(Value::as_str),
                Some("pendingActionResultObjects" | "pendingActionResultQuantity")
            ) || map.values().any(has_pending_reader)
        }
        Value::Array(items) => items.iter().any(has_pending_reader),
        _ => false,
    }
}

fn battlefield_permanent(engine: &GameEngine, id: &str) -> CardInstance {
    engine
        .state
        .players
        .iter()
        .flat_map(|player| player.battlefield.iter())
        .find(|permanent| permanent.instance_id == id)
        .cloned()
        .unwrap_or_else(|| panic!("{id} on the battlefield"))
}

// ---------------------------------------------------------------------------
// Action-result readers (CR 608.2c, 120.4a)
// ---------------------------------------------------------------------------

#[test]
fn scent_of_ivy_counts_the_cards_its_reveal_names() {
    let rules = certified_rules(
        "Scent of Ivy",
        "Instant",
        "{G}",
        "Reveal any number of green cards in your hand. Target creature gets +X/+X until end of turn, where X is the number of cards revealed this way.",
    );
    let spell = rule_of_kind(&rules, "spellAbility");
    // The engine binds the deferred reader to the reveal.
    let bound = super::super::action_result_readers::bind_rule(spell);
    assert!(!has_pending_reader(&bound), "{bound:#}");

    // No green card to reveal: X is zero and the program still resolves.
    let mut engine = test_engine(2);
    engine.state.players[0].hand.clear();
    let bear = test_instance(
        "ivy-bear",
        test_definition("ivy-bear", "Creature \u{2014} Bear"),
        "player-0",
    );
    engine.state.players[0].battlefield.push(bear);
    let mut stack = spell_stack_object(
        test_instance("scent", test_definition("scent", "Instant"), "player-0"),
        spell,
    );
    for id in declared_target_ids(spell) {
        stack.targets.insert(
            id,
            TargetRef::Permanent {
                instance_id: "ivy-bear".to_string(),
            },
        );
    }
    execute_effects_at_resolution_start(
        &mut engine,
        &bound["effects"],
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the bound program resolves");
    let bear = battlefield_permanent(&engine, "ivy-bear");
    assert_eq!(engine.current_power(&bear), 2);
    assert_eq!(engine.current_toughness(&bear), 2);
}

/// `They gain decayed.` after a return: an indefinite grant to the
/// permanents the bound move put onto the battlefield (CR 611.2c, 702.147a).
/// Only the moved card gains the keyword's rules; another creature and the
/// card left in the graveyard do not.
#[test]
fn returned_cards_gain_a_keyword_indefinitely_through_their_binding() {
    let rules = certified_rules(
        "Bound Grant Probe",
        "Sorcery",
        "{2}{B}",
        "Return up to two target creature cards from your graveyard to the battlefield. They gain decayed.",
    );
    let spell = rule_of_kind(&rules, "spellAbility");
    let mut engine = test_engine(2);
    for id in ["grave-returned", "grave-kept"] {
        engine.state.players[0].graveyard.push(test_instance(
            id,
            test_definition(id, "Creature \u{2014} Zombie"),
            "player-0",
        ));
    }
    engine.state.players[0].battlefield.push(test_instance(
        "bystander",
        test_definition("bystander", "Creature \u{2014} Bear"),
        "player-0",
    ));
    let mut stack = spell_stack_object(
        test_instance("probe", test_definition("probe", "Sorcery"), "player-0"),
        spell,
    );
    for id in declared_target_ids(spell) {
        stack.targets.insert(
            format!("{id}:0"),
            TargetRef::Card {
                instance_id: "grave-returned".to_string(),
            },
        );
    }
    execute_effects_at_resolution_start(
        &mut engine,
        &spell["effects"],
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the program resolves");
    let decayed = |card: &CardInstance| {
        card.definition
            .rules
            .iter()
            .filter(|rule| rule["keywordProvenance"]["keyword"] == "decayed")
            .count()
    };
    let returned = battlefield_permanent(&engine, "grave-returned");
    assert_eq!(decayed(&returned), 2, "{:#?}", returned.definition.rules);
    assert_eq!(decayed(&battlefield_permanent(&engine, "bystander")), 0);
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "grave-kept" && decayed(card) == 0)
    );
}

#[test]
fn overwhelming_victory_pumps_by_the_excess_damage_dealt_this_way() {
    let rules = certified_rules(
        "Overwhelming Victory",
        LESSON,
        "{4}{R}",
        "Overwhelming Victory deals 5 damage to target creature. Each creature you control gains trample and gets +X/+0 until end of turn, where X is the amount of excess damage dealt this way.",
    );
    let spell = rule_of_kind(&rules, "spellAbility");
    let bound = super::super::action_result_readers::bind_rule(spell);
    assert!(!has_pending_reader(&bound), "{bound:#}");

    let mut engine = test_engine(2);
    let mine = test_instance(
        "victory-mine",
        test_definition("victory-mine", "Creature \u{2014} Bear"),
        "player-0",
    );
    let theirs = test_instance(
        "victory-theirs",
        test_definition("victory-theirs", "Creature \u{2014} Bear"),
        "player-1",
    );
    engine.state.players[0].battlefield.push(mine);
    engine.state.players[1].battlefield.push(theirs);
    let mut stack = spell_stack_object(
        test_instance("victory", test_definition("victory", LESSON), "player-0"),
        spell,
    );
    for id in declared_target_ids(spell) {
        stack.targets.insert(
            id,
            TargetRef::Permanent {
                instance_id: "victory-theirs".to_string(),
            },
        );
    }
    execute_effects_at_resolution_start(
        &mut engine,
        &bound["effects"],
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the bound program resolves");
    // CR 120.4a: 5 damage to a 2-toughness creature is 3 excess.
    let mine = battlefield_permanent(&engine, "victory-mine");
    assert_eq!(engine.current_power(&mine), 5);
    assert_eq!(engine.current_toughness(&mine), 2);
}

#[test]
fn a_reader_without_its_producing_action_stays_pending_and_refuses() {
    // Near miss: no reveal precedes the reader, so nothing binds it.
    let effects = vec![
        json!({
            "kind": "bind",
            "id": "whereX",
            "value": {
                "kind": "pendingActionResultObjects",
                "reader": 1,
                "verb": "revealed",
                "where": null,
            },
        }),
        json!({
            "kind": "modifyPowerToughness",
            "object": { "kind": "chosenTarget", "id": "targetPermanent" },
            "power": { "kind": "boundValue", "id": "whereX" },
            "toughness": { "kind": "boundValue", "id": "whereX" },
        }),
    ];
    let bound = super::super::action_result_readers::bind_instruction_list(&effects);
    assert!(has_pending_reader(&Value::Array(bound.into_owned())));
}

// ---------------------------------------------------------------------------
// Characteristic share in a casting cost reduction (CR 601.2f, 607.2a)
// ---------------------------------------------------------------------------

#[test]
fn semblance_anvil_reduces_spells_sharing_a_type_with_its_exiled_card() {
    let rules = certified_rules(
        "Semblance Anvil",
        "Artifact",
        "{3}",
        "Imprint \u{2014} When this artifact enters, you may exile a nonland card from your hand.\nSpells you cast that share a card type with the exiled card cost {2} less to cast.",
    );
    let mut engine = test_engine(2);
    let mut anvil_definition = test_definition("anvil", "Artifact");
    anvil_definition.rules = rules;
    let anvil = test_instance("anvil", anvil_definition, "player-0");
    let exiled_definition = test_definition("imprinted", "Artifact Creature \u{2014} Golem");
    let imprinted = test_instance("imprinted", exiled_definition.clone(), "player-0");
    engine.state.players[0].battlefield.push(anvil.clone());
    engine.state.players[0].exile.push(imprinted);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture admission");
    let anvil = battlefield_permanent(&engine, "anvil");
    engine
        .register_linked_exiled_permanent(&anvil, "imprinted", false, &exiled_definition)
        .expect("the imprint link");
    let reduction = |engine: &GameEngine, type_line: &str| {
        let mut spell = test_definition("spell", type_line);
        spell.mana_cost = "{4}".to_string();
        engine
            .checked_global_casting_cost_reduction(
                "player-0",
                &spell,
                "hand",
                &BTreeMap::new(),
                None,
            )
            .expect("the reduction reads")
    };
    // A creature and an artifact share a type; an instant shares none.
    assert_eq!(reduction(&engine, "Creature \u{2014} Bear"), 2);
    assert_eq!(reduction(&engine, "Artifact"), 2);
    assert_eq!(reduction(&engine, "Instant"), 0);
    // The opponent's spells are not `spells you cast`.
    let mut theirs = test_definition("theirs", "Creature \u{2014} Bear");
    theirs.mana_cost = "{4}".to_string();
    assert_eq!(
        engine
            .checked_global_casting_cost_reduction(
                "player-1",
                &theirs,
                "hand",
                &BTreeMap::new(),
                None
            )
            .expect("the reduction reads"),
        0
    );
}

// ---------------------------------------------------------------------------
// A card choice bounded by a resolution-computed number (CR 608.2c)
// ---------------------------------------------------------------------------

#[test]
fn pair_o_dice_lost_never_returns_more_than_two_dice_can_total() {
    let rules = certified_rules(
        "Pair o' Dice Lost",
        "Instant",
        "{3}{G}{G}",
        "Roll two six-sided dice. Return any number of cards with total mana value X or less from your graveyard to your hand, where X is the total of those results. Exile Pair o' Dice Lost.",
    );
    let spell = rule_of_kind(&rules, "spellAbility");
    let mut engine = test_engine(2);
    let mut huge = test_definition("huge", "Creature \u{2014} Leviathan");
    huge.mana_cost = "{13}".to_string();
    engine.state.players[0].graveyard = vec![test_instance("huge", huge, "player-0")];
    let stack = spell_stack_object(
        test_instance("dice", test_definition("dice", "Instant"), "player-0"),
        spell,
    );
    // The self-exile is the spell's own zone change; this proof stops
    // before it and reads only the bounded return.
    let effects = spell["effects"].as_array().expect("a program");
    let bounded = Value::Array(effects[..effects.len() - 1].to_vec());
    execute_effects_at_resolution_start(
        &mut engine,
        &bounded,
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the bounded choice resolves");
    // Two six-sided dice total at most 12: a mana value 13 card stays.
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "huge")
    );
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .all(|card| card.instance_id != "huge")
    );
}

// ---------------------------------------------------------------------------
// A target an opponent chooses (CR 115.1, 602.2b)
// ---------------------------------------------------------------------------

#[test]
fn cuombajj_witches_lets_the_opponent_choose_the_second_target() {
    let rules = certified_rules(
        "Cuombajj Witches",
        "Creature \u{2014} Human Wizard",
        "{B}{B}",
        "{T}: This creature deals 1 damage to any target and 1 damage to any target of an opponent's choice.",
    );
    let activated = rule_of_kind(&rules, "activatedAbility");
    let delegated = activated["declaration"]["decisions"]
        .as_array()
        .expect("declared decisions")
        .iter()
        .find(|decision| {
            value_kind(decision) == Some("chooseTargets") && decision.get("chooser").is_some()
        })
        .expect("a delegated target slot")["id"]
        .as_str()
        .expect("a slot id")
        .to_string();
    let mut engine = test_engine(2);
    let witches = test_instance(
        "witches",
        test_definition("witches", "Creature \u{2014} Human Wizard"),
        "player-0",
    );
    engine.state.players[0].battlefield.push(witches.clone());
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture admission");
    let announced = declared_target_ids(activated)
        .into_iter()
        .map(|id| {
            (
                id,
                TargetRef::Player {
                    player_id: "player-1".to_string(),
                },
            )
        })
        .collect::<BTreeMap<_, _>>();
    let settled = engine
        .settle_activation_choosers(
            &mut EmeritusDecisionProvider,
            activated,
            &witches,
            "player-0",
            "stack:witches",
            announced,
        )
        .expect("the opponent picks a legal target");
    assert!(settled.contains_key(&delegated), "{settled:?}");
}

// ---------------------------------------------------------------------------
// Parser-produced gaps keep their typed reason
// ---------------------------------------------------------------------------

#[test]
fn rielle_and_march_of_wretched_sorrow_keep_their_typed_engine_gap() {
    for (name, type_line, mana_cost, oracle) in [
        (
            "Rielle, the Everwise",
            "Legendary Creature \u{2014} Human Wizard",
            "{1}{U}{R}",
            "Rielle gets +1/+0 for each instant and sorcery card in your graveyard.\nWhenever you discard one or more cards for the first time each turn, draw that many cards.",
        ),
        (
            "March of Wretched Sorrow",
            "Instant",
            "{X}{B}",
            "As an additional cost to cast this spell, you may exile any number of black cards from your hand. This spell costs {2} less to cast for each card exiled this way.\nMarch of Wretched Sorrow deals X damage to target creature or planeswalker and you gain X life.",
        ),
    ] {
        let parsed = parse(name, type_line, mana_cost, oracle);
        assert_ne!(parsed.status, "canonical", "{name}");
        let states = diagnostic_states(&parsed);
        assert!(
            states.iter().any(|state| state.starts_with("engine.gap.")),
            "{name}: {states:?}"
        );
    }
}

#[test]
fn vine_gecko_first_kicked_spell_reduction_still_refuses() {
    // Near miss: whether the first spell each turn is kicked is read at
    // cost determination, before the kicker cost is paid; no executor
    // reads it yet, so the static stays refused.
    let parsed = parse(
        "Vine Gecko",
        "Creature \u{2014} Elemental Lizard",
        "{1}{G}",
        "The first kicked spell you cast each turn costs {1} less to cast.\nWhenever you cast a kicked spell, put a +1/+1 counter on this creature.",
    );
    let reduction = parsed
        .abilities
        .iter()
        .find(|ability| ability.source.text.contains("costs {1} less"))
        .expect("the reduction ability");
    assert!(
        reduction
            .rule
            .as_ref()
            .is_none_or(|rule| !rule_is_executable(rule)),
        "{:#?}",
        reduction.rule
    );
}

// ---------------------------------------------------------------------------
// A superlative population of a distributive player (CR 608.2c)
// ---------------------------------------------------------------------------

fn creature_with_power(id: &str, owner: &str, power: &str) -> CardInstance {
    let mut definition = test_definition(id, "Creature \u{2014} Beast");
    definition.power = Some(power.to_string());
    definition.toughness = Some("9".to_string());
    test_instance(id, definition, owner)
}

/// `for each opponent, choose a creature with the greatest power among
/// creatures that player controls`: the candidate is a member of that
/// player's population, so each iteration offers only that opponent's
/// strongest creature even though you choose and control a stronger one.
#[test]
fn highcliff_felidar_destroys_each_opponents_own_strongest_creature() {
    let rules = certified_rules(
        "Highcliff Felidar",
        "Creature \u{2014} Cat Beast",
        "{5}{W}{W}",
        "Vigilance\nWhen this creature enters, for each opponent, choose a creature with the greatest power among creatures that player controls. Destroy those creatures.",
    );
    let trigger = rule_of_kind(&rules, "triggeredAbility");
    assert_eq!(
        trigger["effects"][0]["effects"][0]["candidates"]["controller"],
        json!({"kind": "boundValue", "id": "iteratedPlayer0"})
    );
    let mut engine = test_engine(3);
    let mut definition = test_definition("felidar", "Creature \u{2014} Cat Beast");
    definition.name = "Highcliff Felidar".to_string();
    definition.power = Some("6".to_string());
    definition.rules = rules.clone();
    let felidar = test_instance("felidar", definition, "player-0");
    engine.state.players[0].battlefield = vec![
        felidar.clone(),
        creature_with_power("mine-big", "player-0", "8"),
    ];
    engine.state.players[1].battlefield = vec![
        creature_with_power("p1-big", "player-1", "4"),
        creature_with_power("p1-small", "player-1", "1"),
    ];
    engine.state.players[2].battlefield = vec![
        creature_with_power("p2-big", "player-2", "3"),
        creature_with_power("p2-small", "player-2", "2"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let (player, index) = engine
        .permanent_position("felidar")
        .expect("on battlefield");
    let live = engine.state.players[player].battlefield[index].clone();
    engine.enqueue_enter_battlefield_triggers(&live);
    assert_eq!(
        engine.state.stack.len(),
        1,
        "the entry trigger is on the stack"
    );
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the entry trigger resolves");
    for gone in ["p1-big", "p2-big"] {
        assert!(
            engine.permanent_position(gone).is_none(),
            "{gone} is destroyed"
        );
    }
    for kept in ["felidar", "mine-big", "p1-small", "p2-small"] {
        assert!(engine.permanent_position(kept).is_some(), "{kept} survives");
    }
}
