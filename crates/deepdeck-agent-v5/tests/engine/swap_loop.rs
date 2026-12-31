//! A swap that untaps its own source, and damage each time the other card enters: repeated until the opponent is dead, each
//! target and each "tap or untap" answered on the way.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_agent_v5::search::comparator::observed_marking;
use deepdeck_agent_v5::search::repeats::{Effort, repeated_win};
use deepdeck_net::Sym;
use serde_json::{Value, json};

pub const LENS: Printed = (
    "Sly Lens",
    "Artifact",
    "{1}",
    "",
    "When this artifact enters or leaves the battlefield, you may tap or untap target creature.",
);
pub const PRESS: Printed = (
    "Spark Press",
    "Artifact",
    "{2}",
    "",
    "When this artifact enters, it deals 2 damage to any target.",
);
pub const SWAPPER: Printed = (
    "Scrap Swapper",
    "Creature — Goblin Artificer",
    "{R}",
    "1/1",
    "{T}: Choose target artifact a player controls and target artifact card in that player's graveyard. If both targets are still legal as this ability resolves, that player simultaneously sacrifices the artifact and returns the artifact card to the battlefield.",
);
const WALL: Printed = ("Plain Wall", "Creature — Wall", "{2}", "0/7", "Defender");
pub const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");

#[test]
fn the_swap_is_repeated_until_the_opponent_is_dead() {
    let cards = Match::new(&[LENS, PRESS, SWAPPER, MOUNTAIN], &[WALL, MOUNTAIN]);
    let library: Vec<Value> = vec![at("Mountain", json!({})); 12];
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": [at("Scrap Swapper", json!({})), at("Sly Lens", json!({}))],
         "graveyard": [at("Spark Press", json!({}))], "library": library.clone()},
        {"playerId": "opponent", "life": 9, "battlefield": [at("Plain Wall", json!({}))], "library": library},
    ]});
    let agent = cards.agent();
    let mut done: Vec<String> = vec![];
    let won = cards.outcome(&there, |state, request| {
        if request.player_id != "me" {
            return nothing(request);
        }
        let taken = answer(&agent, state, request);
        done.push(request.options[taken].label.clone());
        taken
    });
    assert_eq!(won.as_deref(), Some("me"), "{done:#?}");
}

const TRINKETS: [&str; 8] = [
    "Bell", "Bolt", "Coil", "Dial", "Gear", "Hook", "Knob", "Lamp",
];

/// Of all the swaps of a wide board, those that leave the least to give back are gone on from first: the round trip is there
/// after a few positions, not after every swap has been tried.
#[test]
fn the_round_trip_is_found_among_many_other_swaps() {
    let mut mine = vec![LENS, PRESS, SWAPPER, MOUNTAIN];
    mine.extend(TRINKETS.map(|name| (name, "Artifact", "{1}", "", "")));
    let cards = Match::new(&mine, &[WALL, MOUNTAIN]);
    let library: Vec<Value> = vec![at("Mountain", json!({})); 12];
    let [there, gone] = [0, 4].map(|from| TRINKETS[from..from + 4].iter());
    let named = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    let mut board = named(&["Scrap Swapper", "Scrap Swapper", "Spark Press", "Sly Lens"]);
    board.extend(there.map(|n| at(n, json!({}))));
    let mut grave = named(&["Sly Lens"]);
    grave.extend(gone.map(|n| at(n, json!({}))));
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": board, "graveyard": grave, "library": library.clone()},
        {"playerId": "opponent", "life": 9, "battlefield": [at("Plain Wall", json!({}))], "library": library},
    ]});
    let net = cards.net();
    let mut marking = None;
    cards.play(&there, |state, request| {
        marking = Some(observed_marking(
            &net,
            &asked(state, request).game.raw,
            "me",
            None,
        ));
        None
    });
    let effort = Effort {
        positions: 40,
        ..Effort::default()
    };
    let found = repeated_win(
        &net,
        &marking.expect("a decision"),
        Sym::new("me"),
        effort,
        &|| true,
    );
    assert!(found.is_some());
}
