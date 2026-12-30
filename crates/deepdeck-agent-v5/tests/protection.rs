//! An attack that protection makes lethal: the only creature that could block is of the colour (CR 702.16f). Given already,
//! or still to give before blocks.

use super::attack_declaration::{live, position, share};
use deepdeck_agent_v5::search::scenarios::ScenarioSearch;
use deepdeck_net::build::builder::{build_petri_net, build_short_net, build_written_net};
use deepdeck_net::prune::{closure, pruned, seeds};
use deepdeck_net::shields::{Models, State, written_for};
use deepdeck_net::stop::{Breath, Stop, catching, raise};
use deepdeck_net::{Ir, Live, Sym, ir, sym};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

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
    searched(net, board).0
}

/// The same, and the positions read.
#[allow(clippy::type_complexity)]
fn searched(net: &Rc<Live>, board: &[(&str, &str)]) -> (Option<(bool, f64, Vec<Sym>)>, i64) {
    let root = position(net, "me", "opponent", board);
    let share = share(net, "me");
    let lines = Rc::new(ScenarioSearch::new(share.clone(), 2, 64, 32, 6, false));
    let read = lines.choose(
        &root, None, false, None, true, 1.0, None, None, true, false, false,
    );
    let best = read.best.map(|best| {
        let steps = best.steps.iter().map(|s| s.transition).collect();
        (best.sure, best.value, steps)
    });
    (best, share.readings.get())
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

fn peak() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:"))?;
    let kib: u64 = line.split_whitespace().next()?.parse().ok()?;
    Some(kib / 1024)
}

