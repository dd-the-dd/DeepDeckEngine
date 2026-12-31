//! Two copies of a legend that differ by their counters, and an attack that kills exactly with an Equipment on one of
//! several alike creatures.

use crate::{Match, Printed, answer, asked, at, compiled, nothing, read};
use deepdeck_agent_v5::deck::deck_lines::DeckLines;
use deepdeck_agent_v5::search::comparator::observed_marking;
use deepdeck_net::{Ir, sym};
use serde_json::json;

const DEPTHS: Printed = (
    "Dark Depths",
    "Legendary Snow Land",
    "",
    "",
    "Dark Depths enters with ten ice counters on it.\n{3}: Remove an ice counter from Dark Depths.\nWhen Dark Depths has no ice counters on it, sacrifice it. If you do, create Marit Lage, a legendary 20/20 black Avatar creature token with flying and indestructible.",
);
const STAGE: Printed = (
    "Thespian's Stage",
    "Land",
    "",
    "",
    "{T}: Add {C}.\n{2}, {T}: This land becomes a copy of target land, except it has this ability.",
);
/// It copies a card in the graveyard, never the land in play.
const GROVE: Printed = (
    "Echo Grove",
    "Land",
    "",
    "",
    "{T}: Add {G}.\nDelirium — {2}{G}{G}: This land becomes a copy of target permanent card in your graveyard until end of turn. Activate only if there are four or more card types among cards in your graveyard.",
);
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const HASTE: Printed = (
    "Skateboard",
    "Artifact — Equipment",
    "{1}",
    "",
    "When this Equipment enters, tap target permanent.\nEquipped creature gets +1/+0 and has haste.\nEquip {1}",
);
const POWER: Printed = (
    "Shuko",
    "Artifact — Equipment",
    "{1}",
    "",
    "Equipped creature gets +1/+0.\nEquip {0}",
);
const FLYER: Printed = ("Flying Men", "Creature — Human", "{U}", "1/1", "Flying");
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");

/// Their library is empty, so either copy wins in the end: the one the line needs stays, and it wins this turn.
#[test]
fn the_legend_the_plan_goes_on_with_stays() {
    let cards = Match::new(&[DEPTHS, STAGE, HASTE, FOREST], &[ISLAND]);
    let there = json!({
        "turnNumber": 13, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 6, "library": vec![at("Forest", json!({})); 10], "battlefield": [
                at("Dark Depths", json!({"counters": {"ice": 9}})),
                at("Thespian's Stage", json!({})),
                at("Skateboard", json!({"noEnterTriggers": true})),
                at("Forest", json!({})),
                at("Forest", json!({})),
                at("Forest", json!({})),
            ]},
            {"playerId": "opponent", "life": 16, "battlefield": [at("Island", json!({}))]},
        ],
    });
    let agent = cards.agent();
    let (mut asked_which, mut made, mut attacked) = (false, false, false);
    cards.play(&there, |state, request| {
        if request.player_id != "me" {
            return Some(nothing(request));
        }
        let taken = answer(&agent, state, request);
        asked_which |= request.options[taken].id.starts_with("legend-rule:");
        attacked |= request.options[taken].label == "Attack with Marit Lage";
        made |= state.players[0]
            .battlefield
            .iter()
            .any(|card| card.definition.name == "Marit Lage");
        Some(taken)
    });
    assert!(asked_which, "the Stage did not become Dark Depths");
    assert!(made, "the copy with its ice counters was kept");
    assert!(attacked, "Marit Lage did not attack");
}

/// A bonus on one of three alike creatures is read as a third on each: together they still deal all of it.
#[test]
fn a_bonus_shared_by_alike_creatures_is_whole_together() {
    let cards = Match::new(&[FLYER, POWER, ISLAND], &[ISLAND]);
    let net = cards.net();
    let men = |more| at("Flying Men", more);
    let there = json!({
        "turnNumber": 14, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "library": vec![at("Island", json!({})); 10], "battlefield": [
                men(json!({"localId": "first"})), men(json!({})), men(json!({})),
                at("Shuko", json!({"attachedTo": "first"})),
            ]},
            {"playerId": "opponent", "life": 4, "library": vec![at("Island", json!({})); 10]},
        ],
    });
    let mut read = None;
    cards.play(&there, |state, request| {
        let mut raw = asked(state, request).game.raw.clone();
        let stats = deepdeck_engine_runtime::engine::GameEngine::calculated_permanent_stats(state);
        raw = raw.with("calculatedStats", crate::read(&stats));
        read = Some(observed_marking(&net, &raw, "me", None));
        None
    });
    let each = 1.0 + read.expect("a decision").at(sym!("boost:me:Flying Men"));
    // (in whatever order they are dealt, after another's whole damage too)
    for before in 0..4 {
        let dealt = (0..3).fold(f64::from(before), |sum, _| sum + each);
        let whole = f64::from(before) + 4.0;
        assert!(
            dealt >= whole && dealt < whole + 1e-3,
            "{dealt} for {whole}"
        );
    }
}

/// The cards that turn Dark Depths into its token, as the lines of the deck have them.
fn copiers(cards: &[Printed]) -> Vec<String> {
    let deck: Vec<Ir> = cards
        .iter()
        .map(|card| {
            let card = read(&compiled(*card));
            card.with("quantity", 4_i64).with("section", "main")
        })
        .collect();
    let lines = DeckLines::of_deck(&deck, 100, 60.0, &|| 0.0);
    let copies = lines.lines.iter().filter(|line| line.family == *"copy");
    copies
        .flat_map(|line| &line.needs[1].ways)
        .map(|way| way.card.to_string())
        .collect()
}

#[test]
fn a_land_that_copies_a_card_in_the_graveyard_is_no_copy_of_the_land_in_play() {
    assert_eq!(copiers(&[DEPTHS, GROVE, FOREST]), Vec::<String>::new());
    assert_eq!(
        copiers(&[DEPTHS, STAGE, GROVE, FOREST]),
        ["Thespian's Stage"]
    );
}

/// Dark Depths makes no mana: with nothing to take its counters off, the land drop goes to the land that pays for a creature.
#[test]
fn a_land_that_waits_for_its_counters_is_not_played_for_nothing() {
    let cards = Match::new(&[DEPTHS, GROVE, BEAR, FOREST], &[ISLAND]);
    let there = json!({
        "turnNumber": 3, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "library": vec![at("Forest", json!({})); 12],
             "hand": [at("Dark Depths", json!({})), at("Forest", json!({})), at("Bear", json!({}))],
             "battlefield": [at("Echo Grove", json!({}))]},
            {"playerId": "opponent", "life": 20, "library": vec![at("Island", json!({})); 12], "battlefield": [at("Island", json!({}))]},
        ],
    });
    let agent = cards.agent();
    let mut played = String::new();
    cards.play(&there, |state, request| {
        if request.player_id != "me" {
            return Some(nothing(request));
        }
        let taken = answer(&agent, state, request);
        played = request.options[taken].label.clone();
        None
    });
    assert!(played.contains("Forest"), "{played}");
}
