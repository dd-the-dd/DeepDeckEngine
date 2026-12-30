//! "You may ...": no and each way to do it are valued, and what is asked meanwhile has the answers of the best way.

use crate::whole::{agent, asked, card, chosen, counted, creature, mountain, none, position};
use deepdeck_agent_v5::agent::decision::Decision;
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_net::{Ir, Sym, ir};
use std::rc::Rc;

fn known(name: &str) -> Ir {
    let held = Ir::parse(include_str!(
        "../../deepdeck-net/tests/fixtures/optional_actions_ir.json"
    ))
    .expect("a fixture is JSON");
    let card = held.get("cards").get(name).clone();
    assert!(card.is_map(), "no card {name}");
    card.with("id", name)
}

fn question(id: &str, options: Vec<Ir>, more: Ir, source: Ir, observation: Ir) -> Decision {
    let raw = asked("resolutionChoice", options, observation.clone())
        .raw()
        .with("id", id)
        .with("sourceCard", source)
        .with("choice", more);
    Decision::new(id.into(), "p1".into(), raw, observation, None)
}

/// "You may": the Engine's two answers.
fn may(source: &Ir, observation: Ir) -> Decision {
    let option = |id: &str, yes: bool| {
        ir!({"id": id, "kind": "chooseResolution", "label": id, "cardInstanceId": source.get("instanceId").clone(),
             "decisions": ir!({"performOptionalAction": yes})})
    };
    question(
        "optionalAction:stack:7:99",
        vec![option("no", false), option("yes", true)],
        Ir::Null,
        source.clone(),
        observation,
    )
}

/// The combat trigger of this card that asks (`stack:7`), as an agent saw it on the stack: with the damage it told, or not.
fn seen_waiting(agent: &TreeAgent, source: &Ir, observation: &Ir, damage: Option<i64>) {
    let rules = source.get("definition").get("rules").items();
    let rule = rules
        .iter()
        .find(|rule| rule.get("event").kind() == "combatDamageToPlayer");
    let told = ir!({"triggeringPlayerId": "p2"});
    let told = damage.map_or(told.clone(), |n| told.with("damageAmount", n));
    let item = ir!({"id": "stack:7", "abilityKind": "triggeredAbility", "abilityRule": rule.expect("it has one").clone(),
                    "card": source.clone(), "controller": "p1", "targets": Ir::empty(), "decisions": told});
    let there = observation.with("stack", Ir::list([item]));
    agent.remember_stack(&asked("priority", vec![], there));
}

/// The observation with my library of `size` cards, and what is known beside.
fn with_library(observation: &Ir, size: i64, power: Option<(&str, i64)>) -> Ir {
    let seats: Vec<Ir> = observation
        .get("players")
        .items()
        .iter()
        .enumerate()
        .map(|(at, seat)| {
            if at == 0 {
                seat.with("libraryCount", size)
            } else {
                seat.clone()
            }
        })
        .collect();
    let out = observation.with("players", Ir::list(seats));
    match power {
        Some((id, n)) => out.with(
            "calculatedStats",
            Ir::empty().with(id, ir!({"currentPower": n, "currentToughness": n + 1})),
        ),
        None => out,
    }
}

fn unread(agent: &TreeAgent) -> Vec<String> {
    agent
        .value_counters
        .borrow()
        .keys()
        .filter(|k| k.starts_with("optional.unread"))
        .map(Sym::to_string)
        .collect()
}

fn cards_chosen(agent: &TreeAgent, decision: &Decision) -> Vec<String> {
    agent
        .make_decision(decision)
        .get("cardInstanceIds")
        .items()
        .iter()
        .map(Ir::py_str)
        .collect()
}

fn lands(n: usize) -> Vec<Ir> {
    (0..n)
        .map(|i| card(&format!("l{i}"), mountain(), "p1"))
        .collect()
}

