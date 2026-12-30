//! What is discarded as something resolves: all the cards are one choice, of equal cards one.

use crate::whole::{agent, asked, card, counted, creature, mountain, position};
use deepdeck_agent_v5::agent::decision::Decision;
use deepdeck_net::{Ir, ir};
use std::rc::Rc;

#[test]
fn the_card_that_will_never_be_cast_goes() {
    let titan = || creature("Titan", "9").with("manaCost", "{12}{R}{R}");
    let bear = || creature("Bear", "2");
    let deck = [titan(), bear(), mountain()];
    let hand = vec![
        card("b", bear(), "p1"),
        card("c", bear(), "p1"),
        card("t", titan(), "p1"),
    ];
    let mine = vec![card("l", mountain(), "p1"), card("k", mountain(), "p1")];
    let seen = position("precombatMain", 20, hand, mine, vec![], &[]);
    let option = ir!({"id": "cards", "kind": "chooseResolution", "label": "Choose cards"});
    let raw = asked("resolutionChoice", vec![option], seen.clone())
        .raw()
        .with(
            "choice",
            ir!({"kind": "cardSelection", "decisionId": "discardCards:stack:7:40", "minimum": 1_i64, "maximum": 1_i64,
                 "candidateCardInstanceIds": Ir::list(["b", "c", "t"])}),
        );
    let asks = Decision::new("resolution:stack:7:40".into(), "p1".into(), raw, seen, None);
    let agent = agent(&deck, Rc::default());
    let answer = agent.make_decision(&asks);
    let errors = agent.value_errors.borrow().clone();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        answer.get("cardInstanceIds").items(),
        Ir::list(["t"]).items()
    );
    assert_eq!(counted(&agent, "discard.weighed"), 1);
}