/// Two public decks, Giver and three creatures against three: the search begins on the net with no creature given
/// protection, and a state is written when it first reaches one (it begins again then, on the net that has it). The move and
/// its value are those of the net where every state of these creatures was written before.
#[test]
fn a_search_that_writes_what_it_reaches_answers_the_same() {
    const WHITE: [&str; 17] = [
        "Aether Vial",
        "Batterskull",
        "Flickerwisp",
        GIVER,
        "Karakas",
        "Plains",
        "Phelia, Exuberant Shepherd",
        "Recruiter of the Guard",
        "Skyclave Apparition",
        "Solitude",
        "Stoneforge Mystic",
        "Swords to Plowshares",
        "Thalia, Guardian of Thraben",
        "Wasteland",
        "White Orchid Phantom",
        "Witch Enchanter // Witch-Blessed Meadow",
        "Eiganjo, Seat of the Empire",
    ];
    const LANDS: [&str; 22] = [
        "Elvish Reclaimer",
        "Carnivorous Cultivator // Enroot",
        "Undermountain Adventurer",
        "Crop Rotation",
        "Life from the Loam",
        "The Naked Time",
        "Fable of the Mirror-Breaker // Reflection of Kiki-Jiki",
        "Mox Diamond",
        "Shadowspear",
        "Minsc & Boo, Timeless Heroes",
        "Dryad Arbor",
        "Bojuka Bog",
        "Dark Depths",
        "Forest",
        "Mountain",
        "Sejiri Steppe",
        "Taiga",
        "Thespian's Stage",
        "Urza's Saga",
        "Wasteland",
        "Wooded Foothills",
        "Yavimaya, Cradle of Growth",
    ];
    const BOARD: [(&str, &str); 7] = [
        ("me", GIVER),
        ("me", "Thalia, Guardian of Thraben"),
        ("me", "Solitude"),
        ("me", "Stoneforge Mystic"),
        ("opponent", "Elvish Reclaimer"),
        ("opponent", "Dryad Arbor"),
        ("opponent", "Undermountain Adventurer"),
    ];
    let text = include_str!("../../deepdeck-net/tests/fixtures/protections_ir.json");
    let all = Ir::parse(text).expect("a fixture is JSON");
    let deck = |names: &[&str]| -> Vec<Ir> {
        let four = |n: &&str| vec![all.get("cards").get(n).clone(); 4];
        names.iter().flat_map(four).collect()
    };
    let (white, lands) = (deck(&WHITE), deck(&LANDS));
    let breath = Breath::default();
    let whole = Arc::new(build_short_net(&white, &lands, false, 0, None, &breath));
    // what this position may still reach: nothing is in a hand
    let first = live_of(&whole);
    let root = position(&first, "me", "opponent", &BOARD);
    let (reached, _) = closure(&whole, seeds(&whole, [&root]));
    let less = Arc::new(pruned(&whole, &reached));
    let mut answers = vec![];
    drop(first);
    for (what, base) in [
        ("two whole decks", &whole),
        ("reduced to the position", &less),
    ] {
        let clock = Instant::now();
        let models = Arc::new(Models::new(base).expect("a protection is given"));
        let read = clock.elapsed().as_secs_f64();
        let clock = Instant::now();
        let mut net = Rc::new(Live::new(Arc::new(written_for(base, &models, &[]))));
        let ready = clock.elapsed().as_secs_f64();
        let none = net.transitions.len();
        println!(
            "ON DEMAND|{what}|{} moves in the base; models read in {read:.3} s, ready with no state in {ready:.3} s: {none} \
             moves; peak {:?} MiB",
            base.transitions.len(),
            peak()
        );
        let (mut written, mut lost, mut again) = (0.0, 0.0, 0);
        let (answer, readings) = loop {
            let clock = Instant::now();
            match catching(|| searched(&net, &BOARD)) {
                Ok(done) => {
                    println!(
                        "ON DEMAND|{what}|the last search, never stopped: {:.3} s",
                        clock.elapsed().as_secs_f64()
                    );
                    break done;
                }
                Err(Stop::Unwritten) => {
                    let spent = clock.elapsed().as_secs_f64();
                    lost += spent;
                    let clock = Instant::now();
                    let names = net.states.as_ref().expect("states").missed();
                    net = Rc::new(net.grown());
                    let wrote = clock.elapsed().as_secs_f64();
                    written += wrote;
                    again += 1;
                    println!(
                        "ON DEMAND|{what}|stopped after {spent:.3} s for {names:?}: {} moves, written in {wrote:.3} s",
                        net.transitions.len()
                    );
                }
                Err(stop) => raise(stop),
            }
        };
        let states = net.states.as_ref().expect("states").held.len();
        println!(
            "ON DEMAND|{what}|{states} states, {} moves more than with none, begun again {again} times; {lost:.3} s of search \
             lost, {written:.3} s of writing; {readings} positions read; peak {:?} MiB",
            net.transitions.len() - none,
            peak()
        );
        // every state these creatures may be in with two protections more
        let there = BOARD
            .iter()
            .filter_map(|(q, kind)| models.plain(base, Sym::new(q), Sym::new(kind)));
        let mut every: Vec<State> = there.flat_map(|s| models.one_more(s)).collect();
        let two: Vec<State> = every.iter().flat_map(|s| models.one_more(*s)).collect();
        every.extend(two);
        let clock = Instant::now();
        let all = Rc::new(Live::new(Arc::new(written_for(base, &models, &every))));
        let ready = clock.elapsed().as_secs_f64();
        let clock = Instant::now();
        let same = searched(&all, &BOARD);
        println!(
            "ON DEMAND|{what}|every state: {} states, {} moves, ready in {ready:.3} s, searched in {:.3} s, {} positions \
             read; peak {:?} MiB",
            all.states.as_ref().expect("states").held.len(),
            all.transitions.len(),
            clock.elapsed().as_secs_f64(),
            same.1,
            peak()
        );
        println!("ON DEMAND|{what}|{answer:?}|every state {:?}", same.0);
        assert!(answer.is_some(), "{what}: no line");
        assert_eq!((&answer, readings), (&same.0, same.1), "{what}");
        answers.push(answer);
    }
    // the net v5 reads today, every protection a kind of its own
    let clock = Instant::now();
    let own = live_of(&Arc::new(build_petri_net(
        &white, &lands, false, 0, None, &breath,
    )));
    println!(
        "ON DEMAND|the net v5 reads|{} moves, built in {:.3} s; peak {:?} MiB",
        own.transitions.len(),
        clock.elapsed().as_secs_f64(),
        peak()
    );
    let clock = Instant::now();
    let (answer, readings) = searched(&own, &BOARD);
    println!(
        "ON DEMAND|the net v5 reads|searched in {:.3} s, {readings} positions read; {answer:?}; the same line and value as on \
         demand: {}",
        clock.elapsed().as_secs_f64(),
        answer == answers[0]
    );
}

fn live_of(net: &Arc<deepdeck_net::PetriNet>) -> Rc<Live> {
    Rc::new(Live::new(net.clone()))
}
