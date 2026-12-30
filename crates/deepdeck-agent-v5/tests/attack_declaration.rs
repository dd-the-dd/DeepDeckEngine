//! An attack with a creature whose attack triggers, against a deck that counters triggered abilities (Stifle): every pass
//! waits for the trigger, so the step ends once the trigger has resolved. The attack is never dropped for it.

use deepdeck_agent_v5::search::combat_search::CombatSearch;
use deepdeck_agent_v5::search::scenarios::ScenarioSearch;
use deepdeck_agent_v5::search::seat::Seat;
use deepdeck_agent_v5::search::turn_tree::{Ordre, TurnTree};
use deepdeck_agent_v5::search::win_share::{ATTACK, Answer, Reading, WinShare};
use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::build::turn::set_phase;
use deepdeck_net::expr::constant;
use deepdeck_net::stop::Breath;
use deepdeck_net::{Guard, Ir, Live, Marking, PetriNet, Sym, ir, sym};
use std::rc::Rc;
use std::sync::Arc;

const PHELIA: &str = "Phelia, Exuberant Shepherd";
const GUIDE: &str = "Goblin Guide";
pub(super) const ARCHON: &str = "Archon of Cruelty";
const TITAN: &str = "Primeval Titan";
const NULLDRIFTER: &str = "Nulldrifter";
pub(super) const STIFLE: &str = "Stifle";
const SEATS: [(&str, &str); 2] = [("me", "opponent"), ("opponent", "me")];

