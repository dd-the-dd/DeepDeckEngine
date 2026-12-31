//! What the first pass of the race proves: a line is lost only once my blocks and what I can still cast in their turn are read.

use crate::{Match, Printed, asked, at};
use deepdeck_agent_v5::race::game::{Leaves, Reading, weigh};
use deepdeck_agent_v5::race::read::{Deck, Reader};
use deepdeck_agent_v5::race::search::{Proven, Search, decide};
use deepdeck_agent_v5::search::comparator::observed_marking;
use deepdeck_net::{Ir, Live, Map, Marking, Sym, sym};
use serde_json::{Value, json};
use std::rc::Rc;

const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");
const JOLT: Printed = (
    "Quick Jolt",
    "Instant",
    "{R}",
    "",
    "Quick Jolt deals 3 damage to any target.",
);
const OGRE: Printed = ("Hill Brute", "Creature — Ogre", "{2}{R}", "3/3", "");
const WALL: Printed = ("Old Rampart", "Creature — Wall", "{2}", "0/4", "Defender");

/// My decision at this position of the Engine, my library named, and what reads it.
pub fn asked_at(
    cards: &Match,
    position: &Value,
    library: &[(&str, f64)],
) -> (Rc<Live>, Reader, Marking) {
    let net = cards.net();
    let mut found: Option<Marking> = None;
    cards.play(position, |state, request| {
        let raw = &asked(state, request).game.raw;
        found = Some(observed_marking(&net, raw, "me", None));
        None
    });
    let mut start = found.expect("a decision");
    // (the Engine shows a test the order of my library: I do not know it)
    let order: Vec<Sym> = start
        .iter()
        .map(|(p, _)| p)
        .filter(|p| p.starts_with("top:"))
        .collect();
    for place in order
        .into_iter()
        .chain([sym!("known:me"), sym!("libSeen:me")])
    {
        start.set(place, 0.0);
    }
    for (name, n) in library {
        start.set(sym!("lib:me:{name}"), *n);
    }
    let decks = cards.lists().map(|list| {
        let names = list.iter().map(|c| Sym::from(c.get("name").py_str()));
        Deck {
            counts: names.map(|n| (n, 20)).collect::<Map<Sym, i64>>(),
            cards: list,
            lines: None,
        }
    });
    let reader = Reader::new(net.clone(), "me".into(), [&decks[0], &decks[1]]);
    (net, reader, start)
}

/// The race read from my main phase: a creature of theirs attacks for all my life next turn.
fn read_at(cards: &Match, there: &[Value], hand: &[Value]) -> Ir {
    let library: Vec<Value> = vec![at("Mountain", json!({})); 12];
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 3, "battlefield": there, "hand": hand, "library": library.clone()},
        {"playerId": "opponent", "life": 20, "battlefield": [at("Hill Brute", json!({}))], "library": library.clone()},
    ]});
    let (net, reader, start) = asked_at(cards, &position, &[("Mountain", 12.0)]);
    decide(&net, &reader, &start, 2, 40.0, 12_000)
}

/// The two plans, so many turns read, so many positions of each horizon at most.
fn reading(rounds: u8, positions: usize, alone: bool) -> Reading {
    Reading {
        rounds,
        seconds: 60.0,
        positions,
        alone,
        apart: false,
        leaves: Leaves::default(),
        cores: 1,
    }
}

/// The proven ceiling of each move, by what its name holds.
fn ceiling(read: &Ir, holds: &[&str]) -> Vec<f64> {
    let moves = read.get("moves").items().iter();
    let named = moves.filter(|m| {
        let name = m.get("move").text();
        holds.iter().all(|part| name.contains(part))
    });
    named
        .map(|m| m.get("sure").items()[1].num().expect("a number"))
        .collect()
}

