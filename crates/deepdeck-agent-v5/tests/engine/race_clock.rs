//! A loop takes no time: its clock is the renewals the other side gets before the end, not the moves it makes.

use crate::{Match, Printed, asked, at};
use deepdeck_agent_v5::race::clock::{Renewals, renewed};
use deepdeck_agent_v5::search::comparator::observed_marking;
use deepdeck_agent_v5::search::repeats::{Effort, repeated_win};
use deepdeck_net::Sym;
use serde_json::{Value, json};

const LENS: Printed = (
    "Sly Lens",
    "Artifact",
    "{1}",
    "",
    "When this artifact enters or leaves the battlefield, you may tap or untap target creature.",
);
const PRESS: Printed = (
    "Spark Press",
    "Artifact",
    "{2}",
    "",
    "When this artifact enters, it deals 2 damage to any target.",
);
const SWAPPER: Printed = (
    "Scrap Swapper",
    "Creature — Goblin Artificer",
    "{R}",
    "1/1",
    "{T}: Choose target artifact a player controls and target artifact card in that player's graveyard. If both targets are still legal as this ability resolves, that player simultaneously sacrifices the artifact and returns the artifact card to the battlefield.",
);
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");

#[test]
fn a_loop_ends_within_the_same_renewal_however_many_swaps_it_takes() {
    let cards = Match::new(&[LENS, PRESS, SWAPPER, MOUNTAIN], &[MOUNTAIN]);
    let net = cards.net();
    let library: Vec<Value> = vec![at("Mountain", json!({})); 12];
    let mut swaps = vec![];
    for life in [9, 41, 101] {
        let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
            {"playerId": "me", "life": 20, "battlefield": [at("Scrap Swapper", json!({})), at("Sly Lens", json!({}))],
             "graveyard": [at("Spark Press", json!({}))], "library": library.clone()},
            {"playerId": "opponent", "life": life, "battlefield": [], "library": library.clone()},
        ]});
        let mut marking = None;
        cards.play(&there, |state, request| {
            let raw = asked(state, request).game.raw;
            marking = Some(observed_marking(&net, &raw, "me", None));
            None
        });
        let start = marking.expect("a decision");
        let me = Sym::new("me");
        let found = repeated_win(&net, &start, me, Effort::default(), &|| true);
        let line: Vec<Sym> = found.expect("a loop").line.concat();
        let (clock, _) = renewed(&net, &start, &line).expect("the line can be played");
        assert_eq!(clock, Renewals([0, 0]), "at {life} life");
        swaps.push(line.len());
    }
    assert!(swaps[0] < swaps[1] && swaps[1] < swaps[2], "{swaps:?}");
}
