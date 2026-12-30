//! Two creatures of one card and of different sizes attack me: what v5 blocks, played by the Engine to the end of the turn. The
//! same positions with two cards are the control.

use crate::{Match, Printed, answer, at, nothing};
use deepdeck_engine_runtime::engine::ActionKind;
use serde_json::json;

const BEAR: Printed = ("Plain Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const TWIN: Printed = ("Other Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const HAWK: Printed = ("Plain Hawk", "Creature — Bird", "{1}{W}", "1/1", "Flying");
const OGRE: Printed = ("Plain Ogre", "Creature — Ogre", "{3}{R}", "4/4", "");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");

/// I have 3 life, a Hawk that can block and what untaps for my turn. The opponent has a Bear with a +1/+1 counter, a card named
/// `grown`, and one without: the grown one attacks, or `both` do. Who has won at the end of the turn with the blocks v5
/// declares, or with those of `mine` when they are given; and the blocks.
fn blocked(
    grown: &str,
    grown_first: bool,
    both: bool,
    mine: Option<bool>,
) -> (Option<String>, Vec<String>) {
    let cards = Match::new(&[HAWK, OGRE, SWAMP], &[BEAR, TWIN, SWAMP]);
    let library = vec![at("Swamp", json!({})); 12];
    let mut theirs = vec![
        at(grown, json!({"counters": {"+1/+1": 1}})),
        at(BEAR.0, json!({})),
    ];
    if !grown_first {
        theirs.reverse();
    }
    let tapped = json!({"tapped": true});
    let there = json!({"turnNumber": 6, "activePlayerId": "opponent", "step": "declareAttackers", "beginStep": true,
    "players": [
        {"playerId": "me", "life": 3, "library": library.clone(), "battlefield": [
            at(HAWK.0, json!({})), at(HAWK.0, tapped.clone()), at(OGRE.0, tapped)]},
        {"playerId": "opponent", "life": if both { 1 } else { 2 }, "library": library, "battlefield": theirs},
    ]});
    let agent = cards.agent();
    let mut blocks = vec![];
    let winner = cards.outcome(&there, |state, request| {
        let size = |id: &Option<String>| {
            let mut all = state.players.iter().flat_map(|p| &p.battlefield);
            let card = all.find(|c| Some(&c.instance_id) == id.as_ref());
            card.map_or(0, |c| c.counters.get("+1/+1").copied().unwrap_or(0))
        };
        let of = |kind: ActionKind| request.options.iter().position(|o| o.kind == kind);
        if request.player_id == "opponent" {
            let attack = request.options.iter().position(|o| {
                o.kind == ActionKind::DeclareAttacker && (both || size(&o.card_instance_id) == 1)
            });
            return attack.unwrap_or_else(|| nothing(request));
        }
        if of(ActionKind::DeclareBlocker).is_none() {
            return nothing(request);
        }
        let taken = match mine {
            None => answer(&agent, state, request),
            Some(true) => of(ActionKind::DeclareBlocker).expect("a block"),
            Some(false) => nothing(request),
        };
        blocks.push(request.options[taken].label.clone());
        taken
    });
    (winner, blocks)
}

/// The Engine: unblocked, the grown one alone deals the last 3.
#[test]
fn the_grown_one_has_to_be_blocked() {
    for grown in [BEAR.0, TWIN.0] {
        let (left, _) = blocked(grown, true, false, Some(false));
        let (stopped, blocks) = blocked(grown, true, false, Some(true));
        assert_eq!(left.as_deref(), Some("opponent"), "{grown}");
        assert_eq!(stopped, None, "{grown}: {blocks:?}");
    }
}

/// v5 blocks it, whether its card is that of the other or not.
#[test]
fn like_creatures_are_blocked_at_their_own_sizes() {
    let mut wrong = vec![];
    for both in [false, true] {
        for first in [true, false] {
            for (grown, what) in [(TWIN.0, "two cards"), (BEAR.0, "one card")] {
                let (winner, blocks) = blocked(grown, first, both, None);
                let told = format!(
                    "{what}|{}|the grown one {}|{blocks:?}",
                    if both { "both attack" } else { "one attacks" },
                    if first { "first" } else { "last" },
                );
                let dead = winner.as_deref() == Some("opponent");
                println!("DECISION|{told}|{}", if dead { "dead" } else { "alive" });
                if dead {
                    wrong.push(told);
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
