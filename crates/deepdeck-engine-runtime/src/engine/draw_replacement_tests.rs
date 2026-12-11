use super::super::*;
use super::{created_draw_replacement_supported, draw_replacement_modifier_supported};

struct RefuseChoices;
impl DecisionProvider for RefuseChoices {
    fn choose(&mut self, _: &GameState, _: &EngineDecisionRequest) -> Result<usize, EngineError> {
        Err(EngineError::new("no implicit replacement choice"))
    }
}

struct PickReplacement {
    source: String,
    expected_player: String,
    calls: usize,
}
impl DecisionProvider for PickReplacement {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        assert_eq!(request.kind, DecisionKind::ReplacementChoice);
        assert_eq!(request.player_id, self.expected_player);
        self.calls += 1;
        request
            .options
            .iter()
            .position(|action| action.card_instance_id.as_deref() == Some(self.source.as_str()))
            .ok_or_else(|| EngineError::new("the expected replacement is not offered"))
    }
}

fn definition(id: &str, types: &str) -> CardDefinition {
    serde_json::from_value(
        json!({"id":id,"name":id,"typeLine":types,"manaCost":"{1}","power":"2","toughness":"2"}),
    )
    .unwrap()
}

fn engine() -> GameEngine {
    GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|n| PlayerDeck {
                    id: format!("player-{n}"),
                    name: format!("Player {n}"),
                    starting_life: 20,
                    cards: vec![definition("filler", "Basic Land — Island"); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        914,
    )
    .unwrap()
}

fn controller() -> Value {
    json!({"kind":"abilityController"})
}

fn draw_one(player: Value) -> Value {
    json!({"kind":"drawCards","player":player,"count":{"kind":"integer","value":1}})
}

/// `If PLAYER would draw a card [except the first ...], instead that player
/// skips that draw and EFFECTS.`
fn replace_draw(player: Value, except_first: bool, effects: Vec<Value>) -> Value {
    json!({"kind":"replaceDraw","player":player,"exceptFirstInDrawStep":except_first,"effects":effects})
}

fn notion_thief() -> Value {
    replace_draw(
        json!({"kind":"opponentsOf","player":controller()}),
        true,
        vec![draw_one(controller())],
    )
}

fn install(engine: &mut GameEngine, id: &str, modifier: Value) {
    let mut card = card_instance("player-0", &definition(id, "Creature — Human Rogue"), 90);
    card.instance_id = id.to_string();
    card.definition.rules = vec![json!({
        "kind":"staticAbility",
        "source":{"kind":"self"},
        "activeWhile":{"kind":"inZone","object":{"kind":"self"},"zone":{"kind":"battlefield"}},
        "modifiers":[modifier],
    })];
    engine.state.players[0].battlefield.push(card);
}

fn hand_sizes(engine: &GameEngine) -> (usize, usize) {
    (
        engine.state.players[0].hand.len(),
        engine.state.players[1].hand.len(),
    )
}

fn in_draw_step_of(engine: &mut GameEngine, player_index: usize) {
    engine.state.active_player = player_index;
    engine.state.step = GameStep::Draw;
}

#[test]
fn notion_thief_replaces_the_second_draw_of_an_opponents_draw_step_only() {
    let mut engine = engine();
    install(&mut engine, "thief", notion_thief());
    in_draw_step_of(&mut engine, 1);

    engine
        .draw_cards_with_replacements("player-1", 1, &mut RefuseChoices)
        .unwrap();
    assert_eq!(hand_sizes(&engine), (0, 1), "the first draw of the step");

    engine
        .draw_cards_with_replacements("player-1", 1, &mut RefuseChoices)
        .unwrap();
    assert_eq!(
        hand_sizes(&engine),
        (1, 1),
        "the second draw is skipped and the controller draws instead"
    );
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "cardDrawReplaced"
                && event.player_id.as_deref() == Some("player-1"))
    );
}