#[test]
fn only_the_moves_that_leave_no_answer_are_proven_lost() {
    let cards = Match::new(&[MOUNTAIN, JOLT, WALL], &[MOUNTAIN, OGRE]);
    let hand = [at("Quick Jolt", json!({}))];
    let read = read_at(&cards, &[at("Mountain", json!({}))], &hand);
    let all = read.json(false);
    // at the creature now, or kept for its attack: I live
    assert_eq!(ceiling(&read, &["pass"]), [1.0], "{all}");
    assert_eq!(ceiling(&read, &["Hill Brute"]), [1.0], "{all}");
    // at its player: it attacks and I am dead
    let spent = ceiling(&read, &["Quick Jolt"]);
    assert_eq!(
        spent.iter().filter(|c| **c == 0.0).count(),
        spent.len() - 1,
        "{all}"
    );
    assert!(spent.len() > 1, "{all}");
}

#[test]
fn a_block_keeps_a_line_alive_and_nothing_at_all_loses_it() {
    let cards = Match::new(&[MOUNTAIN, JOLT, WALL], &[MOUNTAIN, OGRE]);
    // (a land to play, so that there is something to decide)
    let land = [at("Mountain", json!({}))];
    let blocked = read_at(&cards, &[at("Old Rampart", json!({}))], &land);
    assert_eq!(
        ceiling(&blocked, &["pass"]),
        [1.0],
        "{}",
        blocked.json(false)
    );
    // (the blocked combat is read to its end)
    assert!(
        blocked.json(false).contains("\"stuck\": {}"),
        "{}",
        blocked.json(false)
    );
    let lost = read_at(&cards, &[at("Mountain", json!({}))], &land);
    let of = lost.get("sure").items().to_vec();
    assert_eq!(of[1].num(), Some(0.0), "{}", lost.json(false));
    // and the first pass was enough
    let first = lost.get("passes").items()[0].clone();
    let closed = ceiling(&first, &[""]);
    assert!(
        !closed.is_empty() && closed.iter().all(|c| *c == 0.0),
        "{}",
        first.json(false)
    );
}

/// Moonshadow's text, a land that goes to the graveyard for next to nothing, and damage at any time.
const SHADE: Printed = (
    "Paling Shade",
    "Creature — Elemental",
    "{B}",
    "7/7",
    "This creature enters with six -1/-1 counters on it.\nWhenever one or more permanent cards are put into your graveyard from anywhere while this creature has a -1/-1 counter on it, remove a -1/-1 counter from this creature.",
);
const QUARRY: Printed = (
    "Spent Quarry",
    "Land",
    "",
    "",
    "{T}, Sacrifice this land: You gain 1 life.",
);
const DART: Printed = (
    "Iron Dart",
    "Instant",
    "{R}",
    "",
    "Iron Dart deals 3 damage to target creature.",
);
const HAWK: Printed = (
    "Cinder Hawk",
    "Creature — Bird",
    "{R}{R}",
    "3/1",
    "Flying, haste",
);

#[test]
fn an_answer_they_do_not_see_is_worth_more_kept_until_they_have_spent() {
    // the Shade is a 3/3 and one land away from being a 4/4: the Dart now fails, for they answer it with that land. Kept, it
    // kills the Shade once the land is spent, before it has grown. They spend it because I seldom hold the Dart; when they see
    // it they wait, and I need a Hawk
    let cards = Match::new(&[MOUNTAIN, DART, HAWK], &[MOUNTAIN, SHADE, QUARRY]);
    let mine: Vec<Value> = [("Cinder Hawk", 6), ("Mountain", 3), ("Iron Dart", 1)]
        .iter()
        .flat_map(|(name, n)| vec![at(name, json!({})); *n])
        .collect();
    let theirs = vec![at("Mountain", json!({})); 12];
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 4, "hand": [at("Iron Dart", json!({}))], "library": mine,
         "battlefield": [at("Mountain", json!({})), at("Mountain", json!({})), at("Cinder Hawk", json!({}))]},
        {"playerId": "opponent", "life": 9, "library": theirs,
         "battlefield": [at("Paling Shade", json!({"counters": {"-1/-1": 4}})), at("Spent Quarry", json!({}))]},
    ]});
    let library = [("Cinder Hawk", 6.0), ("Mountain", 3.0), ("Iron Dart", 1.0)];
    let (net, reader, start) = asked_at(&cards, &position, &library);
    let read = |alone| weigh(&net, &reader, &start, reading(2, 2_500, alone));
    let (kept, seen) = (read(false), read(true));
    let value = |of: &Ir, part: &str| {
        let moves = of.get("moves").items().iter();
        let mut named = moves.filter(|m| m.get("move").text().contains(part));
        named
            .next()
            .and_then(|m| m.get("value").num())
            .expect("the move")
    };
    let all = format!("{}\n{}", kept.json(false), seen.json(false));
    assert!(
        value(&kept, "pass") > value(&kept, "Paling Shade") + 0.2,
        "{all}"
    );
    // not knowing never helps them, once both plans are solved: what either side could still gain must be small
    for of in [&kept, &seen] {
        let slack = of.get("slack").items().iter().filter_map(|x| x.num());
        assert!(slack.fold(0.0, f64::max) < 0.05, "not solved: {all}");
    }
    assert!(value(&kept, "pass") >= value(&seen, "pass") - 0.01, "{all}");
}

