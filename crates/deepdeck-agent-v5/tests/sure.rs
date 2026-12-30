//! An attack is won for sure only once every block, and every answer the defending player may have, was read. A search the
//! clock stops before that says what the attack seems worth, never that it is sure.

use super::attack_declaration::{ARCHON, STIFLE, holding, live, made, position};
use deepdeck_agent_v5::search::scenarios::{Choice, ScenarioSearch};
use deepdeck_agent_v5::search::seat::Seat;
use deepdeck_agent_v5::search::win_share::WinShare;
use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Live, Marking, ir, sym};
use std::cell::Cell;
use std::rc::Rc;

type Body = (&'static str, i64, i64);
/// What attacks, what may block it, whether it wins with the defending player at 2 life.
type Fight = (&'static [Body], &'static [Body], bool);

const FIGHTS: [Fight; 5] = [
    // three blockers leave the smallest one unblocked: 1 damage
    (
        &[
            ("Small", 1, 2),
            ("Quick", 2, 1),
            ("Large", 3, 2),
            ("Smith", 1, 2),
        ],
        &[("Elf", 1, 2), ("Arbor", 1, 1), ("Rider", 4, 4)],
        false,
    ),
    (
        &[("Small", 1, 1), ("Quick", 2, 2), ("Large", 3, 3)],
        &[("Elf", 1, 1), ("Rider", 4, 4)],
        false,
    ),
    (
        &[
            ("Small", 1, 1),
            ("Quick", 2, 2),
            ("Large", 3, 3),
            ("Smith", 1, 2),
        ],
        &[("Elf", 1, 1), ("Rider", 4, 4)],
        true,
    ),
    (
        &[("Quick", 2, 2), ("Large", 3, 3), ("Giant", 5, 5)],
        &[("Elf", 1, 1), ("Rider", 4, 4)],
        true,
    ),
    (&[("Quick", 2, 2)], &[], true),
];

fn deck(bodies: &[Body]) -> Vec<Ir> {
    let mut deck = vec![
        ir!({"name": "Island", "typeLine": "Basic Land — Island", "manaCost": "", "rules": Ir::list(Vec::<Ir>::new())});
        4
    ];
    for (name, power, toughness) in bodies {
        let (power, toughness) = (power.to_string(), toughness.to_string());
        deck.push(
            ir!({"name": *name, "typeLine": "Creature — Beast", "manaCost": "{1}", "power": power.as_str(),
                 "toughness": toughness.as_str(), "rules": Ir::list(Vec::<Ir>::new())}),
        );
    }
    deck
}

/// The attack read with a clock that stands for work done: it is over once it was asked `most` times.
fn read(net: &Rc<Live>, root: &Marking, most: u32, answers: i64) -> Choice {
    let asked = Cell::new(0_u32);
    let clock = move || {
        asked.set(asked.get() + 1);
        f64::from(asked.get()) / f64::from(most)
    };
    let seat = Rc::new(Seat::new(net.clone(), "me".into(), None, None, None));
    let share = Rc::new(WinShare::new(seat, None, Rc::new(clock)));
    ScenarioSearch::new(share, 2, 64, 32, answers, false).choose(
        root, None, false, None, true, 1.0, None, None, true, false, false,
    )
}

fn sure(choice: &Choice) -> bool {
    let best = choice.best.as_ref();
    best.is_some_and(|b| b.sure && b.value >= 1.0)
}

#[test]
fn a_search_stopped_early_is_never_sure_of_what_it_did_not_read() {
    let (mut wrong, mut lost) = (vec![], vec![]);
    for (at, (mine, theirs, wins)) in FIGHTS.iter().enumerate() {
        let net = live(build_petri_net(
            &deck(mine),
            &deck(theirs),
            false,
            0,
            None,
            &Breath::default(),
        ));
        let mut board: Vec<(&str, &str)> = mine.iter().map(|b| ("me", b.0)).collect();
        board.extend(theirs.iter().map(|b| ("opponent", b.0)));
        let root = position(&net, "me", "opponent", &board);
        let (mut most, mut stopped, mut claimed) = (64, 0, 0);
        loop {
            let choice = read(&net, &root, most, 6);
            let best = choice.best.as_ref();
            println!(
                "SURE|{at}|wins {wins}|asked {most}|{:?}|cut {}|passes {}|width {}|readings {}|limits {:?}",
                best.map(|b| (b.value, b.sure, b.bounded, b.weighed, b.label)),
                choice.cut,
                choice.passes,
                choice.width,
                choice.readings,
                choice.limits,
            );
            if sure(&choice) && !wins {
                wrong.push(format!("{at}, asked {most}"));
            }
            if !choice.cut || most > 1 << 24 {
                if sure(&choice) != *wins {
                    lost.push(format!("{at}, asked {most}"));
                }
                break;
            }
            stopped += 1;
            claimed += u32::from(sure(&choice));
            most += most / 3;
        }
        println!("SURE|{at}|wins {wins}|stopped {stopped}|sure {claimed}");
    }
    assert!(
        wrong.is_empty(),
        "sure of an attack that does not win: {wrong:#?}"
    );
    assert!(
        lost.is_empty(),
        "read whole, and not told as it is: {lost:#?}"
    );
}

/// 9 life: the 3 that Archon's trigger takes and 6 damage. The Stifle in the other player's hand saves it, whatever the number
/// of answers a line is weighed over.
#[test]
fn an_answer_left_out_is_not_an_answer_they_lack() {
    let net = live(made(&[ARCHON, STIFLE]));
    let mut root = holding(
        &position(&net, "me", "opponent", &[("me", ARCHON)]),
        "opponent",
        true,
    );
    root.set(sym!("lifeLost:opponent"), 11.0);
    for answers in [6, 0] {
        let choice = read(&net, &root, 1 << 24, answers);
        let best = choice.best.as_ref().map(|b| (b.value, b.sure, b.label));
        println!("SURE|answers {answers}|{best:?}|limits {:?}", choice.limits);
        assert!(!sure(&choice), "{answers} answers: {best:?}");
    }
}
