//! The blocks v5 expects of the opponent: those that cost the attacker the most, not every blocker on one attacker.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_agent_v5::search::combat_search::CombatSearch;
use deepdeck_engine_runtime::engine::ActionKind;
use serde_json::{Value, json};

const GIANT: Printed = ("Plain Giant", "Creature — Giant", "{3}{U}", "4/4", "");
const IMP: Printed = ("Plain Imp", "Creature — Imp", "{U}", "1/1", "");
const ELF: Printed = ("Plain Elf", "Creature — Elf", "{U}", "1/1", "");
const JUMP: Printed = (
    "High Leap",
    "Sorcery",
    "{U}",
    "",
    "Target creature gains flying until end of turn.",
);
const LOOK: Printed = ("Plain Study", "Sorcery", "{U}", "", "Draw two cards.");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const WALL: Printed = ("Plain Wall", "Creature — Wall", "{1}{G}", "0/9", "");
const OGRE: Printed = ("Plain Ogre", "Creature — Ogre", "{3}{R}", "9/9", "Trample");

fn cards() -> Match {
    Match::new(&[GIANT, IMP, ELF, JUMP, LOOK, ISLAND], &[WALL, OGRE])
}

/// My Giant and two 1/1 against `walls`; the opponent has 2 life left and a tapped Ogre that kills me next turn.
fn there(step: &str, walls: usize) -> Value {
    let mut theirs = vec![at(WALL.0, json!({})); walls];
    theirs.push(at(OGRE.0, json!({"tapped": true})));
    let mine: Vec<Value> = [GIANT.0, IMP.0, ELF.0, ISLAND.0]
        .map(|name| at(name, json!({})))
        .into();
    json!({"turnNumber": 5, "activePlayerId": "me", "step": step, "beginStep": step == "declareAttackers", "players": [
        {"playerId": "me", "life": 2, "battlefield": mine, "hand": [at(LOOK.0, json!({})), at(JUMP.0, json!({}))],
         "library": vec![at(ISLAND.0, json!({})); 12]},
        {"playerId": "opponent", "life": 2, "battlefield": theirs, "library": vec![at(WALL.0, json!({})); 12]},
    ]})
}

/// Who wins when all my creatures attack into three walls, all three on the Giant or (`spread`) one on each attacker.
fn attacked(spread: bool) -> Option<String> {
    let mut blocked: Vec<Option<String>> = vec![];
    cards().outcome(&there("declareAttackers", 3), |_, request| {
        let of = |kind: ActionKind| request.options.iter().position(|o| o.kind == kind);
        if request.player_id == "me" {
            return of(ActionKind::DeclareAttacker).unwrap_or_else(|| nothing(request));
        }
        let block = request.options.iter().position(|o| {
            o.kind == ActionKind::DeclareBlocker
                && if spread {
                    !blocked.contains(&o.attacker_id)
                } else {
                    o.label.contains(GIANT.0)
                }
        });
        let Some(block) = block else {
            return nothing(request);
        };
        blocked.push(request.options[block].attacker_id.clone());
        block
    })
}

/// The Engine: three walls on the Giant let two damage in, one wall on each attacker lets none.
#[test]
fn one_wall_on_each_attacker_saves_the_defender() {
    assert_eq!(attacked(false).as_deref(), Some("me"));
    assert_eq!(attacked(true), None);
}

/// The first blocks read have one that leaves no attacker unblocked.
#[test]
fn the_first_blocks_read_stop_every_attacker() {
    let mut seen = false;
    cards().play(&there("declareAttackers", 3), |state, request| {
        let agent = cards().agent();
        let seat = agent.seat(&asked(state, request)).expect("a net");
        let (_, declared) = seat.andor.all_out_attack(&seat.marking).expect("an attack");
        let none = Default::default();
        let sets = seat
            .andor
            .natural_block_sets(&declared, &none, &seat.andor.blocks);
        let all = |set: &String| [GIANT, IMP, ELF].iter().all(|c| set.contains(c.0));
        let named: Vec<String> = sets.iter().map(|(steps, _)| format!("{steps:?}")).collect();
        assert!(named.iter().any(all), "{named:#?}");
        seen = true;
        None
    });
    assert!(seen);
}

/// So the attack alone is no win: the Giant has to fly over the walls, and the card that says so is cast before.
#[test]
fn the_giant_flies_over_the_walls() {
    let cards = cards();
    let agent = cards.agent();
    let mut done = vec![];
    let mut blocked: Vec<Option<String>> = vec![];
    let winner = cards.outcome(&there("precombatMain", 3), |state, request| {
        if request.player_id == "me" {
            let taken = answer(&agent, state, request);
            done.push(format!(
                "{} {:?}",
                request.options[taken].label,
                agent.explanation.borrow()
            ));
            return taken;
        }
        let block = request.options.iter().position(|o| {
            o.kind == ActionKind::DeclareBlocker && !blocked.contains(&o.attacker_id)
        });
        let Some(block) = block else {
            return nothing(request);
        };
        blocked.push(request.options[block].attacker_id.clone());
        block
    });
    assert_eq!(winner.as_deref(), Some("me"), "{done:#?}");
}

/// Ten walls may block in more ways than are read at first; with time left the best attack is read against all of them.
#[test]
fn no_block_is_left_out_while_there_is_time() {
    let mut seen = false;
    cards().play(&there("declareAttackers", 10), |state, request| {
        let agent = cards().agent();
        let seat = agent.seat(&asked(state, request)).expect("a net");
        let search = agent.search(&seat.net, &seat.andor);
        let read = CombatSearch::new(search).choose(&seat.marking, None, false, 1e9);
        let best = read.best.expect("a line");
        assert!(!best.bounded, "{}", best.label);
        seen = true;
        None
    });
    assert!(seen);
}