const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const DENIAL: Printed = ("Flat Denial", "Instant", "{U}", "", "Counter target spell.");
const SLOW: Printed = (
    "Slow Jolt",
    "Sorcery",
    "{R}",
    "",
    "Slow Jolt deals 3 damage to any target.",
);
const BALM: Printed = ("Cold Balm", "Instant", "{U}", "", "You gain 3 life.");

#[test]
fn their_plays_ranked_are_worth_what_all_their_hands_are() {
    // the Jolt wins now unless they hold one of the four cards that stop it, two cards out of twelve; else I am dead
    let cards = Match::new(&[MOUNTAIN, JOLT], &[ISLAND, OGRE, DENIAL, BALM]);
    let theirs: Vec<Value> = [("Flat Denial", 2), ("Cold Balm", 2), ("Island", 6)]
        .iter()
        .flat_map(|(name, n)| vec![at(name, json!({})); *n])
        .collect();
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 3, "hand": [at("Quick Jolt", json!({}))], "library": vec![at("Mountain", json!({})); 12],
         "battlefield": [at("Mountain", json!({}))]},
        {"playerId": "opponent", "life": 3, "library": theirs, "hand": [at("Island", json!({})), at("Island", json!({}))],
         "battlefield": [at("Hill Brute", json!({})), at("Island", json!({}))]},
    ]});
    let (net, reader, mut start) = asked_at(&cards, &position, &[("Mountain", 12.0)]);
    // (two cards I do not see: the position of the Engine names them)
    start.set("hand:opponent:Island".into(), 0.0);
    for (name, n) in [("Flat Denial", 2.0), ("Cold Balm", 2.0), ("Island", 8.0)] {
        start.set(sym!("lib:opponent:{name}"), n);
    }
    let read = |deals: bool| {
        let asked = reader.asked(&start);
        let mut search = Search::new(net.clone(), &reader, &asked, 2, None, Proven::default());
        if deals {
            search.deal(true);
        }
        search.run(&|s| s.positions() >= 60_000);
        search.told()
    };
    let (ranked, dealt) = (read(false), read(true));
    let all = format!("{}\n{}", ranked.json(false), dealt.json(false));
    let best = |of: &Ir| of.get("seen").num().expect("read");
    let none = 8.0 * 7.0 / (12.0 * 11.0);
    assert!((best(&ranked) - none).abs() < 1e-3, "{none} {all}");
    assert!((best(&ranked) - best(&dealt)).abs() < 1e-3, "{all}");
    // what is called proven holds the value read hand by hand, move by move
    for of in [&ranked, &dealt] {
        for one in of.get("moves").items() {
            let same = |m: &&Ir| m.get("move").text() == one.get("move").text();
            let whole = dealt
                .get("moves")
                .items()
                .iter()
                .find(same)
                .expect("the same moves");
            let sure = one.get("sure").items();
            let (low, high) = (
                sure[0].num().expect("a floor"),
                sure[1].num().expect("a ceiling"),
            );
            if let Some(value) = whole.get("seen").num() {
                assert!(low - 1e-3 <= value && value <= high + 1e-3, "{all}");
            }
        }
    }
    let opened = |of: &Ir| of.get("opened").num().expect("a count");
    assert!(opened(&ranked) < opened(&dealt), "{all}");
}

