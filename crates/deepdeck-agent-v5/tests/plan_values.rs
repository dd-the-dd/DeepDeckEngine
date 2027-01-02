//! What the two lists say of a position (`PlanValues`): answers held, threats out of reach, and effects it does not read.

use crate::attack_declaration::live;
use deepdeck_agent_v5::agent::value::Switches;
use deepdeck_agent_v5::deck::deck_lines::{DeckLines, Potential};
use deepdeck_agent_v5::deck::plan_values::{ListSheet, PlanValues, Sheet, kept_for};
use deepdeck_agent_v5::outside::Options;
use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Live, Marking, ir, sym};
use std::rc::Rc;

/// One mana, and "deals 3 damage to target creature".
fn burn() -> Ir {
    let text = r#"{"name": "Burn", "typeLine": "Instant", "manaCost": "{R}", "rules": [{
        "kind": "spellAbility", "source": {"kind": "self"},
        "declaration": {"kind": "castingDeclaration", "decisions": [{
            "id": "t", "kind": "chooseTargets", "minimum": 1, "maximum": 1,
            "candidates": {"kind": "permanents", "where": {"kind": "cardTypeContains", "value": "Creature"}}}]},
        "effects": [{"kind": "dealDamage", "amount": {"kind": "integer", "value": 3}, "source": {"kind": "self"},
            "recipient": {"id": "t", "kind": "chosenTarget"}}]}]}"#;
    Ir::parse(text).expect("a card is JSON")
}

/// One mana, and "counter target spell".
fn deny() -> Ir {
    let text = r#"{"name": "Deny", "typeLine": "Instant", "manaCost": "{R}", "rules": [{
        "kind": "spellAbility", "source": {"kind": "self"},
        "declaration": {"kind": "castingDeclaration", "decisions": [{
            "id": "t", "kind": "chooseTargets", "minimum": 1, "maximum": 1, "candidates": {"kind": "spells"}}]},
        "effects": [{"kind": "counterSpell", "spell": {"id": "t", "kind": "chosenTarget"}}]}]}"#;
    Ir::parse(text).expect("a card is JSON")
}

fn land() -> Ir {
    ir!({"name": "Mountain", "typeLine": "Basic Land — Mountain", "manaCost": "", "rules": Ir::list(Vec::<Ir>::new())})
}

fn body(name: &str, size: (&str, &str), rules: Vec<Ir>) -> Ir {
    ir!({"name": name, "typeLine": "Creature — Elf", "manaCost": "{R}", "power": size.0, "toughness": size.1,
        "rules": Ir::list(rules)})
}

/// Four of each card and sixteen lands.
fn deck(cards: &[Ir]) -> Vec<Ir> {
    let mut out = vec![land(); 16];
    for card in cards {
        out.extend(vec![card.clone(); 4]);
    }
    out
}

/// My list is Burn and Deny; theirs is a 1/1, the same 1/1 that also makes mana, a 6/3, a 6/6 and a sorcery with no rules the net knows.
fn readings() -> (Rc<Live>, [Potential; 2]) {
    let mana = r#"{"kind": "manaAbility", "source": {"kind": "self"},
        "costs": [{"kind": "tap", "object": {"kind": "self"}}],
        "effects": [{"kind": "addMana", "mana": "{R}",
            "player": {"kind": "controllerOf", "object": {"kind": "self"}}}]}"#;
    let mana = Ir::parse(mana).expect("a rule is JSON");
    let mine = deck(&[burn(), deny()]);
    let theirs = deck(&[
        body("Small", ("1", "1"), vec![]),
        body("Engine", ("1", "1"), vec![mana]),
        body("Ogre", ("6", "3"), vec![]),
        body("Giant", ("6", "6"), vec![]),
        ir!({"name": "Rite", "typeLine": "Sorcery", "manaCost": "{R}", "rules": Ir::list(Vec::<Ir>::new())}),
    ]);
    let net = live(build_petri_net(
        &mine,
        &theirs,
        false,
        0,
        None,
        &Breath::default(),
    ));
    let list = |cards: &[Ir]| Rc::new(ListSheet::new(cards, Rc::new(DeckLines::none())));
    let sheet = Rc::new(Sheet {
        mine: list(&mine),
        theirs: list(&theirs),
        ms: 0.0,
    });
    let of = || Potential::new(net.clone(), None, "me".into(), 0.5, true, true, true);
    let (off, mut on) = (of(), of());
    on.plan = Some(PlanValues::new(net.clone(), sheet, "me".into(), false));
    (net, [off, on])
}

