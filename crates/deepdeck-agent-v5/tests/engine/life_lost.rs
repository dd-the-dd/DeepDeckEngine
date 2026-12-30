//! "Loses that much life" on the stack: the agent answers it for what it takes (CR 608.2h), as the Engine will.

use crate::{Match, Printed, answer, at, nothing};
use deepdeck_engine_runtime::engine::{DecisionKind, EngineDecisionRequest, GameState};
use serde_json::{Value, json};

const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const PLAINS: Printed = ("Plains", "Basic Land — Plains", "", "", "{T}: Add {W}.");
const STIFLE: Printed = (
    "Stifle",
    "Instant",
    "{U}",
    "",
    "Counter target activated or triggered ability. (Mana abilities can't be targeted.)",
);
const BOND: Printed = (
    "Sanguine Bond",
    "Enchantment",
    "{3}{B}{B}",
    "",
    "Whenever you gain life, target opponent loses that much life.",
);
const BLESSING: Printed = (
    "Chaplain's Blessing",
    "Sorcery",
    "{W}",
    "",
    "You gain 5 life.",
);

/// The opponent about to gain 5 life beside a Sanguine Bond; I have 5 life, a Stifle and an Island.
fn position() -> Value {
    let library = vec![json!({"definitionId": "Island"}); 8];
    json!({"turnNumber": 4, "activePlayerId": "opponent", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 5, "library": library, "hand": [{"definitionId": "Stifle"}],
         "battlefield": [at("Island", json!({}))]},
        {"playerId": "opponent", "life": 20, "library": library, "hand": [{"definitionId": "Chaplain's Blessing"}],
         "battlefield": [at("Sanguine Bond", json!({})), at("Plains", json!({}))]},
    ]})
}

/// What the other player does, and what I do but with the trigger on the stack.
fn scripted(request: &EngineDecisionRequest, cast: &mut bool) -> usize {
    if request.kind != DecisionKind::Priority {
        return 0;
    }
    let blessing = request
        .options
        .iter()
        .position(|o| o.label.contains("Blessing") && !o.label.to_lowercase().starts_with("pass"));
    match blessing.filter(|_| !*cast) {
        Some(blessing) => {
            *cast = true;
            blessing
        }
        None => nothing(request),
    }
}

fn mine_to_answer(state: &GameState, request: &EngineDecisionRequest) -> bool {
    request.kind == DecisionKind::Priority
        && request.player_id == "me"
        && state.stack.iter().any(|o| o.ability_kind.is_some())
}

#[test]
fn the_life_a_trigger_takes_is_what_was_gained() {
    let deck = [ISLAND, PLAINS, STIFLE, BOND, BLESSING];
    let cards = Match::new(&deck, &deck);
    // the Engine: unanswered, it kills me
    let mut cast = false;
    let winner = cards.outcome(&position(), |_, request| scripted(request, &mut cast));
    assert_eq!(winner.as_deref(), Some("opponent"));
    // the agent: so it is countered
    let (mut cast, mut taken) = (false, None);
    cards.play(&position(), |state, request| {
        if mine_to_answer(state, request) {
            let option = answer(&cards.agent(), state, request);
            taken = Some(request.options[option].label.clone());
            return None;
        }
        Some(scripted(request, &mut cast))
    });
    let taken = taken.expect("the trigger was on the stack at a priority of mine");
    assert!(taken.contains("Stifle"), "{taken}");
}