#[test]
fn excepted_first_draw_belongs_only_to_the_drawing_players_own_draw_step() {
    let mut engine = engine();
    install(&mut engine, "thief", notion_thief());
    // The controller's draw step: the opponent's first draw is not the
    // first one of *their* draw step, so it is replaced.
    in_draw_step_of(&mut engine, 0);
    engine
        .draw_cards_with_replacements("player-1", 1, &mut RefuseChoices)
        .unwrap();
    assert_eq!(hand_sizes(&engine), (1, 0));
    // The controller's own draws are never replaced by an opponent pattern.
    engine
        .draw_cards_with_replacements("player-0", 1, &mut RefuseChoices)
        .unwrap();
    assert_eq!(hand_sizes(&engine), (2, 0));
}

#[test]
fn each_draw_of_a_multi_draw_is_replaced_separately() {
    let mut engine = engine();
    install(
        &mut engine,
        "portal",
        replace_draw(json!({"kind":"eachPlayer"}), false, Vec::new()),
    );
    engine.state.step = GameStep::PrecombatMain;
    let library = engine.state.players[1].library.len();
    engine
        .draw_cards_with_replacements("player-1", 3, &mut RefuseChoices)
        .unwrap();
    assert_eq!(hand_sizes(&engine), (0, 0));
    assert_eq!(engine.state.players[1].library.len(), library);
    assert_eq!(
        engine
            .state
            .events
            .iter()
            .filter(|event| event.kind == "cardDrawReplaced")
            .count(),
        3
    );
}

#[test]
fn the_drawing_player_orders_several_applicable_replacements() {
    let mut engine = engine();
    install(
        &mut engine,
        "skipper",
        replace_draw(json!({"kind":"eachPlayer"}), false, Vec::new()),
    );
    install(&mut engine, "thief", notion_thief());
    engine.state.step = GameStep::PrecombatMain;
    let mut provider = PickReplacement {
        source: "thief".to_string(),
        expected_player: "player-1".to_string(),
        calls: 0,
    };
    engine
        .draw_cards_with_replacements("player-1", 1, &mut provider)
        .unwrap();
    assert_eq!(provider.calls, 1);
    // The thief applied; the skipper no longer applies to the replaced
    // draw, but it does apply to the draw the thief's program performs.
    assert_eq!(hand_sizes(&engine), (0, 0));
}

#[test]
fn a_created_replacement_names_its_fixed_player_through_this_turn() {
    let mut engine = engine();
    let source = card_instance("player-0", &definition("plagiarize", "Instant"), 7);
    let source_id = source.instance_id.clone();
    engine.state.players[0].graveyard.push(source);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.rule_modifiers.push(json!({
        "kind":"createdDrawReplacement",
        "playerId":"player-1",
        "exceptFirstInDrawStep":false,
        "effects":[draw_one(controller())],
        "sourceCardInstanceId":source_id,
        "controllerId":"player-0",
        "expiresAfterTurn":engine.state.turn_number,
    }));
    engine
        .draw_cards_with_replacements("player-1", 1, &mut RefuseChoices)
        .unwrap();
    assert_eq!(hand_sizes(&engine), (1, 0));
    engine
        .draw_cards_with_replacements("player-0", 1, &mut RefuseChoices)
        .unwrap();
    assert_eq!(hand_sizes(&engine), (2, 0), "only the named player");
    engine.state.turn_number += 1;
    engine
        .draw_cards_with_replacements("player-1", 1, &mut RefuseChoices)
        .unwrap();
    assert_eq!(hand_sizes(&engine), (2, 1), "expired after its turn");
}

#[test]
fn a_draw_path_without_a_chooser_rejects_a_replacement_program() {
    let mut engine = engine();
    install(&mut engine, "thief", notion_thief());
    engine.state.step = GameStep::PrecombatMain;
    let error = engine.draw_cards("player-1", 1).unwrap_err();
    assert!(error.to_string().contains("without a decision provider"));
    assert_eq!(hand_sizes(&engine), (0, 0));
}

