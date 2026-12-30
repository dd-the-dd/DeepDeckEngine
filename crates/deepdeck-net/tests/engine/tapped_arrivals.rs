//! A creature that enters tapped and that a historic spell untaps (CR 614.1d, 700.6): where it is after each spell, and whether
//! it may attack, are the Engine's.

use super::lasting::Scene;
use super::plays::{RELIC, after, reads};
use super::*;

const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const TRAXOS: Printed = (
    "Traxos, Scourge of Kroog",
    "Legendary Artifact Creature — Dragon Construct",
    "{4}",
    "7/7",
    "Trample\nTraxos enters tapped and doesn't untap during your untap step.\nWhenever you cast a historic spell, untap Traxos. (Artifacts, legendaries, and Sagas are historic.)",
);
const PLAIN: Printed = ("Plain Charm", "Instant", "{0}", "", "You gain 1 life.");
const LEGEND: Printed = (
    "Quiet Decree",
    "Legendary Enchantment",
    "{0}",
    "",
    "",
);
const SAGA: Printed = (
    "Quiet Saga",
    "Enchantment — Saga",
    "{0}",
    "",
    "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after II.)\nI — You gain 1 life.\nII — You gain 1 life.",
);

fn table() -> Table {
    let mut deck = vec![TRAXOS, RELIC, PLAIN, LEGEND, SAGA];
    deck.extend([SWAMP; 20]);
    let table = Table::new(&deck, &deck);
    reads(
        &table,
        &["entersTapped", "untap", "modifier:", "trigger:", "enters:"],
    );
    table
}
fn place(_: &Live, marking: &Marking) -> Vec<String> {
    place_of(TRAXOS.0, marking)
}
/// Where a permanent of mine is: tapped, ready, or untapped and unable to attack (CR 302.6).
fn place_of(name: &str, marking: &Marking) -> Vec<String> {
    ["tapped", "bf", "new", "tappedNew"]
        .iter()
        .filter(|zone| marking.of(&format!("{zone}:me:{name}")) > 0.0)
        .map(|zone| (*zone).to_owned())
        .collect()
}
fn scene(mine: Vec<Value>) -> Scene<'static> {
    Scene {
        pool: &["C", "C", "C", "C"],
        hand: &["Traxos, Scourge of Kroog", "Quiet Relic", "Plain Charm"],
        mine,
        ..Scene::default()
    }
}

#[test]
fn it_enters_tapped_and_an_artifact_untaps_it() {
    let table = table();
    let cast = |cards: &[(&str, &str)]| after(&table, &scene(vec![]), cards, place);
    assert_eq!(cast(&[(TRAXOS.0, "")]), ["tapped", "tappedNew"]);
    // untapped the turn it came, it still can't attack
    assert_eq!(cast(&[(TRAXOS.0, ""), (RELIC.0, "")]), ["new"]);
    // a spell that is not historic does nothing
    let plain = cast(&[(TRAXOS.0, ""), (PLAIN.0, "")]);
    assert_eq!(plain, ["tapped", "tappedNew"]);
}
#[test]
fn one_that_was_there_is_ready_once_untapped() {
    let table = table();
    let there = || scene(vec![at(TRAXOS.0, json!({"tapped": true}))]);
    let cast = |card: &str| {
        let mut scene = there();
        scene.hand = &["Quiet Relic", "Plain Charm", "Quiet Decree", "Quiet Saga"];
        after(&table, &scene, &[(card, "")], place)
    };
    // (artifacts, legendaries and Sagas are historic: CR 700.6)
    for historic in [RELIC, LEGEND, SAGA] {
        assert_eq!(cast(historic.0), ["bf"], "{}", historic.0);
    }
    assert_eq!(cast(PLAIN.0), ["tapped"]);
}
/// Where this one, tapped in the other player's end step, is once my next turn has begun: the same in the Engine and the net.
fn next_turn(table: &Table, name: &str) -> Vec<String> {
    let scene = Scene {
        step: "endStep",
        theirs: true,
        mine: vec![at(name, json!({"tapped": true})), at(RELIC.0, json!({}))],
        ..Scene::default()
    };
    let mut start: Option<Marking> = None;
    let mut begun: Option<Marking> = None;
    let _ = table.try_turns(&scene.position(), 2, |state, request| {
        let marking = table.marking(state, "me");
        if state.active_player == 0 && begun.is_none() {
            begun = Some(marking.clone());
        }
        start.get_or_insert(marking);
        Some(super::lasting::idle(request))
    });
    let (start, begun) = (start.expect("a decision"), begun.expect("my turn begins"));
    let engine = place_of(name, &begun);
    let net = outcomes(table.net, &start, "phase:me:upkeep", |marking| {
        place_of(name, marking)
    });
    assert_eq!(net, BTreeSet::from([engine.clone()]));
    engine
}
#[test]
fn it_does_not_untap_in_my_untap_step() {
    assert_eq!(next_turn(&table(), TRAXOS.0), ["tapped"]);
}

