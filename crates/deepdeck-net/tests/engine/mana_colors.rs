//! Mana whose colour depends on the game (CR 106.7, 903.4): what the Engine lets me cast with it is what the net does, from
//! the same position. A land that does not pay for a spell here is tapped: it still could produce its mana.

use super::granted_mana::{RAYS, cast, main_phase, paid, shown};
use super::*;
use deepdeck_net::cards::cast_profile::cast_profile_in;

const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "");
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "");
const STRAIT: Printed = ("Plain Strait", "Land", "", "", "{T}: Add {U} or {R}.");
const QUARRY: Printed = ("Plain Quarry", "Land", "", "", "{T}: Add {C}.");
const ORCHARD: Printed = (
    "Exotic Orchard",
    "Land",
    "",
    "",
    "{T}: Add one mana of any color that a land an opponent controls could produce.",
);
const POOL: Printed = (
    "Reflecting Pool",
    "Land",
    "",
    "",
    "{T}: Add one mana of any type that a land you control could produce.",
);
const TOWER: Printed = (
    "Command Tower",
    "Land",
    "",
    "",
    "{T}: Add one mana of any color in your commander's color identity.",
);
const URBORG: Printed = (
    "Urborg, Tomb of Yawgmoth",
    "Legendary Land",
    "",
    "",
    "Each land is a Swamp in addition to its other land types.",
);
const LANTERN: Printed = (
    "Chromatic Lantern",
    "Artifact",
    "{3}",
    "",
    "Lands you control have \"{T}: Add one mana of any color.\"\n{T}: Add one mana of any color.",
);
const CRADLE: Printed = (
    "Gaea's Cradle",
    "Legendary Land",
    "",
    "",
    "{T}: Add {G} for each creature you control.",
);
const TENDER: Printed = (
    "Bloom Tender",
    "Creature — Elf Druid",
    "{1}{G}",
    "1/1",
    "{T}: For each color among permanents you control, add one mana of that color.",
);
const HEATH: Printed = (
    "Thriving Heath",
    "Land",
    "",
    "",
    "This land enters tapped. As it enters, choose a color other than white.\n{T}: Add {W} or one mana of the chosen color.",
);
const ALTAR: Printed = (
    "Plain Altar",
    "Artifact",
    "{0}",
    "",
    "Sacrifice a land: You gain 1 life.",
);
const ELDER: Printed = (
    "Plain Elder",
    "Legendary Creature — Elder",
    "{3}",
    "2/2",
    "",
);
const SPRITE: Printed = ("Plain Sprite", "Creature — Faerie", "{U}", "1/1", "");
const IMP: Printed = ("Plain Imp", "Creature — Imp", "{R}", "1/1", "");
const DULL: Printed = ("Dull Ray", "Instant", "{C}", "", "You gain 1 life.");
const BLINK: Printed = (
    "Plain Blink",
    "Instant",
    "{0}",
    "",
    "Exile target permanent you control, then return that card to the battlefield under your control.",
);
/// A spell of two colours.
const PAIR: Printed = ("Pair Ray", "Instant", "{U}{R}", "", "You gain 2 life.");

fn deck(cards: &[Printed]) -> Vec<Printed> {
    let spells = RAYS.iter().chain([&DULL, &PAIR]);
    let mut deck: Vec<Printed> = cards.iter().chain(spells).flat_map(|c| [*c; 4]).collect();
    deck.extend([SWAMP; 12]);
    deck
}
fn table(cards: &[Printed]) -> Table {
    let deck = deck(cards);
    Table::new(&deck, &deck)
}
fn says(table: &Table, what: &str) -> bool {
    table.net.unclassified.keys().any(|key| *key == *what)
}
/// Permanents of a player, each with its own id: `~` before the name of a tapped one.
fn permanents(whose: &str, names: &[&str]) -> Vec<Value> {
    let each = names.iter().enumerate().map(|(i, name)| {
        let card = name.trim_start_matches('~');
        let tapped = name.starts_with('~');
        at(
            card,
            json!({"localId": format!("{whose} {i}"), "tapped": tapped}),
        )
    });
    each.collect()
}
fn position(mine: &[&str], foes: &[&str]) -> Value {
    let hand: Vec<&str> = RAYS.iter().chain([&DULL, &PAIR]).map(|c| c.0).collect();
    main_phase(
        permanents("mine", mine),
        permanents("foe", foes),
        &hand,
        &[],
    )
}
/// What I may cast with these permanents, the same in the Engine and in the net.
fn with(table: &Table, mine: &[&str], foes: &[&str]) -> String {
    cast(table, &position(mine, foes))
}

