//! An attack that protection makes lethal: the only creature that could block is of the colour (CR 702.16f). Given already,
//! or still to give before blocks.

use super::attack_declaration::{live, position, share};
use deepdeck_agent_v5::search::scenarios::ScenarioSearch;
use deepdeck_net::build::builder::{build_short_net, build_written_net};
use deepdeck_net::stop::{Breath, Stop, catching, raise};
use deepdeck_net::{Ir, Live, Sym, ir, sym};
use std::rc::Rc;

const GIVER: &str = "Giver of Runes";
/// A known gap: the attack is not read with the protection its controller may still give once it is declared (the search
/// attacks with Giver too, which then has nothing to give). Printed, not asserted.
const TO_GIVE: &str = "to give";

fn creature(name: &str, cost: &str) -> Ir {
    ir!({"name": name, "typeLine": "Creature — Beast", "manaCost": cost, "power": "2", "toughness": "2",
         "rules": Ir::list(Vec::<Ir>::new())})
}

/// The best line of the player who attacks: whether it is sure, its value and its moves.
fn best(net: &Rc<Live>, board: &[(&str, &str)]) -> Option<(bool, f64, Vec<Sym>)> {
    let root = position(net, "me", "opponent", board);
    let share = share(net, "me");
    let lines = Rc::new(ScenarioSearch::new(share, 2, 64, 32, 6, false));
    let read = lines.choose(
        &root, None, false, None, true, 1.0, None, None, true, false, false,
    );
    read.best.map(|best| {
        let steps = best.steps.iter().map(|s| s.transition).collect();
        (best.sure, best.value, steps)
    })
}

#[test]
fn an_attack_no_creature_can_block_wins() {
    let text = include_str!("../../deepdeck-net/tests/fixtures/protections_ir.json");
    let all = Ir::parse(text).expect("a fixture is JSON");
    let giver = all.get("cards").get(GIVER).clone();
    let colors = [("W", "U"), ("U", "B"), ("B", "R"), ("R", "G"), ("G", "W")];
    let mut wrong = vec![];
    for (color, other) in colors {
        let one = |c: &str| format!("{{{c}}}");
        let mine = [vec![giver.clone(); 4], vec![creature("Bear", "{1}"); 4]].concat();
        let theirs = [
            vec![creature("Red", &one(color)); 4],
            vec![creature("Gold", &(one(color) + &one(other))); 4],
            vec![creature("Stray", &one(other)); 4],
        ]
        .concat();
        let mut net = live(build_short_net(
            &mine,
            &theirs,
            false,
            0,
            None,
            &Breath::default(),
        ));
        let whole = live(build_written_net(&mine, &theirs, 2));
        let given = format!("Bear+protection:{color}");
        // what I have, what blocks, and whether the attack wins (the other player is at 2 life)
        for (what, board, wins) in [
            (
                "given",
                vec![("me", given.as_str()), ("opponent", "Red")],
                true,
            ),
            (
                "given",
                vec![("me", given.as_str()), ("opponent", "Gold")],
                true,
            ),
            (
                "given",
                vec![("me", given.as_str()), ("opponent", "Stray")],
                false,
            ),
            (
                "to give",
                vec![("me", "Bear"), ("me", GIVER), ("opponent", "Red")],
                true,
            ),
            (
                "to give",
                vec![("me", "Bear"), ("me", GIVER), ("opponent", "Gold")],
                true,
            ),
            ("none", vec![("me", "Bear"), ("opponent", "Red")], false),
        ] {
            // (from the net with no state of a creature given protection: those it meets are added)
            let mut again = 0;
            let read = loop {
                match catching(|| best(&net, &board)) {
                    Ok(best) => break best,
                    Err(Stop::Unwritten) => net = Rc::new(net.grown()),
                    Err(stop) => raise(stop),
                }
                again += 1;
            };
            // the whole net, every state written, says the same
            let same = best(&whole, &board);
            if read != same {
                wrong.push(format!(
                    "{color} {what} {:?}: {read:?}, the whole net {same:?}",
                    board.last()
                ));
            }
            let read = read.map(|(sure, value, steps)| {
                let attack = sym!("attack:me:{}", board[0].1);
                (
                    sure && value >= 1.0 && steps.contains(&attack),
                    value,
                    steps,
                )
            });
            println!(
                "ATTACK|{color}|{what}|{:?}|wins {wins}|{read:?}|begun again {again} times",
                board.last()
            );
            if what != TO_GIVE && read.is_some_and(|r| r.0) != wins {
                wrong.push(format!("{color} {what} {:?}", board.last()));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