const WELL: Printed = (
    "Sunken Well",
    "Land",
    "",
    "",
    "{T}, Sacrifice this land: Target creature you control gets +1/+1 until end of turn.\n{T}, Sacrifice this land: Draw a card.",
);
const SPARK: Printed = (
    "Stray Spark",
    "Instant",
    "{0}",
    "",
    "Stray Spark deals 4 damage to any target.",
);

/// I win next turn. In theirs the Brute deals 3 of my 4 life, and their Well either makes it 4 or draws a card; two of the four
/// cards of their library are Sparks, which win at once. By hand: half the time the card of their turn is a Spark. If not, they
/// grow the Brute, which wins unless I answer with the Dart, or they draw, and win with 2 cards of the 3 left.
/// They see the Dart: they draw, 1/2 x 1/3; they see that it is a land: they grow it, and I lose. They do not see it, and I hold
/// it with odds q: growing leaves me q, drawing 1/3. At q = 1/5 they grow it: 1/2 with the Dart, nothing without. At q = 3/5 they
/// draw: 1/6 with either.
/// The best of my moves with this card in hand, the Darts being so many of my five unseen cards.
fn hidden_answer(darts: i32, hand: &str, alone: bool, positions: usize) -> (f64, String) {
    let cards = Match::new(&[MOUNTAIN, DART, HAWK], &[ISLAND, OGRE, WELL, SPARK]);
    let mut library = vec![("Iron Dart", darts), ("Mountain", 5 - darts)];
    library
        .iter_mut()
        .filter(|c| c.0 == hand)
        .for_each(|c| c.1 -= 1);
    let of = |list: &[(&str, i32)]| -> Vec<Value> {
        let cards = list.iter().flat_map(|(name, n)| vec![*name; *n as usize]);
        cards.map(|name| at(name, json!({}))).collect()
    };
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "postcombatMain", "players": [
        {"playerId": "me", "life": 4, "hand": [at(hand, json!({}))], "library": of(&library),
         "battlefield": [at("Mountain", json!({})), at("Cinder Hawk", json!({"tapped": true}))]},
        {"playerId": "opponent", "life": 3, "library": of(&[("Stray Spark", 2), ("Island", 2)]),
         "battlefield": [at("Hill Brute", json!({})), at("Sunken Well", json!({}))]},
    ]});
    let named: Vec<(&str, f64)> = library.iter().map(|(c, n)| (*c, f64::from(*n))).collect();
    let (net, reader, mut start) = asked_at(&cards, &position, &named);
    for name in ["Stray Spark", "Island"] {
        start.set(sym!("lib:opponent:{name}"), 2.0);
    }
    // (some ninety thousand positions up to the end of their turn when my hand is hidden)
    let how = Reading {
        seconds: 240.0,
        ..reading(2, positions, alone)
    };
    let read = weigh(&net, &reader, &start, how);
    let best = read
        .get("moves")
        .items()
        .iter()
        .filter_map(|m| m.get("value").num());
    (best.fold(0.0, f64::max), read.json(false))
}

#[test]
fn a_hidden_answer_is_worth_what_it_is_by_hand() {
    let (hidden, told) = hidden_answer(1, "Iron Dart", false, 150_000);
    assert!((hidden - 1.0 / 2.0).abs() < 0.01, "{told}");
    let (shown, told) = hidden_answer(1, "Iron Dart", true, 150_000);
    assert!((shown - 1.0 / 6.0).abs() < 0.01, "{told}");
}

