//! Costs that tap untapped permanents their controller chooses: a creature that arrived this turn pays them, as summoning
//! sickness binds {T} and {Q} only (CR 302.6).

use super::*;

const DRUID: Printed = (
    "Heritage Druid",
    "Creature — Elf Druid",
    "{G}",
    "1/1",
    "Tap three untapped Elves you control: Add {G}{G}{G}.",
);
const LLANOWAR: Printed = (
    "Llanowar Elves",
    "Creature — Elf Druid",
    "{G}",
    "1/1",
    "{T}: Add {G}.",
);
const DRUM: Printed = (
    "Springleaf Drum",
    "Artifact",
    "{1}",
    "",
    "{T}, Tap an untapped creature you control: Add one mana of any color.",
);
const EARTHCRAFT: Printed = (
    "Earthcraft",
    "Enchantment",
    "{1}{G}",
    "",
    "Tap an untapped creature you control: Untap target basic land.",
);
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "");
/// Always castable: a player with nothing to do is asked nothing.
const MEMNITE: Printed = ("Memnite", "Artifact Creature — Construct", "{0}", "1/1", "");

fn table() -> Table {
    let deck = [DRUID, LLANOWAR, DRUM, EARTHCRAFT, FOREST, MEMNITE].repeat(8);
    Table::new(&deck, &deck)
}

/// A card there since before, arrived this turn, or tapped.
fn ready(name: &str) -> Value {
    at(name, json!({}))
}
fn arrived(name: &str) -> Value {
    at(name, json!({"enteredThisTurn": true}))
}
fn tapped(name: &str) -> Value {
    at(name, json!({"tapped": true}))
}

fn position(mut board: Vec<Value>) -> Value {
    for (i, card) in board.iter_mut().enumerate() {
        card["localId"] = json!(format!("card {i}"));
    }
    let library = vec![json!({"definitionId": "Forest"}); 5];
    json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": board, "library": library, "hand": [{"definitionId": "Memnite"}]},
        {"playerId": "opponent", "life": 20, "library": library}]})
}

/// Where my permanents are, and my mana.
fn mine(marking: &Marking) -> Vec<String> {
    let mut found: Vec<String> = marking
        .iter()
        .filter(|(p, n)| {
            let zones = ["bf:me:", "new:me:", "tapped:me:", "mana:me"];
            *n != 0.0 && zones.iter().any(|z| p.starts_with(z))
        })
        .map(|(p, n)| format!("{p}={n}"))
        .collect();
    found.sort();
    found
}

/// The cards whose mana ability the Engine offers, and those whose ability the net can use.
#[track_caller]
fn sources(board: Vec<Value>) -> BTreeSet<String> {
    let table = table();
    let (state, request) = table.play(&position(board), |_, _| None);
    let engine: BTreeSet<String> = request
        .options
        .iter()
        .filter(|o| o.decisions.get("manaAbility") == Some(&json!(true)))
        .filter_map(|o| Some(name_of(&state, o.card_instance_id.as_ref()?)))
        .collect();
    let moves = table
        .net
        .enabled_transitions(&table.marking(&state, "me"))
        .into_iter();
    let net: BTreeSet<String> = moves
        .filter(|t| t.is("mana") && t.of("me"))
        .filter_map(|t| Some(t.card?.to_string()))
        .collect();
    assert_eq!(net, engine);
    engine
}

#[test]
fn creatures_that_arrived_this_turn_pay_a_cost_that_taps_them() {
    let druid = "Heritage Druid";
    let elf = "Llanowar Elves";
    let three = |board| sources(board).contains(druid);
    assert!(three(vec![arrived(druid), arrived(elf), arrived(elf)]));
    assert!(three(vec![ready(druid), ready(elf), arrived(elf)]));
    assert!(!three(vec![tapped(druid), arrived(elf), arrived(elf)]));
    assert!(!three(vec![arrived(druid), arrived(elf)]));
}

#[test]
fn the_tap_symbol_still_waits_a_turn() {
    let elf = "Llanowar Elves";
    assert!(sources(vec![arrived(elf)]).is_empty());
    assert!(sources(vec![ready(elf)]).contains(elf));
}

#[test]
fn a_creature_that_arrived_plays_the_drum() {
    let (drum, elf) = ("Springleaf Drum", "Llanowar Elves");
    assert!(sources(vec![ready(drum), arrived(elf)]).contains(drum));
    assert!(!sources(vec![ready(drum), tapped(elf)]).contains(drum));
}

/// Three Elves of which one arrived: the Engine and the net tap the same, for the same mana.
#[test]
fn the_same_elves_end_up_tapped() {
    let table = table();
    let elf = "Llanowar Elves";
    let board = vec![ready("Heritage Druid"), ready(elf), arrived(elf)];
    let mut used = false;
    let mut before = None;
    let (after, _) = table.play(&position(board), |state, request| {
        if used {
            return None;
        }
        used = true;
        before = Some(state.clone());
        request.options.iter().position(|o| {
            let card = o.card_instance_id.as_ref();
            o.kind == ActionKind::ActivateAbility
                && card.is_some_and(|id| name_of(state, id) == "Heritage Druid")
        })
    });
    let start = table.marking(&before.expect("a decision"), "me");
    let moves = table.net.enabled_transitions(&start).into_iter();
    let ends: BTreeSet<Vec<String>> = moves
        .filter(|t| t.is("mana") && t.card == Some("Heritage Druid".into()))
        .map(|t| mine(&table.net.fire(&start, &t)))
        .collect();
    let engine = mine(&table.marking(&after, "me"));
    assert_eq!(ends, BTreeSet::from([engine]));
}

/// With more Elves than it takes, those that could not attack go first.
#[test]
fn the_ready_ones_are_kept() {
    let table = table();
    let elf = "Llanowar Elves";
    let board = vec![
        arrived("Heritage Druid"),
        ready(elf),
        ready(elf),
        arrived(elf),
    ];
    let (state, _) = table.play(&position(board), |_, _| None);
    let start = table.marking(&state, "me");
    let left = table
        .net
        .enabled_transitions(&start)
        .into_iter()
        .filter(|t| t.is("mana") && t.card == Some("Heritage Druid".into()))
        .map(|t| table.net.fire(&start, &t).at("bf:me:Llanowar Elves".into()));
    assert_eq!(left.reduce(f64::max), Some(1.0));
}

#[test]
fn it_untaps_a_land_with_earthcraft() {
    let table = table();
    for (creature, can) in [
        (arrived("Llanowar Elves"), true),
        (tapped("Llanowar Elves"), false),
    ] {
        let board = vec![ready("Earthcraft"), tapped("Forest"), creature];
        let (state, request) = table.play(&position(board), |_, _| None);
        let marking = table.marking(&state, "me");
        let engine = offered(&state, &request).contains("activate Earthcraft");
        let net = allowed(table.net, &marking).contains("activate Earthcraft");
        assert_eq!((engine, net), (can, can));
    }
}
