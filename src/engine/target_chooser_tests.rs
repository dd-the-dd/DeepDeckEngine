use super::super::*;
use super::{conditional_mode_minimum_supported, rule_choice_attributes_supported};

/// Picks `pick` (clamped) and records the player asked for each request.
struct RecordingProvider {
    pick: usize,
    asked: Vec<(String, String)>,
}

impl DecisionProvider for RecordingProvider {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.asked
            .push((request.id.clone(), request.player_id.clone()));
        Ok(self.pick.min(request.options.len().saturating_sub(1)))
    }
}

fn definition(id: &str, type_line: &str) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        name: id.to_string(),
        type_line: type_line.to_string(),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        mana_cost: "{0}".to_string(),
        power: Some("2".to_string()),
        toughness: Some("2".to_string()),
        rules: Vec::new(),
    }
}

fn engine(seed: u64) -> GameEngine {
    let filler = definition("filler", "Basic Land - Plains");
    GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|index| PlayerDeck {
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 12],
                })
                .collect(),
            opening_hand_size: 7,
            starting_player: 0,
        },
        seed,
    )
    .expect("target chooser test setup is valid")
}

fn creature_target(chooser: Value) -> Value {
    json!({
        "id": "targetPermanent",
        "kind": "chooseTargets",
        "minimum": 1,
        "maximum": 1,
        "candidates": {
            "kind": "permanents",
            "where": { "kind": "cardTypeContains", "value": "Creature" },
        },
        "chooser": chooser,
    })
}

fn triggered_rule(decisions: Vec<Value>) -> Value {
    json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "beginningOfStep", "step": "upkeep", "player": { "kind": "anyPlayer" } },
        "declaration": { "kind": "castingDeclaration", "decisions": decisions },
        "effects": [{
            "kind": "destroyPermanent",
            "permanent": { "kind": "chosenTarget", "id": "targetPermanent" },
        }],
    })
}

