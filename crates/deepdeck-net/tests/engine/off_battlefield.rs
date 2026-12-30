//! A card that is a creature everywhere but on the battlefield (CR 604.3): found, returned, counted and cast as one, and no
//! creature once there.

use super::whole_cards::ends;
use super::*;

const GRUB: Printed = (
    "Hidden Grub",
    "Enchantment",
    "{G}",
    "",
    "As long as Hidden Grub isn't on the battlefield, it's a 1/1 Insect creature in addition to its other types.",
);
const RAISE: Printed = (
    "Plain Raise",
    "Sorcery",
    "{B}",
    "",
    "Return target creature card from your graveyard to the battlefield.",
);
const SEEK: Printed = (
    "Plain Seek",
    "Sorcery",
    "{B}",
    "",
    "Search your library for a creature card, reveal it, put it into your hand, then shuffle.",
);
const CENSUS: Printed = (
    "Plain Census",
    "Sorcery",
    "{B}",
    "",
    "You gain 1 life for each creature card in your graveyard.",
);
const WATCHER: Printed = (
    "Plain Watcher",
    "Enchantment",
    "{B}",
    "",
    "Whenever you cast a creature spell, you gain 1 life.",
);
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const BALM: Printed = ("Balm", "Instant", "{0}", "", "You gain 1 life.");

const PLACES: [&str; 6] = [
    "life:me",
    "creatures:me",
    "perms:me",
    "hand:me:Hidden Grub",
    "hand:me:Bear",
    "gy:me",
];

fn cards(names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| json!({"definitionId": n})).collect()
}
/// What a card of my hand leaves, by the Engine then by the net.
fn after(name: &str, graveyard: &[&str], library: &[&str]) -> [BTreeSet<Vec<String>>; 2] {
    let all = [GRUB, RAISE, SEEK, CENSUS, WATCHER, BEAR];
    let mut deck: Vec<Printed> = all.iter().flat_map(|c| [*c; 4]).collect();
    deck.extend([BALM; 20]);
    let table = Table::new(&deck, &deck);
    assert_eq!(table.net.unread.get(&Sym::from(GRUB.0)), None);
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "manaPool": ["B", "G"], "hand": cards(&[name]),
         "battlefield": [at(WATCHER.0, json!({}))], "graveyard": cards(graveyard), "library": cards(library)},
        {"playerId": "opponent", "life": 20, "library": cards(&[BALM.0; 5])}]});
    let (engine, net) = ends(&table, &position, name, 0, &PLACES);
    [engine, net]
}
fn some(ends: &BTreeSet<Vec<String>>, what: &str) -> bool {
    ends.iter().any(|left| left.iter().any(|held| held == what))
}

#[test]
fn it_is_returned_as_a_creature_card_and_is_none_there() {
    let [engine, net] = after(RAISE.0, &[GRUB.0, BEAR.0, BALM.0], &[BALM.0; 5]);
    assert_eq!(engine.len(), 2, "{engine:?}");
    assert!(some(&engine, "creatures:me=0"), "{engine:?}");
    assert_eq!(net, engine);
}

#[test]
fn it_is_found_as_a_creature_card() {
    // (the Engine also lets a player find nothing)
    for ends in after(SEEK.0, &[], &[GRUB.0, BALM.0, BALM.0]) {
        assert!(some(&ends, "hand:me:Hidden Grub=1"), "{ends:?}");
    }
}

#[test]
fn it_counts_among_the_creature_cards() {
    let [engine, net] = after(CENSUS.0, &[GRUB.0, BEAR.0, BALM.0], &[BALM.0; 5]);
    assert_eq!(engine.len(), 1);
    assert!(some(&engine, "life:me=22"), "{engine:?}");
    assert_eq!(net, engine);
}

#[test]
fn it_is_cast_as_a_creature_spell() {
    let [engine, net] = after(GRUB.0, &[], &[BALM.0; 5]);
    assert!(some(&engine, "life:me=21"), "{engine:?}");
    assert!(some(&engine, "creatures:me=0"), "{engine:?}");
    assert_eq!(net, engine);
}

/// A card exiled from either graveyard, chosen by name.
#[test]
fn a_card_is_exiled_from_a_graveyard() {
    let vacuum: Printed = (
        "Plain Vacuum",
        "Artifact",
        "{1}",
        "",
        "{T}: Exile target card from a graveyard.",
    );
    let mut deck: Vec<Printed> = [vacuum, BEAR, RAISE].iter().flat_map(|c| [*c; 4]).collect();
    deck.extend([BALM; 20]);
    let table = Table::new(&deck, &deck);
    assert_eq!(table.net.unread.get(&Sym::from(vacuum.0)), None);
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": [at(vacuum.0, json!({}))],
         "graveyard": cards(&[BEAR.0, RAISE.0]), "library": cards(&[BALM.0; 5])},
        {"playerId": "opponent", "life": 20, "graveyard": cards(&[BEAR.0]), "library": cards(&[BALM.0; 5])}]});
    let places = [
        "gy:me",
        "gy:me:Bear",
        "gy:me:Plain Raise",
        "gy:opponent",
        "gy:opponent:Bear",
        "exile:me",
        "exile:opponent",
    ];
    let (engine, net) = ends(&table, &position, vacuum.0, 0, &places);
    assert_eq!(engine.len(), 3, "{engine:?}");
    assert_eq!(net, engine);
}