const DRAKE: Printed = (
    "Sleepy Drake",
    "Creature — Drake",
    "{2}",
    "2/2",
    "This creature enters tapped.",
);
const BEARS: Printed = ("Plain Bears", "Creature — Bear", "{2}", "2/2", "");
const STONE: Printed = (
    "Sleepy Stone",
    "Artifact",
    "{2}",
    "",
    "This artifact enters tapped.\n{T}: Add {C}.",
);
const SHRINE: Printed = (
    "Sleepy Shrine",
    "Enchantment",
    "{2}",
    "",
    "This enchantment enters tapped.\nCreatures you control get +1/+1.",
);
const SIBLING: Printed = (
    "Wary Stone",
    "Artifact",
    "{2}",
    "",
    "This artifact enters tapped unless you control an artifact or a creature.",
);
const CRAB: Printed = (
    "Tidal Crab",
    "Creature — Crab",
    "{2}",
    "2/2",
    "Flash\nThis creature enters tapped if it's not your turn.",
);
const RETURN: Printed = (
    "Quiet Return",
    "Sorcery",
    "{0}",
    "",
    "Return target creature card from your graveyard to the battlefield.",
);
const BLINK: Printed = (
    "Quiet Blink",
    "Instant",
    "{0}",
    "",
    "Exile target creature you control, then return it to the battlefield under its owner's control.",
);

fn sleepers() -> Table {
    let mut deck = vec![
        DRAKE, BEARS, STONE, SHRINE, SIBLING, CRAB, RETURN, BLINK, RELIC, PLAIN,
    ];
    deck.extend([SWAMP; 20]);
    let table = Table::new(&deck, &deck);
    reads(&table, &["entersTapped", "untap"]);
    table
}
/// Where `watched` is once I played this card, these being on my battlefield and in my graveyard. The Charm stays in my hand.
fn played(
    table: &Table,
    card: &str,
    watched: &str,
    (mine, graveyard): (&[&str], &[&str]),
    theirs: bool,
) -> Vec<String> {
    let scene = Scene {
        step: if theirs { "endStep" } else { "precombatMain" },
        theirs,
        pool: &["C", "C"],
        hand: &[card, PLAIN.0],
        graveyard,
        mine: mine.iter().map(|name| at(name, json!({}))).collect(),
        ..Scene::default()
    };
    after(table, &scene, &[(card, "")], |_, marking| {
        place_of(watched, marking)
    })
}
const NOTHING: (&[&str], &[&str]) = (&[], &[]);

/// CR 614.1d: a creature, an artifact, an enchantment; and a creature whose text does not say it.
#[test]
fn a_permanent_cast_enters_as_its_text_says() {
    let table = sleepers();
    let cast = |card: Printed| played(&table, card.0, card.0, NOTHING, false);
    assert_eq!(cast(DRAKE), ["tapped", "tappedNew"]);
    assert_eq!(cast(BEARS), ["new"]);
    assert_eq!(cast(STONE), ["tapped"]);
    assert_eq!(cast(SHRINE), ["tapped"]);
}
/// Whatever puts it there: from the graveyard, or exiled and returned at once.
#[test]
fn it_enters_tapped_by_another_way() {
    let table = sleepers();
    for (card, there) in [
        (DRAKE.0, vec!["tapped", "tappedNew"]),
        (BEARS.0, vec!["new"]),
    ] {
        let returned = played(&table, RETURN.0, card, (&[], &[card]), false);
        assert_eq!(returned, there, "{card}, from the graveyard");
        let blinked = played(&table, BLINK.0, card, (&[card], &[]), false);
        assert_eq!(blinked, there, "{card}, from the battlefield");
    }
}
/// CR 502.3: it untaps with the others as my next turn begins.
#[test]
fn it_untaps_in_my_next_untap_step() {
    let table = sleepers();
    for card in [DRAKE, STONE, SHRINE] {
        assert_eq!(next_turn(&table, card.0), ["bf"], "{}", card.0);
    }
}
/// The condition is read before it is there (CR 614.12): it is no artifact I control yet.
#[test]
fn a_condition_is_read_as_it_enters() {
    let table = sleepers();
    let stone = |mine: &[&str]| played(&table, SIBLING.0, SIBLING.0, (mine, &[]), false);
    assert_eq!(stone(&[]), ["tapped"]);
    assert_eq!(stone(&[BEARS.0]), ["bf"]);
    assert_eq!(stone(&[RELIC.0]), ["bf"]);
    let crab = |theirs: bool| played(&table, CRAB.0, CRAB.0, NOTHING, theirs);
    assert_eq!(crab(false), ["new"]);
    assert_eq!(crab(true), ["tapped", "tappedNew"]);
}
/// A deck where no card says it has none of its places nor of its moves.
#[test]
fn a_deck_without_such_a_card_is_written_as_before() {
    let deck = [[BEARS; 4], [RELIC; 4], [SWAMP; 4]].concat();
    let table = Table::new(&deck, &deck);
    assert!(
        table
            .net
            .places
            .keys()
            .all(|p| !p.starts_with("tappedNew:"))
    );
    let moves = table.net.transitions.all();
    assert!(moves.iter().all(|t| t.told("comesTapped").is_null()));
}