/// Four of each of these cards and of a land, for both players.
pub(super) fn made(names: &[&str]) -> PetriNet {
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

pub(super) fn live(net: PetriNet) -> Rc<Live> {
    Rc::new(Live::new(Arc::new(net)))
}

/// `side` declares its attackers, the other player at 2 life, with these creatures on the battlefield.
pub(super) fn position(net: &Live, side: &str, other: &str, board: &[(&str, &str)]) -> Marking {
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
        marking.set(sym!("lib:{p}:Island"), 40.0);
        if net.has(sym!("startTotal:{p}")) {
            marking.set(sym!("startTotal:{p}"), 20.0);
        }
    }
    marking.set(sym!("lifeLost:{other}"), 18.0);
    for (q, name) in board {
        let creature = sym!("bf:{q}:{name}");
        net.checked([(creature, 1.0)].into_iter().collect()); // (a state it has no moves for yet)
        assert!(net.has(creature), "the net has no {creature}");
        marking.set(creature, 1.0);
        for count in ["creatures", "perms"] {
            let place = sym!("{count}:{q}");
            marking.set(place, marking.at(place) + 1.0);
        }
    }
    let creatures = marking.at(sym!("creatures:{side}"));
    marking.set(sym!("attacks:{side}"), creatures);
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

pub(super) fn share(net: &Rc<Live>, side: &str) -> Rc<WinShare> {
    Rc::new(WinShare::new(seat(net, side), None, Rc::new(|| 0.0)))
}

fn attacked(net: &Live, side: &str, name: &str, at: &Marking) -> Marking {
    let attack = net.transitions.need(sym!("attack:{side}:{name}"));
    net.try_fire(at, &attack).expect("it can attack")
}

/// What the attack with `name` alone is worth to `side`, the other player answering with `script`.
fn worth(net: &Rc<Live>, side: &str, name: &str, root: &Marking, script: &[Answer]) -> Reading {
    let raw = attacked(net, side, name, root);
    let (_, declared) = seat(net, side)
        .declared_attack(&raw)
        .expect("a legal declaration");
    share(net, side).read(&declared, Some(root), script, false)
}

/// The other player's Stifle on a trigger, seen in its hand or not.
fn stifled(net: &Live, side: &str, hidden: bool) -> Answer {
    let casts = net.transitions.values().filter(|t| {
        t.side == Some(side.into()) && t.is("cast") && t.told("countersTrigger").truthy()
    });
    Answer {
        side: side.into(),
        window: ATTACK.into(),
        transitions: casts.map(|t| t.id).collect(),
        label: STIFLE.into(),
        hidden: hidden.then(|| sym!("hand:{side}:{STIFLE}")),
    }
}

/// `side` holds a card and an Island: a Stifle when it is `shown`.
pub(super) fn holding(marking: &Marking, side: &str, shown: bool) -> Marking {
    let mut held = marking.clone();
    held.set(sym!("hand:{side}"), 1.0);
    if shown {
        held.set(sym!("hand:{side}:{STIFLE}"), 1.0);
    }
    for place in ["bf:{}:Island", "lands:{}", "perms:{}"] {
        held.add(Sym::from(place.replace("{}", side)), 1.0);
    }
    held
}

/// The transitions that resolve the attack trigger of `side`'s `name`.
fn resolutions(net: &PetriNet, side: &str, name: &str) -> Vec<Sym> {
    let of = format!("trigger:{side}:{name}:");
    let ids = net.transitions.ids().into_iter();
    ids.filter(|id| id.starts_with(&of)).collect()
}

#[test]
fn an_attack_whose_trigger_waits_is_declared() {
    let net = live(made(&[PHELIA, GUIDE, ARCHON, TITAN, STIFLE]));
    for (side, other) in SEATS {
        // no target, no choice, a chance, "you may"
        for name in [PHELIA, ARCHON, GUIDE, TITAN] {
            let root = position(&net, side, other, &[(side, name)]);
            let raw = attacked(&net, side, name, &root);
            let pass = net.transitions.need(sym!("pass:{side}:declareAttackers"));
            assert!(net.try_fire(&raw, &pass).is_none(), "the pass waits for it");
            assert!(seat(&net, side).all_out_attack(&root).is_some());
            let read = worth(&net, side, name, &root, &[]);
            assert_eq!(read.value, 1.0, "{side} {name}");
        }
    }
}

#[test]
fn without_such_a_spell_the_pass_ends_the_attack() {
    let net = live(made(&[PHELIA, GUIDE]));
    for (side, other) in SEATS {
        let root = position(&net, side, other, &[(side, PHELIA)]);
        let raw = attacked(&net, side, PHELIA, &root);
        let (steps, _) = seat(&net, side).declared_attack(&raw).expect("legal");
        let ids: Vec<Sym> = steps.iter().map(|s| s.transition).collect();
        assert_eq!(ids, [sym!("pass:{side}:declareAttackers")]);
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
        let one = attacked(&net, side, PHELIA, &start);
        let both = attacked(&net, side, GUIDE, &one);
        let seat = seat(&net, side);
        assert!(seat.declared_attack(&start).is_none());
        assert!(seat.declared_attack(&one).is_none());
        assert!(seat.declared_attack(&both).is_some());
    }
}

/// Phelia exiles the only blocker, or not: the choice is worth the most to whoever makes it, never to the attacker when it
/// is the defending player's.
#[test]
fn each_player_chooses_for_its_own() {
    for (side, other) in SEATS {
        for (chooser, wins) in [(side, true), (other, false)] {
            let mut net = made(&[PHELIA, GUIDE, STIFLE]);
            for id in resolutions(&net, side, PHELIA) {
                net.transitions.get_mut(id).expect("listed").side = Some(chooser.into());
            }
            let net = live(net);
            let root = position(&net, side, other, &[(side, PHELIA), (other, GUIDE)]);
            let value = worth(&net, side, PHELIA, &root, &[]).value;
            assert_eq!(value >= 1.0, wins, "{side}, {chooser} chooses: {value}");
        }
    }
}

/// Archon of Cruelty has the defending player sacrifice: which creature is its choice, so one blocker is left.
#[test]
fn what_the_defending_player_sacrifices_is_its_choice() {
    let net = live(made(&[PHELIA, GUIDE, ARCHON, STIFLE]));
    for (side, other) in SEATS {
        let board = [
            (side, ARCHON),
            (side, GUIDE),
            (other, GUIDE),
            (other, PHELIA),
        ];
        // 11 left: 3 lost, 6 in the air, 2 on the ground
        for (blockers, wins) in [(2, false), (1, true)] {
            let mut root = position(&net, side, other, &board[..2 + blockers]);
            root.set(sym!("lifeLost:{other}"), 9.0);
            let one = attacked(&net, side, ARCHON, &root);
            let value = worth(&net, side, GUIDE, &one, &[]).value;
            assert_eq!(value >= 1.0, wins, "{side}, {blockers} blockers: {value}");
        }
    }
}

/// 9 life: the 3 that Archon's trigger takes and 6 damage. Stifle on the trigger saves the defending player.
#[test]
fn a_spell_that_counters_the_trigger_is_weighed() {
    let net = live(made(&[ARCHON, STIFLE]));
    for (side, other) in SEATS {
        for shown in [true, false] {
            let mut root = holding(
                &position(&net, side, other, &[(side, ARCHON)]),
                other,
                shown,
            );
            root.set(sym!("lifeLost:{other}"), 11.0);
            assert_eq!(worth(&net, side, ARCHON, &root, &[]).value, 1.0);
            let answer = stifled(&net, other, !shown);
            let read = worth(&net, side, ARCHON, &root, std::slice::from_ref(&answer));
            assert!(read.used(&answer), "{side}, shown: {shown}");
            assert!(read.value < 1.0, "{side}, shown: {shown}: {}", read.value);
        }
    }
}

/// A trigger with no way to resolve leaves the stack: the attack goes on without it.
#[test]
fn a_trigger_with_no_legal_target_does_not_stop_the_attack() {
    for (side, other) in SEATS {
        let mut net = made(&[PHELIA, STIFLE]);
        for id in resolutions(&net, side, PHELIA) {
            let t = net.transitions.get_mut(id).expect("listed");
            t.guards
                .push(Guard::ge(sym!("Alive:{side}"), constant(2.0)));
        }
        let net = live(net);
        let root = position(&net, side, other, &[(side, PHELIA)]);
        assert_eq!(worth(&net, side, PHELIA, &root, &[]).value, 1.0);
    }
}

/// The opponent at 2 life with an empty board: a creature that attacks wins now, whatever the deck counters.
#[test]
fn the_lethal_attack_is_read_and_chosen() {
    for deck in [
        &[PHELIA, GUIDE, TITAN, STIFLE][..],
        &[PHELIA, GUIDE, TITAN][..],
    ] {
        let net = live(made(deck));
        for name in [PHELIA, GUIDE, TITAN] {
            let root = position(&net, "me", "opponent", &[("me", name)]);
            let lines = Rc::new(ScenarioSearch::new(share(&net, "me"), 2, 64, 32, 6, false));
            let choice = CombatSearch::new(lines.clone()).choose(&root, None, false, 1.0);
            let attack = sym!("attack:me:{name}");
            for (what, best) in [
                ("combat", choice.best),
                (
                    "scenarios",
                    lines
                        .choose(
                            &root, None, false, None, true, 1.0, None, None, true, false, false,
                        )
                        .best,
                ),
            ] {
                let best = best.expect("a line");
                let attacks = best.steps.iter().any(|s| s.transition == attack);
                assert!(attacks, "{what} {name}: {}", best.label);
                assert!(
                    best.sure && best.value >= 1.0,
                    "{what} {name}: {}",
                    best.value
                );
            }
        }
    }
}

/// Annihilator 1: the defending player's only creature is sacrificed, or the land it would rather lose.
#[test]
fn annihilator_does_not_stop_the_attack_and_the_defending_player_chooses() {
    for deck in [&[NULLDRIFTER, GUIDE, STIFLE][..], &[NULLDRIFTER, GUIDE][..]] {
        let net = live(made(deck));
        for (side, other) in SEATS {
            let board = [(side, NULLDRIFTER), (side, GUIDE), (other, GUIDE)];
            for (land, wins) in [(false, true), (true, false)] {
                let mut root = position(&net, side, other, &board);
                root.set(sym!("lifeLost:{other}"), 14.0); // 6 left: 4 in the air, 2 on the ground
                if land {
                    for place in ["bf:{}:Island", "lands:{}", "perms:{}"] {
                        root.add(Sym::from(place.replace("{}", other)), 1.0);
                    }
                }
                assert!(seat(&net, side).all_out_attack(&root).is_some());
                let one = attacked(&net, side, NULLDRIFTER, &root);
                let value = worth(&net, side, GUIDE, &one, &[]).value;
                assert_eq!(value >= 1.0, wins, "{side}, a land: {land}: {value}");
            }
        }
    }
}

/// The defending player gives up the creature it needs the least, the stronger one here: it is tapped, the other blocks.
#[test]
fn the_defending_player_may_give_up_its_stronger_creature() {
    let net = live(made(&[GUIDE, ARCHON, TITAN]));
    for (side, other) in SEATS {
        let board = [
            (side, ARCHON),
            (side, GUIDE),
            (other, GUIDE),
            (other, TITAN),
        ];
        let mut root = position(&net, side, other, &board);
        root.set(sym!("bf:{other}:{TITAN}"), 0.0);
        root.set(sym!("tapped:{other}:{TITAN}"), 1.0);
        root.set(sym!("lifeLost:{other}"), 9.0); // 11 left: 3 lost, 6 in the air, 2 on the ground
        let one = attacked(&net, side, ARCHON, &root);
        let value = worth(&net, side, GUIDE, &one, &[]).value;
        assert!(value < 1.0, "{side}: {value}");
    }
}

/// Two attackers with annihilator take the land and the only blocker: Stifle on one of them saves the blocker.
#[test]
fn annihilator_is_countered() {
    let net = live(made(&[NULLDRIFTER, GUIDE, STIFLE]));
    for (side, other) in SEATS {
        let board = [
            (side, NULLDRIFTER),
            (side, NULLDRIFTER),
            (side, GUIDE),
            (other, GUIDE),
        ];
        for shown in [true, false] {
            let mut root = holding(&position(&net, side, other, &board), other, shown);
            root.set(sym!("bf:{side}:{NULLDRIFTER}"), 2.0);
            root.set(sym!("lifeLost:{other}"), 10.0); // 10 left: 8 in the air, 2 on the ground
            let one = attacked(&net, side, NULLDRIFTER, &root);
            let two = attacked(&net, side, NULLDRIFTER, &one);
            assert_eq!(worth(&net, side, GUIDE, &two, &[]).value, 1.0, "{side}");
            let answer = stifled(&net, other, !shown);
            let read = worth(&net, side, GUIDE, &two, std::slice::from_ref(&answer));
            assert!(read.used(&answer), "{side}, shown: {shown}");
            assert!(read.value < 1.0, "{side}, shown: {shown}: {}", read.value);
        }
    }
}

/// Goblin Guide has the defending player reveal the top card of its library, the next one of a simulated game: a land goes to
/// its hand, another card stays on top.
#[test]
fn a_revealed_card_is_the_next_one_of_the_library() {
    let net = live(made(&[GUIDE, PHELIA, STIFLE]));
    let deck: Vec<Ir> = vec![];
    for (side, other) in SEATS {
        let mut root = position(&net, side, other, &[(side, GUIDE)]);
        root.set(sym!("lifeLost:{other}"), 0.0);
        for q in [side, other] {
            root.set(sym!("lib:{q}:Island"), 20.0);
            root.set(sym!("lib:{q}:{PHELIA}"), 20.0);
        }
        let raw = attacked(&net, side, GUIDE, &root);
        let tree = TurnTree::new(&share(&net, "me"), &deck, &deck);
        for (top, below, taken) in [("Island", PHELIA, 1.0), (PHELIA, "Island", 0.0)] {
            let mut order: Ordre = SEATS
                .iter()
                .map(|(q, _)| (Sym::new(q), vec![Sym::new(top), Sym::new(below)]))
                .collect();
            let after = tree.pioche(raw.clone(), &mut order);
            let what = format!("{side}, {top} on top");
            for q in [side, other] {
                let gone = if q == other { taken } else { 0.0 };
                assert_eq!(after.at(sym!("lib:{q}:Island")), 20.0 - gone, "{what}, {q}");
                assert_eq!(after.at(sym!("lib:{q}:{PHELIA}")), 20.0, "{what}, {q}");
                assert_eq!(after.at(sym!("hand:{q}:Island")), gone, "{what}, {q}");
                assert_eq!(after.at(sym!("hand:{q}")), gone, "{what}, {q}");
                assert_eq!(order[&Sym::new(q)].len(), 2 - gone as usize, "{what}, {q}");
            }
        }
    }
}