/// CR 614.5: two Notion Thieves feed each other's draws. Each replaces one
/// draw of the chain once; the last modified draw is replaced by neither.
#[test]
fn replacements_feeding_each_others_draws_apply_once_each() {
    let mut engine = engine();
    install(&mut engine, "thief", notion_thief());
    let mut opposing = card_instance("player-1", &definition("thief-2", "Creature"), 91);
    opposing.instance_id = "thief-2".to_string();
    opposing.definition.rules = vec![json!({
        "kind":"staticAbility",
        "source":{"kind":"self"},
        "activeWhile":{"kind":"inZone","object":{"kind":"self"},"zone":{"kind":"battlefield"}},
        "modifiers":[notion_thief()],
    })];
    engine.state.players[1].battlefield.push(opposing);
    engine.state.step = GameStep::PrecombatMain;
    engine
        .draw_cards_with_replacements("player-1", 1, &mut RefuseChoices)
        .unwrap();
    assert_eq!(
        hand_sizes(&engine),
        (0, 1),
        "player-0's thief, then player-1's thief, then the draw happens"
    );
    let replaced = engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "cardDrawReplaced")
        .count();
    assert_eq!(replaced, 2);
}

/// `If you would draw a card, draw a card instead.`: the program's own draw
/// is the modified event, which the same replacement does not replace again
/// (CR 614.5); the player draws exactly one card.
#[test]
fn a_replacement_does_not_replace_the_draw_its_own_program_performs() {
    let mut engine = engine();
    install(
        &mut engine,
        "mirror",
        replace_draw(controller(), false, vec![draw_one(controller())]),
    );
    engine.state.step = GameStep::PrecombatMain;
    engine
        .draw_cards_with_replacements("player-0", 2, &mut RefuseChoices)
        .unwrap();
    assert_eq!(
        hand_sizes(&engine),
        (2, 0),
        "one card for each replaced draw"
    );
    let replaced = engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "cardDrawReplaced")
        .count();
    assert_eq!(replaced, 2, "each original draw is replaced once");
}

#[test]
fn validators_accept_the_lowered_shapes_and_reject_near_misses() {
    assert_eq!(
        draw_replacement_modifier_supported(&notion_thief()),
        Some(true)
    );
    assert_eq!(
        draw_replacement_modifier_supported(&json!({"kind":"increaseEachDrawCount"})),
        None
    );
    // A static ability cannot name a declared target player.
    assert_eq!(
        draw_replacement_modifier_supported(&replace_draw(
            json!({"kind":"chosenTarget","id":"targetPlayer"}),
            false,
            Vec::new()
        )),
        Some(false)
    );
    let created = json!({
        "kind":"installDrawReplacement",
        "player":{"kind":"chosenTarget","id":"targetPlayer"},
        "exceptFirstInDrawStep":false,
        "effects":[draw_one(controller())],
        "duration":{"kind":"untilEndOfCurrentTurn"},
    });
    assert!(created_draw_replacement_supported(&created));
    let mut unbounded = created.clone();
    unbounded["duration"] = json!({"kind":"untilYourNextTurn"});
    assert!(!created_draw_replacement_supported(&unbounded));
}

/// CR 121.6: the draw of a prevention shield (`prevent that damage. Draw a
/// card`) is an ordinary draw: with the damage path's decision provider it
/// is replaced like any other draw; without one it stays an explicit
/// refusal rather than an unreplaced draw.
#[test]
fn a_prevention_shield_draw_takes_the_damage_paths_decision_provider() {
    let mut engine = engine();
    install(&mut engine, "thief", notion_thief());
    engine
        .commit_prevented_damage(
            Vec::new(),
            vec![("player-1".to_string(), 1)],
            Vec::new(),
            None,
            Some(&mut RefuseChoices),
        )
        .expect("the shield draw is replaced through the provider");
    assert_eq!(hand_sizes(&engine), (1, 0));
    let error = engine
        .commit_prevented_damage(
            Vec::new(),
            vec![("player-1".to_string(), 1)],
            Vec::new(),
            None,
            None,
        )
        .unwrap_err();
    assert!(error.to_string().contains("without a decision provider"));
}