/// I have a land and, `held`, one Burn; they have three unknown cards and, unless it died of it, `name` in play.
fn at(name: &str, held: bool) -> Marking {
    let mut marking = Marking::new();
    for (side, library) in [("me", 18.0), ("opponent", 28.0)] {
        for (place, n) in [("Alive", 1.0), ("startLife", 20.0), ("lib", library)] {
            marking.set(sym!("{place}:{side}"), n);
        }
    }
    marking.set("bf:me:Mountain".into(), 1.0);
    marking.set("lands:me".into(), 1.0);
    marking.set("hand:opponent".into(), 3.0);
    if held {
        marking.set("hand:me".into(), 1.0);
        marking.set("hand:me:Burn".into(), 1.0);
    }
    let zone = if held { "bf" } else { "gy" };
    marking.set(sym!("{zone}:opponent:{name}"), 1.0);
    marking
}

/// What spending Burn on `name` brings me, of the win.
fn spent(potential: &Potential, name: &str) -> f64 {
    let value = |held| {
        let m = at(name, held);
        potential.share(&m, &m, "me".into()) - potential.share(&m, &m, "opponent".into())
    };
    value(false) - value(true)
}

/// What countering `name` with Deny brings me: it leaves nothing, or `after` is in play.
fn countered(potential: &Potential, name: &str, after: &str) -> f64 {
    let mut root = at("Small", false);
    root.set("hand:me".into(), 1.0);
    root.set("hand:me:Deny".into(), 1.0);
    let mut resolved = root.clone();
    resolved.add(sym!("bf:opponent:{after}"), 1.0);
    if name != after {
        resolved.add(sym!("gy:opponent:{name}"), 1.0);
    }
    let mut stopped = at("Small", false);
    stopped.add(sym!("gy:opponent:{name}"), 1.0);
    stopped.set("gy:me:Deny".into(), 1.0);
    let value = |m: &Marking| {
        potential.share(m, &root, "me".into()) - potential.share(m, &root, "opponent".into())
    };
    value(&stopped) - value(&resolved)
}

#[test]
fn an_answer_is_kept_from_a_weak_creature_but_never_from_an_effect_not_read() {
    let (_, [off, on]) = readings();
    assert!(spent(&off, "Small") > 0.0);
    assert!(spent(&on, "Small") < 0.0, "{}", spent(&on, "Small"));
    assert!(spent(&on, "Engine") >= spent(&off, "Engine") - 1e-12);
    assert!(spent(&on, "Ogre") > 0.0);
    // (the same on the stack: a body is read, what a sorcery does is not)
    let gain = |name, after| countered(&on, name, after) - countered(&off, name, after);
    assert!(gain("Small", "Small") < 0.0);
    assert!(gain("Engine", "Engine") >= -1e-12);
    assert!(gain("Rite", "Small") >= -1e-12);
}

#[test]
fn a_creature_out_of_reach_of_the_answers_to_come_counts_more() {
    let (_, [off, on]) = readings();
    let of = |potential: &Potential, name| {
        let m = at(name, true);
        potential.share(&m, &m, "opponent".into())
    };
    assert!(of(&on, "Giant") > of(&off, "Giant"));
    assert!((of(&on, "Ogre") - of(&off, "Ogre")).abs() < 1e-12);
}

#[test]
fn each_further_answer_is_worth_less_and_none_when_it_comes_too_late() {
    // (by hand: 47 cards unseen, 1 in hand, 4 of them worth 1: the mean over four turns of the chance to see one)
    let kept =
        |others: i64, ready: &[bool]| kept_for(&[(1.0, 4)], 47, 1, &[others], &[0], 40, 0, ready);
    let one = |others, ready: &[bool]| kept(others, ready)[0];
    let all = [true; 4];
    let none_of = |n: i64| (0..n).fold(1.0, |p, i| p * (43 - i) as f64 / (47 - i) as f64);
    let hand = (1..=4).map(|n| 1.0 - none_of(n)).sum::<f64>() / 4.0;
    assert!((one(0, &all) - hand).abs() < 1e-12);
    assert!(one(1, &all) < one(0, &all) && one(2, &all) < one(1, &all));
    assert!(one(0, &[true, false, false, false]) < one(0, &all));
    assert_eq!(one(0, &[false; 4]), 0.0);
    // (the two limits are one with a single size of threat, and apart with two)
    assert!((kept(0, &all)[0] - kept(0, &all)[1]).abs() < 1e-12);
    let [high, low] = kept_for(&[(1.0, 4), (0.5, 20)], 47, 5, &[0, 0], &[0, 0], 40, 0, &all);
    assert!(0.0 < low && low < high);
}

#[test]
fn the_sheet_is_off_unless_it_is_asked_for() {
    let on = Switches::of(&Options::default());
    assert!(!on.plan_values && !on.plan_low);
}