#[test]
fn an_orchard_gives_the_colours_of_the_other_players_lands() {
    let table = table(&[ORCHARD, POOL, ISLAND, FOREST, STRAIT, QUARRY]);
    let orchard = |foes: &[&str]| with(&table, &["Exotic Orchard"], foes);
    assert_eq!(orchard(&[]), "");
    assert_eq!(orchard(&["~Island"]), "Blue Ray");
    assert_eq!(orchard(&["Island", "~Forest"]), "Blue Ray, Green Ray");
    assert_eq!(orchard(&["~Plain Strait"]), "Blue Ray, Red Ray");
    // a type that is no colour
    assert_eq!(orchard(&["~Plain Quarry"]), "");
    // my own lands are not asked
    let mine = ["Exotic Orchard", "~Forest"];
    assert_eq!(with(&table, &mine, &[]), "");
}

#[test]
fn a_pool_gives_the_types_of_my_lands() {
    let table = table(&[ORCHARD, POOL, ISLAND, FOREST, STRAIT, QUARRY]);
    let pool = |others: &[&str], foes: &[&str]| {
        let mine: Vec<&str> = ["Reflecting Pool"].iter().chain(others).copied().collect();
        with(&table, &mine, foes)
    };
    assert_eq!(pool(&[], &["Island"]), "");
    assert_eq!(pool(&["Reflecting Pool"], &["Reflecting Pool"]), "");
    assert_eq!(pool(&["~Island"], &[]), "Blue Ray");
    assert_eq!(pool(&["~Plain Quarry"], &[]), "Dull Ray");
    assert_eq!(
        pool(&["~Plain Strait", "~Plain Quarry"], &[]),
        "Blue Ray, Dull Ray, Red Ray"
    );
}

/// CR 106.7: lands that ask one another give the smallest set that fits.
#[test]
fn lands_that_ask_one_another() {
    let table = table(&[ORCHARD, POOL, ISLAND, FOREST, STRAIT, QUARRY]);
    let orchard = "Exotic Orchard";
    assert_eq!(with(&table, &[orchard], &["~Exotic Orchard"]), "");
    // theirs could give the green of my Forest, so mine can
    let mine = [orchard, "~Forest"];
    assert_eq!(with(&table, &mine, &["~Exotic Orchard"]), "Green Ray");
    // and so can a Pool beside my own Orchard, for a land of theirs
    let mine = ["Reflecting Pool", "~Exotic Orchard"];
    assert_eq!(with(&table, &mine, &["~Island"]), "Blue Ray");
    assert_eq!(with(&table, &mine, &["~Exotic Orchard"]), "");
    // colourless goes through no Orchard
    let mine = [orchard, "~Plain Quarry"];
    assert_eq!(with(&table, &mine, &["~Exotic Orchard"]), "");
    // their Pool adds nothing to their lands
    let theirs = ["~Reflecting Pool", "~Island"];
    assert_eq!(with(&table, &[orchard], &theirs), "Blue Ray");
}

#[test]
fn two_of_them_pay_for_a_spell_of_two_colours() {
    let table = table(&[ORCHARD, POOL, ISLAND, STRAIT]);
    let mine = ["Exotic Orchard", "Reflecting Pool"];
    assert_eq!(
        with(&table, &mine, &["~Plain Strait"]),
        "Blue Ray, Pair Ray, Red Ray"
    );
    assert_eq!(with(&table, &mine, &["~Island"]), "Blue Ray");
}

