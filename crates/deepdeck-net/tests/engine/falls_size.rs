//! The size of the net of two small decks with an Aura that protection takes off, to compare two versions of the code.

use super::*;

const GIVER: Printed = (
    "Giver of Runes",
    "Creature — Kor Cleric",
    "{W}",
    "1/2",
    "{T}: Another target creature you control gains protection from colorless or from the color of your choice until end of turn.",
);
const BEAR: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const OGRE: Printed = ("Gray Ogre", "Creature — Ogre", "{2}{R}", "2/2", "");
const PACIFISM: Printed = (
    "Pacifism",
    "Enchantment — Aura",
    "{1}{W}",
    "",
    "Enchant creature\nEnchanted creature can't attack or block.",
);
const FLIGHT: Printed = (
    "Flight",
    "Enchantment — Aura",
    "{U}",
    "",
    "Enchant creature\nEnchanted creature has flying.",
);

#[test]
fn the_size_of_a_net_with_an_aura_that_falls() {
    let four =
        |cards: &[Printed]| -> Vec<Printed> { cards.iter().flat_map(|card| [*card; 4]).collect() };
    for form in [Form::Agent, Form::Compact] {
        let table = Table::formed(
            form,
            &four(&[GIVER, BEAR, OGRE, FLIGHT]),
            &four(&[PACIFISM, OGRE]),
        );
        let all = table.net().transitions.all();
        let falls = all
            .iter()
            .filter(|t| t.is("fall") && t.id.contains(":protection"));
        println!(
            "SIZE|{form:?}|{} places, {} moves, {} of them falls from protection",
            table.net().places.len(),
            all.len(),
            falls.count()
        );
    }
}
