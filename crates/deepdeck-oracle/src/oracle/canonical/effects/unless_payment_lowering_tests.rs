use super::*;
use crate::oracle::syntax::recognize_entities;

/// `they` / `that player` after one guarded action name the one player
/// every lowered guarded step acts on (CR 118.12). Steps that name two
/// different players, or the controller, leave the payer unnamed: the
/// frame refuses instead of choosing one of them.
#[test]
fn the_acting_payer_is_the_one_player_every_guarded_step_names() {
    let tokens = recognize_entities("they");
    let mut cursor = OracleTokenCursor::new("acting-unless-payer-test", &tokens);
    let event_player = json!({"kind": "triggeringPlayer"});
    let target_player = json!({"kind": "chosenTarget", "id": "targetPlayer"});
    let lose = |player: &Value| json!({"kind": "loseLife", "player": player, "amount": integer(2)});
    let damage =
        |player: &Value| json!({"kind": "dealDamage", "recipient": player, "amount": integer(2)});
    let payer = acting_unless_payer(&mut cursor, &[lose(&event_player), damage(&event_player)]);
    assert_eq!(payer.ok(), Some(event_player.clone()));
    // Two guarded players: neither is the payer `they` names.
    for guarded in [
        [lose(&event_player), damage(&target_player)],
        [damage(&target_player), lose(&event_player)],
        [lose(&event_player), lose(&controller())],
    ] {
        assert!(
            acting_unless_payer(&mut cursor, &guarded).is_err(),
            "{guarded:?}"
        );
    }
    // The controller alone is never the acting payer.
    assert!(acting_unless_payer(&mut cursor, &[lose(&controller())]).is_err());
}

/// The `unless` payment of an outcome (`If they do`) is the one the unless
/// frame built, named by its typed decision-id marker: every id the frame
/// builds carries it, and an identically shaped `tryPayCost` from any other
/// producer (an ordinary payment decision) does not.
#[test]
fn only_payments_the_unless_frame_built_carry_the_unless_marker() {
    let player = json!({"kind": "triggeringPlayer"});
    let cost = json!({"kind": "payMana", "manaCost": "{2}"});
    let steps = unless_payment_steps(
        3,
        &player,
        vec![cost.clone(), cost.clone()],
        vec![json!({"kind": "loseLife", "player": player, "amount": integer(2)})],
    );
    let first = steps[0]["id"].as_str().unwrap();
    assert!(is_unless_payment_decision(first), "{first}");
    let alternative = steps[1]["then"][0]["id"].as_str().unwrap();
    assert!(is_unless_payment_decision(alternative), "{alternative}");
    for foreign in ["resolutionPayment0", "payment0", "unlessPayment", "unless"] {
        assert!(!is_unless_payment_decision(foreign), "{foreign}");
    }
}