/// Answers every offered (`you may ... instead`) replacement the same way.
struct AnswerOptional {
    apply: bool,
    calls: usize,
}
impl DecisionProvider for AnswerOptional {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        assert_eq!(request.kind, DecisionKind::ReplacementChoice);
        assert_eq!(
            request.player_id, "player-0",
            "the replacement's controller"
        );
        self.calls += 1;
        request
            .options
            .iter()
            .position(|action| {
                action.decisions.get("optionalReplacement") == Some(&json!(self.apply))
            })
            .ok_or_else(|| EngineError::new("the optional answer is not offered"))
    }
}

fn optional(mut modifier: Value) -> Value {
    modifier["optional"] = json!(true);
    modifier
}

/// CR 614.1a: `If you would draw a card, you may skip that draw instead.`
/// The controller is asked as each draw would happen; declining lets the
/// draw happen unmodified.
#[test]
fn an_optional_replacement_is_offered_for_each_draw() {
    let mut engine = engine();
    install(
        &mut engine,
        "familiar",
        optional(replace_draw(controller(), false, Vec::new())),
    );
    engine.state.step = GameStep::PrecombatMain;
    let mut decline = AnswerOptional {
        apply: false,
        calls: 0,
    };
    engine
        .draw_cards_with_replacements("player-0", 1, &mut decline)
        .unwrap();
    assert_eq!(decline.calls, 1);
    assert_eq!(hand_sizes(&engine), (1, 0), "declined: the draw happens");
    let mut accept = AnswerOptional {
        apply: true,
        calls: 0,
    };
    engine
        .draw_cards_with_replacements("player-0", 2, &mut accept)
        .unwrap();
    assert_eq!(accept.calls, 2, "asked once per replaced draw");
    assert_eq!(hand_sizes(&engine), (1, 0), "both draws skipped");
}

/// `The next time you would draw a card this turn, ... instead`: the created
/// replacement ends once it replaced one draw.
#[test]
fn a_next_time_replacement_is_used_up_by_the_draw_it_replaces() {
    let mut engine = engine();
    let source = card_instance("player-0", &definition("worship", "Enchantment"), 8);
    let source_id = source.instance_id.clone();
    engine.state.players[0].battlefield.push(source);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.rule_modifiers.push(json!({
        "kind":"createdDrawReplacement",
        "playerId":"player-0",
        "exceptFirstInDrawStep":false,
        "effects":[],
        "optional":false,
        "nextTimeOnly":true,
        "sourceCardInstanceId":source_id,
        "controllerId":"player-0",
        "expiresAfterTurn":engine.state.turn_number,
    }));
    engine
        .draw_cards_with_replacements("player-0", 2, &mut RefuseChoices)
        .unwrap();
    assert_eq!(hand_sizes(&engine), (1, 0), "only the first draw replaced");
    assert!(
        engine
            .state
            .rule_modifiers
            .iter()
            .all(|modifier| value_kind(modifier) != Some("createdDrawReplacement"))
    );
}

#[test]
fn validators_type_the_optional_and_next_time_flags() {
    assert_eq!(
        draw_replacement_modifier_supported(&optional(notion_thief())),
        Some(true)
    );
    let mut untyped = notion_thief();
    untyped["optional"] = json!("yes");
    assert_eq!(draw_replacement_modifier_supported(&untyped), Some(false));
    let created = json!({
        "kind":"installDrawReplacement",
        "player":controller(),
        "exceptFirstInDrawStep":false,
        "effects":[],
        "nextTimeOnly":true,
        "duration":{"kind":"untilEndOfCurrentTurn"},
    });
    assert!(created_draw_replacement_supported(&created));
    let mut untyped_created = created.clone();
    untyped_created["nextTimeOnly"] = json!(1);
    assert!(!created_draw_replacement_supported(&untyped_created));
}
