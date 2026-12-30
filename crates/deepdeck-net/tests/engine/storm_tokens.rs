//! A legendary creature with storm whose copies are tokens (CR 608.3f, 702.40a, 205.4b): the card itself is played as in the
//! Engine, and the net says that it does not make the tokens, each of another size.

use super::lasting::Scene;
use super::plays::{RELIC, after, reads, sizes};
use super::*;

const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const AEVE: Printed = (
    "Aeve, Progenitor Ooze",
    "Legendary Creature — Ooze",
    "{2}{G}{G}{G}",
    "2/2",
    "Storm (When you cast this spell, copy it for each spell cast before it this turn. The copies become tokens.)\nAeve isn't legendary if it's a token.\nAeve enters with a +1/+1 counter on it for each other Ooze you control.",
);
const OOZE: Printed = ("Plain Ooze", "Creature — Ooze", "{1}{G}", "2/2", "");
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");

fn table() -> Table {
    let mut deck = vec![AEVE, OOZE, BEARS, RELIC];
    deck.extend([SWAMP; 20]);
    Table::new(&deck, &deck)
}

#[test]
fn the_card_enters_with_a_counter_for_each_other_ooze() {
    let table = table();
    let beside = |mine: &str, theirs: &str| {
        let scene = Scene {
            pool: &["G"; 5],
            hand: &["Aeve, Progenitor Ooze"],
            mine: vec![at(mine, json!({})), at(RELIC.0, json!({}))],
            foes: vec![at(theirs, json!({}))],
            ..Scene::default()
        };
        let seen = after(&table, &scene, &[(AEVE.0, "")], sizes);
        let size = seen
            .iter()
            .find_map(|one| one.split(&format!("{} x1: ", AEVE.0)).nth(1));
        size.expect("it is there").to_owned()
    };
    assert_eq!(beside(OOZE.0, BEARS.0), "3/3");
    // neither another creature nor another player's Ooze counts
    assert_eq!(beside(BEARS.0, OOZE.0), "2/2");
}
#[test]
fn its_copies_are_said_not_to_be_made() {
    let table = table();
    let key = Sym::from("storm:permanentCopies");
    assert!(table.net.unclassified.contains_key(&key));
    // its other two lines are read
    reads(
        &table,
        &["modifier:", "staticCondition:", "entersWith:", "legend"],
    );
}
