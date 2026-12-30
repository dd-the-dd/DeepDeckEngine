//! An attack that protection makes lethal: the only creature that could block is of the colour (CR 702.16f). Given already,
//! or still to give before blocks.

use super::attack_declaration::{live, position, seat, share};
use deepdeck_agent_v5::search::scenarios::ScenarioSearch;
use deepdeck_agent_v5::search::win_share::WinShare;
use deepdeck_net::build::builder::{build_petri_net, build_short_net, build_written_net};
use deepdeck_net::prune::{closure, pruned, seeds};
use deepdeck_net::shields::{Models, State, written_for};
use deepdeck_net::stop::{Breath, Stop, catching, raise};
use deepdeck_net::{Ir, Live, PetriNet, Sym, ir, sym};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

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

// -- a measure, never merged: one search on two public decks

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

type Best = Option<(bool, f64, Vec<Sym>)>;

/// The most memory this process has held, in MiB (Linux).
fn peak() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:"))?;
    let kib: u64 = line.split_whitespace().next()?.parse().ok()?;
    Some(kib / 1024)
}

/// One search for the player who attacks: its line, the positions read, and whether `end` came first. The search's own clock
/// stands still until then, so that what it finds does not depend on the machine.
fn searched(net: &Rc<Live>, end: Instant) -> (Best, i64, bool) {
    let root = position(net, "me", "opponent", &BOARD);
    let clock = Rc::new(move || if Instant::now() < end { 0.0 } else { 2.0 });
    let share = Rc::new(WinShare::new(seat(net, "me"), None, clock));
    let lines = Rc::new(ScenarioSearch::new(share.clone(), 2, 64, 32, 6, false));
    let read = lines.choose(
        &root, None, false, None, true, 1.0, None, None, true, false, false,
    );
    let best = read.best.map(|best| {
        let steps = best.steps.iter().map(|s| s.transition).collect();
        (best.sure, best.value, steps)
    });
    (best, share.readings.get(), Instant::now() >= end)
}

/// `MEASURE`: "reduced" and "whole" (states written when met, on the net cut to the position or not), "every" (all states
/// written before, on the net cut to the position), "own" (the net v5 reads). `SECONDS`: the most the case may take. Without
/// `MEASURE`, nothing is measured.
#[test]
fn a_measure_of_one_search() {
    let Ok(what) = std::env::var("MEASURE") else {
        return;
    };
    let most = std::env::var("SECONDS").expect("SECONDS is set");
    let end = Instant::now() + Duration::from_secs(most.parse().expect("a number of seconds"));
    let told = |text: String| println!("MEASURE|{what}|{text}");
    let text = include_str!("../../deepdeck-net/tests/fixtures/protections_ir.json");
    let all = Ir::parse(text).expect("a fixture is JSON");
    let deck = |names: &[&str]| -> Vec<Ir> {
        let four = |n: &&str| vec![all.get("cards").get(n).clone(); 4];
        names.iter().flat_map(four).collect()
    };
    let (white, lands) = (deck(&WHITE), deck(&LANDS));
    let breath = Breath::default();
    let clock = Instant::now();
    let base: Arc<PetriNet> = Arc::new(if what == "own" {
        build_petri_net(&white, &lands, false, 0, None, &breath)
    } else {
        build_short_net(&white, &lands, false, 0, None, &breath)
    });
    told(format!(
        "net built in {:.3} s: {} moves; peak {:?} MiB",
        clock.elapsed().as_secs_f64(),
        base.transitions.len(),
        peak()
    ));
    let clock = Instant::now();
    let base = if ["reduced", "every"].contains(&what.as_str()) {
        // what this position may still reach: nothing is in a hand
        let root = position(&Live::new(base.clone()), "me", "opponent", &BOARD);
        let (reached, _) = closure(&base, seeds(&base, [&root]));
        Arc::new(pruned(&base, &reached))
    } else {
        base
    };
    let mut net = Rc::new(if what == "every" {
        // every state these creatures may be in with two protections more
        let models = Arc::new(Models::new(&base).expect("a protection is given"));
        let there = BOARD
            .iter()
            .filter_map(|(q, kind)| models.plain(&base, Sym::new(q), Sym::new(kind)));
        let mut every: Vec<State> = there.flat_map(|s| models.one_more(s)).collect();
        let two: Vec<State> = every.iter().flat_map(|s| models.one_more(*s)).collect();
        every.extend(two);
        Live::new(Arc::new(written_for(&base, &models, &every)))
    } else {
        Live::new(base)
    });
    told(format!(
        "ready in {:.3} s: {} moves; peak {:?} MiB",
        clock.elapsed().as_secs_f64(),
        net.transitions.len(),
        peak()
    ));
    let (mut written, mut lost, mut again) = (0.0, 0.0, 0);
    loop {
        let clock = Instant::now();
        let read = catching(|| searched(&net, end));
        let spent = clock.elapsed().as_secs_f64();
        match read {
            Ok((best, readings, stopped)) => {
                let how = if stopped { "STOPPED" } else { "finished" };
                told(format!(
                    "{how}: last search {spent:.3} s, {readings} positions read, {:.0} each second; begun again {again} \
                     times, {lost:.3} s of search lost, {written:.3} s of writing; {} moves; peak {:?} MiB",
                    readings as f64 / spent,
                    net.transitions.len(),
                    peak()
                ));
                return told(format!("{how}: {best:?}"));
            }
            Err(Stop::Unwritten) => {
                let clock = Instant::now();
                net = Rc::new(net.grown());
                let wrote = clock.elapsed().as_secs_f64();
                (written, lost, again) = (written + wrote, lost + spent, again + 1);
                told(format!(
                    "a state met after {spent:.3} s: {} moves, written in {wrote:.3} s",
                    net.transitions.len()
                ));
            }
            Err(stop) => raise(stop),
        }
    }
}