#[test]
fn hands_that_differ_by_what_nothing_needs_are_worth_what_each_is() {
    // they hold two cards of four: one of the answers, both, or none; I may hold a Jolt or a land. A player who chose before
    // knowing all it holds would not play as one who knows
    let there = ["Hill Brute", "Island", "Mountain"];
    let hidden = [("Island", 2), ("Flat Denial", 1), ("Cold Balm", 1)];
    merged_is_whole(3, &MINE, &there[..2], &hidden);
    // the counterspell is asked for now, by nothing for a while, then again in their turn, with a card only then asked for: hands
    // taken for one in between are two again
    let hidden = [("Island", 2), ("Flat Denial", 1), ("Slow Jolt", 2)];
    merged_is_whole(6, &MINE, &there, &hidden);
    // the counterspell is cast from the hand or, once milled, from the graveyard, and the library may be left empty
    let there = ["Hill Brute", "Island", "Island"];
    let hidden = [("Grave Denial", 2), ("Blue Sift", 2)];
    merged_is_whole(3, &MINE, &there, &hidden);
    // one card in their hand and the other in their library: the one they draw is no longer there
    let there = ["Hill Brute", "Island", "Island"];
    merged_is_whole(3, &MINE, &there, &[("Grave Denial", 1), ("Blue Sift", 1)]);
    // cards that nothing asks for, one or the other left without a name where the reading ends on an estimate: it is worth the mean
    // of what they are worth
    let mine = [("Mountain", 3), ("Quick Jolt", 2), ("Great Wurm", 2)];
    let hidden = [
        ("Flat Denial", 2),
        ("Cold Balm", 1),
        ("Great Wurm", 2),
        ("Greater Wurm", 2),
        ("Island", 2),
    ];
    merged_is_whole(3, &mine, &there[..2], &hidden);
}
const MINE: [(&str, usize); 2] = [("Mountain", 2), ("Quick Jolt", 1)];
/// My life, my library, what they have in play, and the cards of theirs I do not see, as many as the first copies in their hand.
fn merged_is_whole(life: i32, mine: &[(&str, usize)], there: &[&str], hidden: &[(&str, usize)]) {
    let grave = "Counter target spell.\nYou may cast this card from your graveyard.";
    let wurm = ("Great Wurm", "Creature — Wurm", "{6}{G}{G}", "8/8", "");
    let theirs = [
        ISLAND,
        MOUNTAIN,
        OGRE,
        DENIAL,
        BALM,
        SLOW,
        ("Grave Denial", "Instant", "{U}", "", grave),
        ("Blue Sift", "Instant", "{U}", "", "Mill two cards."),
        wurm,
        ("Greater Wurm", "Creature — Wurm", "{7}{G}{G}", "9/9", ""),
    ];
    let cards = Match::new(&[MOUNTAIN, JOLT, wurm], &theirs);
    let of = |list: &[(&str, usize)]| -> Vec<Value> {
        let cards = list.iter().flat_map(|(name, n)| vec![*name; *n]);
        cards.map(|name| at(name, json!({}))).collect()
    };
    let there: Vec<(&str, usize)> = there.iter().map(|c| (*c, 1)).collect();
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": life, "hand": of(&[("Quick Jolt", 1)]), "library": of(mine),
         "battlefield": of(&[("Mountain", 1)])},
        {"playerId": "opponent", "life": 3, "hand": of(&hidden[..1]), "battlefield": of(&there), "library": of(&hidden[1..])},
    ]});
    let library: Vec<(&str, f64)> = mine.iter().map(|(c, n)| (*c, *n as f64)).collect();
    let (net, reader, mut start) = asked_at(&cards, &position, &library);
    for (name, n) in hidden {
        start.set(sym!("hand:opponent:{name}"), 0.0);
        start.set(sym!("lib:opponent:{name}"), *n as f64);
    }
    for alone in [true, false] {
        let read = |apart, cores, leaves| {
            let how = Reading {
                apart,
                cores,
                leaves,
                ..reading(2, 400_000, alone)
            };
            weigh(&net, &reader, &start, how)
        };
        let [merged, whole] = [false, true].map(|apart| read(apart, 1, Leaves::Precise));
        // (the estimates shared out among several threads are the same)
        let shared = read(false, 3, Leaves::Precise);
        // (what was read quickly is told apart)
        let quick = read(false, 1, Leaves::Quick);
        let told = [&merged, &whole, &shared, &quick].map(|r| r.json(false));
        let told = told.join("\n");
        for (of, sure) in [(&merged, true), (&quick, false)] {
            let last = of.get("horizons").items().last().expect("one").clone();
            let [precise, quick] =
                ["read", "readQuick"].map(|k| last.get(k).num().expect("a share"));
            assert!((precise + quick - 1.0).abs() < 0.01, "{told}");
            assert!(!sure || quick == 0.0, "{told}");
        }
        let best = |of: &Ir| {
            assert_eq!(of.get("horizon").num(), Some(2.0), "not all read: {told}");
            let moves = of.get("moves").items().iter();
            let all = moves.filter_map(|m| m.get("value").num());
            all.fold(0.0, f64::max)
        };
        assert!((best(&merged) - best(&whole)).abs() < 0.01, "{told}");
        assert!((best(&merged) - best(&shared)).abs() < 0.01, "{told}");
    }
}

