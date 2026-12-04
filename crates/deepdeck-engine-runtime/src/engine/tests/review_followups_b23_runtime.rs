//! Runtime proofs of the batch 22 review follow-ups closed with batch 23:
//! - several `permanentsEnterAsCopy` sources are a choice of the entering
//!   object's controller (CR 616.1), one source asks nothing;
//! - a universal sacrifice cost sacrifices every matching permanent, the
//!   source included (Tomb of Urami), and is paid by sacrificing nothing
//!   when nothing matches (CR 701.21a, 118.3);
//! - a life floor read through the shared static player possessive bounds
//!   only the players it names (CR 614.1a);
//! - a step trigger's `opponentsOf` and `playersExcept` owners are read from
//!   the same observer `you` (its owner outside the battlefield, CR 109.5);
//! - a trigger limit counts one object's triggers: a card that changed
//!   zones triggers again (CR 400.7).
//!
//! Each rule is parsed from Oracle text and certified executable.
use super::*;

fn parsed_rules(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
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

fn card(id: &str, name: &str, type_line: &str, oracle: &str, owner: &str) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.name = name.to_string();
    definition.rules = parsed_rules(name, type_line, "{2}", oracle);
    test_instance(id, definition, owner)
}

/// Picks the option whose label is given; fails on any other request.
struct PickLabel(&'static str);

impl DecisionProvider for PickLabel {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        request
            .options
            .iter()
            .position(|option| option.label == self.0)
            .ok_or_else(|| EngineError::new(format!("no option labeled `{}`", self.0)))
    }
}

/// Any decision is a failure: the program offers no choice.
struct NoChoice;

impl DecisionProvider for NoChoice {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Err(EngineError::new(format!(
            "no decision expected, got {:?} with {} options",
            request.kind,
            request.options.len()
        )))
    }
}

const ENTER_AS_COPY: &str = "Creatures you control enter as a copy of CARDNAME.";

fn copy_source(id: &str, name: &str) -> CardInstance {
    card(
        id,
        name,
        "Creature \u{2014} Avatar",
        &ENTER_AS_COPY.replace("CARDNAME", name),
        "player-0",
    )
}

#[test]
fn several_enter_as_copy_sources_are_the_entering_controllers_choice() {
    for (sources, provider_label, copied) in [
        (
            vec![("essence", "Essence of the Wild")],
            None,
            "Essence of the Wild",
        ),
        (
            vec![
                ("essence", "Essence of the Wild"),
                ("mirror", "Mirror Probe Avatar"),
            ],
            Some("Enter as a copy using Mirror Probe Avatar"),
            "Mirror Probe Avatar",
        ),
        (
            vec![
                ("essence", "Essence of the Wild"),
                ("mirror", "Mirror Probe Avatar"),
            ],
            Some("Enter as a copy using Essence of the Wild"),
            "Essence of the Wild",
        ),
    ] {
        let mut engine = test_engine(2);
        engine.state.players[0].battlefield = sources
            .iter()
            .map(|(id, name)| copy_source(id, name))
            .collect();
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        let mut bear = test_instance(
            "entering-bear",
            test_definition("entering-bear", "Creature - Bear"),
            "player-0",
        );
        match provider_label {
            Some(label) => engine
                .apply_enter_replacements_allowing_replaced_entry(&mut bear, &mut PickLabel(label))
                .expect("the entry applies"),
            None => engine
                .apply_enter_replacements_allowing_replaced_entry(&mut bear, &mut NoChoice)
                .expect("one source asks nothing"),
        }
        assert_eq!(bear.definition.name, copied, "{provider_label:?}");
    }
}

const TOMB_OF_URAMI: &str = "{T}: Add {B}. Tomb of Urami deals 1 damage to you if you don't control an Ogre.\n{2}{B}{B}, {T}, Sacrifice all lands you control: Create Urami, a legendary 5/5 black Demon Spirit creature token with flying.";

fn floating(symbols: &[&str]) -> Vec<FloatingMana> {
    symbols
        .iter()
        .map(|symbol| FloatingMana {
            symbol: (*symbol).to_string(),
            spend_restriction: None,
        })
        .collect()
}

/// Activates the source's non-mana activated ability and resolves it.
fn activate_and_resolve(engine: &mut GameEngine, source_id: &str) {
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some(source_id)
                && action.decisions.get("manaAbility") != Some(&Value::Bool(true))
        })
        .unwrap_or_else(|| panic!("{source_id}'s ability is offered"));
    engine
        .apply_priority_action(&action, &mut RandomAi::seeded(7))
        .expect("the activation pays its costs");
    engine
        .resolve_top_stack(&mut RandomAi::seeded(7))
        .expect("the ability resolves");
}

#[test]
fn tomb_of_urami_sacrifices_every_land_it_controls_itself_included() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].battlefield = vec![
        card(
            "tomb",
            "Tomb of Urami",
            "Legendary Land",
            TOMB_OF_URAMI,
            "player-0",
        ),
        test_instance(
            "swamp-a",
            test_definition("swamp-a", "Basic Land - Swamp"),
            "player-0",
        ),
        test_instance(
            "swamp-b",
            test_definition("swamp-b", "Basic Land - Swamp"),
            "player-0",
        ),
    ];
    // An opponent's land is no land you control.
    engine.state.players[1].battlefield = vec![test_instance(
        "opposing-swamp",
        test_definition("opposing-swamp", "Basic Land - Swamp"),
        "player-1",
    )];
    engine.state.players[0].mana_pool = floating(&["B", "B", "C", "C"]);
    activate_and_resolve(&mut engine, "tomb");
    let graveyard = &engine.state.players[0].graveyard;
    for land in ["tomb", "swamp-a", "swamp-b"] {
        assert!(
            graveyard.iter().any(|card| card.instance_id == land),
            "{land} was sacrificed"
        );
    }
    let battlefield = &engine.state.players[0].battlefield;
    assert!(
        battlefield
            .iter()
            .all(|permanent| !is_land(&permanent.definition))
    );
    assert!(battlefield.iter().any(|permanent| {
        permanent.definition.is_token && permanent.definition.name == "Urami"
    }));
    assert_eq!(engine.state.players[1].battlefield.len(), 1);
}

