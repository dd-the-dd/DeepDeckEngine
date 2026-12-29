use super::*;

const SPELLS: [&str; 6] = [
    "Lotus Petal",
    "Ornithopter",
    "Dark Ritual",
    "Sol Ring",
    "Frogmite",
    "Gitaxian Probe",
];
const LAVINIA: &str = "Lavinia, Azorius Renegade";
const BOROMIR: &str = "Boromir, Warden of the Tower";
const BAUBLE: &str = "Vexing Bauble";
const MIRROR: &str = "Void Mirror";
const LOCKS: [&str; 4] = [LAVINIA, BOROMIR, BAUBLE, MIRROR];

fn cards() -> Cards {
    Cards::read(include_str!("../fixtures/free_spells_ir.json"))
}

fn net(lock: &str) -> Live {
    let deck = cards().four(&[&[lock][..], &SPELLS[..]].concat());
    built(&deck, &deck)
}

/// The position of `side` with one card in hand and this mana ("CR": one colourless, one red).
fn hand(net: &Live, side: &str, name: &str, mana: &str) -> Marking {
    let mut marking = put!(initial(net, side, "main1"); "hand:{side}:{name}" => 1, "hand:{side}" => 1, "mana:{side}" => 0,
        "lands:{side}" => 9, "artifacts:{side}" => 0);
    for c in mana.chars() {
        marking.add(sym!("mana:{side}"), 1.0);
        marking.add(sym!("mana:{side}:{c}"), 1.0);
    }
    marking
}

fn casts(net: &Live, marking: Marking, side: &str, name: &str) -> Vec<Arc<Transition>> {
    moves(net, &net.settle(&marking), "cast", side, name)
}

#[test]
fn a_free_spell_is_lost_while_it_is_there() {
    for lock in LOCKS {
        let net = net(lock);
        for (side, foe) in SEATS {
            for name in ["Lotus Petal", "Ornithopter"] {
                assert!(!casts(&net, hand(&net, side, name, ""), side, name).is_empty());
                let ready = put!(hand(&net, side, name, "GGGGG"); "bf:{foe}:{lock}" => 1, "perms:{foe}" => 1);
                assert!(casts(&net, ready, side, name).is_empty(), "{lock} {name}");
                let tapped = put!(hand(&net, side, name, ""); "tapped:{foe}:{lock}" => 1, "perms:{foe}" => 1);
                assert!(casts(&net, tapped, side, name).is_empty(), "{lock} {name}");
            }
            let paid = put!(hand(&net, side, "Dark Ritual", "B"); "bf:{foe}:{lock}" => 1, "perms:{foe}" => 1);
            assert!(!casts(&net, paid, side, "Dark Ritual").is_empty());
            // whose spells it names
            let own = put!(hand(&net, side, "Lotus Petal", ""); "bf:{side}:{lock}" => 1, "perms:{side}" => 1);
            assert_eq!(
                !casts(&net, own, side, "Lotus Petal").is_empty(),
                lock == LAVINIA || lock == BOROMIR,
                "{lock}"
            );
        }
    }
}

#[test]
fn paid_with_life_is_no_mana() {
    let (net, name) = (net(BAUBLE), "Gitaxian Probe");
    for (side, foe) in SEATS {
        let under = |mana: &str| put!(hand(&net, side, name, mana); "bf:{foe}:{BAUBLE}" => 1, "perms:{foe}" => 1);
        let (free, held) = (
            casts(&net, hand(&net, side, name, "U"), side, name).len(),
            casts(&net, under("U"), side, name).len(),
        );
        assert!(free > held && held > 0);
        assert!(casts(&net, under(""), side, name).is_empty());
    }
}

#[test]
fn a_cost_reduced_to_nothing() {
    let (net, name) = (net(LAVINIA), "Frogmite");
    for (side, foe) in SEATS {
        for (artifacts, may) in [(0, true), (2, true), (4, false)] {
            let there = || put!(hand(&net, side, name, "GGGGG"); "artifacts:{side}" => artifacts);
            assert!(!casts(&net, there(), side, name).is_empty());
            let under = put!(there(); "bf:{foe}:{LAVINIA}" => 1, "perms:{foe}" => 1);
            assert_eq!(
                !casts(&net, under, side, name).is_empty(),
                may,
                "{artifacts}"
            );
        }
    }
}

#[test]
fn a_generic_cost_needs_a_colour_under_the_mirror() {
    let (net, name) = (net(MIRROR), "Sol Ring");
    for (side, foe) in SEATS {
        let under = |mana: &str| {
            net.settle(
                &put!(hand(&net, side, name, mana); "bf:{foe}:{MIRROR}" => 1, "perms:{foe}" => 1),
            )
        };
        assert!(!casts(&net, hand(&net, side, name, "C"), side, name).is_empty());
        assert!(casts(&net, under("CCC"), side, name).is_empty());
        let marking = under("CR");
        let ways = moves(&net, &marking, "cast", side, name);
        assert!(
            !ways.is_empty()
                && ways
                    .iter()
                    .all(|t| net.fire(&marking, t).at(sym!("mana:{side}:C")) == 1.0)
        );
        assert_eq!(
            casts(&net, hand(&net, side, name, "RG"), side, name).len(),
            1
        ); // one way, without it
    }
}

#[test]
fn what_is_read_is_not_reported() {
    for lock in LOCKS {
        let net = net(lock);
        assert!(
            !net.unclassified
                .contains_key(&Sym::new("edge:targets:stack"))
        );
        assert!(
            !net.unclassified
                .keys()
                .any(|k| k.starts_with("counter:manaSpent:castBy"))
        );
    }
}

#[test]
fn the_other_cost_of_a_counterspell_spends_no_mana() {
    let deck = cards().four(&[BAUBLE, "Force of Will", "Dark Ritual"]);
    let net = built(&deck, &deck);
    for (side, _) in SEATS {
        let (mut free, mut paid) = (0, 0);
        for t in net
            .transitions
            .values()
            .filter(|t| t.is("cast") && t.of(side) && of_card(t, "Force of Will"))
        {
            let none_spent = t.generic.is_none() && !t.takes(sym!("mana:{side}"));
            assert_eq!(
                none_spent,
                t.guards.iter().any(|g| g.place.contains(BAUBLE)),
                "{}",
                t.id
            );
            if none_spent { free += 1 } else { paid += 1 }
        }
        assert!(free > 0 && paid > 0); // its card and life, or its mana
    }
}

#[test]
fn a_spell_that_cannot_be_countered_is_still_cast() {
    let (cards, name) = (cards(), "Supreme Verdict");
    let deck = [
        vec![cards.get(BAUBLE).clone(); 4],
        vec![cards.get(name).with("manaCost", "{0}"); 4],
    ]
    .concat();
    let net = built(&deck, &deck);
    for (side, foe) in SEATS {
        let under = put!(hand(&net, side, name, ""); "bf:{foe}:{BAUBLE}" => 1, "perms:{foe}" => 1);
        assert!(!casts(&net, under, side, name).is_empty());
    }
}