/// Two creatures for player-1, one for player-0, and the trigger's source
/// for player-0; the pending trigger names player-1 as its event player.
fn pending_trigger(engine: &mut GameEngine, rule: Value) -> String {
    for (player, name) in [(1usize, "bear-a"), (1, "bear-b"), (0, "bear-c")] {
        let card = definition(name, "Creature - Bear");
        let instance = card_instance(&format!("player-{player}"), &card, 50 + player);
        engine.state.players[player].battlefield.push(instance);
    }
    let source = definition("abyss", "World Enchantment");
    let source = card_instance("player-0", &source, 60);
    engine.state.players[0].battlefield.push(source.clone());
    let stack_id = "stack:chooser".to_string();
    engine.state.stack.push(StackObject {
        id: stack_id.clone(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(rule),
        decisions: BTreeMap::from([("triggeringPlayerId".to_string(), json!("player-1"))]),
        targets: BTreeMap::new(),
    });
    // Target capture records each candidate's incarnation (CR 400.7).
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    stack_id
}

fn committed_target(engine: &GameEngine, stack_id: &str) -> Option<TargetRef> {
    engine
        .state
        .stack
        .iter()
        .find(|object| object.id == stack_id)
        .and_then(|object| object.targets.get("targetPermanent").cloned())
}

#[test]
fn the_gate_admits_each_attribute_only_where_its_declaration_path_applies_it() {
    let delegated = triggered_rule(vec![creature_target(json!({ "kind": "triggeringPlayer" }))]);
    assert!(rule_choice_attributes_supported(&delegated));
    // The same slot on an activated ability or a spell has no delegation.
    for kind in ["activatedAbility", "spellAbility"] {
        let mut rule = delegated.clone();
        rule["kind"] = json!(kind);
        assert!(!rule_choice_attributes_supported(&rule), "{kind}");
    }
    // A delegated slot shares no request with the controller's own slot.
    let mut mixed = triggered_rule(vec![creature_target(json!({ "kind": "anOpponent" }))]);
    let mut own = creature_target(Value::Null);
    own["id"] = json!("ownTarget");
    own.as_object_mut().expect("decision").remove("chooser");
    mixed["declaration"]["decisions"]
        .as_array_mut()
        .expect("decisions")
        .push(own);
    assert!(!rule_choice_attributes_supported(&mixed));
    // A chooser left in a candidate set, or nested in an effect, is refused.
    let mut unhoisted = triggered_rule(vec![creature_target(Value::Null)]);
    let decision = &mut unhoisted["declaration"]["decisions"][0];
    decision
        .as_object_mut()
        .expect("decision")
        .remove("chooser");
    decision["candidates"]["chooser"] = json!({ "kind": "random" });
    assert!(!rule_choice_attributes_supported(&unhoisted));
    let mut nested = triggered_rule(Vec::new());
    nested["effects"][0]["declaration"] =
        json!({ "decisions": [creature_target(json!({ "kind": "random" }))] });
    assert!(!rule_choice_attributes_supported(&nested));
    // Mode attributes: a history on triggered and activated abilities, a
    // random pick on triggered abilities only, nothing on a spell.
    let modes = |attributes: Value| {
        let mut decision = json!({
            "id": "chosenModes", "kind": "chooseModes", "minimum": 1, "maximum": 1,
            "options": ["mode1", "mode2"], "allowRepeated": false,
        });
        for (key, value) in attributes.as_object().expect("attributes") {
            decision[key.as_str()] = value.clone();
        }
        decision
    };
    let history = modes(json!({ "history": { "scope": "sourceObjectThisTurn" } }));
    let random = modes(json!({ "chooser": { "kind": "random" } }));
    for (kind, decision, supported) in [
        ("triggeredAbility", &history, true),
        ("activatedAbility", &history, true),
        ("spellAbility", &history, false),
        ("triggeredAbility", &random, true),
        ("activatedAbility", &random, false),
    ] {
        let mut rule = triggered_rule(vec![decision.clone()]);
        rule["kind"] = json!(kind);
        assert_eq!(
            rule_choice_attributes_supported(&rule),
            supported,
            "{kind} {decision}"
        );
    }
    let unknown = modes(json!({ "history": { "scope": "lastCombat" } }));
    assert!(!rule_choice_attributes_supported(&triggered_rule(vec![
        unknown
    ])));
}

#[test]
fn an_instructed_mode_count_upgrade_raises_the_minimum_conditionally() {
    let conditional = |if_true: i64, if_false: i64| {
        json!({
            "kind": "conditionalValue",
            "condition": { "kind": "spellWasKicked" },
            "ifTrue": { "kind": "integer", "value": if_true },
            "ifFalse": { "kind": "integer", "value": if_false },
        })
    };
    assert!(conditional_mode_minimum_supported(&conditional(2, 1)));
    // A branch of zero modes is still not a declarable mode count.
    assert!(!conditional_mode_minimum_supported(&conditional(2, 0)));
    assert!(!conditional_mode_minimum_supported(&json!(1)));
}

/// The Abyss: `destroy target nonartifact creature that player controls of
/// their choice` — the upkeep player, not the controller, picks the target.
#[test]
fn the_event_player_picks_a_delegated_trigger_target() {
    let mut engine = engine(7);
    let rule = triggered_rule(vec![creature_target(json!({ "kind": "triggeringPlayer" }))]);
    let stack_id = pending_trigger(&mut engine, rule);
    let mut provider = RecordingProvider {
        pick: 0,
        asked: Vec::new(),
    };
    engine
        .commit_pending_triggered_targets(&mut provider)
        .expect("the delegated target is committed");
    assert_eq!(
        provider.asked,
        vec![(format!("triggerTargets:{stack_id}"), "player-1".to_string())]
    );
    assert!(committed_target(&engine, &stack_id).is_some());
}

/// `of an opponent's choice` in a two-player game: the only opponent picks.
#[test]
fn the_only_opponent_picks_an_opponents_choice_target() {
    let mut engine = engine(7);
    let rule = triggered_rule(vec![creature_target(json!({ "kind": "anOpponent" }))]);
    let _stack_id = pending_trigger(&mut engine, rule);
    let mut provider = RecordingProvider {
        pick: 0,
        asked: Vec::new(),
    };
    engine
        .commit_pending_triggered_targets(&mut provider)
        .expect("the delegated target is committed");
    assert_eq!(provider.asked.len(), 1);
    assert_eq!(provider.asked[0].1, "player-1");
}

/// `target ... chosen at random`: no player is asked, and the same seed
/// picks the same target.
#[test]
fn a_random_target_is_picked_by_the_seeded_game() {
    let pick = |seed: u64| {
        let mut engine = engine(seed);
        let rule = triggered_rule(vec![creature_target(json!({ "kind": "random" }))]);
        let stack_id = pending_trigger(&mut engine, rule);
        let mut provider = RecordingProvider {
            pick: 0,
            asked: Vec::new(),
        };
        engine
            .commit_pending_triggered_targets(&mut provider)
            .expect("the random target is committed");
        // One remaining declaration: the provider is asked about nothing it
        // could change.
        assert!(provider.asked.len() <= 1);
        committed_target(&engine, &stack_id).expect("a random target")
    };
    assert_eq!(pick(11), pick(11));
}

/// `choose one that hasn't been chosen this turn`: a recorded mode is not
/// available again this turn for the same ability of the same object, and
/// is again on a later turn.
#[test]
fn a_recorded_mode_is_excluded_for_its_ability_and_window() {
    let mut engine = engine(3);
    let rule = triggered_rule(vec![json!({
        "id": "chosenModes", "kind": "chooseModes", "minimum": 1, "maximum": 1,
        "options": ["mode1", "mode2"], "allowRepeated": false,
        "history": { "scope": "sourceObjectThisTurn" },
    })]);
    let source = card_instance("player-0", &definition("greeter", "Creature - Elf"), 70);
    let declarations = |modes: &[&str]| {
        modes
            .iter()
            .map(|mode| CastingDeclaration {
                decisions: BTreeMap::from([("chosenModes".to_string(), json!([mode]))]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
            })
            .collect::<Vec<_>>()
    };
    engine.record_mode_choice(
        &rule,
        &source,
        "player-0",
        &BTreeMap::from([("chosenModes".to_string(), json!(["mode1"]))]),
    );
    let kept = engine.retain_unchosen_mode_declarations(
        &rule,
        Some(&source),
        declarations(&["mode1", "mode2"]),
    );
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].decisions["chosenModes"], json!(["mode2"]));
    // Another object's history is its own.
    let other = card_instance(
        "player-0",
        &definition("other-greeter", "Creature - Elf"),
        71,
    );
    assert_eq!(
        engine
            .retain_unchosen_mode_declarations(
                &rule,
                Some(&other),
                declarations(&["mode1", "mode2"])
            )
            .len(),
        2
    );
    // The window `this turn` ends with the turn.
    engine.state.turn_number += 1;
    assert_eq!(
        engine
            .retain_unchosen_mode_declarations(
                &rule,
                Some(&source),
                declarations(&["mode1", "mode2"])
            )
            .len(),
        2
    );
    // Without `this turn`, the history lasts as long as the object.
    let mut lasting = rule.clone();
    lasting["declaration"]["decisions"][0]["history"]["scope"] = json!("sourceObject");
    engine.record_mode_choice(
        &lasting,
        &source,
        "player-0",
        &BTreeMap::from([("chosenModes".to_string(), json!(["mode2"]))]),
    );
    engine.state.turn_number += 1;
    let kept = engine.retain_unchosen_mode_declarations(
        &lasting,
        Some(&source),
        declarations(&["mode1", "mode2"]),
    );
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].decisions["chosenModes"], json!(["mode1"]));
}