const WILL: Printed = (
    "Stern Refusal",
    "Instant",
    "{3}{U}{U}",
    "",
    "You may pay 1 life and exile a blue card from your hand rather than pay this spell's mana cost.\nCounter target spell.",
);
const DRAKE: Printed = ("Tide Drake", "Creature — Drake", "{4}{U}", "3/3", "");

#[test]
fn a_free_counterspell_needs_a_card_that_pays_for_it() {
    // the Jolt wins now, else I am dead. They hold three cards of ten: the Refusal is one of the ten, and two others are blue. 36
    // hands of 120 hold it, 15 of these a blue card as well: 12.5 %, and not 30 %
    let cards = Match::new(&[MOUNTAIN, JOLT], &[MOUNTAIN, OGRE, WILL, DRAKE]);
    let of = |list: &[(&str, usize)]| -> Vec<Value> {
        let cards = list.iter().flat_map(|(name, n)| vec![*name; *n]);
        cards.map(|name| at(name, json!({}))).collect()
    };
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 3, "hand": of(&[("Quick Jolt", 1)]), "library": of(&[("Mountain", 4)]),
         "battlefield": of(&[("Mountain", 1)])},
        {"playerId": "opponent", "life": 3, "hand": of(&[("Mountain", 3)]), "battlefield": of(&[("Hill Brute", 1)]),
         "library": of(&[("Stern Refusal", 1), ("Tide Drake", 2), ("Mountain", 4)])},
    ]});
    let (net, reader, mut start) = asked_at(&cards, &position, &[("Mountain", 4.0)]);
    start.set("hand:opponent:Mountain".into(), 0.0);
    for (name, n) in [
        ("Stern Refusal", 1.0),
        ("Tide Drake", 2.0),
        ("Mountain", 7.0),
    ] {
        start.set(sym!("lib:opponent:{name}"), n);
    }
    for apart in [false, true] {
        let how = Reading {
            apart,
            ..reading(2, 100_000, true)
        };
        let read = weigh(&net, &reader, &start, how);
        let moves = read.get("moves").items().iter();
        let best = moves.filter_map(|m| m.get("value").num());
        let best = best.fold(0.0, f64::max);
        assert!((best - 0.875).abs() < 0.01, "{best} {}", read.json(false));
    }
}

#[test]
fn each_player_is_asked_at_every_moment_something_can_be_done() {
    // each holds an instant with its mana, and I attack with a Hawk
    let cards = Match::new(&[MOUNTAIN, JOLT, HAWK], &[ISLAND, WELL]);
    let library = vec![at("Mountain", json!({})); 12];
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": [at("Quick Jolt", json!({}))], "library": library,
         "battlefield": [at("Mountain", json!({})), at("Cinder Hawk", json!({}))]},
        {"playerId": "opponent", "life": 20, "library": vec![at("Island", json!({})); 12],
         "battlefield": [at("Sunken Well", json!({}))]},
    ]});
    let (net, reader, mut start) = asked_at(&cards, &position, &[("Mountain", 12.0)]);
    start.set(sym!("lib:opponent:Island"), 12.0);
    let search = Search::new(
        net,
        &reader,
        &reader.asked(&start),
        2,
        None,
        Proven::default(),
    );
    let asked = search.moments(&|name| name.starts_with("attack:"));
    let told: Vec<String> = asked
        .iter()
        .map(|(who, step)| format!("{who} {step}"))
        .collect();
    // (left out: what is the same moment as the next one of that player, nothing having changed)
    let expected = [
        "me main1",
        "opponent beginCombat",
        "me beginCombat",
        "me declareAttackers",
        "me declareAttackers",
        "opponent declareBlockers",
        "me declareBlockers",
        "opponent combatDamage",
        "me main2",
        "opponent end",
        "me end",
        "opponent upkeep",
        "me upkeep",
        "me draw",
        "opponent main1",
        "me beginCombat",
        "opponent beginCombat",
        "opponent main2",
        "me end",
        "opponent end",
    ];
    assert_eq!(told[..expected.len()], expected);
}

