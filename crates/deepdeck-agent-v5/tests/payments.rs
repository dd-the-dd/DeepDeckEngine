//! What pays for a move and which moves are choices, on nets of a few public cards (the net crate's fixtures: the Engine's
//! compiled rules).

use deepdeck_agent_v5::search::mover::Mover;
use deepdeck_agent_v5::search::seat::Seat;
use deepdeck_agent_v5::search::step::{Moved, Step};
use deepdeck_agent_v5::search::turn_tree::{Ordre, TurnTree};
use deepdeck_agent_v5::search::win_share::WinShare;
use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::build::turn::set_phase;
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Live, Marking, Sym, Transition, ir, sym};
use std::rc::Rc;
use std::sync::Arc;

const SEATS: [(&str, &str); 2] = [("me", "opponent"), ("opponent", "me")];

macro_rules! fixture {
    ($name:literal) => {
        cards(include_str!(concat!(
            "../../deepdeck-net/tests/fixtures/",
            $name,
            "_ir.json"
        )))
    };
}

fn cards(text: &str) -> Vec<Ir> {
    Ir::parse(text)
        .expect("a fixture is JSON")
        .get("cards")
        .entries()
        .iter()
        .map(|(_, card)| card.clone())
        .collect()
}

fn land(name: &str) -> Ir {
    ir!({"name": name, "typeLine": format!("Basic Land — {name}"), "manaCost": "", "rules": Ir::list(Vec::<Ir>::new())})
}

fn four(cards: &[Ir]) -> Vec<Ir> {
    cards.iter().flat_map(|c| vec![c.clone(); 4]).collect()
}

fn built(mine: &[Ir], theirs: &[Ir]) -> Rc<Live> {
    Rc::new(Live::new(Arc::new(build_petri_net(
        mine,
        theirs,
        false,
        0,
        None,
        &Breath::default(),
    ))))
}

/// Both players at 20, the phase at `active`'s `step`, its land drop unused, with these places too.
fn position(net: &Live, active: &str, step: &str, more: &[(Sym, f64)]) -> Marking {
    let mut marking = Marking::new();
    for p in &net.players {
        for (place, value) in [
            ("Alive", 1.0),
            ("startLife", 20.0),
            ("libSize", 53.0),
            ("lib", 53.0),
            ("handLimit", 7.0),
        ] {
            marking.set(sym!("{place}:{p}"), value);
        }
        if net.has(sym!("startTotal:{p}")) {
            marking.set(sym!("startTotal:{p}"), 20.0);
        }
    }
    set_phase(&mut marking, &net.players, active.into(), step.into());
    marking.set(sym!("landDrops:{active}"), 1.0);
    more.iter().for_each(|(place, n)| marking.set(*place, *n));
    net.settle(&marking)
}

fn mover(net: &Rc<Live>, side: &str, likely_only: bool) -> Mover {
    Mover::new(net.clone(), side.into(), None, true, likely_only, None)
}

fn choices(net: &Rc<Live>, side: &str, marking: &Marking) -> Vec<Moved> {
    mover(net, side, true).moves(marking, None, true, None, false, false)
}

const HOGAAK: &str = "Hogaak, Arisen Necropolis";
const SKYSWIMMER: &str = "Merrow Skyswimmer";
const SUPPLIER: &str = "Stitcher's Supplier";
const WALL: &str = "Wall of Roots";
const CRUISE: &str = "Treasure Cruise";
const ELECTROMANCER: &str = "Goblin Electromancer";
const REGENT: &str = "Murktide Regent";

fn convoke_net() -> Rc<Live> {
    let mut all = fixture!("convoke_delve");
    all.extend([land("Swamp"), land("Island")]);
    built(&four(&all), &four(&all))
}

