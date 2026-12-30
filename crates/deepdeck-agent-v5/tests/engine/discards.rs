//! At the end of the turn the Engine asks for the cards over seven: a reanimator puts its creature in the graveyard.

use crate::{Match, Printed, answer, at, nothing, read};
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::{Ir, Marking, Sym, sym};
use serde_json::{Value, json};

const REANIMATE: Printed = (
    "Reanimate",
    "Sorcery",
    "{B}",
    "",
    "Put target creature card from a graveyard onto the battlefield under your control. You lose life equal to its mana value.",
);
const DEMON: Printed = (
    "Old Demon",
    "Creature — Demon",
    "{8}{B}{B}",
    "7/7",
    "Flying",
);
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");

#[test]
fn the_creature_to_reanimate_is_discarded() {
    let cards = Match::new(&[REANIMATE, DEMON, SWAMP], &[SWAMP]);
    let named = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    let mut hand = named(&["Reanimate", "Old Demon"]);
    hand.extend(named(&["Swamp"; 7]));
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "postcombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": hand, "battlefield": named(&["Swamp"]), "library": named(&["Swamp"; 12])},
            {"playerId": "opponent", "life": 20, "library": named(&["Swamp"; 12])},
        ],
    });
    let agent = cards.agent();
    let mut gone: Vec<String> = vec![];
    cards.play(&there, |state, request| {
        if request.kind != DecisionKind::Discard {
            return Some(nothing(request));
        }
        let taken = answer(&agent, state, request);
        gone.push(request.options[taken].label.clone());
        Some(taken)
    });
    gone.sort();
    assert_eq!(gone, ["Discard Old Demon", "Discard Swamp"]);
}

const GAMBLE: Printed = (
    "Gamble",
    "Sorcery",
    "{R}",
    "",
    "Search your library for a card, put that card into your hand, discard a card at random, then shuffle.",
);
/// What keeps me asked: without a choice to make, the Engine passes for me.
const ORB: Printed = (
    "Zuran Orb",
    "Artifact",
    "{0}",
    "",
    "Sacrifice a land: You gain 2 life.",
);
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");

/// Gamble's discard is a draw among the cards held once the card found is in hand, that one included: the net has each of
/// them go to the graveyard by name, by chance, and the Engine's own discard is one of these.
#[test]
fn a_card_discarded_at_random_may_be_the_one_just_found() {
    let cards = Match::new(&[GAMBLE, DEMON, ORB, MOUNTAIN], &[MOUNTAIN]);
    let net = cards.net();
    let front = "cast:me:Gamble:Old Demon";
    let casts = net.transitions.all();
    let casts: Vec<_> = casts.iter().filter(|t| t.id.starts_with(front)).collect();
    assert_eq!(casts.len(), 1, "finding the Demon is one move");
    let mut held = Marking::new();
    for (place, n) in [
        ("window:sorcery:me", 1.0),
        ("mana:me", 1.0),
        ("mana:me:R", 1.0),
        ("hand:me", 2.0),
        ("hand:me:Gamble", 1.0),
        ("hand:me:Mountain", 1.0),
        ("lib:me", 5.0),
        ("lib:me:Old Demon", 1.0),
    ] {
        held = held.with(Sym::new(place), n);
    }
    let found = net.settle(&net.try_fire(&held, casts[0]).expect("Gamble is cast"));
    let discards = net.transitions.all();
    let chances: Vec<_> = discards
        .iter()
        .filter(|t| t.is("discard") && net.enabled(&found, t))
        .collect();
    let mut gone: Vec<&str> = chances.iter().map(|t| t.told("discards").text()).collect();
    gone.sort();
    assert_eq!(gone, ["Mountain", "Old Demon"]);
    for t in chances {
        assert!(t.told("chance").truthy());
        let (card, after) = (t.told("discards"), net.fire(&found, t));
        let count = |zone: &str| after.at(sym!("{zone}:me:{}", card.text()));
        assert_eq!((count("gy"), count("hand")), (1.0, 0.0));
        assert_eq!(
            (after.at("gy:me".into()), after.at("hand:me".into())),
            (2.0, 1.0)
        );
    }

    let named = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": named(&["Gamble", "Mountain"]),
             "battlefield": named(&["Mountain", "Zuran Orb"]), "library": named(&["Old Demon"; 8])},
            {"playerId": "opponent", "life": 20, "library": named(&["Mountain"; 12])},
        ],
    });
    let mut zones: Option<(Vec<String>, Vec<String>)> = None;
    cards.play(&there, |state, request| {
        let names = |cards: Ir| {
            let name = |c: &Ir| c.get("definition").get("name").text().to_string();
            let mut names: Vec<String> = cards.items().iter().map(name).collect();
            names.sort();
            names
        };
        let me = &state.players[0];
        if me.graveyard.len() == 2 && zones.is_none() {
            zones = Some((names(read(&me.hand)), names(read(&me.graveyard))));
        }
        let cast = request
            .options
            .iter()
            .position(|o| o.label.contains("Cast Gamble"));
        Some(cast.unwrap_or_else(|| nothing(request)))
    });
    let (hand, graveyard) = zones.expect("Gamble resolved");
    let lists = |names: &[&str]| -> Vec<String> { names.iter().map(|n| n.to_string()).collect() };
    let kept_the_land =
        hand == lists(&["Mountain"]) && graveyard == lists(&["Gamble", "Old Demon"]);
    let kept_the_demon =
        hand == lists(&["Old Demon"]) && graveyard == lists(&["Gamble", "Mountain"]);
    assert!(kept_the_land || kept_the_demon, "{hand:?} {graveyard:?}");
}
