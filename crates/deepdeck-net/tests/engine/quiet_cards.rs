//! Cards with a part no move of the net names, though nothing is told of it: what each leaves, by the Engine and by the net.

use super::whole_cards::ends_from;
use super::*;

const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const OX: Printed = ("Ox", "Creature — Ox", "{4}", "4/4", "");
const WURM: Printed = ("Wurm", "Creature — Wurm", "{5}", "5/5", "");
const BALM: Printed = ("Balm", "Instant", "{0}", "", "You gain 1 life.");
const CHARM: Printed = (
    "Charm",
    "Artifact",
    "{0}",
    "",
    "Sacrifice Charm: You gain 1 life.",
);
const PUSH: Printed = (
    "Plain Push",
    "Instant",
    "{B}",
    "",
    "Destroy target creature if it has mana value 2 or less.\nRevolt — Destroy that creature if it has mana value 4 or less instead if a permanent left the battlefield under your control this turn.",
);
const ARCHERS: Printed = (
    "Orc Archers",
    "Creature — Orc Archer",
    "{1}{B}",
    "1/1",
    "Flash\nWhen this creature enters and whenever an opponent draws a card except the first one they draw in each of their draw steps, this creature deals 1 damage to any target. Then amass Orcs 1. (Put a +1/+1 counter on an Army you control. It's also an Orc. If you don't control an Army, create a 0/0 black Orc Army creature token first.)",
);
const DRAGON: Printed = (
    "River Dragon",
    "Creature — Dragon",
    "{5}{U}{U}",
    "3/3",
    "Delve (Each card you exile from your graveyard while casting this spell pays for {1}.)\nFlying\nRiver Dragon enters with a +1/+1 counter on it for each instant and sorcery card exiled with it.\nWhenever an instant or sorcery card leaves your graveyard, put a +1/+1 counter on River Dragon.",
);
const RING: Printed = (
    "Plain Ring",
    "Legendary Artifact",
    "{4}",
    "",
    "Indestructible\nWhen Plain Ring enters, if you cast it, you gain protection from everything until your next turn.\nAt the beginning of your upkeep, you lose 1 life for each burden counter on Plain Ring.\n{T}: Put a burden counter on Plain Ring, then draw a card for each burden counter on Plain Ring.",
);
const SHATTER: Printed = ("Shatter", "Instant", "{R}", "", "Destroy target artifact.");
const PATIENCE: Printed = (
    "Patience",
    "Creature — Elemental Incarnation",
    "{1}{G}{G}",
    "3/4",
    "Flash\nReach\nWhen this creature enters, up to one target player puts all the cards from their graveyard on the bottom of their library in a random order.\nEvoke—Exile a green card from your hand.",
);
const PLATING: Printed = (
    "Metal Plating",
    "Artifact",
    "{2}",
    "",
    "{T}: Target permanent becomes an artifact in addition to its other types until end of turn.",
);
const VIGOR: Printed = (
    "Quick Amulet",
    "Artifact",
    "{1}",
    "",
    "Whenever a permanent you control enters tapped, untap it.",
);
const BOG: Printed = (
    "Plain Bog",
    "Land",
    "",
    "",
    "This land enters tapped.\n{T}: Add {B}.",
);
const RECALL: Printed = (
    "Plain Recall",
    "Sorcery",
    "{0}",
    "",
    "Return target instant card from your graveyard to your hand.",
);

fn cards(names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| json!({"definitionId": n})).collect()
}
struct Seats<'a> {
    pool: &'a [&'a str],
    hand: &'a [&'a str],
    yard: &'a [&'a str],
    mine: Vec<Value>,
    foes: Vec<Value>,
    their_yard: &'a [&'a str],
}
const EMPTY: Seats = Seats {
    pool: &[],
    hand: &[],
    yard: &[],
    mine: vec![],
    foes: vec![],
    their_yard: &[],
};
fn table() -> Table {
    let all = [
        BEAR, OX, WURM, CHARM, PUSH, ARCHERS, DRAGON, RING, SHATTER, PATIENCE, PLATING, VIGOR, BOG,
        RECALL,
    ];
    let mut deck: Vec<Printed> = all.iter().flat_map(|c| [*c; 4]).collect();
    deck.extend([BALM; 30]);
    Table::new(&deck, &deck)
}
fn board(names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| at(n, json!({}))).collect()
}
type Ends = BTreeSet<Vec<String>>;
fn both(seats: Seats, setup: &[&str], name: &str, places: &[&str]) -> (Ends, Ends) {
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "manaPool": seats.pool, "hand": cards(seats.hand), "battlefield": seats.mine,
         "graveyard": cards(seats.yard), "library": cards(&[BALM.0; 9])},
        {"playerId": "opponent", "life": 20, "battlefield": seats.foes, "graveyard": cards(seats.their_yard),
         "library": cards(&[BALM.0; 9])}]});
    ends_from(&table(), &position, setup, name, places)
}
/// The same ends in both, once `setup` was played.
fn same(seats: Seats, setup: &[&str], name: &str, places: &[&str]) -> Ends {
    let (engine, net) = both(seats, setup, name, places);
    assert_eq!(net, engine, "{name} after {setup:?}");
    engine
}