#[test]
fn barrowgoyf_mills_when_the_library_allows_it() {
    let goyf = card("g", known("Barrowgoyf"), "p1");
    let deck = [
        known("Barrowgoyf"),
        creature("Bear", "2"),
        creature("Wurm", "5"),
        mountain(),
    ];
    let at = |size: i64| {
        let mut mine = lands(4);
        mine.push(goyf.clone());
        let seen = position("combatDamage", 20, vec![], mine, vec![], &["g"]);
        may(&goyf, with_library(&seen, size, Some(("g", 4))))
    };
    let one = agent(&deck, Rc::default());
    seen_waiting(&one, &goyf, &at(40).game.raw, Some(4));
    assert_eq!(chosen(&one, &at(40)), "yes");
    assert_eq!(counted(&one, "optional.weighed"), 1);
    // the whole library would go, and the next draw loses
    let two = agent(&deck, Rc::default());
    seen_waiting(&two, &goyf, &at(4).game.raw, Some(4));
    assert_eq!(chosen(&two, &at(4)), "no");
    assert_eq!(counted(&two, "optional.weighed"), 1);
    assert!(unread(&one).is_empty() && unread(&two).is_empty());
    // the damage is not told: its power is not taken for it
    let three = agent(&deck, Rc::default());
    seen_waiting(&three, &goyf, &at(4).game.raw, None);
    chosen(&three, &at(4));
    assert_eq!(counted(&three, "optional.weighed"), 0);
    assert_eq!(unread(&three), ["optional.unread.Barrowgoyf"]);
    assert_eq!(counted(&three, "stack.triggerAmountUnread.Barrowgoyf"), 1);
}

#[test]
fn barrowgoyf_takes_the_best_creature_milled() {
    let goyf = card("g", known("Barrowgoyf"), "p1");
    let deck = [
        known("Barrowgoyf"),
        creature("Elf", "1"),
        creature("Wurm", "5"),
        mountain(),
    ];
    let mut mine = lands(4);
    mine.push(goyf.clone());
    let seen = position("combatDamage", 20, vec![], mine, vec![], &["g"]);
    let ask = |milled: Vec<Ir>| {
        let ids: Vec<Ir> = milled.iter().map(|c| c.get("instanceId").clone()).collect();
        let seats = seen.get("players").items();
        let seats = vec![
            seats[0].with("graveyard", Ir::list(milled)),
            seats[1].clone(),
        ];
        let choice = ir!({"kind": "cardSelection", "decisionId": "milledCardForHand", "minimum": 0_i64, "maximum": 1_i64,
                          "candidateCardInstanceIds": Ir::list(ids)});
        question(
            "resolution:stack:7:milledCardForHand",
            vec![],
            choice,
            goyf.clone(),
            seen.with("players", Ir::list(seats)),
        )
    };
    let both = vec![
        card("e", creature("Elf", "1"), "p1"),
        card("w", creature("Wurm", "5"), "p1"),
    ];
    let agent = agent(&deck, Rc::default());
    assert_eq!(cards_chosen(&agent, &ask(both.clone())), ["w"]);
    // alone, it is taken all the same
    assert_eq!(cards_chosen(&agent, &ask(both[1..].to_vec())), ["w"]);
}

#[test]
fn necrodominance_pays_what_it_can_afford() {
    let necro = card("n", known("Necrodominance"), "p1");
    let deck = [known("Necrodominance"), creature("Bear", "2"), mountain()];
    let at = |life: i64| {
        let mut mine = lands(4);
        mine.push(necro.clone());
        let theirs = vec![card("b", creature("Bear", "2"), "p2")];
        let seen = position("endStep", 20, vec![], mine, theirs, &[]);
        let seats = seen.get("players").items();
        let seats = vec![seats[0].with("life", life), seats[1].clone()];
        seen.with("players", Ir::list(seats))
    };
    let one = agent(&deck, Rc::default());
    assert_eq!(chosen(&one, &may(&necro, at(20))), "yes");
    let number = |life: i64| {
        let choice = ir!({"kind": "numberSelection", "decisionId": "effect0:chosenNumber", "minimum": 0_i64, "maximum": life});
        question(
            "resolution:stack:7:effect0:chosenNumber",
            vec![ir!({"id": "number", "kind": "chooseResolution", "label": "A number"})],
            choice,
            necro.clone(),
            at(life),
        )
    };
    let paid = one
        .make_decision(&number(20))
        .get("numberValue")
        .num()
        .expect("a number");
    assert!((1.0..20.0).contains(&paid), "{paid}");
    assert_eq!(counted(&one, "optional.followed"), 1);
    // the last life is not paid
    let two = agent(&deck, Rc::default());
    assert_eq!(chosen(&two, &may(&necro, at(1))), "no");
    assert!(unread(&one).is_empty() && unread(&two).is_empty());
}

