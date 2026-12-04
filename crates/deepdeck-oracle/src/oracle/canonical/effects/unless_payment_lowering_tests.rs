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
