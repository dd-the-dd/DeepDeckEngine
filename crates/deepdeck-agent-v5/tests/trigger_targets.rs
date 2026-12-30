//! What a trigger of mine aims at: the targets worth the most, and a stated rule for a trigger the net does not read.

use crate::whole::{agent, asked, card, chosen, counted, creature, mountain, position};
use deepdeck_agent_v5::agent::decision::Decision;
use deepdeck_net::{Ir, ir};
use std::rc::Rc;

fn apparition() -> Ir {
    let held = Ir::parse(include_str!(
        "../../deepdeck-net/tests/fixtures/enter_target_ir.json"
    ))
    .expect("a fixture is JSON");
    let card = held.get("cards").get("Skyclave Apparition").clone();
    assert!(card.is_map());
    card.with("id", "Skyclave Apparition")
}

/// The same card, with an ability nothing reads.
fn unheard(effect: &str) -> Ir {
    let card = apparition();
    let rule = card.get("rules").items()[0].with(
        "effects",
        Ir::list([ir!({"kind": effect, "permanent": ir!({"kind": "chosenTarget", "id": "targetPermanent"})})]),
    );
    card.with("rules", Ir::list([rule]))
}

/// The trigger of `source`, on the stack, asks for its target among `theirs` (or for none).
fn aims(source: Ir, theirs: &[(&str, Ir)]) -> Decision {
    let source = card("s", source, "p1");
    let there = theirs
        .iter()
        .map(|(id, def)| card(id, def.clone(), "p2"))
        .collect();
    let mine = vec![source.clone(), card("l", mountain(), "p1")];
    let rule = source.get("definition").get("rules").items()[0].clone();
    let item = ir!({"id": "stack:7", "abilityKind": "triggeredAbility", "abilityRule": rule, "card": source.clone(),
                    "controller": "p1", "targets": Ir::empty(), "decisions": Ir::empty()});
    let seen =
        position("precombatMain", 20, vec![], mine, there, &[]).with("stack", Ir::list([item]));
    let option = |id: &str, targets: Ir| {
        ir!({"id": id, "kind": "chooseResolution", "label": "Choose targets", "cardInstanceId": "s", "decisions": Ir::empty(),
             "targets": targets})
    };
    let mut options = vec![option("none", Ir::empty())];
    options.extend(theirs.iter().map(|(id, _)| {
        option(
            id,
            ir!({"targetPermanent": ir!({"permanent": ir!({"instanceId": *id})})}),
        )
    }));
    let raw = asked("resolutionChoice", options, seen.clone())
        .raw()
        .with("sourceCard", source);
    Decision::new(
        "triggerTargets:stack:7".into(),
        "p1".into(),
        raw,
        seen,
        None,
    )
}

#[test]
fn it_takes_the_creature_worth_the_most() {
    let deck = [
        apparition(),
        creature("Elf", "1"),
        creature("Wurm", "5"),
        mountain(),
    ];
    for order in [["Elf", "Wurm"], ["Wurm", "Elf"]] {
        let theirs =
            order.map(|name| (name, creature(name, if name == "Elf" { "1" } else { "5" })));
        let agent = agent(&deck, Rc::default());
        let took = chosen(&agent, &aims(apparition(), &theirs));
        assert_eq!(took, "Wurm", "{:?}", agent.explanation.borrow());
        assert_eq!(counted(&agent, "triggerTargets.weighed"), 1);
        assert_eq!(
            counted(&agent, "triggerTargets.unread.Skyclave Apparition"),
            0
        );
        let errors = agent.value_errors.borrow().clone();
        assert!(errors.is_empty(), "{errors:?}");
    }
}

#[test]
fn what_is_not_read_is_counted_and_goes_to_the_side_it_is_meant_for() {
    let source = unheard("destroyInSomeNewWay");
    let deck = [source.clone(), creature("Elf", "1"), mountain()];
    let agent = agent(&deck, Rc::default());
    let asks = aims(source, &[("e", creature("Elf", "1"))]);
    assert_eq!(chosen(&agent, &asks), "e");
    assert_eq!(
        counted(&agent, "triggerTargets.unread.Skyclave Apparition"),
        1
    );
}
