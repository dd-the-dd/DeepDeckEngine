//! Leyline of the Void: the cards that come to the opponent's graveyard are exiled, those that were there before stay (CR
//! 614.1a), in the Engine and in the net.

use crate::storm::{MEMNITE, SWAMP};
use crate::{Match, Printed, asked, at, nothing, read};
use deepdeck_engine_runtime::engine::{DecisionKind, GameState};
use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::{Live, Marking, Sym, ir, sym};
use serde_json::{Value, json};

const LEYLINE: Printed = (
    "Leyline of the Void",
    "Enchantment",
    "{2}{B}{B}",
    "",
    "If this card is in your opening hand, you may begin the game with it on the battlefield.\nIf a card would be put into an opponent's graveyard from anywhere, exile it instead.",
);
const MURDER: Printed = (
    "Murder",
    "Instant",
    "{1}{B}{B}",
    "",
    "Destroy target creature.",
);

fn named(names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| at(n, json!({}))).collect()
}

/// The position as I see it, with every move that must be made made.
fn seen(net: &Live, state: &GameState) -> Marking {
    let decision = ir!({"playerId": "me", "observation": read(state)});
    net.settle(&marking_from_decision(net.net(), &decision, None))
}

/// The opponent's graveyard (Memnites, Swamps, all of it) and exile.
fn theirs(m: &Marking) -> [f64; 4] {
    [
        "gy:opponent:Memnite",
        "gy:opponent:Swamp",
        "gy:opponent",
        "exile:opponent",
    ]
    .map(|place| m.at(Sym::new(place)))
}

#[test]
fn a_leyline_leaves_the_cards_already_in_the_graveyard() {
    let cards = Match::new(&[LEYLINE, MURDER, SWAMP], &[MEMNITE, SWAMP]);
    let net = cards.net();
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": named(&["Leyline of the Void", "Murder"]), "battlefield": named(&["Swamp"; 7]),
         "library": named(&["Swamp"; 12])},
        {"playerId": "opponent", "life": 20, "battlefield": named(&["Memnite"]),
         "graveyard": named(&["Memnite", "Swamp", "Swamp"]), "library": named(&["Swamp"; 12])}
    ]});
    // what I do, the move of the net that does it, and the opponent's cards after it
    let script = [
        (
            "Cast Leyline of the Void",
            "cast:me:Leyline of the Void",
            [1.0, 2.0, 3.0, 0.0],
        ),
        ("Cast Murder", "cast:me:Murder", [1.0, 2.0, 3.0, 1.0]),
    ];
    let (mut done, mut failed) = (0, Vec::<String>::new());
    cards.play(&there, |state, request| {
        if request.player_id != "me"
            || request.kind != DecisionKind::Priority
            || !state.stack.is_empty()
        {
            return Some(nothing(request));
        }
        let here = seen(&net, state);
        if done > 0 && theirs(&here) != script[done - 1].2 {
            failed.push(format!(
                "read after {}: {:?}",
                script[done - 1].0,
                theirs(&here)
            ));
        }
        let (label, id, after) = *script.get(done)?;
        let offered = asked(state, request).actions();
        let Some(at) = offered
            .iter()
            .position(|a| a.label().as_str().contains(label))
        else {
            return Some(nothing(request)); // (a land tapped)
        };
        // the mana is not compared: the pool is full
        let paid = ["mana:me", "mana:me:B"]
            .into_iter()
            .fold(here.clone(), |m, pool| m.with(Sym::new(pool), 9.0));
        let moves = net.transitions.all();
        let way = moves
            .iter()
            .filter(|t| t.id.starts_with(id))
            .find_map(|t| net.try_fire(&paid, t));
        match way.map(|m| theirs(&net.settle(&m))) {
            Some(found) if found == after => {}
            found => failed.push(format!("{id} in the net: {found:?}, not {after:?}")),
        }
        done += 1;
        Some(at)
    });
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    assert_eq!(done, script.len(), "every step was played");
    assert!(net.has(sym!("keeps:opponent:Memnite")));
}