/// The casts of `card` that can be paid from here, each with the taps that pay for it.
fn ways(
    net: &Rc<Live>,
    side: &str,
    card: &str,
    grave: usize,
    board: &[(&str, usize)],
) -> Vec<(Arc<Transition>, Vec<Step>)> {
    let count = |lands: bool| {
        board
            .iter()
            .filter(|(n, _)| ["Swamp", "Island"].contains(n) == lands)
            .map(|(_, k)| *k as f64)
            .sum::<f64>()
    };
    let mut more: Vec<(Sym, f64)> = board
        .iter()
        .map(|(n, k)| (sym!("bf:{side}:{n}"), *k as f64))
        .collect();
    more.extend([
        (sym!("creatures:{side}"), count(false)),
        (sym!("lands:{side}"), count(true)),
        (sym!("perms:{side}"), count(true) + count(false)),
        (sym!("hand:{side}"), 1.0),
        (sym!("hand:{side}:{card}"), 1.0),
        (sym!("gy:{side}"), grave as f64),
    ]);
    let marking = position(net, side, "main1", &more);
    let mover = mover(net, side, false);
    let casts = net
        .transitions
        .values()
        .filter(|t| t.is("cast") && t.of(side) && t.card == Some(card.into()));
    casts
        .filter_map(|t| {
            let steps = mover.with_mana(&marking, t);
            assert_eq!(mover.can_pay(&marking, t), steps.is_some(), "{}", t.id);
            steps.map(|steps| (t.clone(), steps))
        })
        .collect()
}

#[test]
fn no_mana_pays_for_a_spell_that_forbids_it() {
    // {5}{B/G}{B/G}: seven to pay, cards of the graveyard for the {5} only
    let net = convoke_net();
    for (side, _) in SEATS {
        for (grave, creatures, may) in [
            (5, 2, true),
            (4, 3, true),
            (3, 3, false),
            (5, 1, false),
            (7, 1, false),
        ] {
            let found = ways(
                &net,
                side,
                HOGAAK,
                grave,
                &[(SUPPLIER, creatures), ("Swamp", 4)],
            );
            assert_eq!(!found.is_empty(), may, "{side} {grave} {creatures}");
            for (t, taps) in found {
                assert!(
                    !taps.is_empty()
                        && taps
                            .iter()
                            .all(|tap| tap.transition.starts_with("convoke:"))
                );
                assert_eq!(
                    taps.len() as f64 + t.told("delve").num().unwrap_or(0.0),
                    7.0
                );
            }
        }
        let all = ways(&net, side, HOGAAK, 0, &[(SUPPLIER, 4), (WALL, 3)]);
        assert!(!all.is_empty() && all.iter().all(|(_, taps)| taps.len() == 7));
    }
}

#[test]
fn a_creature_of_either_colour_pays_a_hybrid_symbol() {
    let net = convoke_net();
    for (side, _) in SEATS {
        for creature in [SUPPLIER, WALL] {
            assert!(!ways(&net, side, HOGAAK, 5, &[(creature, 2)]).is_empty());
        }
        let both = ways(&net, side, HOGAAK, 5, &[(SUPPLIER, 1), (WALL, 1)]);
        assert!(!both.is_empty() && both.iter().all(|(_, taps)| taps.len() == 2));
        // one of neither colour pays the generic part only
        assert!(ways(&net, side, HOGAAK, 5, &[(REGENT, 2)]).is_empty());
        assert!(!ways(&net, side, HOGAAK, 4, &[(REGENT, 1), (WALL, 2)]).is_empty());
        // {3}{W/U}{W/U}: two blue creatures and three lands
        assert!(!ways(&net, side, SKYSWIMMER, 0, &[(REGENT, 2), ("Swamp", 3)]).is_empty());
        assert!(ways(&net, side, SKYSWIMMER, 0, &[(WALL, 2), ("Swamp", 3)]).is_empty());
    }
}

#[test]
fn a_reducer_and_delve_pay_together() {
    let net = convoke_net(); // {7}{U}
    for (side, _) in SEATS {
        for (reducers, grave, islands, may) in [
            (0, 7, 1, true),
            (0, 6, 1, false),
            (1, 6, 1, true),
            (1, 5, 1, false),
            (1, 5, 2, true),
        ] {
            let found = ways(
                &net,
                side,
                CRUISE,
                grave,
                &[(ELECTROMANCER, reducers), ("Island", islands)],
            );
            assert_eq!(
                !found.is_empty(),
                may,
                "{side} {reducers} {grave} {islands}"
            );
        }
        let found = ways(&net, side, CRUISE, 9, &[(ELECTROMANCER, 2), ("Island", 1)]);
        assert!(
            !found.is_empty()
                && found
                    .iter()
                    .all(|(t, _)| t.told("delve").num() == Some(5.0))
        );
    }
}