#[test]
fn a_universal_sacrifice_cost_with_no_match_sacrifices_nothing() {
    const TEXT: &str = "{1}, Sacrifice all artifacts you control: Draw a card.";
    for artifacts in [0usize, 2] {
        let mut engine = test_engine(2);
        engine.state.step = GameStep::PrecombatMain;
        let mut battlefield = vec![card(
            "golem",
            "Universal Sacrifice Probe",
            "Creature \u{2014} Golem",
            TEXT,
            "player-0",
        )];
        battlefield.extend((0..artifacts).map(|index| {
            let id = format!("trinket-{index}");
            test_instance(&id, test_definition(&id, "Artifact"), "player-0")
        }));
        engine.state.players[0].battlefield = battlefield;
        engine.state.players[0].mana_pool = floating(&["C"]);
        let hand = engine.state.players[0].hand.len();
        activate_and_resolve(&mut engine, "golem");
        assert_eq!(
            engine.state.players[0].graveyard.len(),
            artifacts,
            "{artifacts} artifacts"
        );
        assert!(
            engine.state.players[0]
                .battlefield
                .iter()
                .any(|permanent| permanent.instance_id == "golem"),
            "a creature is no artifact"
        );
        assert_eq!(engine.state.players[0].hand.len(), hand + 1);
    }
}

#[test]
fn a_possessive_life_floor_bounds_only_the_players_it_names() {
    for (text, floored) in [
        (
            "Damage that would reduce your life total to less than 1 reduces it to 1 instead.",
            [true, false],
        ),
        (
            "Damage that would reduce each opponent's life total to less than 1 reduces it to 1 instead.",
            [false, true],
        ),
        (
            "Damage that would reduce each player's life total to less than 1 reduces it to 1 instead.",
            [true, true],
        ),
    ] {
        let mut engine = test_engine(2);
        engine.state.players[0].battlefield = vec![card(
            "floor",
            "Floor Probe",
            "Enchantment",
            text,
            "player-0",
        )];
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        for (player, floored) in ["player-0", "player-1"].into_iter().zip(floored) {
            let after = engine
                .life_after_damage(player, 3, 5)
                .expect("damage life total");
            assert_eq!(after, if floored { 1 } else { -2 }, "{text}: {player}");
        }
    }
}

#[test]
fn step_owner_populations_read_the_observers_you() {
    let engine = test_engine(2);
    // An exiled card's `you` is its owner (CR 109.5), even when a stale
    // controller field names another player.
    let mut exiled = test_instance(
        "exiled",
        test_definition("exiled", "Creature - Spirit"),
        "player-0",
    );
    exiled.controller = "player-1".to_string();
    for kind in ["opponentsOf", "playersExcept"] {
        let reference = json!({
            "kind": kind,
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
        });
        assert!(
            engine.step_owner_matches(&reference, &exiled, "player-0", "player-1"),
            "{kind}: the owner's opponent's step"
        );
        assert!(
            !engine.step_owner_matches(&reference, &exiled, "player-0", "player-0"),
            "{kind}: the owner's own step"
        );
    }
}

/// Publishes `rule` from the battlefield source `id` and returns the stack
/// size afterwards.
fn publish_from(engine: &mut GameEngine, id: &str, rule: &Value) -> usize {
    let (player, index) = engine
        .permanent_position(id)
        .expect("the source is on the battlefield");
    let source = engine.state.players[player].battlefield[index].clone();
    engine.put_triggered_ability_on_stack(&source, rule.clone());
    engine.state.stack.len()
}

/// CR 400.7: a trigger limit counts the triggers of one object. Once the
/// card changes zones it is a new object, so `This ability triggers only
/// once` and `only once each turn` start over; the same object stays
/// limited.
#[test]
fn a_trigger_limit_starts_over_for_a_new_object() {
    for (name, oracle) in [
        (
            "Acrobatic Cheerleader",
            "Survival \u{2014} At the beginning of your second main phase, if this creature is tapped, put a flying counter on it. This ability triggers only once.",
        ),
        (
            "Once Each Turn Probe",
            "Whenever you gain life, put a +1/+1 counter on this creature. This ability triggers only once each turn.",
        ),
    ] {
        let mut engine = test_engine(2);
        let mut creature = card(
            "limited",
            name,
            "Creature \u{2014} Human Survivor",
            oracle,
            "player-0",
        );
        creature.tapped = true;
        let rule = creature.definition.rules[0].clone();
        assert!(rule.get("triggerLimit").is_some(), "{name}: {rule:#}");
        engine.state.players[0].battlefield = vec![creature];
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        assert_eq!(publish_from(&mut engine, "limited", &rule), 1, "{name}");
        assert_eq!(
            publish_from(&mut engine, "limited", &rule),
            1,
            "{name}: the same object is limited"
        );
        // The card leaves and returns: a new object (CR 400.7).
        let mut returned = engine.state.players[0].battlefield.remove(0);
        engine
            .assign_new_object_incarnation(&mut returned)
            .expect("a new incarnation");
        engine.state.players[0].battlefield.push(returned);
        assert_eq!(
            publish_from(&mut engine, "limited", &rule),
            2,
            "{name}: the new object triggers again"
        );
        assert_eq!(
            publish_from(&mut engine, "limited", &rule),
            2,
            "{name}: and is limited in turn"
        );
    }
}
