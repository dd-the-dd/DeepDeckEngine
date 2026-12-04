//! Runtime proofs of batch 20 zone-change operands and destinations, each
//! executing the IR the production compiler emits for real Oracle text: a
//! modal return of a targeted spell to its owner's hand, a target returned
//! together with the related Auras attached to it, and the performer's choice
//! between two written library positions (`second from the top or on the
//! bottom`, CR 401.2, 608.2d).
use super::*;

fn compiled_rules(name: &str, type_line: &str, oracle_text: &str) -> Vec<Value> {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: None,
        oracle_text: Some(oracle_text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("canonical rule"))
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

/// The first operation of `kind` anywhere in a compiled rule.
fn find_operation(value: &Value, kind: &str) -> Option<Value> {
    if value["kind"].as_str() == Some(kind) {
        return Some(value.clone());
    }
    match value {
        Value::Array(items) => items.iter().find_map(|item| find_operation(item, kind)),
        Value::Object(fields) => fields.values().find_map(|item| find_operation(item, kind)),
        _ => None,
    }
}

fn declared_target_id(rule: &Value) -> String {
    rule["declaration"]["decisions"][0]["id"]
        .as_str()
        .expect("one declared target")
        .to_string()
}

fn spell_stack(
    id: &str,
    controller: &str,
    rule: Option<Value>,
    targets: BTreeMap<String, TargetRef>,
) -> StackObject {
    StackObject {
        id: format!("stack:{id}"),
        controller: controller.to_string(),
        card: test_instance(id, test_definition(id, "Instant"), controller),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        // A spell on the stack carries no ability record; only the
        // resolving spell here runs its compiled rule.
        ability_kind: rule.as_ref().map(|_| "spellAbility".to_string()),
        ability_rule: rule,
        decisions: BTreeMap::new(),
        targets,
    }
}

fn permanent(id: &str, type_line: &str, owner: &str) -> CardInstance {
    let mut instance = test_instance(id, test_definition(id, type_line), owner);
    instance.summoning_sick = false;
    instance
}

fn in_hand(engine: &GameEngine, player: usize, id: &str) -> bool {
    engine.state.players[player]
        .hand
        .iter()
        .any(|card| card.instance_id == id)
}

fn on_battlefield(engine: &GameEngine, id: &str) -> bool {
    engine
        .state
        .players
        .iter()
        .flat_map(|player| &player.battlefield)
        .any(|card| card.instance_id == id)
}

/// Answers every option selection with the first option containing `word`
/// and records who was asked.
struct PositionChoice {
    word: &'static str,
    choosers: Vec<String>,
}

impl DecisionProvider for PositionChoice {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let Some(DecisionChoice::OptionSelection { options, .. }) = request.choice.as_ref() else {
            return Err(EngineError::new("only the library position is chosen"));
        };
        self.choosers.push(request.player_id.clone());
        options
            .iter()
            .position(|option| option.contains(self.word))
            .ok_or_else(|| EngineError::new("the offered positions name both places"))
    }
}

struct NoChoices;

impl DecisionProvider for NoChoices {
    fn choose(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Err(EngineError::new("the return asks no question"))
    }
}

#[test]
fn modal_return_puts_a_targeted_spell_into_its_owners_hand() {
    let rules = compiled_rules(
        "Brutal Expulsion",
        "Instant",
        "Devoid (This card has no color.)\nChoose one or both —\n• Return target spell or creature to its owner's hand.\n• Brutal Expulsion deals 2 damage to target creature or planeswalker. If that creature or planeswalker would die this turn, exile it instead.",
    );
    let rule = rules
        .iter()
        .find(|rule| find_operation(rule, "returnToOwnersHand").is_some())
        .expect("the return mode")
        .clone();
    let operation = find_operation(&rule, "returnToOwnersHand").unwrap();
    let target_id = operation["object"]["id"]
        .as_str()
        .expect("the declared target")
        .to_string();
    let mut engine = test_engine(2);
    engine.state.players[1].hand.clear();
    let target = spell_stack("target-spell", "player-1", None, BTreeMap::new());
    engine.state.stack.push(target);
    let expulsion = spell_stack(
        "brutal-expulsion",
        "player-0",
        Some(rule),
        BTreeMap::from([(
            target_id,
            TargetRef::StackObject {
                stack_id: "stack:target-spell".to_string(),
            },
        )]),
    );
    execute_effects_at_resolution_start(
        &mut engine,
        &json!([operation]),
        &expulsion,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut NoChoices,
    )
    .expect("the spell returns");
    assert!(
        engine
            .state
            .stack
            .iter()
            .all(|object| object.id != "stack:target-spell"),
        "the spell left the stack"
    );
    assert!(in_hand(&engine, 1, "target-spell"), "its owner's hand");
}

