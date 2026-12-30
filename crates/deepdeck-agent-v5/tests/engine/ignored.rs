//! What the net leaves out of a card is told of that card once the game is over: my deck's, and the other player's cards seen.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_net::{Ir, Sym};
use serde_json::{Value, json};
use std::time::Instant;

/// The net does not read the ability it gives to other cards (`unread::a_rule_given_to_the_graveyard_is_said_of_its_card`).
const BREACH: Printed = (
    "Underworld Breach",
    "Enchantment",
    "{1}{R}",
    "",
    "Each nonland card in your graveyard has escape. The escape cost is equal to the card's mana cost plus exile three other cards from your graveyard. (You may cast cards from your graveyard for their escape cost.)\nAt the beginning of the end step, sacrifice this enchantment.",
);
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");

/// Told at the end of my turn, when the other player has these permanents.
fn told(cards: &Match, theirs: &[&str]) -> Ir {
    let of = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": of(&[MOUNTAIN.0, BEAR.0]), "library": of(&[MOUNTAIN.0; 5])},
        {"playerId": "opponent", "life": 20, "battlefield": of(theirs), "library": of(&[MOUNTAIN.0; 5])},
    ]});
    let agent = cards.agent();
    let mut asked_of_me = 0;
    cards.outcome(&there, |state, request| {
        if request.player_id == "opponent" {
            return nothing(request);
        }
        asked_of_me += 1;
        if asked_of_me == 1 {
            // what the count costs a decision
            let (net, decision) = (cards.net(), asked(state, request));
            let began = Instant::now();
            for _ in 0..1000 {
                let mut held = agent.ignored.borrow_mut();
                held.read(&net, &decision.game.raw, decision.player_id);
            }
            println!("a decision: {} us", began.elapsed().as_micros() / 1000);
            drop(agent.ignored.take());
        }
        answer(&agent, state, request)
    });
    assert!(asked_of_me > 0);
    agent.effects_ignored()
}

fn cards_of(told: &Ir, whose: &str) -> Vec<Sym> {
    told.get(whose).entries().iter().map(|(c, _)| *c).collect()
}

#[test]
fn an_effect_left_out_of_my_deck_is_told_though_its_card_was_never_drawn() {
    let told = told(&Match::new(&[BREACH, BEAR, MOUNTAIN], &[MOUNTAIN]), &[]);
    assert_eq!(cards_of(&told, "mine"), [Sym::new(BREACH.0)]);
    let effects = told.get("mine").get(BREACH.0).items();
    assert!(
        effects.iter().any(|e| *e == "modifier:grantCardRule"),
        "{told:?}"
    );
    assert!(cards_of(&told, "theirs").is_empty());
}

#[test]
fn an_effect_left_out_of_their_deck_is_told_once_its_card_is_seen() {
    let cards = Match::new(&[BEAR, MOUNTAIN], &[BREACH, MOUNTAIN]);
    let hidden = told(&cards, &[]);
    assert!(cards_of(&hidden, "theirs").is_empty(), "{hidden:?}");
    let seen = told(&cards, &[BREACH.0]);
    assert_eq!(cards_of(&seen, "theirs"), [Sym::new(BREACH.0)]);
    assert!(cards_of(&seen, "mine").is_empty(), "{seen:?}");
}

#[test]
fn a_new_game_begins_with_nothing_told() {
    let cards = Match::new(&[BEAR, MOUNTAIN], &[MOUNTAIN]);
    let agent = cards.agent();
    let net = Match::new(&[BREACH], &[]).net();
    let raw = Ir::parse(
        r#"{"players": [{"id": "me", "hand": [{"definition": {"name": "Underworld Breach"}}]}]}"#,
    )
    .expect("plain data");
    agent.ignored.borrow_mut().read(&net, &raw, "me".into());
    assert_eq!(
        cards_of(&agent.effects_ignored(), "mine"),
        [Sym::new(BREACH.0)]
    );
    agent.starts(&raw, "me".into(), &[]);
    assert!(cards_of(&agent.effects_ignored(), "mine").is_empty());
}
