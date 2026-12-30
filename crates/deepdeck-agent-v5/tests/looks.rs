//! Scry: what stays on top is what the next draw needs, and the order asked for after it is the one chosen.

use crate::whole::{agent, asked, card, counted, creature, mountain, position};
use deepdeck_agent_v5::agent::decision::Decision;
use deepdeck_net::{Ir, ir};
use std::rc::Rc;

#[test]
fn a_card_never_cast_goes_to_the_bottom_and_the_order_follows() {
    let titan = || creature("Titan", "9").with("manaCost", "{12}{R}{R}");
    let bear = || creature("Bear", "4");
    let deck = [titan(), bear(), mountain()];
    let mine = vec![card("l", mountain(), "p1"), card("k", mountain(), "p1")];
    let seen = position("precombatMain", 20, vec![], mine, vec![], &[]);
    let looked = [card("t", titan(), "p1"), card("b", bear(), "p1")];
    let seats: Vec<Ir> = seen.get("players").items().to_vec();
    // (the bottom first, as the Engine shows a library; the cards not known have no name)
    let mut library: Vec<Ir> = (0..38)
        .map(|i| ir!({"instanceId": format!("hidden{i}"), "hidden": true}))
        .collect();
    library.extend(looked);
    let me = seats[0].with("library", Ir::list(library));
    let seen = seen.with("players", Ir::list([me, seats[1].clone()]));
    let option = ir!({"id": "cards", "kind": "chooseResolution", "label": "Choose cards"});
    let asks = |choice: Ir| {
        let raw = asked("resolutionChoice", vec![option.clone()], seen.clone())
            .raw()
            .with("choice", choice);
        let id = "resolution:stack:7:40".into();
        Decision::new(id, "p1".into(), raw, seen.clone(), None)
    };
    let agent = agent(&deck, Rc::default());
    let which = asks(
        ir!({"kind": "cardSelection", "decisionId": "scryBottomCards", "minimum": 0_i64, "maximum": 2_i64,
             "candidateCardInstanceIds": Ir::list(["t", "b"])}),
    );
    let answer = agent.make_decision(&which);
    let errors = agent.value_errors.borrow().clone();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(counted(&agent, "look.weighed"), 1);
    assert_eq!(
        answer.get("cardInstanceIds").items(),
        Ir::list(["t"]).items()
    );
    let order = asks(
        ir!({"kind": "cardOrder", "decisionId": "scryTopOrder", "cardInstanceIds": Ir::list(["b"])}),
    );
    let answer = agent.make_decision(&order);
    assert_eq!(
        answer.get("cardInstanceIds").items(),
        Ir::list(["b"]).items()
    );
}
