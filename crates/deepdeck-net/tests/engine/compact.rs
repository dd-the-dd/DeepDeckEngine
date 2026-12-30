//! The compact net against the whole one, for what may change around a protected creature: an Aura or an
//! Equipment on it, damage of a colour
//! that targets nothing, a permanent that becomes a creature, a creature of another colour, a colourless one, and a
//! creature the grant itself cannot target.

use super::same_moves::compare;
use super::{Printed, compiled};
use deepdeck_net::Ir;

pub const GIVER: Printed = (
    "Giver of Runes",
    "Creature — Kor Cleric",
    "{W}",
    "1/2",
    "{T}: Another target creature you control gains protection from colorless or from the color of your choice until end of turn.",
);
pub const BEAR: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
pub const OGRE: Printed = ("Gray Ogre", "Creature — Ogre", "{2}{R}", "2/2", "");
pub const PACIFISM: Printed = (
    "Pacifism",
    "Enchantment — Aura",
    "{1}{W}",
    "",
    "Enchant creature\nEnchanted creature can't attack or block.",
);
pub const STRENGTH: Printed = (
    "Unholy Strength",
    "Enchantment — Aura",
    "{B}",
    "",
    "Enchant creature\nEnchanted creature gets +2/+1.",
);
pub const PYROCLASM: Printed = (
    "Pyroclasm",
    "Sorcery",
    "{1}{R}",
    "",
    "Pyroclasm deals 2 damage to each creature.",
);
pub const CHAINWHIRLER: Printed = (
    "Goblin Chainwhirler",
    "Creature — Goblin Warrior",
    "{R}{R}{R}",
    "3/3",
    "First strike\nWhen Goblin Chainwhirler enters, it deals 1 damage to each opponent and each creature and planeswalker they control.",
);
pub const MUTAVAULT: Printed = (
    "Mutavault",
    "Land",
    "",
    "",
    "{T}: Add {C}.\n{1}: This land becomes a 2/2 creature with all creature types until end of turn. It's still a land.",
);
pub const WISPS: Printed = (
    "Crimson Wisps",
    "Instant",
    "{R}",
    "",
    "Target creature becomes red and gains haste until end of turn.\nDraw a card.",
);
pub const MEMNITE: Printed = ("Memnite", "Artifact Creature — Construct", "{0}", "1/1", "");
pub const SCOUT: Printed = (
    "Gladecover Scout",
    "Creature — Elf Scout",
    "{G}",
    "1/1",
    "Hexproof",
);
pub const ENCHANTRESS: Printed = (
    "Argothian Enchantress",
    "Creature — Human Druid",
    "{1}{G}",
    "0/1",
    "Shroud\nWhenever you cast an enchantment spell, draw a card.",
);

const PLAIN: Printed = (
    "Plain Gear",
    "Artifact — Equipment",
    "{1}",
    "",
    "Equipped creature gets +1/+1.\nEquip {5}",
);
pub const FLYING: Printed = (
    "Flying Gear",
    "Artifact — Equipment",
    "{1}",
    "",
    "Equipped creature gets +1/+1 and has flying.\nEquip {5}",
);
pub const WHITE: Printed = (
    "White Gear",
    "Artifact — Equipment",
    "{W}",
    "",
    "Equipped creature gets +1/+1 and has flying.\nEquip {5}",
);

fn four(cards: &[Printed]) -> Vec<Ir> {
    let read = |card: &Printed| {
        let json = serde_json::to_string(&compiled(*card)).expect("a definition");
        vec![Ir::parse(&json).expect("a definition"); 4]
    };
    cards.iter().flat_map(read).collect()
}

/// The moves that differ, both ways: the protected creature is mine, then the other player's.
fn wrong(what: &str, mine: &[Printed], theirs: &[Printed]) -> usize {
    let (mine, theirs) = (four(mine), four(theirs));
    compare(what, &mine, &theirs, 1) + compare(&format!("{what}, the other way"), &theirs, &mine, 1)
}
fn same(what: &str, mine: &[Printed], theirs: &[Printed]) {
    assert_eq!(wrong(what, mine, theirs), 0, "{what}: moves that differ");
}

#[test]
fn an_aura_on_a_protected_creature() {
    // (each pair is told before any fails)
    let theirs = wrong(
        "an Aura of the other player's",
        &[GIVER, BEAR],
        &[PACIFISM, OGRE],
    );
    let mine = wrong(
        "an Aura of its controller's",
        &[GIVER, BEAR, STRENGTH],
        &[OGRE],
    );
    // (two protections on one creature: told only, for what a bonus kept from an earlier state becomes)
    compare(
        "an Aura of the other player's, twice protected",
        &four(&[GIVER, BEAR]),
        &four(&[PACIFISM]),
        2,
    );
    assert_eq!((theirs, mine), (0, 0), "moves that differ");
}

#[test]
fn damage_of_a_colour_that_targets_nothing() {
    same("damage to each creature", &[GIVER, BEAR], &[PYROCLASM]);
    same(
        "damage to each creature of a player's",
        &[GIVER, BEAR],
        &[CHAINWHIRLER],
    );
}

#[test]
fn a_permanent_that_becomes_a_creature() {
    same(
        "a land that is given protection",
        &[GIVER, MUTAVAULT],
        &[OGRE],
    );
    same(
        "a land against a protected creature",
        &[GIVER, BEAR],
        &[MUTAVAULT],
    );
}

#[test]
fn a_creature_that_changes_colour() {
    same(
        "a protected creature made red",
        &[GIVER, BEAR, WISPS],
        &[OGRE],
    );
    same("a blocker made red", &[GIVER, BEAR], &[MEMNITE, WISPS]);
}

#[test]
fn a_colourless_creature() {
    same("against a colourless creature", &[GIVER, BEAR], &[MEMNITE]);
    same(
        "a colourless creature protected",
        &[GIVER, MEMNITE],
        &[OGRE],
    );
}

#[test]
fn a_creature_the_grant_cannot_target() {
    same("hexproof", &[GIVER, SCOUT], &[OGRE]);
    same("shroud", &[GIVER, ENCHANTRESS], &[OGRE]);
}

#[test]
fn an_equipment_on_a_protected_creature() {
    let each = [
        ("an Equipment that gives no keyword", PLAIN),
        ("an Equipment that gives one", FLYING),
        ("a white Equipment", WHITE),
    ]
    .map(|(what, gear)| wrong(what, &[GIVER, BEAR, gear], &[OGRE]));
    assert_eq!(each, [0, 0, 0], "moves that differ");
}