#[test]
fn target_and_its_attached_auras_return_together() {
    let rules = compiled_rules(
        "Hubris",
        "Instant",
        "Return target creature and all Auras attached to it to their owners' hands.",
    );
    let rule = rules[0].clone();
    let mut engine = test_engine(2);
    engine.state.players[0].hand.clear();
    engine.state.players[1].hand.clear();
    engine.state.players[1].battlefield = vec![
        permanent("bear", "Creature — Bear", "player-1"),
        permanent("other-bear", "Creature — Bear", "player-1"),
    ];
    let mut aura = permanent("aura", "Enchantment — Aura", "player-0");
    aura.attached_to = Some("bear".to_string());
    let mut other_aura = permanent("other-aura", "Enchantment — Aura", "player-0");
    other_aura.attached_to = Some("other-bear".to_string());
    engine.state.players[0].battlefield = vec![aura, other_aura];
    let hubris = spell_stack(
        "hubris",
        "player-0",
        Some(rule.clone()),
        BTreeMap::from([(
            declared_target_id(&rule),
            TargetRef::Permanent {
                instance_id: "bear".to_string(),
            },
        )]),
    );
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &hubris,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut NoChoices,
    )
    .expect("the collection returns");
    assert!(in_hand(&engine, 1, "bear"), "the target, to its owner");
    assert!(
        in_hand(&engine, 0, "aura"),
        "its Aura, to that Aura's owner"
    );
    assert!(on_battlefield(&engine, "other-bear"));
    assert!(
        on_battlefield(&engine, "other-aura"),
        "an Aura attached to another creature stays"
    );
}

fn deem_inferior_resolves(word: &'static str) -> (GameEngine, Vec<String>) {
    let rules = compiled_rules(
        "Deem Inferior",
        "Sorcery",
        "This spell costs {1} less to cast for each card you've drawn this turn.\nThe owner of target nonland permanent puts it into their library second from the top or on the bottom.",
    );
    let rule = rules
        .iter()
        .find(|rule| find_operation(rule, "putPermanentOnOwnerLibrary").is_some())
        .expect("the library placement")
        .clone();
    let operation = find_operation(&rule, "putPermanentOnOwnerLibrary").unwrap();
    assert_eq!(operation["position"], "controllerChoice");
    let mut engine = test_engine(2);
    engine.state.players[1].battlefield = vec![permanent("relic", "Artifact", "player-1")];
    // The library's last card is its top.
    engine.state.players[1].library = ["bottom-card", "middle-card", "top-card"]
        .into_iter()
        .map(|id| test_instance(id, test_definition(id, "Instant"), "player-1"))
        .collect();
    let deem = spell_stack(
        "deem-inferior",
        "player-0",
        Some(rule.clone()),
        BTreeMap::from([(
            declared_target_id(&rule),
            TargetRef::Permanent {
                instance_id: "relic".to_string(),
            },
        )]),
    );
    let mut provider = PositionChoice {
        word,
        choosers: Vec::new(),
    };
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &deem,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut provider,
    )
    .expect("the permanent is placed");
    (engine, provider.choosers)
}

fn library_ids(engine: &GameEngine, player: usize) -> Vec<String> {
    engine.state.players[player]
        .library
        .iter()
        .map(|card| card.instance_id.clone())
        .collect()
}

#[test]
fn performer_chooses_second_from_the_top() {
    let (engine, choosers) = deem_inferior_resolves("top");
    // The owner performs the instruction and so makes its choice.
    assert_eq!(choosers, vec!["player-1".to_string()]);
    assert!(!on_battlefield(&engine, "relic"));
    assert_eq!(
        library_ids(&engine, 1),
        vec!["bottom-card", "middle-card", "relic", "top-card"],
        "one card stays above it"
    );
}

#[test]
fn performer_chooses_the_bottom() {
    let (engine, choosers) = deem_inferior_resolves("bottom");
    assert_eq!(choosers, vec!["player-1".to_string()]);
    assert_eq!(
        library_ids(&engine, 1),
        vec!["relic", "bottom-card", "middle-card", "top-card"],
        "no card stays below it"
    );
}

#[test]
fn chosen_library_positions_are_validated_before_execution() {
    let permanent = json!({ "kind": "chosenTarget", "id": "targetPermanent" });
    let choice = |choices: Value| {
        json!({
            "kind": "putPermanentOnOwnerLibrary",
            "permanent": permanent,
            "position": "controllerChoice",
            "positionChoices": choices,
        })
    };
    assert!(effect_supported(&choice(json!([
        { "position": "top", "cardsAbove": { "kind": "integer", "value": 1 } },
        { "position": "bottom" },
    ]))));
    // One offered position is no choice; the bottom has no cards beneath
    // the top; an unknown place is refused.
    assert!(!effect_supported(&choice(
        json!([{ "position": "bottom" }])
    )));
    assert!(!effect_supported(&choice(json!([
        { "position": "top" },
        { "position": "bottom", "cardsAbove": { "kind": "integer", "value": 1 } },
    ]))));
    assert!(!effect_supported(&choice(json!([
        { "position": "top" },
        { "position": "hand" },
    ]))));
}
