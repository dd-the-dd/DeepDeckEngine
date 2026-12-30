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

fn table() -> Table {
    let mut deck = vec![TRAXOS, RELIC, PLAIN];
    deck.extend([SWAMP; 20]);
    let table = Table::new(&deck, &deck);
    reads(
        &table,
        &["entersTapped", "untap", "modifier:", "trigger:", "enters:"],
    );
    table
}
/// Where it is: tapped, ready, or untapped and unable to attack (CR 302.6).
fn place(_: &Live, marking: &Marking) -> Vec<String> {
    ["tapped", "bf", "new", "tappedNew"]
        .iter()
        .filter(|zone| marking.of(&format!("{zone}:me:{}", TRAXOS.0)) > 0.0)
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
        scene.hand = &["Quiet Relic", "Plain Charm"];
        after(&table, &scene, &[(card, "")], place)
    };
    assert_eq!(cast(RELIC.0), ["bf"]);
    assert_eq!(cast(PLAIN.0), ["tapped"]);
}
/// It is as tapped once my next turn has begun, in the Engine and in the net.
#[test]
fn it_does_not_untap_in_my_untap_step() {
    let table = table();
    let mut scene = scene(vec![at(TRAXOS.0, json!({"tapped": true}))]);
    scene.mine.push(at(RELIC.0, json!({})));
    scene.theirs = true;
    scene.hand = &[];
    scene.pool = &[];
    scene.step = "endStep";
    let mut read: Option<(Marking, Marking)> = None;
    let mut start = None;
    let _ = table.try_turns(&scene.position(), 2, |state, request| {
        let marking = table.marking(state, "me");
        if start.is_none() {
            start = Some(marking.clone());
        }
        if state.active_player == 0 && read.is_none() {
            read = Some((start.clone()?, marking));
        }
        Some(super::lasting::idle(request))
    });
    let (before, engine) = read.expect("my turn begins");
    assert_eq!(place(table.net, &engine), ["tapped"]);
    let net = outcomes(table.net, &before, "phase:me:upkeep", |marking| {
        place(table.net, marking)
    });
    assert_eq!(net, BTreeSet::from([vec!["tapped".to_owned()]]));
}
