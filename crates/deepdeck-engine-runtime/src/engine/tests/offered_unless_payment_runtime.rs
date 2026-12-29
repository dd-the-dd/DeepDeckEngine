//! Runtime proofs of `unless any player pays` (CR 118.12, 101.4), from the
//! rules real Oracle text parses to.
use super::parsed_card_support::{Asked, parsed_rules, run_effects};
use super::*;

/// Resolves `EFFECT unless PAYER pays 5 life.` controlled by player 0.
fn resolve(text: &str, answers: Vec<usize>) -> (GameEngine, Vec<String>) {
    let mut engine = test_engine(2);
    let rules = parsed_rules("Rift Probe", "Sorcery", "{1}{R}", text);
    let card = test_instance("rift", test_definition("rift", "Sorcery"), "player-0");
    let mut provider = Asked {
        answers,
        players: Vec::new(),
    };
    run_effects(&mut engine, &rules[0], card, &mut provider);
    (engine, provider.players)
}

const ANY_PLAYER: &str = "You gain 4 life unless any player pays 5 life.";

#[test]
fn the_guarded_effect_happens_when_every_player_declines() {
    let (engine, asked) = resolve(ANY_PLAYER, vec![0, 0]);
    assert_eq!(asked, ["player-0", "player-1"], "asked in turn order");
    assert_eq!(engine.state.players[0].life, 24);
    assert_eq!(engine.state.players[1].life, 20);
}

#[test]
fn the_first_payment_ends_the_offer_and_the_guarded_effect() {
    // The payer accepts, then confirms the one way to pay.
    let (engine, asked) = resolve(ANY_PLAYER, vec![1, 0]);
    assert_eq!(asked, ["player-0", "player-0"]);
    assert_eq!(engine.state.players[0].life, 15);
    assert_eq!(engine.state.players[1].life, 20);
    let (engine, asked) = resolve(ANY_PLAYER, vec![0, 1, 0]);
    assert_eq!(asked, ["player-0", "player-1", "player-1"]);
    assert_eq!(engine.state.players[0].life, 20);
    assert_eq!(engine.state.players[1].life, 15);
}

#[test]
fn an_opponent_payer_never_asks_the_controller() {
    let (engine, asked) = resolve("You gain 4 life unless an opponent pays 5 life.", vec![0]);
    assert_eq!(asked, ["player-1"]);
    assert_eq!(engine.state.players[0].life, 24);
}

#[test]
fn a_player_who_cannot_pay_is_not_asked() {
    let mut engine = test_engine(2);
    engine.state.players[1].life = 3;
    let rules = parsed_rules("Rift Probe", "Sorcery", "{1}{R}", ANY_PLAYER);
    let card = test_instance("rift", test_definition("rift", "Sorcery"), "player-0");
    let mut provider = Asked {
        answers: vec![0],
        players: Vec::new(),
    };
    run_effects(&mut engine, &rules[0], card, &mut provider);
    assert_eq!(provider.players, ["player-0"]);
    assert_eq!(engine.state.players[0].life, 24);
}
