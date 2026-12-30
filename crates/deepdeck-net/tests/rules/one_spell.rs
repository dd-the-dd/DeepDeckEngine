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
