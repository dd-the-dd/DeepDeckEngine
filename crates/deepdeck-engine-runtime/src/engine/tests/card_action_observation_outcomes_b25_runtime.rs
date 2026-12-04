use super::*;

// An observed library card survives a guarded branch that only revealed it,
// so a restated `If you don't put the card ...` (CR 608.2c) reads the same
// card whether the guarded option was declined or never offered. A guarded
// offered cast measures its own performance from the cast binding.

/// Vivien's Grizzly's activated ability.
const GRIZZLY_TEXT: &str = "{3}{G}: Look at the top card of your library. If it's a creature or planeswalker card, you may reveal it and put it into your hand. If you don't put the card into your hand, put it on the bottom of your library.";
/// Descendants' Path's triggered ability.
const PATH_TEXT: &str = "At the beginning of your upkeep, reveal the top card of your library. If it's a creature card that shares a creature type with a creature you control, you may cast it without paying its mana cost. If you don't cast it, put it on the bottom of your library.";

/// Answers every optional choice with `self.0`: an `optionalAction` option
/// carrying `performOptionalAction`, a resolution cast (a spell, or `Finish
/// casting spells` when declining), or an `optionalEffects` confirmation.
/// Any other decision takes its first option.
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
        if let Some(finish) = request
            .options
            .iter()
            .position(|option| option.id.starts_with("finishCasting:"))
        {
            let cast = request
                .options
                .iter()
                .position(|option| option.kind == ActionKind::CastSpell);
            return Ok(match (self.0, cast) {
                (true, Some(cast)) => cast,
                _ => finish,
            });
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

/// A library whose top card (its last entry) has `top_type_line`.
fn library_engine(source_type_line: &str, top_type_line: &str) -> (GameEngine, CardInstance) {
    let mut engine = test_engine(2);
    let source = card(&mut engine, "source", source_type_line);
    engine.state.players[0].battlefield = vec![source.clone()];
    let bottom = card(&mut engine, "bottom", "Sorcery");
    let top = card(&mut engine, "top", top_type_line);
    engine.state.players[0].library = vec![bottom, top];
    (engine, source)
}

fn library_ids(engine: &GameEngine) -> Vec<String> {
    engine.state.players[0]
        .library
        .iter()
        .map(|card| card.instance_id.clone())
        .collect()
}

fn in_hand(engine: &GameEngine, id: &str) -> bool {
    engine.state.players[0]
        .hand
        .iter()
        .any(|card| card.instance_id == id)
}

#[test]
fn unoffered_reveal_option_still_bottoms_the_looked_card() {
    let rule = parsed_rule("Vivien's Grizzly", "Creature — Bear Spirit", GRIZZLY_TEXT);
    let (mut engine, source) = library_engine("Creature — Bear Spirit", "Instant");
    resolve_rule(
        &mut engine,
        source,
        &rule,
        "activatedAbility",
        &mut Perform(true),
    );
    assert_eq!(library_ids(&engine), ["top", "bottom"], "{rule:#}");
    assert!(!in_hand(&engine, "top"));
}

#[test]
fn declined_reveal_option_bottoms_the_looked_creature() {
    let rule = parsed_rule("Vivien's Grizzly", "Creature — Bear Spirit", GRIZZLY_TEXT);
    let (mut engine, source) = library_engine("Creature — Bear Spirit", "Creature — Elf");
    resolve_rule(
        &mut engine,
        source,
        &rule,
        "activatedAbility",
        &mut Perform(false),
    );
    assert_eq!(library_ids(&engine), ["top", "bottom"], "{rule:#}");
    assert!(!in_hand(&engine, "top"));
}

#[test]
fn performed_reveal_option_keeps_the_creature_in_hand() {
    let rule = parsed_rule("Vivien's Grizzly", "Creature — Bear Spirit", GRIZZLY_TEXT);
    let (mut engine, source) = library_engine("Creature — Bear Spirit", "Creature — Elf");
    resolve_rule(
        &mut engine,
        source,
        &rule,
        "activatedAbility",
        &mut Perform(true),
    );
    assert!(in_hand(&engine, "top"), "{rule:#}");
    assert_eq!(library_ids(&engine), ["bottom"]);
}

/// Descendants' Path with an Elf on the battlefield.
fn path_engine(top_type_line: &str) -> (GameEngine, CardInstance) {
    let (mut engine, source) = library_engine("Enchantment", top_type_line);
    let elf = card(&mut engine, "elf", "Creature — Elf");
    engine.state.players[0].battlefield.push(elf);
    (engine, source)
}

#[test]
fn declined_offered_cast_is_not_performed() {
    let rule = parsed_rule("Descendants' Path", "Enchantment", PATH_TEXT);
    let text = rule.to_string();
    assert!(text.contains("bindingNotEmpty"), "{rule:#}");
    let (mut engine, source) = path_engine("Creature — Elf Druid");
    resolve_rule(
        &mut engine,
        source,
        &rule,
        "triggeredAbility",
        &mut Perform(false),
    );
    assert!(engine.state.stack.is_empty(), "nothing was cast");
    assert_eq!(library_ids(&engine), ["top", "bottom"], "{rule:#}");
}

#[test]
fn unoffered_cast_without_a_shared_type_is_not_performed() {
    let rule = parsed_rule("Descendants' Path", "Enchantment", PATH_TEXT);
    let (mut engine, source) = path_engine("Creature — Goblin");
    resolve_rule(
        &mut engine,
        source,
        &rule,
        "triggeredAbility",
        &mut Perform(true),
    );
    assert!(engine.state.stack.is_empty(), "the cast was never offered");
    assert_eq!(library_ids(&engine), ["top", "bottom"], "{rule:#}");
}

#[test]
fn performed_offered_cast_skips_the_declined_branch() {
    let rule = parsed_rule("Descendants' Path", "Enchantment", PATH_TEXT);
    let (mut engine, source) = path_engine("Creature — Elf Druid");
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
            .stack
            .iter()
            .any(|spell| spell.card.instance_id == "top"),
        "the shared-type creature is cast: {rule:#}"
    );
    assert_eq!(library_ids(&engine), ["bottom"]);
}
