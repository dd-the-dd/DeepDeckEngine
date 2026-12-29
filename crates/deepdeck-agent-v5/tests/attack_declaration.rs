//! An attack with a creature whose attack triggers, against a deck that counters triggered abilities (Stifle): every pass
//! waits for the trigger, so the declaration ends once the trigger has resolved. It is never dropped for it.

use deepdeck_agent_v5::search::combat_search::CombatSearch;
use deepdeck_agent_v5::search::scenarios::ScenarioSearch;
use deepdeck_agent_v5::search::seat::Seat;
use deepdeck_agent_v5::search::step::{Moved, Step};
use deepdeck_agent_v5::search::win_share::WinShare;
use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::build::turn::set_phase;
use deepdeck_net::expr::constant;
use deepdeck_net::stop::Breath;
use deepdeck_net::{Guard, Ir, Live, Marking, PetriNet, Sym, ir, sym};
use std::rc::Rc;
use std::sync::Arc;

const PHELIA: &str = "Phelia, Exuberant Shepherd";
const GUIDE: &str = "Goblin Guide";
const STIFLE: &str = "Stifle";
const SEATS: [(&str, &str); 2] = [("me", "opponent"), ("opponent", "me")];

/// Four of each of these cards and of a land, for both players.
fn made(names: &[&str]) -> PetriNet {
    let text = include_str!("../../deepdeck-net/tests/fixtures/attack_trigger_ir.json");
    let all = Ir::parse(text).expect("a fixture is JSON");
    let all = all.get("cards");
    let mut deck = vec![
        ir!({"name": "Island", "typeLine": "Basic Land — Island", "manaCost": "", "rules": Ir::list(Vec::<Ir>::new())});
        4
    ];
    for name in names {
        let (_, card) = all
            .entries()
            .iter()
            .find(|(key, _)| *key == **name)
            .expect("a card of the fixture");
        deck.extend(vec![card.clone(); 4]);
    }
    build_petri_net(&deck, &deck, false, 0, None, &Breath::default())
}

fn live(net: PetriNet) -> Rc<Live> {
    Rc::new(Live::new(Arc::new(net)))
}

/// `side` declares its attackers, the other player at 2 life, with these creatures on the battlefield.
fn position(net: &Live, side: &str, other: &str, board: &[(&str, &str)]) -> Marking {
    let mut marking = Marking::new();
    for p in &net.players {
        for (place, value) in [
            ("Alive", 1.0),
            ("startLife", 20.0),
            ("libSize", 40.0),
            ("lib", 40.0),
            ("handLimit", 7.0),
        ] {
            marking.set(sym!("{place}:{p}"), value);
        }
        if net.has(sym!("startTotal:{p}")) {
            marking.set(sym!("startTotal:{p}"), 20.0);
        }
    }
    marking.set(sym!("lifeLost:{other}"), 18.0);
    for (q, name) in board {
        marking.set(sym!("bf:{q}:{name}"), 1.0);
        for count in ["creatures", "perms"] {
            let place = sym!("{count}:{q}");
            marking.set(place, marking.at(place) + 1.0);
        }
    }
    set_phase(
        &mut marking,
        &net.players,
        side.into(),
        "declareAttackers".into(),
    );
    net.settle(&marking)
}

fn seat(net: &Rc<Live>, side: &str) -> Rc<Seat> {
    Rc::new(Seat::new(net.clone(), side.into(), None, None, None))
}

fn attacked(net: &Live, side: &str, name: &str, at: &Marking) -> Marking {
    let attack = net.transitions.need(sym!("attack:{side}:{name}"));
    net.try_fire(at, &attack).expect("it can attack")
}

fn names(steps: &[Step]) -> Vec<Sym> {
    steps.iter().map(|s| s.transition).collect()
}

/// The declaration ended: the blocks come next, the creature attacks, nothing waits.
fn ended(side: &str, name: &str, ends: &[Moved]) {
    for (steps, end) in ends {
        assert_eq!(
            names(steps).last(),
            Some(&sym!("pass:{side}:declareAttackers"))
        );
        assert!(end.at(sym!("atk:{side}:{name}")) >= 1.0, "{side} {name}");
        let waiting = end.iter().any(|(p, n)| p.starts_with("trig:") && n > 0.0);
        assert!(!waiting, "{side} {name}");
    }
}

