//! What the race reads of a card is what the net does with it: its size once there, what makes it grow, what an answer cannot take.

use crate::race_answers::asked_at;
use crate::{Match, Printed, at};
use deepdeck_agent_v5::race::duel::{Brake, Card, When};
use serde_json::json;

const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");
const SHADE: Printed = (
    "Fading Husk",
    "Creature — Shade",
    "{B}",
    "5/5",
    "This creature enters with three -1/-1 counters on it.\nWhenever one or more permanent cards are put into your graveyard from anywhere, remove a -1/-1 counter from this creature.",
);
const DIGGER: Printed = (
    "Old Digger",
    "Creature — Zombie",
    "{B}",
    "1/1",
    "When this creature enters, mill three cards.",
);
const SCHOLAR: Printed = (
    "Raging Scholar",
    "Creature — Human Shaman",
    "{B}",
    "1/1",
    "Delirium — As long as there are four or more card types among cards in your graveyard, this creature gets +2/+2 and has flying.",
);
const WARD: Printed = (
    "Quiet Ward",
    "Enchantment",
    "{1}",
    "",
    "If a card would be put into an opponent's graveyard from anywhere, exile it instead.",
);
const BARGE: Printed = ("Old Barge", "Artifact", "{1}", "", "");
const OATH: Printed = ("Old Oath", "Enchantment", "{1}", "", "");
const JOLT: Printed = (
    "Quick Jolt",
    "Instant",
    "{B}",
    "",
    "Quick Jolt deals 3 damage to target creature.",
);
const CUT: Printed = (
    "Clean Cut",
    "Instant",
    "{1}{B}",
    "",
    "Destroy target nonblack creature.",
);
const SCOLD: Printed = (
    "Red Scolding",
    "Instant",
    "{B}",
    "",
    "Counter target spell if it's black.",
);
const WANDER: Printed = ("Far Wanderer", "Creature — Bear", "{1}{G}", "2/2", "");
const GIANT: Printed = ("Far Giant", "Creature — Giant", "{1}{G}", "6/6", "");

/// These cards of mine, then of theirs, as they are read on an empty table of mine with these held.
fn read(mine: &[Printed], theirs: &[Printed], held: &[&str]) -> impl Fn(usize, &str) -> Card {
    let cards = Match::new(mine, theirs);
    let hand: Vec<_> = held.iter().map(|n| at(n, json!({}))).collect();
    let library = vec![at("Swamp", json!({})); 12];
    let there = [at("Swamp", json!({})), at("Swamp", json!({}))];
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": there, "hand": hand, "library": library.clone()},
        {"playerId": "opponent", "life": 20, "battlefield": [], "library": library},
    ]});
    let (_, reader, start) = asked_at(&cards, &position, &[("Swamp", 12.0)]);
    let read = reader.position(&start);
    move |side, name| {
        let rank = reader.names(side).iter().position(|n| n.as_str() == name);
        read.tables[side].cards[rank.expect("a card of the list")].clone()
    }
}

#[test]
fn a_creature_that_loses_its_counters_is_read_at_its_size_and_at_what_it_becomes() {
    let of = read(
        &[SWAMP, SHADE, DIGGER, JOLT],
        &[SWAMP, WARD],
        &["Fading Husk"],
    );
    let husk = of(0, "Fading Husk");
    assert_eq!(husk.body.map(|b| (b.power, b.toughness)), Some((2.0, 2.0)));
    let grows = husk.grows.expect("it grows");
    assert_eq!((grows.each, grows.to, grows.yard), (1.0, 5.0, true));
    // what fills the graveyard feeds it, a spell that is no permanent does not
    let digger = of(0, "Old Digger");
    assert_eq!(digger.mills, 3);
    assert_ne!(grows.by, 0);
    assert_eq!(of(0, "Quick Jolt").grows, None);
}

#[test]
fn a_creature_that_wants_card_types_is_read_with_how_many() {
    let of = read(
        &[SWAMP, SCHOLAR, JOLT, BARGE, OATH],
        &[SWAMP],
        &["Raging Scholar"],
    );
    let scholar = of(0, "Raging Scholar");
    assert_eq!(scholar.body.map(|b| b.power), Some(1.0));
    let grown = scholar.grown.expect("it changes");
    assert_eq!((grown.body.power, grown.when), (3.0, When::Types(4)));
    assert!(grown.body.flies);
    let types = ["Quick Jolt", "Old Barge", "Old Oath"].map(|n| of(0, n).types);
    assert!(types.iter().all(|t| t.count_ones() == 1), "{types:?}");
    assert!(of(0, "Quick Jolt").bins && !of(0, "Old Barge").bins);
}

#[test]
fn an_answer_is_read_with_what_it_cannot_take() {
    let of = read(
        &[SWAMP, JOLT, CUT, SCOLD],
        &[SWAMP, SCHOLAR, WANDER, GIANT],
        &["Quick Jolt", "Clean Cut", "Swamp"],
    );
    assert_eq!(of(0, "Quick Jolt").brake, Some(Brake::Kill { upto: 3.0 }));
    let cut = of(0, "Clean Cut");
    assert_eq!(
        cut.brake,
        Some(Brake::Kill {
            upto: f64::INFINITY
        })
    );
    // (the black one alone is out of its reach)
    assert_eq!(cut.misses.count_ones(), 1);
    assert_eq!(of(0, "Quick Jolt").misses, 0);
    // one that counters what is black only does nothing to the three others: the land, the Bear, the Giant
    assert_eq!(of(0, "Red Scolding").misses.count_ones(), 3);
}

const SEEKER: Printed = (
    "Careful Seeker",
    "Creature — Goblin",
    "{B}",
    "1/1",
    "When this creature enters, you may search your library for an artifact card, put it into your graveyard, then shuffle.",
);
const DROPPER: Printed = (
    "Careless Dropper",
    "Creature — Goblin",
    "{B}",
    "1/1",
    "{T}: Draw a card, then discard a card.",
);

#[test]
fn what_a_card_does_on_entering_is_behind_it_once_it_is_there() {
    let of = read(
        &[SWAMP, SEEKER, DROPPER, BARGE],
        &[SWAMP],
        &["Careful Seeker"],
    );
    assert!(of(0, "Careful Seeker").spent);
    assert!(!of(0, "Careless Dropper").spent && !of(0, "Old Barge").spent);
}
