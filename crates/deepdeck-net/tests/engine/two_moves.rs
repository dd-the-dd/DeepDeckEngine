//! A sacrifice made as an ability resolves, then the trigger it makes, in the agent's net: from positions of the Engine's, the
//! two moves reach what one move for each pair of choices does, and nobody acts between them.

use crate::{Form, Printed, Table, at};
use deepdeck_net::{Live, Marking, Transition};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// The sacrifice may be refused.
const GRIST: Printed = (
    "Grist, the Hunger Tide",
    "Legendary Planeswalker — Grist",
    "{1}{B}{G}",
    "3",
    "As long as Grist isn't on the battlefield, it's a 1/1 Insect creature in addition to its other types.\n+1: Create a 1/1 black and green Insect creature token, then mill a card. If an Insect card was milled this way, put a loyalty counter on Grist and repeat this process.\n−2: You may sacrifice a creature. When you do, destroy target creature or planeswalker.\n−5: Each opponent loses life equal to the number of creature cards in your graveyard.",
);
/// What follows reads the creature given up.
const HURLER: Printed = (
    "Beast Hurler",
    "Legendary Planeswalker — Hurler",
    "{2}{R}",
    "3",
    "−2: Sacrifice a creature. When you do, Beast Hurler deals X damage to any target, where X is that creature's power.",
);
/// At instant speed, so in response to itself too: made in one move.
const BUTCHER: Printed = (
    "Patient Butcher",
    "Creature — Human",
    "{1}{B}",
    "1/1",
    "{1}: Sacrifice a creature. When you do, destroy target creature.",
);
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const ELK: Printed = ("Elk", "Creature — Elk", "{2}{G}", "3/3", "");
const OGRE: Printed = ("Ogre", "Creature — Ogre", "{3}{R}", "4/4", "");

/// What a marking holds, but what the two moves keep for themselves.
fn held(marking: &Marking) -> String {
    let own = ["owed:", "gave:", "fired:"];
    let mut places: Vec<String> = marking
        .iter()
        .filter(|(p, n)| *n != 0.0 && !own.iter().any(|front| p.starts_with(front)))
        .map(|(p, n)| format!("{p}={n}"))
        .collect();
    places.sort();
    places.join(" ")
}

fn owed(marking: &Marking) -> bool {
    let mut places = marking.iter();
    places.any(|(p, n)| n != 0.0 && p.starts_with("owed:") && p.contains(":reflex:"))
}

/// A move of the ability that sacrifices: in one move, the first of two, or the one that sacrifices nothing.
fn ability(t: &Transition, side: &str, card: Printed) -> bool {
    let told = ["sacrifices", "reflex", "exit"];
    t.is("activate")
        && t.of(side)
        && t.card.is_some_and(|c| *c == *card.0)
        && told.iter().any(|key| t.told(key).truthy())
}

/// Four copies of each.
fn four(cards: &[Printed]) -> Vec<Printed> {
    cards.iter().flat_map(|card| [*card; 4]).collect()
}

/// `active` has the card and these creatures, the other player those.
fn position(active: &str, card: Printed, mine: &[Value], theirs: &[Value]) -> Value {
    let other = if active == "me" { "opponent" } else { "me" };
    let mut there = vec![at(card.0, json!({"counters": {"loyalty": 3}}))];
    there.extend_from_slice(mine);
    let mut theirs = theirs.to_vec();
    for (n, card) in there.iter_mut().chain(&mut theirs).enumerate() {
        card["localId"] = json!(format!("permanent {n}"));
    }
    json!({
        "turnNumber": 5, "activePlayerId": active, "step": "precombatMain",
        "players": [
            {"playerId": active, "life": 20, "battlefield": there},
            {"playerId": other, "life": 20, "battlefield": theirs},
        ],
    })
}

/// What the ability reaches in one move, a pair of choices each.
fn in_one(net: &Live, start: &Marking, side: &str, card: Printed) -> BTreeSet<String> {
    let moves = net.enabled_transitions(start).into_iter();
    moves
        .filter(|t| ability(t, side, card))
        .map(|t| held(&net.resolve_held(&net.fire(start, &t))))
        .collect()
}

