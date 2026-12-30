//! The blocks v5 expects of the opponent: those that cost the attacker the most, not every blocker on one attacker.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_agent_v5::search::combat_search::CombatSearch;
use deepdeck_agent_v5::search::turn_tree::TurnTree;
use deepdeck_engine_runtime::engine::{ActionKind, DecisionKind, LegalAction};
use deepdeck_net::Sym;
use serde_json::{Value, json};

const GIANT: Printed = ("Plain Giant", "Creature — Giant", "{3}{U}", "4/4", "");
const IMP: Printed = ("Plain Imp", "Creature — Imp", "{U}", "1/1", "");
const ELF: Printed = ("Plain Elf", "Creature — Elf", "{0}", "1/1", "");
const MENTOR: Printed = (
    "Mentor of the Meek",
    "Creature — Human Soldier",
    "{2}{W}",
    "2/2",
    "Whenever another creature you control with power 2 or less enters, you may pay {1}. If you do, draw a card.",
);
const BOLT: Printed = (
    "Lightning Bolt",
    "Instant",
    "{R}",
    "",
    "Lightning Bolt deals 3 damage to any target.",
);
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const WALL: Printed = ("Plain Wall", "Creature — Wall", "{1}{G}", "0/9", "");
const OGRE: Printed = ("Plain Ogre", "Creature — Ogre", "{3}{R}", "9/9", "Trample");

fn cards() -> Match {
    Match::new(&[GIANT, IMP, ELF, ISLAND], &[WALL, OGRE])
}

/// My Giant and two 1/1 against `walls`; the opponent has 2 life left and a tapped Ogre that kills me next turn.
fn there(step: &str, walls: usize) -> Value {
    let mut theirs = vec![at(WALL.0, json!({})); walls];
    theirs.push(at(OGRE.0, json!({"tapped": true})));
    let mine: Vec<Value> = [GIANT.0, IMP.0, ELF.0, ISLAND.0]
        .map(|name| at(name, json!({})))
        .into();
    json!({"turnNumber": 5, "activePlayerId": "me", "step": step, "beginStep": step == "declareAttackers", "players": [
        {"playerId": "me", "life": 2, "battlefield": mine,
         "library": vec![at(ISLAND.0, json!({})); 12]},
        {"playerId": "opponent", "life": 2, "battlefield": theirs, "library": vec![at(WALL.0, json!({})); 5]},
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

/// So the attack alone is no win: the mana is kept for the spell that deals the last 3, not paid for a card.
#[test]
fn the_mana_is_kept_for_the_spell_that_wins() {
    let cards = Match::new(&[GIANT, IMP, MENTOR, ELF, BOLT, MOUNTAIN], &[WALL, OGRE]);
    let named =
        |names: &[&str]| -> Vec<Value> { names.iter().map(|name| at(name, json!({}))).collect() };
    let mut theirs = named(&[WALL.0; 3]);
    theirs.push(at(OGRE.0, json!({"tapped": true})));
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 2, "battlefield": named(&[MENTOR.0, GIANT.0, IMP.0, MOUNTAIN.0]),
         "hand": named(&[ELF.0, BOLT.0]), "library": named(&[GIANT.0; 12])},
        {"playerId": "opponent", "life": 3, "battlefield": theirs, "library": named(&[WALL.0; 5])},
    ]});
    let agent = cards.agent();
    let mut said = vec![];
    cards.play(&there, |state, request| {
        agent.remember_stack(&asked(state, request));
        if request.kind == DecisionKind::ResolutionChoice && request.player_id == "me" {
            said.push(
                request.options[answer(&agent, state, request)]
                    .label
                    .clone(),
            );
            return None;
        }
        let elf = request.options.iter().position(|o| o.label.contains(ELF.0));
        Some(elf.unwrap_or_else(|| nothing(request)))
    });
    let why = format!("{said:?} {:?}", agent.explanation.borrow());
    assert!(said.iter().any(|s| s.starts_with("Decline")), "{why}");
}

const HILL: Printed = ("Plain Hill", "Creature — Elemental", "{U}", "0/9", "");
const TITAN: Printed = ("Plain Titan", "Creature — Giant", "{4}{U}", "6/6", "");
const BEAR: Printed = ("Plain Bear", "Creature — Bear", "{1}{G}", "2/2", "");

/// Who wins after my next turn when my Titan and two 0/9 attack three Bears, all three on the Titan or (`spread`) one on each
/// attacker; and what the blocks v5 expects leave of the Titan.
fn titan(spread: bool) -> (Option<String>, f64) {
    let cards = Match::new(&[TITAN, HILL, ISLAND], &[BEAR]);
    let mine: Vec<Value> = [TITAN.0, HILL.0, HILL.0]
        .map(|name| at(name, json!({})))
        .into();
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "declareAttackers", "beginStep": true, "players": [
        {"playerId": "me", "life": 20, "battlefield": mine, "library": vec![at(ISLAND.0, json!({})); 12]},
        {"playerId": "opponent", "life": 6, "battlefield": vec![at(BEAR.0, json!({})); 3],
         "library": vec![at(BEAR.0, json!({})); 5]},
    ]});
    let mut left = None;
    let mut blocked: Vec<Option<String>> = vec![];
    let winner = cards.outcome_in(&there, 3, |state, request| {
        let turn = state.turn_number;
        if left.is_none() {
            let agent = cards.agent();
            let seat = agent.seat(&asked(state, request)).expect("a net");
            let (_, declared) = seat.andor.all_out_attack(&seat.marking).expect("an attack");
            let tree = TurnTree::new(&agent.search(&seat.net, &seat.andor).e, &[], &[]);
            let end = tree.blocs(Sym::new("me"), &declared, &seat.marking);
            let titan = |zone: &str| end.at(Sym::new(&format!("{zone}:me:{}", TITAN.0)));
            left = Some(titan("bf") + titan("tapped"));
        }
        if request.player_id == "me" {
            let attack = |o: &LegalAction| o.kind == ActionKind::DeclareAttacker;
            return request
                .options
                .iter()
                .position(attack)
                .unwrap_or_else(|| nothing(request));
        }
        let block = request.options.iter().position(|o| {
            o.kind == ActionKind::DeclareBlocker
                && turn == 5
                && if spread {
                    !blocked.contains(&o.attacker_id)
                } else {
                    o.label.contains(TITAN.0)
                }
        });
        let Some(block) = block else {
            return nothing(request);
        };
        blocked.push(request.options[block].attacker_id.clone());
        block
    });
    (winner, left.expect("an attack"))
}

/// One blocker on each attacker is only what is tried first: where the three together kill the Titan, that is the answer.
#[test]
fn every_blocker_on_the_largest_attacker_when_it_kills_it() {
    let (together, left) = titan(false);
    assert_eq!(together, None, "the Titan is dead");
    assert_eq!(titan(true).0.as_deref(), Some("me"), "the Titan comes back");
    assert_eq!(left, 0.0);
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
