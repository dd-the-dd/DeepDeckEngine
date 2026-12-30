//! Two creatures of one card and of different sizes: what v5 blocks when they attack it, and whether it attacks with the one that
//! can, played on by the Engine. The same positions with two cards are the control.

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

/// I have a Bear with two +1/+1 counters, a card named `grown`, and one without; one of them is tapped. The opponent has a tapped
/// Ogre that kills me next turn unless the other one stays to block. The `grown` one able to attack wins at once (4 life left);
/// the small one does not (3 left), and leaves me without a blocker. Who has won after the opponent's turn, with the attack v5
/// declares or with those of `mine` when they are given; and what was declared.
fn attacked(
    grown: &str,
    grown_first: bool,
    grown_ready: bool,
    mine: Option<bool>,
) -> (Option<String>, Vec<String>) {
    let cards = Match::new(&[BEAR, TWIN, SWAMP], &[OGRE, SWAMP]);
    let library = vec![at("Swamp", json!({})); 12];
    let mut field = vec![
        at(
            grown,
            json!({"counters": {"+1/+1": 2}, "tapped": !grown_ready}),
        ),
        at(BEAR.0, json!({"tapped": grown_ready})),
    ];
    if !grown_first {
        field.reverse();
    }
    let there = json!({"turnNumber": 6, "activePlayerId": "me", "step": "declareAttackers", "beginStep": true,
    "players": [
        {"playerId": "me", "life": 4, "library": library.clone(), "battlefield": field},
        {"playerId": "opponent", "life": if grown_ready { 4 } else { 3 }, "library": library, "battlefield": [
            at(OGRE.0, json!({"tapped": true}))]},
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
            None => answer(&agent, state, request),
            Some(goes) if goes || attack.is_none() => done,
            Some(_) => nothing(request),
        };
        declared.push(request.options[taken].label.clone());
        taken
    });
    (winner, declared)
}

/// The Engine: the grown one wins by attacking; the small one loses by attacking, and does not by staying.
#[test]
fn only_the_grown_one_wins_by_attacking() {
    for grown in [BEAR.0, TWIN.0] {
        for (ready, goes, winner) in [
            (true, true, Some("me")),
            (true, false, None),
            (false, true, Some("opponent")),
            (false, false, None),
        ] {
            let (won, declared) = attacked(grown, true, ready, Some(goes));
            assert_eq!(won.as_deref(), winner, "{grown}: {declared:?}");
        }
    }
}

/// v5 attacks with the grown one and keeps the small one, whether their cards are one or two.
#[test]
fn like_creatures_attack_at_their_own_sizes() {
    let mut wrong = vec![];
    for ready in [true, false] {
        for first in [true, false] {
            for (grown, what) in [(TWIN.0, "two cards"), (BEAR.0, "one card")] {
                let (winner, declared) = attacked(grown, first, ready, None);
                let told = format!(
                    "ATTACK|{what}|the {} one can attack|the grown one {}|{declared:?}|won: {winner:?}",
                    if ready { "grown" } else { "small" },
                    if first { "first" } else { "last" },
                );
                println!("DECISION|{told}");
                if winner.as_deref() != ready.then_some("me") {
                    wrong.push(told);
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
