//! A spell of several paragraphs is one ability: what a later one does to "that creature" is done to the target the first chose.

use super::*;

const PUSH: &str = "Fatal Push";

fn net() -> Live {
    let sized = |name: &str, cost: &str| creature(name, "3").with("manaCost", cost);
    let deck = Cards::read(include_str!("../fixtures/one_spell_ir.json"))
        .with(basic("Swamp"))
        .with(sized("Bear", "{1}{G}"))
        .with(sized("Ogre", "{3}{G}"))
        .with(sized("Wurm", "{4}{G}"))
        .four_of_all();
    built(&deck, &deck)
}

#[test]
fn only_a_creature_is_pushed() {
    let net = net();
    let aims: Vec<String> = net
        .transitions
        .values()
        .filter(|t| t.is("cast") && t.card == Some(PUSH.into()))
        .map(|t| t.told("target").py_str())
        .collect();
    assert!(aims.iter().any(|name| name == "Ogre"), "{aims:?}");
    for card in ["Swamp", "Cavern of Souls"] {
        assert!(!aims.iter().any(|name| name == card), "{aims:?}");
    }
}

#[test]
fn revolt_reaches_the_dearer_creature() {
    let net = net();
    for (side, foe) in SEATS {
        for (name, left, dies) in [
            ("Bear", 0, true),
            ("Bear", 1, true),
            ("Ogre", 0, false),
            ("Ogre", 1, true),
            ("Wurm", 1, false),
        ] {
            let marking = put!(with_mana(initial(&net, side, "main1"), side); "hand:{side}" => 1, "hand:{side}:{PUSH}" => 1,
                "bf:{foe}:{name}" => 1, "creatures:{foe}" => 1, "perms:{foe}" => 1, "leftThisTurn:{side}" => left);
            let gone = moves(&net, &marking, "cast", side, PUSH)
                .iter()
                .map(|t| resolved(&net, &go(&net, &marking, t)))
                .filter(|after| after.at(sym!("bf:{foe}:{name}")) == 0.0)
                .map(|after| after.at(sym!("gy:{foe}:{name}")))
                .collect::<Vec<_>>();
            assert_eq!(!gone.is_empty(), dies, "{side} {name} {left}");
            assert!(gone.iter().all(|n| *n == 1.0), "{gone:?}");
        }
    }
}

#[test]
fn the_type_chosen_is_read_on_the_permanent() {
    const CAVERN: &str = "Cavern of Souls";
    let net = net();
    let cards = Cards::read(include_str!("../fixtures/one_spell_ir.json"));
    let printed = cards.get(CAVERN);
    let mut rules = printed.get("rules").items().to_vec();
    rules.push(
        ir!({"kind": "storedDecisionValue", "decisionId": "chosenCreatureType", "value": "Bear"}),
    );
    for (definition, kind) in [
        (printed.with("rules", Ir::list(rules)), "Bear"),
        (printed.clone(), "any"),
    ] {
        let land =
            ir!({"instanceId": "c", "controller": "p1", "owner": "p1", "definition": definition});
        let mine = player("p1").with("battlefield", Ir::list([land]));
        let there = ir!({"turnNumber": 3_i64, "activePlayer": 0_i64, "step": "precombatMain", "stack": nothing(),
                         "players": Ir::list([mine, player("p2")])});
        let marking = seen(&net, "p1", there);
        for other in ["Bear", "any"] {
            let found = marking.at(sym!("typed:me:{CAVERN}:{other}"));
            assert_eq!(
                found,
                if other == kind { 1.0 } else { 0.0 },
                "{kind} {other}"
            );
        }
    }
}

#[test]
fn a_cavern_that_enters_may_still_choose() {
    let net = net();
    let plays = net.transitions.values();
    let plays: Vec<_> = plays
        .filter(|t| t.is("land") && t.card == Some("Cavern of Souls".into()))
        .collect();
    assert!(!plays.is_empty());
    for t in plays {
        let chosen = t
            .outputs
            .iter()
            .filter(|(p, _)| p.ends_with("Cavern of Souls:any"));
        assert_eq!(chosen.count(), 1, "{}", t.id);
    }
}

/// A Cavern gives a colour for creatures only, and one colourless mana is free of any condition: the two pay a creature,
/// never the {B} of another spell.
#[test]
fn mana_for_creatures_does_not_pay_the_colour_of_another_spell() {
    const CAVERN: &str = "Cavern of Souls";
    let net = net();
    for (side, foe) in SEATS {
        let open = put!(initial(&net, side, "main1"); "bf:{side}:{CAVERN}" => 1, "typed:{side}:{CAVERN}:any" => 1,
            "perms:{side}" => 1, "lands:{side}" => 1, "hand:{side}" => 2, "hand:{side}:{PUSH}" => 1, "hand:{side}:Bear" => 1,
            "bf:{foe}:Bear" => 1, "creatures:{foe}" => 1, "perms:{foe}" => 1);
        // the Cavern tapped for this colour, one colourless mana beside it
        let tapped_for = |color: &str| {
            let taps = moves(&net, &open, "mana", side, CAVERN);
            let made = |t: &&Arc<Transition>| gives(t, sym!("mana:{side}:{color}"));
            let after = go(&net, &open, taps.iter().find(made).expect("a Cavern"));
            put!(after; "mana:{side}" => 2)
        };
        let black = tapped_for("B");
        assert_eq!(black.at(sym!("mana:{side}:B")), 1.0, "{side}");
        assert!(moves(&net, &black, "cast", side, PUSH).is_empty(), "{side}");
        // a black mana with no condition pays it, beside the Cavern's
        let free = put!(black; "mana:{side}" => 2, "mana:{side}:B" => 2);
        assert!(!moves(&net, &free, "cast", side, PUSH).is_empty(), "{side}");
        // the Bear is paid with both, and nothing is kept apart any more
        let green = tapped_for("G");
        let bear = moves(&net, &green, "cast", side, "Bear");
        assert!(!bear.is_empty(), "{side}");
        let after = go(&net, &green, &bear[0]);
        let kept = after.iter().filter(|(p, _)| p.starts_with("only:"));
        assert_eq!(kept.map(|(_, n)| n).sum::<f64>(), 0.0, "{side}");
    }
}