#[test]
fn a_land_that_left_gives_no_colour_any_more() {
    let table = table(&[POOL, STRAIT, ALTAR]);
    let start = position(&["Reflecting Pool", "~Plain Strait", "Plain Altar"], &[]);
    let net = table.net();
    let marking = net.settle(&table.marking(&table.placed(&start), "me"));
    assert_eq!(
        shown(&paid(net, &marking)),
        "activate Plain Altar, Blue Ray, Red Ray"
    );
    let mut found = 0;
    for t in net.enabled_transitions(&marking) {
        if t.is("activate") && t.outputs.iter().any(|(p, _)| *p == *"gy:me:Plain Strait") {
            let after = net.resolve_held(&net.fire(&marking, &t));
            // (the Pool may be sacrificed next)
            assert_eq!(
                shown(&paid(net, &after)),
                "activate Plain Altar",
                "{}",
                t.id
            );
            found += 1;
        }
    }
    assert!(found > 0);
    assert_eq!(with(&table, &["Reflecting Pool"], &[]), "");
}

/// The types and the abilities other permanents give lands, and mana that is counted.
#[test]
fn what_a_land_is_given_counts() {
    let table = table(&[ORCHARD, POOL, URBORG, LANTERN, CRADLE, QUARRY, SPRITE]);
    let mine = ["Exotic Orchard", "~Urborg, Tomb of Yawgmoth"];
    // (the Orchard itself is a Swamp)
    assert_eq!(with(&table, &mine, &["~Plain Quarry"]), "Black Ray");
    let foes = ["~Plain Quarry", "~Chromatic Lantern"];
    assert_eq!(
        with(&table, &["Exotic Orchard"], &foes),
        "Black Ray, Blue Ray, Green Ray, Red Ray, White Ray"
    );
    // no creature: the land would make no mana, so none of a colour
    let orchard = ["Exotic Orchard"];
    assert_eq!(with(&table, &orchard, &["~Gaea's Cradle"]), "");
    let foes = ["~Gaea's Cradle", "~Plain Sprite"];
    assert_eq!(with(&table, &orchard, &foes), "Green Ray");
}

/// The table where each player's commander has this colour identity; None: no commander.
fn led(identity: Option<&[&str]>) -> Table {
    let mut cards: Vec<CardDefinition> = deck(&[TOWER]).into_iter().map(compiled).collect();
    let mut elder = compiled(ELDER);
    if let Some(identity) = identity {
        elder.is_commander = true;
        let marker =
            json!({"kind": "rulesMarker", "text": "Color identity", "colorIdentity": identity});
        elder.rules.push(marker);
    }
    cards.push(elder);
    Table::of([cards.clone(), cards])
}

#[test]
fn a_tower_gives_the_colours_of_my_commander() {
    let mine = ["Command Tower", "~Plain Elder"];
    let colourless: &[&str] = &[];
    for (identity, castable) in [
        (colourless, ""), // CR 903.4f
        (&["U"][..], "Blue Ray"),
        (&["U", "R"][..], "Blue Ray, Red Ray"),
    ] {
        let table = led(Some(identity));
        assert_eq!(with(&table, &mine, &[]), castable);
        assert!(!says(&table, "manaColors:commander"));
    }
    let two = with(
        &led(Some(&["U", "R"])),
        &["Command Tower", "Command Tower", "~Plain Elder"],
        &[],
    );
    assert_eq!(two, "Blue Ray, Pair Ray, Red Ray");
}

#[test]
fn a_tower_with_no_commander_in_the_list_is_told() {
    let table = led(None);
    assert_eq!(with(&table, &["Command Tower"], &[]), "");
    assert!(says(&table, "manaColors:commander"));
}

#[test]
fn each_colour_among_my_permanents_at_once() {
    let table = table(&[TENDER, SPRITE, IMP]);
    let tender = "Bloom Tender";
    assert_eq!(with(&table, &[tender], &["Plain Imp"]), "Green Ray");
    assert_eq!(
        with(&table, &[tender, "~Plain Sprite", "~Plain Sprite"], &[]),
        "Blue Ray, Green Ray"
    );
    assert_eq!(
        with(&table, &[tender, "~Plain Sprite", "~Plain Imp"], &[]),
        "Blue Ray, Green Ray, Pair Ray, Red Ray"
    );
}