#[test]
fn a_second_answer_comes_as_often_as_over_all_their_hands() {
    // one of my two Jolts is enough, and I am dead next turn: they need two Denials in two cards out of twelve, four of them
    // Denials. By hand 1 - 6/66; one Denial seen and one card drawn from the eleven left would make it 1 - 38/66 x 3/11
    let cards = Match::new(&[MOUNTAIN, JOLT], &[ISLAND, OGRE, DENIAL]);
    let theirs: Vec<Value> = [("Flat Denial", 4), ("Island", 6)]
        .iter()
        .flat_map(|(name, n)| vec![at(name, json!({})); *n])
        .collect();
    let two = |name: &str| vec![at(name, json!({})); 2];
    let brute = at("Hill Brute", json!({}));
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 3, "hand": two("Quick Jolt"), "library": vec![at("Mountain", json!({})); 12],
         "battlefield": two("Mountain")},
        {"playerId": "opponent", "life": 3, "library": theirs, "hand": two("Island"),
         "battlefield": [brute, at("Island", json!({})), at("Island", json!({}))]},
    ]});
    let (net, reader, mut start) = asked_at(&cards, &position, &[("Mountain", 12.0)]);
    start.set("hand:opponent:Island".into(), 0.0);
    for (name, n) in [("Flat Denial", 4.0), ("Island", 8.0)] {
        start.set(sym!("lib:opponent:{name}"), n);
    }
    let right = 60.0 / 66.0;
    let best = |read: &Ir, value: &str| {
        let moves = read.get("moves").items().iter();
        let all = moves.filter_map(|m| m.get(value).num());
        all.fold(0.0, f64::max)
    };
    let asked = reader.asked(&start);
    let mut search = Search::new(net.clone(), &reader, &asked, 2, None, Proven::default());
    search.run(&|s| s.positions() >= 20_000);
    let read = search.told();
    assert!(
        (best(&read, "seen") - right).abs() < 1e-3,
        "{}",
        read.json(false)
    );
    // against plans, all of it read: nothing is left to a position before the end of a line
    let whole = weigh(&net, &reader, &start, reading(2, 60_000, true));
    let told = whole.json(false);
    assert!((best(&whole, "value") - right).abs() < 1e-3, "{told}");
    assert_eq!(whole.get("horizon").num(), Some(2.0), "{told}");
    assert_eq!(whole.get("waiting").num(), Some(0.0), "{told}");
}

