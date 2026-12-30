//! Two copies of a legend that differ by their counters, and an attack that kills exactly with an Equipment on one of
//! several alike creatures.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_agent_v5::search::comparator::observed_marking;
use deepdeck_net::{Live, Marking, sym};
use serde_json::json;
use std::rc::Rc;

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
const AURA: Printed = (
    "Small Wings",
    "Enchantment — Aura",
    "{U}",
    "",
    "Enchant creature\nEnchanted creature gets +1/+0.",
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

/// Three Flying Men, the first with this on it, as the net reads them; with the power the Engine shows, or without.
fn three_men(on: Printed, shown: bool) -> (Rc<Live>, Marking) {
    let cards = Match::new(&[FLYER, on, ISLAND], &[ISLAND]);
    let net = cards.net();
    let men = |more| at("Flying Men", more);
    let there = json!({
        "turnNumber": 14, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "library": vec![at("Island", json!({})); 10], "battlefield": [
                men(json!({"localId": "first"})), men(json!({})), men(json!({})),
                at(on.0, json!({"attachedTo": "first"})),
            ]},
            {"playerId": "opponent", "life": 4, "library": vec![at("Island", json!({})); 10]},
        ],
    });
    let mut read = None;
    cards.play(&there, |state, request| {
        let mut raw = asked(state, request).game.raw.clone();
        let stats = deepdeck_engine_runtime::engine::GameEngine::calculated_permanent_stats(state);
        if shown {
            raw = raw.with("calculatedStats", crate::read(&stats));
        }
        read = Some(observed_marking(&net, &raw, "me", None));
        None
    });
    (net, read.expect("a decision"))
}

/// The one that wears an Equipment is apart: its power is its own, and the others have none of it.
#[test]
fn the_bonus_of_an_equipment_is_on_the_one_that_wears_it() {
    for shown in [true, false] {
        let (net, m) = three_men(POWER, shown);
        assert_eq!(m.at(sym!("bf:me:Flying Men")), 2.0);
        assert_eq!(m.at(sym!("boost:me:Flying Men")), 0.0);
        let mut wearers = net.kinds.iter().filter(|((side, kind), info)| {
            *side == *"me" && !info.worn.is_empty() && m.at(sym!("bf:me:{kind}")) == 1.0
        });
        let ((_, kind), info) = wearers.next().expect("one wears it");
        assert_eq!(info.power + m.at(sym!("boost:me:{kind}")), 2.0, "{shown}");
        assert!(wearers.next().is_none());
    }
}

/// A bonus on one of three alike creatures is read as a third on each: together they still deal all of it.
#[test]
fn a_bonus_shared_by_alike_creatures_is_whole_together() {
    let (_, read) = three_men(AURA, true);
    let each = 1.0 + read.at(sym!("boost:me:Flying Men"));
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