#[test]
fn a_land_does_not_pay_for_its_own_ability() {
    let saga = "Urza's Saga";
    let mut all: Vec<Ir> = fixture!("mana_condition")
        .into_iter()
        .filter(|c| c.get("name").text() == saga)
        .collect();
    all.extend([land("Swamp"), land("Island")]);
    let net = built(&four(&all), &[]);
    for (lands, may) in [(1.0, false), (2.0, true)] {
        let marking = position(
            &net,
            "me",
            "main1",
            &[
                (sym!("bf:me:{saga}"), 1.0),
                (sym!("lore:me:{saga}:2"), 1.0),
                (sym!("bf:me:Swamp"), lands),
                (sym!("lands:me"), 1.0 + lands),
                (sym!("perms:me"), 1.0 + lands),
            ],
        );
        let moves = choices(&net, "me", &marking);
        let paid: Vec<_> = moves
            .iter()
            .map(|(steps, _)| steps)
            .filter(|steps| {
                steps
                    .last()
                    .is_some_and(|s| s.transition == sym!("act:me:{saga}:5"))
            })
            .collect();
        assert_eq!(!paid.is_empty(), may);
        let taps = paid.iter().flat_map(|steps| &steps[..steps.len() - 1]);
        assert!(
            taps.map(|s| net.transitions.need(s.transition))
                .all(|t| t.card == Some("Swamp".into()))
        );
    }
}

fn hand(net: &Live, side: &str, names: &[&str], more: &[(Sym, f64)]) -> Marking {
    let mut held: Vec<(Sym, f64)> = names
        .iter()
        .map(|n| (sym!("hand:{side}:{n}"), 1.0))
        .collect();
    held.extend([
        (sym!("hand:{side}"), names.len() as f64),
        (sym!("mana:{side}"), 6.0),
        (sym!("mana:{side}:U"), 6.0),
        (sym!("bf:{side}:Island"), 1.0),
        (sym!("lands:{side}"), 1.0),
        (sym!("perms:{side}"), 1.0),
    ]);
    held.extend(more);
    position(net, side, "main1", &held)
}

fn offered(net: &Rc<Live>, side: &str, marking: &Marking) -> Vec<Sym> {
    let moves = choices(net, side, marking);
    let last = moves.iter().map(|(steps, _)| {
        net.transitions
            .need(steps.last().expect("a move").transition)
    });
    last.filter(|t| t.is("cast"))
        .filter_map(|t| t.card)
        .collect()
}

#[test]
fn a_spell_that_targets_the_stack_is_no_choice_while_it_is_empty() {
    let mut all = fixture!("stack_target");
    all.push(land("Island"));
    let net = built(&four(&all), &four(&all));
    for (side, _) in SEATS {
        for name in ["Force of Will", "Daze", "Flusterstorm", "Stifle"] {
            let casts = offered(&net, side, &hand(&net, side, &[name, "Brainstorm"], &[]));
            assert!(
                casts.contains(&"Brainstorm".into()) && !casts.contains(&name.into()),
                "{side} {name}"
            );
        }
    }
    let casts = offered(
        &net,
        "me",
        &hand(
            &net,
            "me",
            &["Brainstorm", "Prismari Charm"],
            &[("mana:me:R".into(), 1.0)],
        ),
    );
    assert!(casts.contains(&"Brainstorm".into()) && casts.contains(&"Prismari Charm".into()));
    // a reader of the stack may still pay for one
    let marking = hand(&net, "me", &["Flusterstorm"], &[]);
    let fluster = net.transitions.need("cast:me:Flusterstorm".into());
    assert!(
        mover(&net, "me", false)
            .with_mana(&marking, &fluster)
            .is_some_and(|s| s.is_empty())
    );
}

#[test]
fn a_suspended_card_is_a_choice_then_is_cast_in_the_upkeep() {
    let mut all = fixture!("suspend");
    all.push(land("Mountain"));
    let deck = four(&all);
    let net = built(&deck, &deck);
    let mut more: Vec<(Sym, f64)> = vec![
        ("hand:me".into(), 1.0),
        ("hand:me:Profane Tutor".into(), 1.0),
        ("mana:me".into(), 9.0),
    ];
    more.extend(["R", "B", "G"].map(|c| (sym!("mana:me:{c}"), 9.0)));
    let moves = choices(&net, "me", &position(&net, "me", "main1", &more));
    assert!(moves.iter().any(|(steps, _)| {
        steps
            .last()
            .is_some_and(|s| s.transition == *"suspend:me:Profane Tutor")
    }));
    for (side, other) in SEATS {
        let mut more = vec![
            (sym!("suspended:{side}:Rift Bolt:1"), 1.0),
            (sym!("exile:{side}"), 1.0),
            (sym!("lifeLost:{other}"), 17.0),
        ];
        more.extend(
            SEATS
                .iter()
                .flat_map(|(q, _)| [(sym!("lib:{q}"), 20.0), (sym!("lib:{q}:Mountain"), 20.0)]),
        );
        let marking = Rc::new(position(&net, side, "untap", &more));
        let seat = Rc::new(Seat::new(net.clone(), "me".into(), None, None, None));
        let tree = TurnTree::new(
            &Rc::new(WinShare::new(seat, None, Rc::new(|| 0.0))),
            &deck,
            &deck,
        );
        let mut order: Ordre = SEATS
            .iter()
            .map(|(q, _)| (Sym::new(q), vec![Sym::new("Mountain"); 20]))
            .collect();
        let after = tree.one_turn(side.into(), &marking, &mut order);
        assert_eq!(after.at(sym!("lifeLost:{other}")), 20.0, "{side}");
    }
}

