use super::*;

// Restated action outcomes (CR 608.2c) read from the runtime's own records:
// `If you search your library this way` follows the search's
// `recordLibrarySearch`, and `If you don't put the card onto the
// battlefield` follows a guarded option that was declined or never offered.

/// Runed Crown's shape, with a search that may skip the library and an
/// outcome the in-automaton shuffle recipe does not claim.
/// A searched library is shuffled only by a written instruction (CR
/// 701.23a), here inside the same performed-search outcome.
const SEARCHED_TEXT: &str = "When this creature enters, you may search your library for a basic land card and put it onto the battlefield tapped. If you search your library this way, you gain 2 life, then shuffle.";
/// Lantern of Revealing's activated ability (CR 608.2c restated decline).
const LANTERN_TEXT: &str = "{4}, {T}: Look at the top card of your library. If it's a land card, you may put it onto the battlefield tapped. If you don't put the card onto the battlefield, you may put it on the bottom of your library.";

/// Answers every optional-action choice with `self.0`: an `optionalAction`
/// option carrying `performOptionalAction`, or an `optionalEffects`
/// confirmation (`Decline` against the action's label). Any other decision
/// takes its first option.
struct Perform(bool);
impl DecisionProvider for Perform {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if let Some(index) = request.options.iter().position(|option| {
            option.decisions.get("performOptionalAction") == Some(&Value::Bool(self.0))
        }) {
            return Ok(index);
        }
        let declines = |option: &LegalAction| {
            option.label == "Decline"
                || option
                    .decisions
                    .values()
                    .any(|value| *value == serde_json::json!(["Decline"]))
        };
        let confirmation =
            request.options.len() == 2 && request.options.iter().any(|option| declines(option));
        Ok(match (confirmation, self.0) {
            (true, perform) => request
                .options
                .iter()
                .position(|option| declines(option) != perform)
                .unwrap_or(0),
            (false, _) => 0,
        })
    }
}

fn parsed_rule(name: &str, type_line: &str, text: &str) -> Value {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rule = parsed.abilities[0].rule.clone().expect("canonical rule");
    assert!(rule_is_executable(&rule), "{rule:#}");
    let text = rule.to_string();
    assert!(!text.contains("pendingPerformedAction"), "{rule:#}");
    assert!(!text.contains("pendingOptionalOutcome"), "{rule:#}");
    rule
}

fn card(engine: &mut GameEngine, id: &str, type_line: &str) -> CardInstance {
    let mut card = test_instance(id, test_definition(id, type_line), "player-0");
    engine
        .assign_new_object_incarnation(&mut card)
        .expect("admit test object");
    card
}

/// Resolves every effect of `rule` in order with one shared binding and
/// decision environment, as the resolving ability does.
fn resolve_rule(
    engine: &mut GameEngine,
    source: CardInstance,
    rule: &Value,
    ability_kind: &str,
    provider: &mut impl DecisionProvider,
) {
    let stack_object = StackObject {
        id: "stack:ability".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some(ability_kind.to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let effects = rule["effects"].as_array().expect("rule effects");
    let mut bindings = BTreeMap::new();
    let mut decisions = BTreeMap::new();
    for (index, effect) in effects.iter().enumerate() {
        engine
            .execute_effect(
                effect,
                effects.get(index + 1),
                &stack_object,
                &mut bindings,
                &mut decisions,
                provider,
            )
            .expect("the ability resolves");
    }
}

fn searched_engine() -> (GameEngine, CardInstance) {
    let mut engine = test_engine(2);
    let source = card(&mut engine, "source", "Creature — Elf");
    engine.state.players[0].battlefield = vec![source.clone()];
    let forest = card(&mut engine, "forest", "Basic Land — Forest");
    let spell = card(&mut engine, "spell", "Sorcery");
    engine.state.players[0].library = vec![forest, spell];
    (engine, source)
}

#[test]
fn performed_search_outcome_follows_the_library_search_record() {
    let rule = parsed_rule("Fixture Searched Life", "Creature — Elf", SEARCHED_TEXT);
    let text = rule.to_string();
    assert!(text.contains("recordLibrarySearch"), "{rule:#}");
    assert!(text.contains("bindingNotEmpty"), "{rule:#}");

    let (mut engine, source) = searched_engine();
    let life = engine.state.players[0].life;
    resolve_rule(
        &mut engine,
        source,
        &rule,
        "triggeredAbility",
        &mut Perform(true),
    );
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "librarySearched"),
        "the accepted search records its library search"
    );
    assert_eq!(engine.state.players[0].life, life + 2, "{rule:#}");
}

#[test]
fn declined_search_skips_the_performed_search_outcome() {
    let rule = parsed_rule("Fixture Searched Life", "Creature — Elf", SEARCHED_TEXT);
    let (mut engine, source) = searched_engine();
    let life = engine.state.players[0].life;
    resolve_rule(
        &mut engine,
        source,
        &rule,
        "triggeredAbility",
        &mut Perform(false),
    );
    assert!(
        !engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "librarySearched"),
        "a declined search searched nothing"
    );
    assert_eq!(engine.state.players[0].life, life, "{rule:#}");
    assert_eq!(engine.state.players[0].library.len(), 2);
}

fn lantern_engine(top_type_line: &str) -> (GameEngine, CardInstance) {
    let mut engine = test_engine(2);
    let source = card(&mut engine, "lantern", "Artifact");
    engine.state.players[0].battlefield = vec![source.clone()];
    let bottom = card(&mut engine, "bottom", "Sorcery");
    let top = card(&mut engine, "top", top_type_line);
    // The library's last card is its top.
    engine.state.players[0].library = vec![bottom, top];
    (engine, source)
}

#[test]
fn unoffered_guarded_option_runs_the_restated_declined_branch() {
    let rule = parsed_rule("Lantern of Revealing", "Artifact", LANTERN_TEXT);
    let (mut engine, source) = lantern_engine("Instant");
    resolve_rule(
        &mut engine,
        source,
        &rule,
        "activatedAbility",
        &mut Perform(true),
    );
    let library = &engine.state.players[0].library;
    assert_eq!(library.len(), 2);
    assert_eq!(
        library[0].instance_id, "top",
        "the nonland goes to the bottom"
    );
    assert!(
        !engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "top")
    );
}

#[test]
fn performed_guarded_option_skips_the_restated_declined_branch() {
    let rule = parsed_rule("Lantern of Revealing", "Artifact", LANTERN_TEXT);
    let (mut engine, source) = lantern_engine("Basic Land — Island");
    resolve_rule(
        &mut engine,
        source,
        &rule,
        "activatedAbility",
        &mut Perform(true),
    );
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "top"),
        "the land enters the battlefield"
    );
    let library = &engine.state.players[0].library;
    assert_eq!(library.len(), 1);
    assert_eq!(library[0].instance_id, "bottom");
}