#[test]
fn fable_discards_what_it_weighed() {
    let fable = card(
        "f",
        known("Fable of the Mirror-Breaker // Reflection of Kiki-Jiki"),
        "p1",
    );
    let deck = [
        known("Fable of the Mirror-Breaker // Reflection of Kiki-Jiki"),
        creature("Wurm", "5"),
        mountain(),
    ];
    let mut mine = lands(6);
    mine.push(fable.clone());
    let hand = vec![
        card("m1", mountain(), "p1"),
        card("m2", mountain(), "p1"),
        card("m3", mountain(), "p1"),
    ];
    let seen = position("precombatMain", 20, hand, mine, vec![], &[]);
    let agent = agent(&deck, Rc::default());
    assert_eq!(chosen(&agent, &may(&fable, seen.clone())), "yes");
    let choice = ir!({"kind": "cardSelection", "decisionId": "effect0:discardSelection", "minimum": 0_i64, "maximum": 2_i64,
                      "candidateCardInstanceIds": Ir::list(["m1", "m2", "m3"])});
    let asked = question(
        "resolution:stack:7:effect0:discardSelection",
        vec![],
        choice,
        fable,
        seen,
    );
    let thrown = cards_chosen(&agent, &asked);
    assert!(!thrown.is_empty() && thrown.iter().all(|id| id.starts_with('m')));
    assert_eq!(counted(&agent, "optional.followed"), 1);
    assert!(unread(&agent).is_empty());
}

#[test]
fn counterbalance_looks_at_the_top_card() {
    let balance = card("c", known("Counterbalance"), "p1");
    let deck = [known("Counterbalance"), creature("Bear", "2"), mountain()];
    let mut mine = lands(2);
    mine.push(balance.clone());
    let wurm = |id: &str| card(id, creature("Wurm", "5"), "p2");
    let spell =
        ir!({"id": "stack:6", "controller": "p2", "card": wurm("w2"), "targets": Ir::empty()});
    let seen = position("precombatMain", 20, vec![], mine, vec![wurm("w1")], &[])
        .with("activePlayer", 1_i64)
        .with("stack", Ir::list([spell]));
    let agent = agent(&deck, Rc::default());
    assert_eq!(chosen(&agent, &may(&balance, seen)), "yes");
    assert_eq!(counted(&agent, "optional.weighed"), 1);
    assert!(unread(&agent).is_empty());
}

#[test]
fn isochron_scepter_copies_its_card() {
    let scepter = card("s", known("Isochron Scepter"), "p1").with("tapped", true);
    let deck = [known("Isochron Scepter"), known("Brainstorm"), mountain()];
    let mut mine = lands(2);
    mine.push(scepter.clone());
    let seen = position("precombatMain", 20, vec![], mine, vec![], &[]);
    let agent = agent(&deck, Rc::default());
    assert_eq!(chosen(&agent, &may(&scepter, seen)), "yes");
}

#[test]
fn what_is_not_read_is_counted_and_never_costs() {
    let odd = |action: &str| {
        let rule = ir!({"kind": "triggeredAbility", "event": ir!({"kind": "noSuchEvent"}),
            "effects": Ir::list([ir!({"kind": "optionalAction", "action": ir!({"kind": action}), "onPerformed": none(),
                                      "onDeclined": Ir::list([ir!({"kind": "noSuchEffect"})])})])});
        creature("Oddity", "1").with("rules", Ir::list([rule]))
    };
    for (action, answer) in [("sacrificePermanent", "no"), ("lookAround", "yes")] {
        let source = card("o", odd(action), "p1");
        let agent = agent(&[odd(action), mountain()], Rc::default());
        let seen = position(
            "precombatMain",
            20,
            vec![],
            vec![source.clone()],
            vec![],
            &[],
        );
        assert_eq!(chosen(&agent, &may(&source, seen)), answer);
        assert_eq!(unread(&agent), ["optional.unread.Oddity"]);
    }
}
