use super::super::*;
use super::{
    created_player_event_replacement_supported, player_event_replacement_modifier_supported,
};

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
        104,
    )
    .unwrap()
}

fn controller() -> Value {
    json!({"kind":"controllerOf","object":{"kind":"self"}})
}

/// `your life total becomes N`.
fn life_becomes(amount: i32) -> Value {
    json!({"kind":"setLifeTotal","player":{"kind":"abilityController"},"amount":{"kind":"integer","value":amount}})
}

/// `If you would lose the game, instead your life total becomes N.`
fn game_loss_replacement(amount: i32) -> Value {
    json!({
        "kind":"replacePlayerEvent",
        "event":{"kind":"loseGame"},
        "player":controller(),
        "effects":[life_becomes(amount)],
    })
}

fn install(engine: &mut GameEngine, id: &str, modifier: Value) {
    let mut card = card_instance("player-0", &definition(id, "Creature — Angel"), 90);
    card.instance_id = id.to_string();
    card.definition.rules = vec![json!({
        "kind":"staticAbility",
        "source":{"kind":"self"},
        "activeWhile":{"kind":"inZone","object":{"kind":"self"},"zone":{"kind":"battlefield"}},
        "modifiers":[modifier],
    })];
    engine.state.players[0].battlefield.push(card);
}

#[test]
fn a_game_loss_replacement_performs_its_program_instead() {
    assert_eq!(
        player_event_replacement_modifier_supported(&game_loss_replacement(20)),
        Some(true)
    );
    let mut engine = engine();
    install(&mut engine, "archangel", game_loss_replacement(20));
    engine.state.players[0].life = 0;
    engine.check_life_totals_with_provider(None).unwrap();
    assert!(!engine.state.players[0].has_lost, "the loss was replaced");
    assert_eq!(engine.state.players[0].life, 20);
    assert!(engine.state.outcome.is_none());
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "playerEventReplaced"
                && event.player_id.as_deref() == Some("player-0"))
    );
    // The replacement names its controller only: an opponent still loses.
    engine.state.players[1].life = 0;
    engine.check_life_totals_with_provider(None).unwrap();
    assert!(engine.state.players[1].has_lost);
}

#[test]
fn a_created_next_time_loss_replacement_is_used_up_by_one_loss() {
    let mut engine = engine();
    let source = card_instance("player-0", &definition("reversal", "Instant"), 91);
    let source_id = source.instance_id.clone();
    engine.state.players[0].graveyard.push(source);
    let install = json!({
        "kind":"installPlayerEventReplacement",
        "event":{"kind":"loseGame"},
        "player":controller(),
        "effects":[life_becomes(1)],
        "nextTimeOnly":true,
        "duration":{"kind":"untilEndOfCurrentTurn"},
    });
    assert!(created_player_event_replacement_supported(&install));
    engine.state.rule_modifiers.push(json!({
        "kind":"createdPlayerEventReplacement",
        "event":{"kind":"loseGame"},
        "player":controller(),
        "effects":[life_becomes(1)],
        "optional":false,
        "nextTimeOnly":true,
        "sourceCardInstanceId":source_id,
        "controllerId":"player-0",
        "expiresAfterTurn":engine.state.turn_number,
    }));
    engine.state.players[0].life = -3;
    engine.check_life_totals_with_provider(None).unwrap();
    assert!(!engine.state.players[0].has_lost);
    assert_eq!(engine.state.players[0].life, 1);
    engine.state.players[0].life = 0;
    engine.check_life_totals_with_provider(None).unwrap();
    assert!(
        engine.state.players[0].has_lost,
        "the replacement was used up"
    );
}

#[test]
fn unsupported_player_event_replacements_are_refused() {
    let mut unknown = game_loss_replacement(20);
    unknown["event"] = json!({"kind":"beginExtraTurn"});
    assert_eq!(
        player_event_replacement_modifier_supported(&unknown),
        Some(false)
    );
    let mut empty = game_loss_replacement(20);
    empty["effects"] = json!([]);
    assert_eq!(
        player_event_replacement_modifier_supported(&empty),
        Some(false)
    );
    let mut targeted = game_loss_replacement(20);
    targeted["player"] = json!({"kind":"chosenTarget","decisionId":"targetPlayer"});
    assert_eq!(
        player_event_replacement_modifier_supported(&targeted),
        Some(false)
    );
    assert_eq!(
        player_event_replacement_modifier_supported(&json!({"kind":"replaceDraw"})),
        None
    );
}

/// Accepts the replacement of `preferred` and counts the questions.
struct Prefer {
    preferred: &'static str,
    calls: usize,
}
impl DecisionProvider for Prefer {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        assert_eq!(request.player_id, "player-0");
        self.calls += 1;
        request
            .options
            .iter()
            .position(|option| option.card_instance_id.as_deref() == Some(self.preferred))
            .ok_or_else(|| EngineError::new("preferred replacement is not offered"))
    }
}

/// A life loss that nobody can be asked about, under two game-loss
/// replacements: the loss waits for the state-based check, which asks.
#[test]
fn a_game_loss_that_needs_a_choice_waits_for_the_check_that_can_ask() {
    let mut engine = engine();
    install(&mut engine, "archangel", game_loss_replacement(20));
    install(&mut engine, "lich", game_loss_replacement(7));
    engine.lose_life("player-0", 20, "source").unwrap();
    assert_eq!(engine.state.players[0].life, 0);
    assert!(!engine.state.players[0].has_lost, "not decided yet");
    let mut provider = Prefer {
        preferred: "lich",
        calls: 0,
    };
    engine
        .check_state_based_actions_with_provider(Some(&mut provider))
        .unwrap();
    assert_eq!(provider.calls, 1);
    assert_eq!(engine.state.players[0].life, 7);
    assert!(!engine.state.players[0].has_lost);
}
