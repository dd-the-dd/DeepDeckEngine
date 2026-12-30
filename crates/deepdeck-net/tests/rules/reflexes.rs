//! A sacrifice made as an ability resolves, then the trigger it makes (Minsc & Boo): two moves reach what the pairs of
//! choices reach in one, and nothing stays owed.

use super::*;
use deepdeck_net::build::builder::{build_net_together, build_short_net};
use std::collections::BTreeSet;

const MINSC: &str = "Minsc & Boo, Timeless Heroes";

fn short(mine: &[Ir], theirs: &[Ir]) -> Live {
    let breath = Breath::default();
    Live::new(Arc::new(build_short_net(
        mine, theirs, false, 0, None, &breath,
    )))
}

/// What a marking holds, but what the two moves keep for themselves.
fn held(marking: &Marking) -> String {
    let mut places: Vec<String> = marking
        .iter()
        .filter(|(p, n)| {
            *n != 0.0
                && !p.starts_with("owed:")
                && !p.starts_with("gave:")
                && !p.starts_with("fired:")
        })
        .map(|(p, n)| format!("{p}={n}"))
        .collect();
    places.sort();
    places.join(" ")
}

fn owed(marking: &Marking) -> bool {
    marking.iter().any(|(p, n)| {
        n != 0.0 && p.starts_with("owed:") && (p.contains(":reflex:") || p.contains(":enters:"))
    })
}

/// "Only as a sorcery" is one guard of each move of the ability, however many targets it has.
#[test]
fn a_condition_guards_each_activation_once() {
    let cards = Cards::read(include_str!("../fixtures/protections_ir.json"));
    let bears = ["Bear", "Elk", "Ogre"].map(|name| creature(name, "2"));
    let mine = [vec![cards.get(MINSC).clone(); 4], vec![bears; 4].concat()].concat();
    let net = build_net_together(&mine, &mine);
    let window = |t: &Transition| {
        let guards = t.guards.iter();
        guards.filter(|g| g.place == *"window:sorcery:me").count()
    };
    let moves = net.transitions.values();
    let moves =
        moves.filter(|t| t.is("activate") && t.of("me") && t.card.is_some_and(|c| *c == *MINSC));
    let counts: Vec<(Sym, usize)> = moves.map(|t| (t.id, window(t))).collect();
    assert!(counts.len() > 9, "{counts:?}");
    assert!(counts.iter().all(|(_, n)| *n == 1), "{counts:?}");
}