/// `choose one at random`: the game keeps one mode's declarations only,
/// the same one under the same seed.
#[test]
fn a_random_mode_keeps_one_mode_under_a_seeded_game() {
    let pick = |seed: u64| {
        let mut engine = engine(seed);
        let rule = triggered_rule(vec![json!({
            "id": "chosenModes", "kind": "chooseModes", "minimum": 1, "maximum": 1,
            "options": ["mode1", "mode2", "mode3"], "allowRepeated": false,
            "chooser": { "kind": "random" },
        })]);
        let stack_id = pending_trigger(&mut engine, rule.clone());
        let stack_object = engine
            .state
            .stack
            .iter()
            .find(|object| object.id == stack_id)
            .cloned()
            .expect("pending trigger");
        let declarations = ["mode1", "mode2", "mode3"]
            .iter()
            .map(|mode| CastingDeclaration {
                decisions: BTreeMap::from([("chosenModes".to_string(), json!([mode]))]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
            })
            .collect::<Vec<_>>();
        let mut provider = RecordingProvider {
            pick: 0,
            asked: Vec::new(),
        };
        let (chooser, kept) = engine
            .settle_trigger_choosers(&mut provider, &rule, &stack_object, declarations)
            .expect("a random mode");
        assert_eq!(chooser, None);
        assert_eq!(kept.len(), 1);
        kept[0].decisions["chosenModes"].clone()
    };
    assert_eq!(pick(5), pick(5));
}