#[test]
fn a_trigger_that_can_be_countered_resolves_before_the_attack_ends() {
    let net = live(made(&[PHELIA, GUIDE, STIFLE]));
    for (side, other) in SEATS {
        for name in [PHELIA, GUIDE] {
            let raw = attacked(
                &net,
                side,
                name,
                &position(&net, side, other, &[(side, name)]),
            );
            let pass = net.transitions.need(sym!("pass:{side}:declareAttackers"));
            assert!(net.try_fire(&raw, &pass).is_none(), "the pass waits for it");
            let ends = seat(&net, side).attack_ends(&raw);
            assert!(!ends.is_empty(), "{side} {name}");
            ended(side, name, &ends);
        }
    }
}

#[test]
fn each_choice_of_the_trigger_is_an_end_of_its_own() {
    let net = live(made(&[PHELIA, GUIDE, STIFLE]));
    for (side, other) in SEATS {
        let start = position(&net, side, other, &[(side, PHELIA), (other, GUIDE)]);
        let ends = seat(&net, side).attack_ends(&attacked(&net, side, PHELIA, &start));
        ended(side, PHELIA, &ends);
        let left = |n: f64| {
            ends.iter()
                .any(|(_, end)| end.at(sym!("bf:{other}:{GUIDE}")) == n)
        };
        assert!(left(0.0), "{side}: their creature exiled");
        assert!(left(1.0), "{side}: \"up to one\": no target");
    }
}

#[test]
fn without_such_a_spell_the_pass_alone_ends_the_attack() {
    let net = live(made(&[PHELIA, GUIDE]));
    for (side, other) in SEATS {
        let raw = attacked(
            &net,
            side,
            PHELIA,
            &position(&net, side, other, &[(side, PHELIA)]),
        );
        let ends = seat(&net, side).attack_ends(&raw);
        assert_eq!(ends.len(), 1);
        assert_eq!(names(&ends[0].0), [sym!("pass:{side}:declareAttackers")]);
    }
}

#[test]
fn an_attack_requirement_unmet_is_still_not_a_legal_declaration() {
    // (no rule of the net asks for an attack yet: a requirement is a guard of the pass)
    for (side, other) in SEATS {
        let mut net = made(&[PHELIA, GUIDE, STIFLE]);
        net.transitions
            .get_mut(sym!("pass:{side}:declareAttackers"))
            .expect("the pass")
            .guards
            .push(Guard::ge(sym!("atk:{side}:{GUIDE}"), constant(1.0)));
        let net = live(net);
        let start = position(&net, side, other, &[(side, PHELIA), (side, GUIDE)]);
        let seat = seat(&net, side);
        let one = attacked(&net, side, PHELIA, &start);
        assert!(seat.attack_ends(&start).is_empty());
        assert!(seat.attack_ends(&one).is_empty());
        assert!(
            !seat
                .attack_ends(&attacked(&net, side, GUIDE, &one))
                .is_empty()
        );
    }
}

/// The opponent at 2 life with an empty board: a 2/2 that attacks wins now, whatever the deck counters.
#[test]
fn the_lethal_attack_is_read_and_chosen() {
    for deck in [&[PHELIA, GUIDE, STIFLE][..], &[PHELIA, GUIDE][..]] {
        let net = live(made(deck));
        for name in [PHELIA, GUIDE] {
            let root = position(&net, "me", "opponent", &[("me", name)]);
            assert!(!seat(&net, "me").all_out_attack(&root).is_empty());
            let share = Rc::new(WinShare::new(seat(&net, "me"), None, Rc::new(|| 0.0)));
            let lines = Rc::new(ScenarioSearch::new(share, 2, 64, 32, 6, false));
            let choice = CombatSearch::new(lines.clone()).choose(&root, None, false, 1.0);
            let attack = sym!("attack:me:{name}");
            for (what, best) in [
                ("combat", choice.best),
                (
                    "scenarios",
                    lines
                        .choose(&root, None, true, None, true, 1.0, None, Default::default())
                        .best,
                ),
            ] {
                let best = best.expect("a line");
                assert!(
                    names(&best.steps).contains(&attack),
                    "{what} {name}: {}",
                    best.label
                );
                assert!(
                    best.sure && best.value >= 1.0,
                    "{what} {name}: {}",
                    best.value
                );
            }
        }
    }
}
