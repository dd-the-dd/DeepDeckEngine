//! An attack that does not kill, with the only creature that can stop what kills me next turn: it stays.

use crate::{Match, Printed, answer, at, nothing};
use deepdeck_engine_runtime::engine::ActionKind;
use serde_json::json;

const SMALL: Printed = ("Plain Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const LARGE: Printed = ("Tall Bear", "Creature — Bear", "{3}{G}", "4/4", "");
const OGRE: Printed = ("Plain Ogre", "Creature — Ogre", "{3}{R}", "4/4", "");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");

/// I have 4 life, a small creature that can attack and a large one, tapped; the opponent has 3 life and a tapped Ogre. Who has
/// won after their turn, the small one attacking or not (`mine`), or as v5 declares; and what was declared, with its reasons.
fn played(mine: Option<bool>) -> (Option<String>, Vec<String>) {
    let cards = Match::new(&[SMALL, LARGE, SWAMP], &[OGRE, SWAMP]);
    let library = vec![at("Swamp", json!({})); 12];
    let tapped = json!({"tapped": true});
    let there = json!({"turnNumber": 6, "activePlayerId": "me", "step": "declareAttackers", "beginStep": true,
    "players": [
        {"playerId": "me", "life": 4, "library": library.clone(),
         "battlefield": [at(SMALL.0, json!({})), at(LARGE.0, tapped.clone())]},
        {"playerId": "opponent", "life": 3, "library": library, "battlefield": [at(OGRE.0, tapped)]},
    ]});
    let agent = cards.agent();
    let mut declared = vec![];
    let winner = cards.outcome_in(&there, 2, |state, request| {
        let of = |kind: ActionKind| request.options.iter().position(|o| o.kind == kind);
        let attack = of(ActionKind::DeclareAttacker);
        let block = of(ActionKind::DeclareBlocker);
        if request.player_id == "opponent" {
            return attack.unwrap_or_else(|| nothing(request));
        }
        let Some(done) = attack.or(block) else {
            return nothing(request);
        };
        let taken = match mine {
            None => {
                let taken = answer(&agent, state, request);
                let (why, counted) = (agent.explanation.borrow(), agent.value_counters.borrow());
                declared.push(format!("{why:?} {counted:?}"));
                taken
            }
            Some(goes) if goes || attack.is_none() => done,
            Some(_) => nothing(request),
        };
        declared.push(request.options[taken].label.clone());
        taken
    });
    (winner, declared)
}

/// The Engine: attacking loses, staying does not.
#[test]
fn the_attack_of_the_last_blocker_loses() {
    assert_eq!(played(Some(true)).0.as_deref(), Some("opponent"));
    assert_eq!(played(Some(false)).0, None);
}

#[test]
fn the_last_blocker_stays() {
    let (winner, declared) = played(None);
    assert_eq!(winner, None, "{declared:#?}");
}
