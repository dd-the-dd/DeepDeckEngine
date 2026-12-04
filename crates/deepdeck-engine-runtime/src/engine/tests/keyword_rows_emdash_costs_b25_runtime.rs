//! Batch 25 keyword rows and em-dash costs, executed by the engine:
//! Phasing (CR 702.26a) phases its permanent out on its controller's untap
//! step together with the Auras attached to it (CR 702.26g), and both phase
//! back in on the next one; Compleated (CR 702.150) reduces the entering
//! loyalty by two per Phyrexian symbol paid with life, read from the cast's
//! payment receipt only; a `Morph—Discard a card.` cost (CR 702.37e) is the
//! shared resolution cost program, payable only while the controller has a
//! card to discard. Helpers are local so the module runs alone.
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

fn instance(id: &str, owner: &str, definition: CardDefinition) -> CardInstance {
    let mut card = card_instance(owner, &definition, 0);
    card.instance_id = id.to_string();
    card.summoning_sick = false;
    card
}

fn engine() -> GameEngine {
    let filler = definition("filler", "Basic Land - Island");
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
        25,
    )
    .expect("test setup is valid");
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    for player in &mut engine.state.players {
        player.battlefield.clear();
        player.graveyard.clear();
        player.hand.clear();
    }
    engine
}

/// Every canonical rule the parser emits for `text`, each executable.
fn parsed_rules(type_line: &str, mana_cost: &str, text: &str) -> Vec<Value> {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Keyword Row Source".to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(
        parsed.status, "canonical",
        "{text}: {:#?}",
        parsed.abilities
    );
    parsed
        .abilities
        .iter()
        .map(|ability| ability.rule.clone().expect("canonical rule"))
        // A template keyword is one `keywordExpansion`; the engine plays
        // the rules of its definition.
        .flat_map(|rule| crate::oracle::keyword_expansion_rules(&rule))
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

fn flag(engine: &GameEngine, instance_id: &str, name: &str) -> bool {
    // A phased-out permanent stays on the battlefield; ordinary readers
    // (`permanent_position`) treat it as nonexistent (CR 702.26b).
    engine
        .state
        .players
        .iter()
        .flat_map(|player| player.battlefield.iter())
        .find(|card| card.instance_id == instance_id)
        .expect("permanent stays on the battlefield while phased out")
        .flags
        .get(name)
        .copied()
        .unwrap_or(false)
}

/// Pays every offered resolution cost.
struct Pay;
impl DecisionProvider for Pay {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(request
            .options
            .iter()
            .position(|option| option.kind == ActionKind::ChooseResolution)
            .unwrap_or(0))
    }
}

/// Player 0 controls a Phasing creature enchanted by player 1's Aura.
fn phasing_engine() -> GameEngine {
    let mut engine = engine();
    let mut crocodile = definition("crocodile", "Creature - Crocodile");
    crocodile.rules = parsed_rules(
        "Creature - Crocodile",
        "{4}{U}",
        "Phasing (This phases in or out before you untap during each of your untap steps. \
         While it's phased out, it's treated as though it doesn't exist.)",
    );
    engine.state.players[0].battlefield = vec![instance("crocodile", "player-0", crocodile)];
    let mut aura = instance("aura", "player-1", definition("aura", "Enchantment - Aura"));
    aura.attached_to = Some("crocodile".to_string());
    engine.state.players[1].battlefield = vec![aura];
    engine
}

#[test]
fn phasing_permanent_phases_out_with_its_aura_on_its_controllers_untap() {
    let mut engine = phasing_engine();
    // Only the controller's untap step phases the keyword's permanent; the
    // Aura has no phasing of its own.
    assert!(engine.permanents_phasing_out_for("player-1").is_empty());
    let phasing = engine.permanents_phasing_out_for("player-0");
    assert_eq!(phasing, vec!["crocodile".to_string()]);
    engine.phase_out_phasing_permanents(&phasing);
    assert!(flag(&engine, "crocodile", "phasedOut"));
    assert!(!flag(
        &engine,
        "crocodile",
        crate::engine::phasing::PHASED_OUT_INDIRECTLY
    ));
    // CR 702.26g: the attached Aura phases out indirectly, whoever controls it.
    assert!(flag(&engine, "aura", "phasedOut"));
    assert!(flag(
        &engine,
        "aura",
        crate::engine::phasing::PHASED_OUT_INDIRECTLY
    ));
    // A phased-out permanent is not read again as phasing out.
    assert!(engine.permanents_phasing_out_for("player-0").is_empty());
}

