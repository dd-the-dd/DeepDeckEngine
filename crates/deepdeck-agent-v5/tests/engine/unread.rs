//! What the net does not read of a card is said of that card.

use crate::{Match, Printed};
use deepdeck_net::Sym;

const BREACH: Printed = (
    "Underworld Breach",
    "Enchantment",
    "{1}{R}",
    "",
    "Each nonland card in your graveyard has escape. The escape cost is equal to the card's mana cost plus exile three other cards from your graveyard. (You may cast cards from your graveyard for their escape cost.)\nAt the beginning of the end step, sacrifice this enchantment.",
);
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");

#[test]
fn a_rule_given_to_the_graveyard_is_said_of_its_card() {
    let net = Match::new(&[BREACH, MOUNTAIN], &[MOUNTAIN]).net();
    let said = net.unread.get(&Sym::new(BREACH.0));
    let said = said.unwrap_or_else(|| panic!("{:?} {:?}", net.unread, net.unclassified));
    assert!(
        said.contains(&Sym::new("modifier:grantCardRule")),
        "{said:?}"
    );
    assert!(!net.unread.contains_key(&Sym::new(MOUNTAIN.0)));
}
