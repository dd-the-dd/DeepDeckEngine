//! A loss that ends the game keeps the final board (CR 104.2a); only a
//! player who leaves a game that goes on takes their objects (CR 800.4a).
use super::*;

fn zone_sizes(engine: &GameEngine, player_id: &str) -> [usize; 5] {
    let player = engine
        .state
        .players
        .iter()
        .find(|player| player.id == player_id)
        .expect("the seat stays in the state");
    [
        player.library.len(),
        player.hand.len(),
        player.battlefield.len(),
        player.graveyard.len(),
        player.exile.len(),
    ]
}

fn seat_with_a_board(engine: &mut GameEngine, index: usize) {
    let owner = engine.state.players[index].id.clone();
    let bear = test_instance(
        &format!("{owner}:bear"),
        test_definition("bear", "Creature - Bear"),
        &owner,
    );
    let mut dead = bear.clone();
    dead.instance_id = format!("{owner}:dead-bear");
    let mut exiled = bear.clone();
    exiled.instance_id = format!("{owner}:exiled-bear");
    let player = &mut engine.state.players[index];
    player.battlefield.push(bear);
    player.graveyard.push(dead);
    player.exile.push(exiled);
}

#[test]
fn a_two_player_loss_keeps_the_losers_final_board() {
    let mut engine = test_engine(2);
    seat_with_a_board(&mut engine, 1);
    let before = zone_sizes(&engine, "player-1");
    engine.state.players[1].life = 0;

    engine.check_life_totals();

    let outcome = engine.state.outcome.as_ref().expect("the game ended");
    assert_eq!(outcome.winner.as_deref(), Some("player-0"));
    assert_eq!(outcome.losers, vec!["player-1".to_string()]);
    assert_eq!(zone_sizes(&engine, "player-1"), before);
    assert!(before.iter().all(|size| *size > 0), "{before:?}");
}

#[test]
fn a_player_eliminated_while_the_game_goes_on_takes_their_objects() {
    let mut engine = test_engine(3);
    seat_with_a_board(&mut engine, 2);
    engine.state.players[2].life = 0;

    engine.check_life_totals();

    assert!(engine.state.outcome.is_none(), "two players remain");
    assert_eq!(zone_sizes(&engine, "player-2"), [0; 5]);

    // The last elimination ends the game and keeps that loser's board.
    seat_with_a_board(&mut engine, 1);
    let before = zone_sizes(&engine, "player-1");
    engine.state.players[1].life = 0;
    engine.check_life_totals();

    assert!(engine.state.outcome.is_some());
    assert_eq!(zone_sizes(&engine, "player-1"), before);
    assert_eq!(zone_sizes(&engine, "player-2"), [0; 5]);
}
