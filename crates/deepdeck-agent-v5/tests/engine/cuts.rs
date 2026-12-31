//! What a card takes away from the other side is read from the net: how, when, and what it cannot take.

use crate::{Match, Printed};
use deepdeck_agent_v5::deck::cuts::{Cut, How, When};
use deepdeck_agent_v5::race::read::{Deck, Reader};
use deepdeck_net::{Ir, Map, Sym};

const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");
const MINE: [Printed; 8] = [
    SWAMP,
    (
        "Quick Jolt",
        "Instant",
        "{B}",
        "",
        "Quick Jolt deals 3 damage to target creature.",
    ),
    (
        "Clean Cut",
        "Sorcery",
        "{1}{B}",
        "",
        "Destroy target nonblack creature.",
    ),
    (
        "Red Scolding",
        "Instant",
        "{B}",
        "",
        "Counter target spell if it's black.",
    ),
    (
        "Quiet Ward",
        "Enchantment",
        "{1}",
        "",
        "If a card would be put into an opponent's graveyard from anywhere, exile it instead.",
    ),
    (
        "Heavy Air",
        "Artifact",
        "{2}",
        "",
        "Spells cost {1} more to cast.",
    ),
    (
        "Slow Hours",
        "Enchantment",
        "{2}",
        "",
        "Each opponent can cast spells only any time they could cast a sorcery.",
    ),
    (
        "Broken Ground",
        "Land",
        "",
        "",
        "{T}: Add {C}.\n{T}, Sacrifice this land: Destroy target nonbasic land.",
    ),
];
const THEIRS: [Printed; 5] = [
    SWAMP,
    ("Night Bear", "Creature — Bear", "{1}{B}", "2/2", ""),
    ("Far Giant", "Creature — Giant", "{1}{G}", "6/6", ""),
    ("Quick Trick", "Instant", "{G}", "", "Draw a card."),
    ("Tall Gate", "Land", "", "", "{T}: Add {G}."),
];

#[test]
fn each_answer_is_read_with_what_it_takes_and_when() {
    let cards = Match::new(&MINE, &THEIRS);
    let decks = cards.lists().map(|list| {
        let names = list.iter().map(|c: &Ir| Sym::from(c.get("name").py_str()));
        Deck {
            counts: names.map(|n| (n, 20)).collect::<Map<Sym, i64>>(),
            cards: list,
            lines: None,
        }
    });
    let found = Reader::new(cards.net(), "me".into(), [&decks[0], &decks[1]]).cuts(0);
    let of = |by: &str| {
        let mut all: Vec<Cut> = found
            .all
            .iter()
            .filter(|c| c.by.as_str() == by)
            .copied()
            .collect();
        all.sort_by_key(|c| c.takes.as_str());
        all
    };
    let takes = |by: &str| of(by).iter().map(|c| c.takes.as_str()).collect::<Vec<_>>();
    let burnt = of("Quick Jolt");
    let size = |c: &Cut| match c.how {
        How::Burns { now, toughness, .. } => (now, toughness),
        how => panic!("{how:?}"),
    };
    assert_eq!(burnt.iter().map(size).collect::<Vec<_>>(), [(3, 6), (3, 2)]);
    assert!(
        burnt
            .iter()
            .all(|c| c.when == When::Response && c.price.mana == 1)
    );
    // the black one alone is out of its reach, and a sorcery comes after
    assert_eq!(takes("Clean Cut"), ["Far Giant"]);
    assert_eq!(of("Clean Cut")[0].when, When::After);
    assert_eq!(takes("Red Scolding"), ["Night Bear"]);
    assert_eq!(takes("Broken Ground"), ["Tall Gate"]);
    // what stays works from before, and costs no card each time
    assert_eq!(takes("Quiet Ward").len(), THEIRS.len());
    let closes = |c: &Cut| c.how == How::Closes && c.when == When::Before && c.price.cards == 0;
    assert!(of("Quiet Ward").iter().all(closes));
    assert_eq!(
        takes("Heavy Air"),
        ["Far Giant", "Night Bear", "Quick Trick"]
    );
    assert!(of("Heavy Air").iter().all(|c| c.how == How::Taxes(1)));
    // (a creature is cast in its own turn all the same)
    let shut = of("Slow Hours");
    let trick = shut.iter().find(|c| c.takes.as_str() == "Quick Trick");
    assert!(matches!(
        trick.expect("it is slowed").how,
        How::Forbids { offturn: true, .. }
    ));
}
