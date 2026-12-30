//! The cards on top of my library, of which some are taken and the others go under it: the agent takes what the next turns ask.

use crate::nomads::ORACLE;
use crate::picks::Caster;
use crate::{Match, Printed, at};
use deepdeck_agent_v5::agent::value::TreeAgent;
use serde_json::{Value, json};

const STUDY: Printed = (
    "Long Study",
    "Sorcery",
    "{2}{U}",
    "",
    "Look at the top five cards of your library. Put two of them into your hand and the rest on the bottom of your library in any order.",
);
const SHOCK: Printed = (
    "Shock",
    "Instant",
    "{R}",
    "",
    "Shock deals 2 damage to any target.",
);
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");

fn row(cards: &[(&str, usize)]) -> Vec<Value> {
    let each = |(name, n): &(&str, usize)| vec![at(name, json!({})); *n];
    cards.iter().flat_map(each).collect()
}

/// What is taken by this spell, one Shock among the cards it looks at and lands beside it; the opponent has two life left.
fn taken(spell: Printed, agent: impl Fn(&Match) -> TreeAgent) -> (Vec<String>, String) {
    let cards = Match::new(&[spell, SHOCK, ISLAND, MOUNTAIN], &[ISLAND]);
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": row(&[(spell.0, 1)]), "battlefield": row(&[("Island", 3), ("Mountain", 1)]),
         // (one of the first two and of the last two: the top is either end)
         "library": row(&[("Island", 1), ("Shock", 1), ("Island", 8), ("Shock", 1), ("Island", 1)])},
        {"playerId": "opponent", "life": 2, "library": row(&[("Island", 12)])},
    ]});
    let mut caster = Caster::new(agent(&cards), spell.0);
    let told = caster.plays(&cards, &there);
    (caster.taken, told)
}

#[test]
fn the_card_that_wins_is_put_on_top() {
    let (taken, told) = taken(ORACLE, Match::agent);
    assert_eq!(taken, ["Shock"], "{told}");
    assert!(told.contains("picks.sets"), "{told}");
    assert!(!told.contains("picks.unread"), "{told}");
}

/// With the nets of whole decks, and with those of the cards at hand only.
#[test]
fn the_card_that_wins_is_put_into_my_hand() {
    for at_hand in [false, true] {
        let (taken, told) = taken(STUDY, |cards| cards.counted_agent(at_hand));
        assert_eq!(taken, ["Island", "Shock"], "{told}");
        assert!(!told.contains("picks.unread"), "{told}");
    }
}