#[test]
fn a_land_makes_the_colour_it_keeps() {
    let mut cards: Vec<CardDefinition> = deck(&[ISLAND]).into_iter().map(compiled).collect();
    cards.push(compiled(HEATH));
    let table = Table::of([cards.clone(), cards]);
    assert!(!says(&table, "manaColors:chosen:copies"));
    let mut kept = compiled(HEATH);
    let blue = json!({"kind": "storedDecisionValue", "decisionId": "chosenColor", "value": "U"});
    kept.rules.push(blue);
    let mut start = position(&[], &[]);
    start["players"][0]["battlefield"] =
        json!([{"definition": kept, "localId": "heath", "noEnterTriggers": true}]);
    assert_eq!(cast(&table, &start), "Blue Ray, White Ray");
    // one that entered in this reading: its player says the colour as it is first needed, and it stays
    let mut marking = table.marking(&table.placed(&start), "me");
    marking.set("dyed:me:Thriving Heath:U".into(), 0.0);
    marking.set("dyed:me:Thriving Heath:any".into(), 1.0);
    let net = table.net();
    assert_eq!(
        shown(&paid(net, &marking)),
        "Black Ray, Blue Ray, Green Ray, Red Ray, White Ray"
    );
    for t in net.enabled_transitions(&net.settle(&marking)) {
        if t.is("mana") && t.id.ends_with(":R:choosing") {
            let after = net.fire(&marking, &t);
            assert_eq!(after.of("dyed:me:Thriving Heath:R"), 1.0);
            assert_eq!(after.of("dyed:me:Thriving Heath:any"), 0.0);
        }
    }
}

/// A land exiled and returned by one spell is a new object: it has not chosen yet (CR 400.7).
#[test]
fn a_land_that_comes_back_chooses_again() {
    let mut cards: Vec<CardDefinition> = deck(&[BLINK]).into_iter().map(compiled).collect();
    cards.push(compiled(HEATH));
    let table = Table::of([cards.clone(), cards]);
    let start = main_phase(
        permanents("mine", &["Thriving Heath"]),
        vec![],
        &[BLINK.0],
        &[],
    );
    let net = table.net();
    let mut marking = table.marking(&table.placed(&start), "me");
    marking.set("dyed:me:Thriving Heath:U".into(), 1.0);
    marking.set("dyed:me:Thriving Heath:any".into(), 0.0);
    let marking = net.settle(&marking);
    let mut found = 0;
    for t in net.enabled_transitions(&marking) {
        let aimed = t.told("target").text() == "Thriving Heath";
        if t.is("cast") && t.card.is_some_and(|c| c == *BLINK.0) && aimed {
            let after = net.resolve_held(&net.fire(&marking, &t));
            assert_eq!(after.of("dyed:me:Thriving Heath:U"), 0.0, "{}", t.id);
            assert_eq!(after.of("dyed:me:Thriving Heath:any"), 1.0, "{}", t.id);
            found += 1;
        }
    }
    assert!(found > 0);
}

/// What the odds of a deck's lines read of a land: the colours of the list's commanders, and no mana when they have none.
#[test]
fn a_land_supplies_the_colours_of_the_commanders() {
    let tower =
        Ir::parse(&serde_json::to_string(&compiled(TOWER)).expect("a card")).expect("a card");
    let units = |identity: Option<&[Sym]>| {
        let profile = cast_profile_in(&tower, identity);
        let units = profile.get("mana").get("units").items().iter();
        units.map(Ir::py_str).collect::<Vec<String>>()
    };
    assert_eq!(units(Some(&["U".into(), "R".into()])), ["RU"]);
    assert!(units(Some(&[])).is_empty());
}

#[test]
fn a_deck_without_such_mana_has_nothing_of_it() {
    let table = table(&[ISLAND, STRAIT, QUARRY]);
    let mut told = table.net.unclassified.keys();
    assert!(!told.any(|key| key.starts_with("manaColors:")));
    assert!(!table.net.places.keys().any(|p| p.starts_with("dyed:")));
}
