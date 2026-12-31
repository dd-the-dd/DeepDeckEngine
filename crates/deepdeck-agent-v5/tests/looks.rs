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
    assert_eq!(1, 2, "broken on purpose");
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

/// "Look at the top three cards, put them back in any order. You may shuffle. Draw a card."
fn ponder(looked: Vec<Ir>) -> Decision {
    let may = ir!({"kind": "optionalEffects", "effects": Ir::list([
        ir!({"kind": "shuffleZone", "zone": ir!({"kind": "library"})})])});
    let draw = ir!({"kind": "drawCards", "count": ir!({"kind": "integer", "value": 1_i64}),
                    "player": ir!({"kind": "controllerOf"})});
    let rules = [may, draw].map(|e| ir!({"kind": "spellAbility", "effects": Ir::list([e])}));
    let source = card(
        "s",
        mountain()
            .with("name", "Look")
            .with("rules", Ir::list(rules)),
        "p1",
    );
    let decision_id = "chooseOption:stack:7:41";
    let options = ["Keep the current order", "Shuffle the library"];
    let options: Vec<Ir> = options
        .into_iter()
        .map(|said| {
            let told = Ir::map([(decision_id, Ir::list([said]))]);
            ir!({"id": said, "kind": "chooseResolution", "label": said, "decisions": told})
        })
        .collect();
    let choice = ir!({"kind": "optionSelection", "decisionId": decision_id});
    let there = asks(looked, choice);
    let raw = there
        .raw()
        .with("options", Ir::list(options))
        .with("sourceCard", source);
    let id = "resolution:stack:7:chooseOption:stack:7:41".into();
    Decision::new(id, "p1".into(), raw, there.game.raw.clone(), None)
}

#[test]
fn a_bad_top_is_shuffled_away_and_a_good_one_is_kept() {
    let agent = agent(&[titan(), bear(), mountain()], Rc::default());
    let three = |name: &str, definition: Ir| -> Vec<Ir> {
        let ids = ["1", "2", "3"].map(|n| format!("{name}{n}"));
        ids.iter()
            .map(|id| card(id, definition.clone(), "p1"))
            .collect()
    };
    for (looked, expected) in [
        (three("t", titan()), "Shuffle the library"),
        (three("b", bear()), "Keep the current order"),
    ] {
        let answer = agent.make_decision(&ponder(looked));
        let errors = agent.value_errors.borrow().clone();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(
            answer.get("actionId").py_str(),
            expected,
            "{:?}",
            agent.explanation.borrow()
        );
    }
    assert_eq!(counted(&agent, "look.weighed"), 2);
}
