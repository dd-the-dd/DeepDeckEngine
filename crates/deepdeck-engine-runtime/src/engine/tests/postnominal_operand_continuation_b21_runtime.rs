//! Real Oracle text -> entry copy of a graveyard card -> engine behavior.
//!
//! Activated Sleeper (`enter as a copy of any creature card in a graveyard
//! that was put there from the battlefield this turn, except it's a Phyrexian
//! in addition to its other types`, CR 707.9) and its `in your graveyard`
//! sibling: the postnominal zone tail and history relative continue the
//! entry-copy operand, the choice offers only the cards whose own zone
//! history matches, and the copy keeps the copied card's power/toughness.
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

/// Records the offered replacement options and takes the last one (the
/// single eligible card after the optional decline).
struct TakeLastOption {
    offered: Vec<String>,
}

impl DecisionProvider for TakeLastOption {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if !matches!(request.kind, DecisionKind::ReplacementChoice) {
            return EmeritusDecisionProvider.choose(state, request);
        }
        self.offered = request
            .options
            .iter()
            .map(|option| option.label.clone())
            .collect();
        Ok(request.options.len() - 1)
    }
}

fn graveyard_creature(engine: &mut GameEngine, player: usize, id: &str, type_line: &str) {
    let mut definition = test_definition(id, type_line);
    definition.power = Some("3".to_string());
    definition.toughness = Some("5".to_string());
    let owner = engine.state.players[player].id.clone();
    let card = test_instance(id, definition, &owner);
    engine.state.players[player].graveyard.push(card);
}

fn record_death(engine: &mut GameEngine, id: &str) {
    engine.record_event(
        "permanentToGraveyard",
        None,
        Some(id.to_string()),
        json!({}),
    );
    engine.record_event(
        "permanentLeftBattlefield",
        None,
        Some(id.to_string()),
        json!({ "destination": "graveyard" }),
    );
}

fn entering(oracle: &str) -> CardInstance {
    let mut definition = test_definition("sleeper", "Creature — Phyrexian Shapeshifter");
    definition.name = "Activated Sleeper".to_string();
    definition.rules = parsed_rules(
        "Activated Sleeper",
        "Creature — Phyrexian Shapeshifter",
        "{2}{B}",
        oracle,
    );
    test_instance("sleeper", definition, "player-0")
}

#[test]
fn activated_sleeper_copies_only_a_creature_card_that_died_this_turn() {
    let mut engine = test_engine(2);
    graveyard_creature(&mut engine, 1, "died-last-turn", "Creature — Ogre");
    record_death(&mut engine, "died-last-turn");
    engine.state.turn_number += 1;
    graveyard_creature(&mut engine, 1, "died-this-turn", "Creature — Wizard");
    record_death(&mut engine, "died-this-turn");
    graveyard_creature(&mut engine, 0, "discarded", "Creature — Beast");
    engine.record_event(
        "cardDiscarded",
        Some("player-0".to_string()),
        Some("discarded".to_string()),
        json!({}),
    );
    let mut sleeper = entering(
        "Flash\nYou may have this creature enter as a copy of any creature card in a graveyard that was put there from the battlefield this turn, except it's a Phyrexian in addition to its other types.",
    );
    let mut provider = TakeLastOption {
        offered: Vec::new(),
    };

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_enter_replacements_with_decisions(&mut sleeper, &mut provider, &BTreeMap::new())
        .expect("the entry copy resolves");

    assert_eq!(
        provider.offered,
        vec![
            "Do not copy a graveyard card".to_string(),
            "Copy died-this-turn".to_string()
        ]
    );
    assert_eq!(sleeper.definition.name, "died-this-turn");
    assert!(type_line_contains(&sleeper.definition.type_line, "Wizard"));
    assert!(type_line_contains(
        &sleeper.definition.type_line,
        "Phyrexian"
    ));
    // No power/toughness exception: the copiable values are the card's.
    assert_eq!(sleeper.definition.power.as_deref(), Some("3"));
    assert_eq!(sleeper.definition.toughness.as_deref(), Some("5"));
    // The copied card stays in its graveyard.
    assert!(
        engine.state.players[1]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "died-this-turn")
    );
}

#[test]
fn your_graveyard_tail_offers_only_the_entering_controllers_cards() {
    let mut engine = test_engine(2);
    graveyard_creature(&mut engine, 1, "opponent-creature", "Creature — Ogre");
    graveyard_creature(&mut engine, 0, "own-creature", "Creature — Wizard");
    let mut copier = entering(
        "You may have this creature enter tapped as a copy of a creature card in your graveyard.",
    );
    let mut provider = TakeLastOption {
        offered: Vec::new(),
    };

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_enter_replacements_with_decisions(&mut copier, &mut provider, &BTreeMap::new())
        .expect("the entry copy resolves");

    assert_eq!(
        provider.offered,
        vec![
            "Do not copy a graveyard card".to_string(),
            "Copy own-creature".to_string()
        ]
    );
    assert_eq!(copier.definition.name, "own-creature");
    assert!(copier.tapped);
}

/// Echoing Deeps (`enter tapped as a copy of any land card in a graveyard,
/// except it's a Cave in addition to its other types`, CR 707.9b, 205.3i):
/// a land subtype is an additive copy exception like a creature subtype.
/// Only land cards are offered, from every graveyard, and the copy enters
/// tapped with the copied land's types plus Cave.
#[test]
fn echoing_deeps_copies_a_land_card_and_adds_the_cave_land_type() {
    let mut engine = test_engine(2);
    let owner = engine.state.players[1].id.clone();
    engine.state.players[1].graveyard.push(test_instance(
        "opponent-desert",
        test_definition("opponent-desert", "Land — Desert"),
        &owner,
    ));
    graveyard_creature(&mut engine, 0, "own-creature", "Creature — Wizard");
    let mut definition = test_definition("echoing-deeps", "Land — Cave");
    definition.name = "Echoing Deeps".to_string();
    definition.rules = parsed_rules(
        "Echoing Deeps",
        "Land — Cave",
        "",
        "You may have this land enter tapped as a copy of any land card in a graveyard, except it's a Cave in addition to its other types.\n{T}: Add {C}.",
    );
    let mut deeps = test_instance("echoing-deeps", definition, "player-0");
    let mut provider = TakeLastOption {
        offered: Vec::new(),
    };

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_enter_replacements_with_decisions(&mut deeps, &mut provider, &BTreeMap::new())
        .expect("the entry copy resolves");

    assert_eq!(
        provider.offered,
        vec![
            "Do not copy a graveyard card".to_string(),
            "Copy opponent-desert".to_string()
        ]
    );
    assert_eq!(deeps.definition.name, "opponent-desert");
    assert!(type_line_contains(&deeps.definition.type_line, "Desert"));
    assert!(type_line_contains(&deeps.definition.type_line, "Cave"));
    assert!(deeps.tapped);
}
