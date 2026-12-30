//! "If you tap a permanent for mana, it produces twice as much of that mana instead" (CR 106.12, 614.1a): the spells the mana
//! of my permanents pays for are those of the Engine.

use super::granted_mana::{cast, main_phase};
use super::*;

const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const REFLECTION: Printed = (
    "Mana Reflection",
    "Enchantment",
    "{4}{G}{G}",
    "",
    "If you tap a permanent for mana, it produces twice as much of that mana instead.",
);
const TREASURE: Printed = (
    "Quiet Petal",
    "Artifact",
    "{0}",
    "",
    "Sacrifice this artifact: Add {G}.",
);
/// One instant per amount of green mana.
const RAYS: [Printed; 5] = [
    ("Ray 1", "Instant", "{G}", "", "You gain 1 life."),
    ("Ray 2", "Instant", "{G}{G}", "", "You gain 1 life."),
    ("Ray 3", "Instant", "{G}{G}{G}", "", "You gain 1 life."),
    ("Ray 4", "Instant", "{G}{G}{G}{G}", "", "You gain 1 life."),
    (
        "Ray 5",
        "Instant",
        "{G}{G}{G}{G}{G}",
        "",
        "You gain 1 life.",
    ),
];

fn table() -> Table {
    let cards = [REFLECTION, TREASURE, FOREST];
    let mut deck: Vec<Printed> = cards.iter().chain(&RAYS).flat_map(|c| [*c; 3]).collect();
    deck.extend([SWAMP; 12]);
    let table = Table::new(&deck, &deck);
    super::plays::reads(&table, &["mana:", "modifier:multiplyManaProduction"]);
    table
}
/// The Rays I may cast with these permanents.
fn rays(table: &Table, mine: &[&str], foes: &[&str]) -> String {
    let there = |cards: &[&str]| -> Vec<Value> {
        let each = cards.iter().enumerate();
        each.map(|(n, card)| at(card, json!({"localId": format!("{card} {n}")})))
            .collect()
    };
    let hand: Vec<&str> = RAYS.iter().map(|ray| ray.0).collect();
    cast(table, &main_phase(there(mine), there(foes), &hand, &[]))
}

#[test]
fn each_of_them_doubles_the_mana_once() {
    let table = table();
    let card = REFLECTION.0;
    assert_eq!(rays(&table, &["Forest"], &[]), "Ray 1");
    assert_eq!(rays(&table, &["Forest", card], &[]), "Ray 1, Ray 2");
    // each replaces what the other gives (CR 614.5)
    assert_eq!(
        rays(&table, &["Forest", card, card], &[]),
        "Ray 1, Ray 2, Ray 3, Ray 4"
    );
    assert_eq!(
        rays(&table, &["Forest", "Forest", card], &[]),
        "Ray 1, Ray 2, Ray 3, Ray 4"
    );
}
#[test]
fn another_players_and_a_permanent_that_is_not_tapped_give_no_more() {
    let table = table();
    assert_eq!(rays(&table, &["Forest"], &[REFLECTION.0]), "Ray 1");
    // it is sacrificed, not tapped (CR 106.12)
    assert_eq!(rays(&table, &["Quiet Petal", REFLECTION.0], &[]), "Ray 1");
}
/// A deck without it has none of its moves.
#[test]
fn a_deck_without_it_is_written_as_before() {
    let deck = [[FOREST; 12], [RAYS[0]; 12]].concat();
    let table = Table::new(&deck, &deck);
    let moves = table.net.transitions.all();
    assert!(moves.iter().all(|t| !t.id.contains("*Mana Reflection")));
}