/// I have this turn to win: all they hold is a Jolt cast at sorcery speed, and I am at 3. My hand, my library, what is in my
/// graveyard, my lands. The game read by cells, and the one that names every card.
fn this_turn(
    hand: &[&str],
    library: &[(&str, usize)],
    graveyard: &[&str],
    lands: &[&str],
) -> [Ir; 2] {
    let mine: [Printed; 12] = [
        MOUNTAIN,
        ISLAND,
        JOLT,
        OGRE,
        ("Deep Sift", "Instant", "{R}", "", "Mill two cards."),
        ("Grave Sift", "Instant", "{R}", "", "Mill a card."),
        (
            "Ash Jolt",
            "Instant",
            "{R}",
            "",
            "Ash Jolt deals 3 damage to any target.\nYou may cast this card from your graveyard.",
        ),
        (
            "Grave Heat",
            "Instant",
            "{R}",
            "",
            "Grave Heat deals 1 damage to any target.\nDelirium — Grave Heat deals 3 damage instead if there are four or more card types among cards in your graveyard.",
        ),
        ("Slow Study", "Sorcery", "{3}{R}", "", "Delve\nDraw a card."),
        SPARK,
        (
            "Brainstorm",
            "Instant",
            "{U}",
            "",
            "Draw three cards, then put two cards from your hand on top of your library in any order.",
        ),
        (
            "Burnt Shore",
            "Land",
            "",
            "",
            "{T}, Pay 1 life, Sacrifice this land: Search your library for a Mountain card, put it onto the battlefield, then shuffle.",
        ),
    ];
    let cards = Match::new(&mine, &[MOUNTAIN, SLOW]);
    let one = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    let all: Vec<&str> = library.iter().flat_map(|(c, n)| vec![*c; *n]).collect();
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 3, "hand": one(hand), "library": one(&all), "graveyard": one(graveyard),
         "battlefield": one(lands)},
        {"playerId": "opponent", "life": 3, "hand": one(&["Slow Jolt"]), "library": one(&["Slow Jolt"; 5]),
         "battlefield": one(&["Mountain"])},
    ]});
    let named: Vec<(&str, f64)> = library.iter().map(|(c, n)| (*c, *n as f64)).collect();
    let (net, reader, mut start) = asked_at(&cards, &position, &named);
    start.set("hand:opponent:Slow Jolt".into(), 0.0);
    start.set("lib:opponent:Slow Jolt".into(), 6.0);
    [false, true].map(|apart| {
        let how = Reading {
            apart,
            ..reading(2, 60_000, true)
        };
        weigh(&net, &reader, &start, how)
    })
}

/// Both games, read to the end of their turn, give this value.
fn both(read: &[Ir; 2], right: f64) {
    for of in read {
        let told = of.json(false);
        assert_eq!(of.get("horizon").num(), Some(2.0), "not all read: {told}");
        let moves = of.get("moves").items().iter();
        let best = moves.filter_map(|m| m.get("value").num());
        let best = best.fold(0.0, f64::max);
        assert!((best - right).abs() < 0.01, "{right} {told}");
    }
}

#[test]
fn a_milled_card_is_worth_what_it_is_by_hand() {
    // two of eight cards are cast from the graveyard, two are milled
    let library = [("Mountain", 3), ("Ash Jolt", 2), ("Hill Brute", 3)];
    let read = this_turn(&["Deep Sift"], &library, &[], &["Mountain"; 2]);
    both(&read, 1.0 - 30.0 / 56.0);
    let [cells, names] = read.map(|r| r.get("opened").num().expect("a count"));
    assert!(cells < names, "{cells} {names}");
    // three types are there: three creatures of eight cards make the fourth
    let library = [("Mountain", 5), ("Hill Brute", 3)];
    let there = ["Mountain", "Slow Study", "Quick Jolt"];
    let hand = ["Grave Sift", "Grave Heat"];
    both(
        &this_turn(&hand, &library, &there, &["Mountain"; 2]),
        3.0 / 8.0,
    );
}

#[test]
fn a_card_put_back_is_known_until_the_library_is_shuffled() {
    // the Spark is one of six cards and Brainstorm sees three, then pays for the other draw from the graveyard: if the Spark was
    // not there, that draw is a card put back
    let library = [("Mountain", 1), ("Stray Spark", 1), ("Hill Brute", 4)];
    let hand = ["Brainstorm", "Slow Study"];
    let lands = ["Mountain", "Mountain", "Mountain", "Island"];
    both(&this_turn(&hand, &library, &[], &lands), 1.0 / 2.0);
    // this land takes the Mountain and shuffles: the draw is one of the four left. Taken first it would be 3/5
    let lands = ["Mountain", "Island", "Burnt Shore"];
    let after = 1.0 / 2.0 + 1.0 / 2.0 / 4.0;
    both(&this_turn(&hand, &library, &[], &lands), after);
}
