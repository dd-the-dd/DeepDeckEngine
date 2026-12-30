//! An attack into a wide board: the blocks it is weighed against are the ones the defender would choose.

use crate::{Match, Printed, asked, at, nothing};
use deepdeck_agent_v5::search::combat_search::CombatSearch;
use deepdeck_agent_v5::search::step::Step;
use deepdeck_agent_v5::search::win_share::NATURAL;
use deepdeck_engine_runtime::engine::GameState;
use serde_json::{Value, json};
use std::rc::Rc;

const BEAR: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const MEMNITE: Printed = ("Memnite", "Artifact Creature — Construct", "{0}", "1/1", "");
const SHADE: Printed = (
    "Frozen Shade",
    "Creature — Shade",
    "{2}{B}",
    "0/1",
    "{B}: Frozen Shade gets +1/+1 until end of turn.",
);

/// Three Bears of mine may attack; the opponent has a Shade grown to 3/4 and `small` Memnites.
fn position(small: usize) -> Value {
    let mut theirs = vec![at("Frozen Shade", json!({"counters": {"+1/+1": 3}}))];
    theirs.extend(vec![at("Memnite", json!({})); small]);
    json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "declareAttackers", "beginStep": true,
        "players": [
            {"playerId": "me", "life": 20, "battlefield": vec![at("Grizzly Bears", json!({})); 3],
             "library": vec![at("Grizzly Bears", json!({})); 12]},
            {"playerId": "opponent", "life": 16, "battlefield": theirs,
             "library": vec![at("Memnite", json!({})); 12]},
        ],
    })
}

fn creatures(state: &GameState, player: usize, name: &str) -> usize {
    state.players[player]
        .battlefield
        .iter()
        .filter(|card| card.definition.name == name)
        .count()
}

/// The Engine: a 3/4 that blocks a 2/2 kills it and lives.
#[test]
fn a_grown_creature_blocks_for_free() {
    let cards = Match::new(&[BEAR], &[SHADE, MEMNITE]);
    let mut attacked = 0;
    let mut end = None;
    cards.play(&position(3), |state, request| {
        if json!(state.step) == "postcombatMain" {
            end = Some((
                creatures(state, 0, "Grizzly Bears"),
                creatures(state, 1, "Frozen Shade"),
            ));
            return None;
        }
        let option = |word: &str| request.options.iter().position(|o| o.label.contains(word));
        if let Some(attack) = option("Attack with").filter(|_| attacked < 3) {
            attacked += 1;
            return Some(attack);
        }
        let block = request
            .options
            .iter()
            .position(|o| o.label.starts_with("Block") && o.label.ends_with("with Frozen Shade"));
        Some(block.unwrap_or_else(|| nothing(request)))
    });
    assert_eq!(attacked, 3);
    assert_eq!(end, Some((2, 1)), "a Bear died, the Shade lives");
}

/// So the first blocks an attack is weighed against have it block, though the card is printed 0/1.
#[test]
fn the_first_blocks_read_are_judged_at_the_sizes_in_play() {
    let cards = Match::new(&[BEAR], &[SHADE, MEMNITE]);
    let mut seen = false;
    cards.play(&position(3), |state, request| {
        let agent = cards.agent();
        let seat = agent.seat(&asked(state, request)).expect("a net");
        let (_, declared) = seat.andor.all_out_attack(&seat.marking).expect("an attack");
        let none = Default::default();
        let sets = seat
            .andor
            .natural_block_sets(&declared, &none, &seat.andor.blocks);
        let shade = |steps: &Vec<Step>| {
            steps
                .iter()
                .filter(|s| s.transition.contains("Frozen Shade"))
                .count()
        };
        let good = &sets.last().expect("a block").0;
        assert_eq!(shade(good), 1, "{good:?}");
        seen = true;
        None
    });
    assert!(seen);
}

/// A search the clock stops has read several attacks, and the best of them against more blocks than the two first ones.
#[test]
fn a_search_cut_short_has_read_its_best_attack_the_most() {
    let cards = Match::new(&[BEAR], &[SHADE, MEMNITE]);
    let mut seen = false;
    cards.play(&position(5), |state, request| {
        let agent = cards.agent();
        let seat = agent.seat(&asked(state, request)).expect("a net");
        let search = agent.search(&seat.net, &seat.andor);
        let whole = CombatSearch::new(search.clone()).choose(&seat.marking, None, false, 1e9);
        let best = whole.best.expect("read whole");
        // (each reading of the search is one line's)
        for most in [6, 12, 24] {
            let search = agent.search(&seat.net, &seat.andor);
            let e = search.e.clone();
            let until = e.readings.get() + most;
            let read = Rc::downgrade(&e);
            *e.halted.borrow_mut() = Some(Rc::new(move || {
                read.upgrade().is_none_or(|e| e.readings.get() >= until)
            }));
            let cut = CombatSearch::new(search).choose(&seat.marking, None, false, 1e9);
            *e.halted.borrow_mut() = None;
            assert!(
                cut.lines.len() > NATURAL as usize,
                "{most}: {}",
                cut.lines.len()
            );
            let chosen = cut.best.expect("a line");
            let value = |label| {
                whole
                    .lines
                    .iter()
                    .find(|l| l.label == label)
                    .map(|l| l.value)
            };
            println!(
                "{most}: {} {} {:?}",
                chosen.label,
                chosen.value,
                value(chosen.label)
            );
            assert_eq!(chosen.label, best.label, "{most}");
        }
        seen = true;
        None
    });
    assert!(seen);
}
