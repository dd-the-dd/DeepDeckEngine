//! Speed (CR 702.179): a player's speed and its inherent triggered ability.
//!
//! ```text
//! trigger  an opponent of the active player loses life (CR 702.179d)
//!   gate   the active player has speed (CR 702.179b)
//!   limit  triggers only once each turn          (triggerLimit onceEachTurn)
//!   if     that player's speed is less than 4    (intervening if, CR 603.4)
//! effect   { kind: increaseSpeed, player }       (+1, never past 4, CR 702.179c)
//! ```
//!
//! The ability is a triggered ability put on the stack (CR 702.179d), not an
//! immediate change: players may respond to it, and its intervening `if` is
//! checked again as it resolves. It has no printed source object; like the
//! initiative's abilities (`initiative.rs`), it is published with a speed
//! game piece of its player as its stack source and emblem provenance, so no
//! trigger-multiplicity effect applies to it. The once-each-turn limit counts
//! the times it triggered, not the times speed increased: a trigger whose
//! `if` fails on resolution still used the turn's trigger.
use super::state_condition_atoms::{MAX_SPEED, SPEED_COUNTER};
use super::*;

const SPEED_PIECE_ID: &str = "speed";
const SPEED_TRIGGER_EVENT: &str = "speedIncreaseTrigger";
const SPEED_TRIGGER_LIMIT: &str = "speed:onceEachTurn";

/// The inherent speed ability of the player who controls it.
pub(super) fn speed_rule() -> Value {
    let controller = json!({ "kind": "abilityController" });
    json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": SPEED_TRIGGER_EVENT, "player": controller.clone() },
        "condition": {
            "kind": "compare",
            "left": { "kind": "countPlayerCounters", "counter": SPEED_COUNTER, "player": controller.clone() },
            "operator": "<",
            "right": { "kind": "integer", "value": MAX_SPEED },
        },
        "triggerLimit": { "kind": "onceEachTurn", "id": SPEED_TRIGGER_LIMIT },
        "effects": [{ "kind": "increaseSpeed", "player": controller }],
    })
}

/// `increaseSpeed` names one player.
pub(super) fn increase_speed_supported(effect: &Value) -> bool {
    value_kind(effect) == Some("increaseSpeed") && player_reference_supported(&effect["player"])
}

/// The speed game piece of one player: the stack source of the inherent
/// ability. Its identity is stable for the player, so the once-each-turn
/// limit reads every trigger of that player's ability.
fn speed_piece(player_id: &str) -> CardInstance {
    let definition = CardDefinition {
        id: SPEED_PIECE_ID.to_string(),
        name: "Speed".to_string(),
        type_line: String::new(),
        is_commander: false,
        is_token: false,
        is_game_piece: true,
        is_sideboard: false,
        mana_cost: String::new(),
        power: None,
        toughness: None,
        rules: vec![speed_rule()],
    };
    card_instance(player_id, &definition, usize::MAX)
}

impl GameEngine {
    /// CR 702.179d: `player_id` lost life. When that player is an opponent
    /// of the active player and the active player has speed, the active
    /// player's speed ability triggers (once each turn, while speed is
    /// below 4).
    pub(super) fn enqueue_speed_trigger(&mut self, player_id: &str) {
        let active_index = self.state.active_player;
        let active_player_id = self.state.players[active_index].id.clone();
        if player_id == active_player_id
            || self.state.players[active_index].has_lost
            || !self.state.players[active_index]
                .counters
                .contains_key(SPEED_COUNTER)
        {
            return;
        }
        let piece = speed_piece(&active_player_id);
        if let trigger_multiplicity::TriggerPublicationOutcome::Failed = self
            .put_triggered_ability_on_stack_with_origin(
                &piece,
                speed_rule(),
                BTreeMap::from([(
                    "triggeringPlayerId".to_string(),
                    Value::String(player_id.to_string()),
                )]),
                trigger_multiplicity::TriggerOrigin::Emblem,
            )
        {
            let _ = self.check_quantity_failure();
        }
    }

    /// CR 702.179c-d: the player's speed increases by 1. A player without
    /// speed has none to increase, and speed never exceeds 4.
    pub(super) fn increase_speed(&mut self, player_id: &str, source_id: &str) {
        let Ok(index) = self.player_index(player_id) else {
            return;
        };
        let speed = self.state.players[index]
            .counters
            .get(SPEED_COUNTER)
            .copied()
            .unwrap_or(0);
        if !(1..MAX_SPEED).contains(&speed) {
            return;
        }
        self.state.players[index]
            .counters
            .insert(SPEED_COUNTER.to_string(), speed + 1);
        self.record_event(
            "speedIncreased",
            Some(player_id.to_string()),
            Some(source_id.to_string()),
            json!({ "speed": speed + 1 }),
        );
    }
}