/// Mana for creature spells only does not pay for another spell (CR 106.6): an Island and two Caverns make no {U}{U}.
#[test]
fn mana_for_creature_spells_does_not_pay_for_an_instant() {
    const SINK: &str = "Sink into Stupor";
    const CAVERN: &str = "Cavern of Souls";
    let mut mine = fixture!("one_spell");
    mine.extend([land("Island"), sphere()]);
    let net = built(&four(&mine), &four(&mine));
    for (side, foe) in SEATS {
        for (card, islands, caverns, may) in [
            (SINK, 1, 2, false),
            (SINK, 2, 1, true),
            (SINK, 3, 0, true),
            (SINK, 0, 4, false),
            ("Sphere", 1, 4, true),
        ] {
            let more = [
                (sym!("bf:{side}:Island"), f64::from(islands)),
                (sym!("bf:{side}:{CAVERN}"), f64::from(caverns)),
                (sym!("typed:{side}:{CAVERN}:Test"), f64::from(caverns)),
                (sym!("lands:{side}"), f64::from(islands + caverns)),
                (sym!("perms:{side}"), f64::from(islands + caverns)),
                (sym!("hand:{side}"), 1.0),
                (sym!("hand:{side}:{card}"), 1.0),
                (sym!("bf:{foe}:Sphere"), 1.0),
                (sym!("creatures:{foe}"), 1.0),
                (sym!("perms:{foe}"), 1.0),
            ];
            let marking = position(&net, side, "main1", &more);
            let mover = mover(&net, side, false);
            let paid: Vec<Sym> = net
                .transitions
                .values()
                .filter(|t| t.is("cast") && t.of(side) && t.card == Some(card.into()))
                .filter(|t| mover.can_pay(&marking, t))
                .map(|t| t.id)
                .collect();
            assert_eq!(
                !paid.is_empty(),
                may,
                "{side} {card} {islands} {caverns} {paid:?}"
            );
        }
    }
}

fn sphere() -> Ir {
    ir!({"name": "Sphere", "typeLine": "Creature — Test", "manaCost": "{5}", "power": "5", "toughness": "5",
         "rules": Ir::list(Vec::<Ir>::new())})
}

/// Its mana pays for the creatures of the type chosen as it entered, and for no other (CR 106.6).
#[test]
fn mana_for_the_chosen_type_pays_for_no_other_creature() {
    const CAVERN: &str = "Cavern of Souls";
    let mut mine = fixture!("one_spell");
    let elf = sphere()
        .with("name", "Elf")
        .with("typeLine", "Creature — Elf Druid");
    mine.extend([sphere(), elf.with("manaCost", "{G}{G}")]);
    let net = built(&four(&mine), &four(&mine));
    for (side, _) in SEATS {
        for (chosen, may) in [
            ("Elf", true),
            ("Druid", true),
            ("Test", false),
            ("any", true),
        ] {
            let more = [
                (sym!("bf:{side}:{CAVERN}"), 2.0),
                (sym!("typed:{side}:{CAVERN}:{chosen}"), 2.0),
                (sym!("lands:{side}"), 2.0),
                (sym!("perms:{side}"), 2.0),
                (sym!("hand:{side}"), 1.0),
                (sym!("hand:{side}:Elf"), 1.0),
            ];
            let marking = position(&net, side, "main1", &more);
            let mover = mover(&net, side, false);
            let casts = net.transitions.values();
            let paid = casts
                .filter(|t| t.is("cast") && t.of(side) && t.card == Some("Elf".into()))
                .any(|t| mover.can_pay(&marking, t));
            assert_eq!(paid, may, "{side} {chosen}");
        }
    }
}