#[test]
fn a_creature_is_destroyed_by_its_mana_value() {
    let places = [
        "gy:opponent:Bear",
        "gy:opponent:Ox",
        "gy:opponent:Wurm",
        "gy:me",
    ];
    for (setup, ends) in [(&[][..], 2), (&["Charm"][..], 3)] {
        let seats = Seats {
            pool: &["B"],
            hand: &["Plain Push"],
            mine: board(&["Charm"]),
            foes: board(&["Bear", "Ox", "Wurm"]),
            ..EMPTY
        };
        assert_eq!(same(seats, setup, "Plain Push", &places).len(), ends);
    }
}

#[test]
fn the_archers_shoot_and_raise_an_army() {
    let places = [
        "life:opponent",
        "life:me",
        "creatures:me",
        "gy:opponent:Bear",
        "perms:me",
    ];
    let seats = Seats {
        pool: &["B", "B"],
        hand: &["Orc Archers"],
        foes: board(&["Bear"]),
        ..EMPTY
    };
    let (engine, net) = both(seats, &[], "Orc Archers", &places);
    // (the net leaves out the choice to shoot themselves)
    let themselves = ["20", "20", "1", "0", "1"];
    let themselves = places.iter().zip(themselves).map(|(p, n)| format!("{p}={n}"));
    let mut kept = engine;
    assert!(kept.remove(&themselves.collect::<Vec<_>>()));
    assert_eq!(net, kept);
}

#[test]
fn the_dragon_grows_with_what_leaves_the_graveyard() {
    let places = [
        "hand:me",
        "gy:me",
        "boost:me:River Dragon",
        "ctr:me:River Dragon",
    ];
    let seats = Seats {
        hand: &["Plain Recall"],
        yard: &["Balm", "Bear"],
        mine: board(&["River Dragon"]),
        ..EMPTY
    };
    same(seats, &[], "Plain Recall", &places);
}

#[test]
fn the_dragon_enters_with_what_it_exiled() {
    let places = [
        "gy:me",
        "exile:me",
        "gy:me:Balm",
        "gy:me:Bear",
        "creatures:me",
    ];
    let seats = Seats {
        pool: &["U", "U", "U", "U"],
        hand: &["River Dragon"],
        yard: &["Balm", "Balm", "Bear"],
        ..EMPTY
    };
    same(seats, &[], "River Dragon", &places);
}

#[test]
fn the_ring_is_not_destroyed_and_draws() {
    let places = ["hand:me", "gy:me", "perms:me", "pctr:me:Plain Ring:burden"];
    let seats = Seats {
        pool: &["R"],
        hand: &["Shatter"],
        mine: board(&["Plain Ring"]),
        ..EMPTY
    };
    same(seats, &[], "Shatter", &places);
    for burden in [0, 1, 3] {
        let ring = at(RING.0, json!({"counters": {"burden": burden}}));
        let seats = Seats {
            mine: vec![ring],
            ..EMPTY
        };
        same(seats, &[], "Plain Ring", &places);
    }
}

#[test]
fn a_graveyard_goes_under_its_library() {
    let places = [
        "gy:me",
        "lib:me",
        "gy:opponent",
        "lib:opponent",
        "creatures:me",
        "exile:me",
        "hand:me",
    ];
    for (pool, hand) in [
        (&["G", "G", "G"][..], &["Patience"][..]),
        (&[][..], &["Patience", "Bear", "Balm"][..]),
    ] {
        let seats = Seats {
            pool,
            hand,
            yard: &["Balm", "Bear"],
            their_yard: &["Ox"],
            ..EMPTY
        };
        same(seats, &[], "Patience", &places);
    }
}

/// What became an artifact is destroyed as one.
#[test]
fn a_permanent_becomes_an_artifact() {
    let places = ["gy:opponent:Bear", "gy:opponent", "gy:me", "artifacts:me"];
    let seats = Seats {
        pool: &["R"],
        hand: &["Shatter"],
        mine: board(&["Metal Plating"]),
        foes: board(&["Bear"]),
        ..EMPTY
    };
    same(seats, &[], "Metal Plating", &places);
}

#[test]
fn a_land_that_enters_tapped_is_untapped() {
    let places = ["bf:me:Plain Bog", "tapped:me:Plain Bog", "lands:me"];
    for amulets in [&[][..], &["Quick Amulet"][..]] {
        let seats = Seats {
            hand: &["Plain Bog", "Balm"],
            mine: board(amulets),
            ..EMPTY
        };
        same(seats, &[], "Plain Bog", &places);
    }
}
