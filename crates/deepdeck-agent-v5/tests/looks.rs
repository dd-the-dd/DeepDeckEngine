//! Scry: what stays on top is what the next draw needs, and the order asked for after it is the one chosen.

use crate::whole::{agent, asked, card, counted, creature, mountain, position};
use deepdeck_agent_v5::agent::decision::Decision;
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_net::{Ir, ir};
use std::rc::Rc;

fn titan() -> Ir {
    creature("Titan", "9").with("manaCost", "{12}{R}{R}")
}
fn bear() -> Ir {
    creature("Bear", "4")
}

/// Two lands and no hand, these cards seen on top of my library, and a question about them.
fn asks(looked: Vec<Ir>, choice: Ir) -> Decision {
    let mine = vec![card("l", mountain(), "p1"), card("k", mountain(), "p1")];
    let seen = position("precombatMain", 20, vec![], mine, vec![], &[]);
    let seats: Vec<Ir> = seen.get("players").items().to_vec();
    // (the bottom first, as the Engine shows a library; the cards not known have no name)
    let mut library: Vec<Ir> = (0..38)
        .map(|i| ir!({"instanceId": format!("hidden{i}"), "hidden": true}))
        .collect();
    library.extend(looked);
    let me = seats[0].with("library", Ir::list(library));
    let seen = seen.with("players", Ir::list([me, seats[1].clone()]));
    let option = ir!({"id": "cards", "kind": "chooseResolution", "label": "Choose cards"});
    let raw = asked("resolutionChoice", vec![option], seen.clone())
        .raw()
        .with("choice", choice);
    let id = "resolution:stack:7:40".into();
    Decision::new(id, "p1".into(), raw, seen, None)
}

fn scry(ids: &[&str]) -> Ir {
    ir!({"kind": "cardSelection", "decisionId": "scryBottomCards", "minimum": 0_i64, "maximum": ids.len() as i64,
         "candidateCardInstanceIds": Ir::list(ids.iter().copied().collect::<Vec<&str>>())})
}

fn answered(agent: &TreeAgent, asks: &Decision) -> Vec<String> {
    let answer = agent.make_decision(asks);
    let errors = agent.value_errors.borrow().clone();
    assert!(errors.is_empty(), "{errors:?}");
    let ids = answer.get("cardInstanceIds");
    ids.items().iter().map(Ir::py_str).collect()
}

#[test]
fn a_card_never_cast_goes_to_the_bottom() {
    let agent = agent(&[titan(), bear(), mountain()], Rc::default());
    let looked = vec![card("t", titan(), "p1")];
    let away = answered(&agent, &asks(looked, scry(&["t"])));
    assert_eq!(counted(&agent, "look.weighed"), 1);
    assert_eq!(away, ["t"], "{:?}", agent.explanation.borrow());
}

#[test]
fn what_can_be_cast_is_drawn_first_and_the_order_follows() {
    let agent = agent(&[titan(), bear(), mountain()], Rc::default());
    let looked = || vec![card("t", titan(), "p1"), card("b", bear(), "p1")];
    let away = answered(&agent, &asks(looked(), scry(&["t", "b"])));
    let said = agent.explanation.borrow().clone();
    assert!(!away.contains(&"b".to_owned()), "{said:?}");
    let kept: Vec<&str> = ["t", "b"]
        .into_iter()
        .filter(|id| !away.iter().any(|gone| gone == id))
        .collect();
    let order = ir!({"kind": "cardOrder", "decisionId": "scryTopOrder", "cardInstanceIds": Ir::list(kept.clone())});
    let order = answered(&agent, &asks(looked(), order));
    assert_eq!(order.len(), kept.len());
    assert_eq!(order[0], "b", "{said:?}"); // (the first one listed is on top)
}