/// The same in two.
fn in_two(net: &Live, start: &Marking, side: &str, card: Printed) -> BTreeSet<String> {
    let mut reached = BTreeSet::new();
    for t in net.enabled_transitions(start) {
        if !ability(&t, side, card) {
            continue;
        }
        let then = net.settle(&net.fire(start, &t));
        if t.told("exit").truthy() {
            assert!(!owed(&then), "nothing was sacrificed");
            continue;
        }
        assert!(owed(&then), "{} is the first of two", t.id);
        let next = net.enabled_transitions(&then);
        assert!(!next.is_empty(), "no way out of {}", t.id);
        for u in &next {
            assert!(u.told("owes").truthy(), "{} before the trigger", u.id);
            let end = net.resolve_held(&net.fire(&then, u));
            assert!(!owed(&end), "still owed after {}", u.id);
            reached.insert(held(&end));
        }
    }
    reached
}

#[test]
fn the_agents_net_reaches_in_two_moves_what_the_pairs_of_choices_do() {
    let one = |c: Printed| at(c.0, json!({}));
    let tapped = |c: Printed| at(c.0, json!({"tapped": true}));
    let boards: [(&[Value], &[Value]); 6] = [
        (&[one(BEAR)], &[]),
        (&[one(BEAR)], &[one(OGRE)]),
        (&[one(BEAR), one(ELK)], &[one(OGRE), one(OGRE)]),
        (&[one(BEAR), one(BEAR)], &[one(BEAR), tapped(OGRE)]),
        (&[tapped(BEAR), one(ELK)], &[one(ELK)]),
        (
            &[one(BEAR), tapped(BEAR), one(ELK)],
            &[tapped(ELK), one(OGRE)],
        ),
    ];
    for card in [GRIST, HURLER] {
        let deck = four(&[card, BEAR, ELK, OGRE]);
        let two = Table::new(&deck, &deck);
        let pairs = Table::formed(Form::Together, &deck, &deck);
        let sizes = [&two, &pairs].map(|t| t.net.transitions.len());
        assert!(sizes[0] < sizes[1], "{}: {sizes:?}", card.0);
        for side in ["me", "opponent"] {
            for (n, (mine, theirs)) in boards.iter().enumerate() {
                let there = position(side, card, mine, theirs);
                let start = |t: &Table| t.marking(&t.placed(&there), "me");
                let expected = in_one(pairs.net, &start(&pairs), side, card);
                let found = in_two(two.net, &start(&two), side, card);
                assert!(!expected.is_empty(), "{} {side} {n}", card.0);
                let missing: Vec<_> = expected.difference(&found).take(2).collect();
                let more: Vec<_> = found.difference(&expected).take(2).collect();
                assert!(
                    missing.is_empty() && more.is_empty(),
                    "{} {side} {n}: only in one move {missing:?}, only in two {more:?}",
                    card.0
                );
            }
        }
    }
}

/// With no creature the ability can still be activated: it costs its loyalty (CR 602.2, 608.2c).
#[test]
fn nothing_to_sacrifice_leaves_nothing_owed() {
    for card in [GRIST, HURLER] {
        let deck = four(&[card, BEAR, OGRE]);
        let table = Table::new(&deck, &deck);
        let there = position("me", card, &[], &[at(OGRE.0, json!({}))]);
        let start = table.marking(&table.placed(&there), "me");
        let moves = table.net.enabled_transitions(&start);
        let used: Vec<_> = moves.iter().filter(|t| ability(t, "me", card)).collect();
        assert!(!used.is_empty(), "{}", card.0);
        for t in used {
            assert!(t.told("exit").truthy(), "{}", t.id);
            let then = table.net.settle(&table.net.fire(&start, t));
            assert!(!owed(&then), "{}", t.id);
        }
    }
}

#[test]
fn an_ability_of_instant_speed_stays_in_one_move() {
    let deck = four(&[BUTCHER, BEAR, OGRE]);
    let net = Table::new(&deck, &deck).net;
    let own: Vec<_> = net
        .transitions
        .values()
        .filter(|t| ability(t, "me", BUTCHER))
        .collect();
    assert!(!own.is_empty(), "it has the ability");
    assert!(own.iter().all(|t| !t.told("reflex").truthy()));
}

/// A position that has Grist on the battlefield has a planeswalker there, no creature (CR 604.3).
#[test]
fn grist_on_the_battlefield_is_no_creature() {
    let table = Table::new(&four(&[GRIST, BEAR]), &[BEAR]);
    let mut there = position("me", GRIST, &[], &[]);
    there["players"][0]["hand"] = json!([{"definitionId": GRIST.0}]);
    let me = &table.placed(&there).players[0];
    let is_creature = |types: &str| types.contains("Creature");
    assert!(!is_creature(&me.battlefield[0].definition.type_line));
    assert!(is_creature(&me.hand[0].definition.type_line));
}