#[test]
fn phased_out_permanent_and_its_aura_phase_in_on_the_next_untap_step() {
    let mut engine = phasing_engine();
    let phasing = engine.permanents_phasing_out_for("player-0");
    engine.phase_out_phasing_permanents(&phasing);
    engine.state.active_player = 0;
    engine.start_turn(&mut Pay).expect("untap step");
    // CR 702.26a: it phases in (it was phased out as the step began, so it
    // does not phase out again this step) and brings the Aura with it even
    // though player 1 controls the Aura.
    assert!(!flag(&engine, "crocodile", "phasedOut"));
    assert!(!flag(&engine, "aura", "phasedOut"));
    assert!(!flag(
        &engine,
        "aura",
        crate::engine::phasing::PHASED_OUT_INDIRECTLY
    ));
    assert_eq!(
        engine.state.players[1].battlefield[0]
            .attached_to
            .as_deref(),
        Some("crocodile")
    );
}

#[test]
fn indirectly_phased_out_aura_does_not_phase_in_on_its_own_controllers_untap() {
    let mut engine = phasing_engine();
    let phasing = engine.permanents_phasing_out_for("player-0");
    engine.phase_out_phasing_permanents(&phasing);
    engine.state.active_player = 1;
    engine.start_turn(&mut Pay).expect("untap step");
    assert!(flag(&engine, "crocodile", "phasedOut"));
    assert!(flag(&engine, "aura", "phasedOut"));
}

#[test]
fn compleated_reduces_entering_loyalty_by_the_life_paid_receipt_only() {
    let mut tamiyo = definition("tamiyo", "Legendary Planeswalker - Tamiyo");
    tamiyo.rules = parsed_rules(
        "Legendary Planeswalker - Tamiyo",
        "{2}{G}{G/U/P}{U}",
        "Compleated ({G/U/P} can be paid with {G}, {U}, or 2 life. If life was paid, \
         this planeswalker enters with two fewer loyalty counters.)\n+1: Draw a card.",
    );
    let paid_with_life = BTreeMap::from([(
        "manaPayment".to_string(),
        json!([{ "kind": "phyrexianManaPayment", "lifePaid": 2 }]),
    )]);
    let paid_with_mana = BTreeMap::from([(
        "manaPayment".to_string(),
        json!([{ "kind": "phyrexianManaPayment", "lifePaid": 0 }]),
    )]);
    assert_eq!(
        crate::engine::entering_keywords::compleated_loyalty_reduction(&tamiyo, &paid_with_life),
        2
    );
    assert_eq!(
        crate::engine::entering_keywords::compleated_loyalty_reduction(&tamiyo, &paid_with_mana),
        0
    );
    // Put onto the battlefield without being cast: no receipt, no reduction.
    assert_eq!(
        crate::engine::entering_keywords::compleated_loyalty_reduction(&tamiyo, &BTreeMap::new()),
        0
    );
    // The same receipt on a planeswalker without Compleated changes nothing.
    let plain = definition("plain-walker", "Legendary Planeswalker - Probe");
    assert_eq!(
        crate::engine::entering_keywords::compleated_loyalty_reduction(&plain, &paid_with_life),
        0
    );
}

#[test]
fn morph_dash_discard_cost_is_paid_from_the_controllers_hand() {
    let mut engine = engine();
    let mut raiders = definition("raiders", "Creature - Human Warrior");
    raiders.rules = parsed_rules(
        "Creature - Human Warrior",
        "{3}{R}{R}",
        "Morph\u{2014}Discard a card. (You may cast this card face down as a 2/2 creature \
         for {3}. Turn it face up any time for its morph cost.)",
    );
    let cost = GameEngine::face_up_cost_program(&raiders).expect("nonmana morph cost");
    assert_eq!(value_kind(&cost), Some("discardCard"));
    let permanent = instance("raiders", "player-0", raiders);
    engine.state.players[0].battlefield = vec![permanent.clone()];
    // CR 118.3: no card in hand, so the special action is not offered.
    assert!(
        !engine
            .face_up_cost_program_payable(&permanent, &cost)
            .expect("decoded")
    );
    engine.state.players[0].hand = vec![instance(
        "discarded",
        "player-0",
        definition("discarded", "Instant"),
    )];
    // An opponent's card in hand never pays the controller's cost.
    engine.state.players[1].hand = vec![instance(
        "opponent-card",
        "player-1",
        definition("opponent-card", "Instant"),
    )];
    assert!(
        engine
            .face_up_cost_program_payable(&permanent, &cost)
            .expect("decoded")
    );
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects admitted");
    engine
        .pay_face_up_cost_program(&permanent, &cost, &mut Pay)
        .expect("paid");
    assert!(engine.state.players[0].hand.is_empty());
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "discarded")
    );
    assert_eq!(engine.state.players[1].hand.len(), 1);
}
