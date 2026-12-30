//! Played from real Oracle text: the owner of a permanent entering under
//! another player's control (CR 108.3) and an exhaust ability with a timing
//! restriction of its own (CR 602.5, 702.177a).
use super::lot1c_play_support::*;
use super::*;

const BRAINSTEALER: &str = "Flying\nAt the beginning of your end step, exile the top card of each opponent's library. You may play those cards for as long as they remain exiled. If you cast a spell this way, you may spend mana as though it were mana of any color to cast it.\nWhenever a nonland permanent an opponent owns enters the battlefield under your control, they lose life equal to its mana value.";
const RAISE: &str =
    "Put target creature card from a graveyard onto the battlefield under your control.";
const BITTER_WORK: &str = "Whenever you attack a player with one or more creatures with power 4 or greater, draw a card.\nExhaust \u{2014} {4}: Earthbend 4. Activate only during your turn. (Target land you control becomes a 0/0 creature with haste that's still a land. Put four +1/+1 counters on it. When it dies or is exiled, return it to the battlefield tapped. Activate each exhaust ability only once.)";

#[test]
fn the_owner_of_a_permanent_taken_loses_its_mana_value() {
    for owner in [0, 1] {
        let mut engine = table(3);
        let dragon = compiled(
            "dragon",
            "Creature \u{2014} Dragon Horror",
            "{5}{B}{B}",
            Some(("6", "6")),
            BRAINSTEALER,
        );
        let raise = compiled("raise", "Sorcery", "{1}", None, RAISE);
        let mut dead = test_definition("dead", "Creature \u{2014} Bear");
        dead.mana_cost = "{2}{G}".to_string();
        engine.state.players[0].battlefield = vec![card_of(dragon, 0)];
        engine.state.players[0].hand = vec![card_of(raise, 0)];
        engine.state.players[owner].graveyard = vec![card_of(dead, owner)];
        let before = [engine.state.players[0].life, engine.state.players[1].life];
        play(&mut engine, 0, "raise", is_cast);
        assert!(ids(&engine.state.players[0].battlefield).contains(&"dead"));
        let lost = if owner == 1 { 3 } else { 0 };
        assert_eq!(engine.state.players[1].life, before[1] - lost);
        assert_eq!(engine.state.players[0].life, before[0]);
    }
}

#[test]
fn the_exhaust_ability_is_activated_once_during_its_controllers_turn() {
    let mut engine = table(8);
    let work = compiled("work", "Enchantment", "{1}{R}{G}", None, BITTER_WORK);
    engine.state.players[0].battlefield = vec![card_of(work, 0)];
    engine.state.players[0]
        .battlefield
        .extend(vanilla("field", "Land", 0, 1));
    engine.state.active_player = 1;
    engine.state.priority_player = Some(0);
    admit(&mut engine);
    assert!(!offers(&engine, 0, "work").iter().any(is_activation));
    engine.state.active_player = 0;
    play(&mut engine, 0, "work", is_activation);
    let field = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "field-0")
        .expect("the land stays");
    assert_eq!(field.counters.get("+1/+1"), Some(&4));
    engine.state.priority_player = Some(0);
    assert!(!offers(&engine, 0, "work").iter().any(is_activation));
}