#[test]
fn a_sacrifice_then_its_trigger_reach_what_the_pairs_of_choices_do() {
    let cards = Cards::read(include_str!("../fixtures/protections_ir.json"));
    let mine = [
        vec![cards.get(MINSC).clone(); 4],
        vec![creature("Bear", "2"); 4],
        vec![creature("Elk", "3"); 4],
        vec![creature("Wall", "0").with("toughness", "4"); 4],
    ]
    .concat();
    let ogres = vec![creature("Ogre", "4"); 4];
    let mine = [mine, ogres].concat();
    let theirs = mine.clone();
    let two = short(&mine, &theirs);
    let one = Live::new(Arc::new(build_net_together(&mine, &theirs)));
    println!(
        "TWO MOVES|{} moves, together {}",
        two.transitions.len(),
        one.transitions.len()
    );
    println!("TWO MOVES|said {:?}", two.unclassified);
    assert!(two.transitions.len() < one.transitions.len());
    // countered, the ability has cost its loyalty and nothing was sacrificed (CR 602.2b, 608.2)
    let told = |t: &&Arc<Transition>| !t.told("reflex").is_null();
    let costs: Vec<_> = two.transitions.values().filter(told).collect();
    assert!(!costs.is_empty(), "it has the ability");
    for t in costs {
        let paid = t.paid.as_ref().expect("its cost is told apart");
        let places: Vec<Sym> = paid.inputs.iter().map(|(p, _)| *p).collect();
        assert!(
            places.iter().any(|p| p.starts_with("loyalty:")),
            "{}: {places:?}",
            t.id
        );
        let creature = |p: &Sym| t.inputs.iter().any(|(q, _)| q == p) && p.starts_with("bf:");
        assert!(
            !places.iter().any(|p| creature(p) && !p.contains(MINSC)),
            "{}: {places:?}",
            t.id
        );
    }
    let boards: [&[(&str, i32)]; 12] = [
        &[],
        &[("bf:me:Bear", 1)],
        &[("bf:me:Wall", 1)],
        &[("bf:me:Bear", 1), ("bf:opponent:Ogre", 1)],
        &[("bf:me:Bear", 2), ("bf:opponent:Ogre", 2)],
        &[
            ("bf:me:Bear", 1),
            ("tapped:me:Elk", 1),
            ("bf:opponent:Ogre", 1),
        ],
        &[
            ("new:me:Bear", 1),
            ("bf:me:Wall", 1),
            ("tapped:opponent:Ogre", 1),
        ],
        // three until end of turn: the power it last had
        &[
            ("bf:me:Bear", 1),
            ("boostEot:me:Bear", 3),
            ("toughEot:me:Bear", 3),
            ("bf:opponent:Ogre", 1),
        ],
        // damage already there
        &[
            ("bf:me:Bear", 1),
            ("bf:opponent:Ogre", 1),
            ("dmg:opponent:Ogre", 2),
        ],
        &[("bf:me:Elk", 1), ("bf:me:Bear", 1), ("dmg:me:Elk", 1)],
        &[("bf:me:Boo", 1), ("bf:opponent:Ogre", 1)],
        &[("bf:opponent:Ogre", 1)],
    ];
    let place = |net: &Live, side: &str, other: &str, board: &[(&str, i32)]| {
        let mut m = initial(net, side, "main1");
        m.set(sym!("bf:{side}:{MINSC}"), 1.0);
        m.set(sym!("perms:{side}"), 1.0);
        m.set(sym!("loyalty:{side}:{MINSC}"), 3.0);
        m.set(sym!("once:{side}:{MINSC}"), 1.0);
        for (p, n) in board {
            let mut parts: Vec<&str> = p.split(':').collect();
            parts[1] = if parts[1] == "me" { side } else { other };
            let at = parts.join(":");
            if !net.has(sym!("{at}")) {
                println!("TWO MOVES|no place {at}");
                continue;
            }
            m.add(sym!("{at}"), f64::from(*n));
            if ["bf", "new", "tapped"].contains(&parts[0]) {
                for count in ["creatures", "perms"] {
                    m.add(sym!("{count}:{}", parts[1]), f64::from(*n));
                }
            }
        }
        net.settle(&m)
    };
    let mut wrong = vec![];
    for (side, other) in SEATS {
        for (n, board) in boards.iter().enumerate() {
            let (start, reference) = (
                place(&two, side, other, board),
                place(&one, side, other, board),
            );
            let reached: BTreeSet<String> = one
                .enabled_transitions(&reference)
                .iter()
                .filter(|t| t.of(side) && t.is("activate") && t.told("sacrifices").truthy())
                .map(|t| held(&one.resolve_held(&one.fire(&reference, t))))
                .collect();
            let first: Vec<_> = two
                .enabled_transitions(&start)
                .into_iter()
                .filter(|t| t.of(side) && (t.told("reflex").truthy() || t.told("exit").truthy()))
                .collect();
            let mine = board
                .iter()
                .any(|(p, _)| p.contains(":me:") && !p.contains("Eot:") && !p.starts_with("dmg"));
            assert!(
                !first.is_empty(),
                "{side} {n}: the ability can be activated"
            );
            assert_eq!(
                first.iter().all(|t| t.told("exit").truthy()),
                !mine,
                "{side} {n}"
            );
            let mut after = BTreeSet::new();
            for t in &first {
                let then = two.settle(&two.fire(&start, t));
                if t.told("exit").truthy() {
                    assert!(!owed(&then), "{side} {n}: nothing was sacrificed");
                    continue;
                }
                assert!(owed(&then), "{side} {n}");
                let next = two.enabled_transitions(&then);
                assert!(!next.is_empty(), "{side} {n}: no way out of {}", t.id);
                for u in &next {
                    assert!(
                        u.told("owes").truthy(),
                        "{side} {n}: {} before the trigger",
                        u.id
                    );
                    let end = two.resolve_held(&two.fire(&then, u));
                    assert!(!owed(&end), "{side} {n}: still owed after {}", u.id);
                    after.insert(held(&end));
                }
            }
            println!(
                "TWO MOVES|{side}|{n}|{} reached, {} in one move",
                after.len(),
                reached.len()
            );
            for (what, a, b) in [
                ("only in two", &after, &reached),
                ("only in one", &reached, &after),
            ] {
                for m in a.difference(b).take(2) {
                    println!("  {what}: {m}");
                    wrong.push(format!("{side} {n} {what}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// A creature whose enter trigger exiles a creature, cast for its mana or for a card exiled: the payment, then the target
/// once it is there, against the pairs of both.
#[test]
fn a_cast_then_its_enter_trigger_reach_what_the_pairs_of_choices_do() {
    let cards = Cards::read(include_str!("../fixtures/protections_ir.json"));
    for card in ["Solitude", "Skyclave Apparition", "Flickerwisp"] {
        let mine = [
            vec![cards.get(card).clone(); 4],
            vec![creature("Bear", "2").with("manaCost", "{W}"); 4],
            vec![creature("Elk", "3").with("manaCost", "{W}"); 4],
            vec![creature("Ogre", "4"); 4],
        ]
        .concat();
        let two = short(&mine, &mine);
        let one = Live::new(Arc::new(build_net_together(&mine, &mine)));
        println!(
            "ENTERS|{card}|{} moves, together {}",
            two.transitions.len(),
            one.transitions.len()
        );
        println!("ENTERS|{card}|said {:?}", two.unclassified);
        let boards: [&[(&str, i32)]; 6] = [
            &[],
            &[("bf:opponent:Ogre", 1)],
            &[("bf:opponent:Ogre", 1), ("tapped:opponent:Bear", 1)],
            &[("bf:opponent:Ogre", 2), ("bf:me:Elk", 1)],
            &[("bf:me:Elk", 1)],
            &[
                ("new:me:Bear", 1),
                ("tapped:me:Elk", 1),
                ("new:opponent:Elk", 1),
            ],
        ];
        let place = |net: &Live, side: &str, other: &str, board: &[(&str, i32)]| {
            let mut m = initial(net, side, "main1");
            for (p, n) in [("mana", 5.0), ("hand", 3.0)] {
                m.set(sym!("{p}:{side}"), n);
            }
            m.set(sym!("mana:{side}:W"), 5.0);
            for name in [card, "Bear", "Elk"] {
                m.set(sym!("hand:{side}:{name}"), 1.0);
            }
            for (p, n) in board {
                let parts: Vec<&str> = p.split(':').collect();
                let whose = if parts[1] == "me" { side } else { other };
                let at = sym!("{}:{whose}:{}", parts[0], parts[2]);
                assert!(net.has(at), "no place {at}");
                m.add(at, f64::from(*n));
                for count in ["creatures", "perms"] {
                    m.add(sym!("{count}:{whose}"), f64::from(*n));
                }
            }
            net.settle(&m)
        };
        let casts = |net: &Live, side: &str, m: &Marking| -> Vec<Arc<Transition>> {
            let moves = net.enabled_transitions(m).into_iter();
            let own = |t: &Arc<Transition>| {
                t.is("cast") && t.of(side) && t.card.is_some_and(|c| c == *card)
            };
            moves.filter(own).collect()
        };
        let mut wrong = vec![];
        for (side, other) in SEATS {
            for (n, board) in boards.iter().enumerate() {
                let (start, reference) = (
                    place(&two, side, other, board),
                    place(&one, side, other, board),
                );
                let reached: BTreeSet<String> = casts(&one, side, &reference)
                    .iter()
                    .map(|t| held(&one.resolve_held(&one.fire(&reference, t))))
                    .collect();
                let mut after = BTreeSet::new();
                for t in casts(&two, side, &start) {
                    let then = two.settle(&two.fire(&start, &t));
                    if !owed(&then) {
                        after.insert(held(&two.resolve_held(&then)));
                        continue;
                    }
                    let next = two.enabled_transitions(&then);
                    assert!(
                        !next.is_empty(),
                        "{card} {side} {n}: no way out of {}",
                        t.id
                    );
                    for u in &next {
                        assert!(
                            u.told("owes").truthy(),
                            "{card} {side} {n}: {} before the trigger",
                            u.id
                        );
                        let end = two.resolve_held(&two.fire(&then, u));
                        assert!(!owed(&end), "{card} {side} {n}: still owed after {}", u.id);
                        after.insert(held(&end));
                    }
                }
                println!(
                    "ENTERS|{card}|{side}|{n}|{} reached, {} in one move",
                    after.len(),
                    reached.len()
                );
                for (what, a, b) in [
                    ("only in two", &after, &reached),
                    ("only in one", &reached, &after),
                ] {
                    for m in a.difference(b).take(2) {
                        println!("  {what}: {m}");
                        wrong.push(format!("{card} {side} {n} {what}"));
                    }
                }
            }
        }
        println!("ENTERS|{card}|differ {wrong:?}");
        assert!(wrong.is_empty(), "{wrong:?}");
    }
}

/// The opponent answers the trigger once it is aimed, not before; its target gone, it does nothing (CR 603.3d, 608.2b).
#[test]
fn an_enter_trigger_is_answered_once_it_is_aimed() {
    const SWORDS: &str = "Swords to Plowshares";
    let cards = Cards::read(include_str!("../fixtures/protections_ir.json"));
    for card in ["Solitude", "Skyclave Apparition", "Flickerwisp"] {
        let mine = vec![cards.get(card).clone(); 4];
        let theirs = [
            vec![cards.get(SWORDS).clone(); 4],
            vec![creature("Ogre", "4"); 4],
            vec![creature("Bear", "2"); 4],
        ]
        .concat();
        let net = short(&mine, &theirs);
        let start = net.settle(&put!(initial(&net, "me", "main1");
            "mana:me" => 5, "mana:me:W" => 5, "hand:me" => 1, "hand:me:{card}" => 1,
            "mana:opponent" => 1, "mana:opponent:W" => 1, "hand:opponent" => 1, "hand:opponent:{SWORDS}" => 1,
            "bf:opponent:Ogre" => 1, "bf:opponent:Bear" => 1, "creatures:opponent" => 2, "perms:opponent" => 2));
        let swords = |m: &Marking| -> Vec<Arc<Transition>> {
            let moves = net.enabled_transitions(m).into_iter();
            let theirs = |t: &Arc<Transition>| {
                t.of("opponent") && t.is("cast") && t.card.is_some_and(|c| c == *SWORDS)
            };
            moves.filter(theirs).collect()
        };
        let at_ogre = |t: &&Arc<Transition>| t.id.contains("Ogre");
        let cast = net.enabled_transitions(&start).into_iter();
        let cast = cast
            .filter(|t| t.of("me") && t.is("cast"))
            .find(|t| t.told("enters").truthy())
            .unwrap_or_else(|| panic!("{card}: a cast that owes its trigger"));
        let entered = net.settle(&net.fire(&start, &cast));
        assert!(owed(&entered), "{card}: its trigger has yet to aim");
        assert!(
            swords(&entered).is_empty(),
            "{card}: nobody has priority yet"
        );
        let aims = net.enabled_transitions(&entered);
        let aim = aims.iter().find(at_ogre).expect("it may aim at the Ogre");
        let waiting = net.settle(&net.fire(&entered, aim));
        assert!(!owed(&waiting), "{card}: it has aimed, by {}", aim.id);
        let answers = swords(&waiting);
        let answer = answers.iter().find(at_ogre);
        let answer = answer.unwrap_or_else(|| panic!("{card}: no answer after {}", aim.id));
        let gone = net.settle(&net.fire(&waiting, answer));
        assert_eq!(gone.at(sym!("bf:opponent:Ogre")), 0.0, "{card}");
        let left: Vec<_> = net.enabled_transitions(&gone).into_iter().collect();
        let left: Vec<_> = left.iter().filter(|t| t.is("resolve")).collect();
        assert!(!left.is_empty(), "{card}: the trigger leaves the stack");
        for t in left {
            assert!(t.told("fizzle").truthy(), "{card}: {}", t.id);
            let end = net.settle(&net.fire(&gone, t));
            assert_eq!(end.at(sym!("bf:opponent:Bear")), 1.0, "{card}: {}", t.id);
            let aimed_again = |(p, n): (Sym, f64)| n != 0.0 && p.starts_with("retarget:");
            assert!(
                !end.iter().any(aimed_again) && !owed(&end),
                "{card}: {}",
                t.id
            );
        }
        // unanswered, it does what it says
        let done = net.resolve_held(&waiting);
        assert_eq!(done.at(sym!("bf:opponent:Ogre")), 0.0, "{card}");
        println!("ANSWERED|{card}|{}|{}", aim.id, answer.id);
    }
}

/// The last resort is there exactly while no other move that takes what is owed is, for the net and for its kernel.
#[test]
fn the_last_resort_waits_for_every_other_move() {
    let mut net = PetriNet::new(&["me", "opponent"]);
    for p in ["owed", "target", "other", "done"] {
        net.place(p, "rule", None);
    }
    let one = deepdeck_net::constant(1.0);
    let made = |id: &str| Transition {
        inputs: vec![("owed".into(), one)],
        outputs: vec![("done".into(), one)],
        ..Transition::new(id, "trigger", None, None, id)
    };
    for p in ["target", "other"] {
        net.add(Transition {
            reads: vec![(p.into(), one)],
            ..made(&format!("aim@{p}"))
        });
    }
    net.add(Transition {
        last_resort: Some("owed".into()),
        ..made("none")
    });
    let live = Live::new(Arc::new(net));
    let none = live.transitions.get("none".into()).expect("the exit");
    let at = |owed: i32, target: i32, other: i32| {
        let mut m = Marking::new();
        for (p, n) in [("owed", owed), ("target", target), ("other", other)] {
            m.set(p.into(), f64::from(n));
        }
        m
    };
    let plain: &PetriNet = &live;
    // there, gone, there again, another one there, both gone, nothing owed
    for (owed, target, other, open) in [
        (1, 1, 0, false),
        (1, 0, 0, true),
        (1, 1, 0, false),
        (1, 0, 1, false),
        (1, 0, 0, true),
        (0, 0, 0, false),
    ] {
        let m = at(owed, target, other);
        assert_eq!(
            plain.enabled(&m, &none),
            open,
            "the net, {owed} {target} {other}"
        );
        assert_eq!(
            live.enabled(&m, &none),
            open,
            "the kernel, {owed} {target} {other}"
        );
        let listed = live.enabled_transitions(&m);
        assert_eq!(listed.iter().any(|t| t.id == none.id), open);
    }
}
