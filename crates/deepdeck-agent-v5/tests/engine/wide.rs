//! An attack into a wide board: the blocks it is weighed against are the ones the defender would choose.

use crate::{Match, Printed, Script, asked, at, nothing};
use deepdeck_agent_v5::search::combat_search::CombatSearch;
use deepdeck_agent_v5::search::step::Step;
use deepdeck_agent_v5::search::win_share::NATURAL;
use deepdeck_engine_runtime::engine::{EngineDecisionRequest, GameState};
use serde_json::{Value, json};
use std::rc::Rc;

const BEAR: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const KNIGHT: Printed = (
    "Youthful Knight",
    "Creature — Human Knight",
    "{1}{W}",
    "2/1",
    "First strike",
);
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

/// The game at the end of the turn, as `pick` plays it.
fn end_of_turn(
    cards: &Match,
    position: &Value,
    mut pick: impl FnMut(&EngineDecisionRequest) -> usize,
) -> GameState {
    let mut engine = cards.engine(position);
    let turn = engine.state().turn_number;
    let mut script = Script {
        pick: |_: &GameState, request: &EngineDecisionRequest| Some(pick(request)),
        over: false,
    };
    let ended = engine.run_next_turn_dyn(&mut script, turn);
    assert!(ended.is_ok(), "the game stopped: {:?}", ended.err());
    engine.state().clone()
}

/// The Engine: a 3/4 that blocks a 2/2 kills it and lives.
#[test]
fn a_grown_creature_blocks_for_free() {
    let cards = Match::new(&[BEAR], &[SHADE, MEMNITE]);
    let mut attacked = 0;
    let end = end_of_turn(&cards, &position(3), |request| {
        let option = |word: &str| request.options.iter().position(|o| o.label.contains(word));
        if let Some(attack) = option("Attack with").filter(|_| attacked < 3) {
            attacked += 1;
            return attack;
        }
        let block = request
            .options
            .iter()
            .position(|o| o.label.starts_with("Block") && o.label.ends_with("with Frozen Shade"));
        block.unwrap_or_else(|| nothing(request))
    });
    assert_eq!(attacked, 3);
    let left = (
        creatures(&end, 0, "Grizzly Bears"),
        creatures(&end, 1, "Frozen Shade"),
    );
    assert_eq!(left, (2, 1), "a Bear died, the Shade lives");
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

/// One creature of mine attacks into `their` creatures.
fn duel(mine: &str, theirs: &str, many: usize) -> Value {
    json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "declareAttackers", "beginStep": true,
        "players": [
            {"playerId": "me", "life": 20, "battlefield": [at(mine, json!({}))],
             "library": vec![at(mine, json!({})); 12]},
            {"playerId": "opponent", "life": 20, "battlefield": vec![at(theirs, json!({})); many],
             "library": vec![at(theirs, json!({})); 12]},
        ],
    })
}

/// The Engine's end of a duel where every creature that can block does: (creatures of mine, creatures of theirs).
fn all_block(cards: &Match, position: &Value, mine: &str, theirs: &str) -> (usize, usize) {
    let end = end_of_turn(cards, position, |request| {
        let go = |o: &str| o.starts_with("Attack with") || o.starts_with("Block");
        let option = request.options.iter().position(|o| go(&o.label));
        option.unwrap_or_else(|| nothing(request))
    });
    (creatures(&end, 0, mine), creatures(&end, 1, theirs))
}

/// Two 1/1 that block a 2/2 together kill it, and the first blocks read have them do it.
#[test]
fn small_creatures_block_together() {
    let cards = Match::new(&[BEAR], &[MEMNITE]);
    let position = duel("Grizzly Bears", "Memnite", 2);
    let end = all_block(&cards, &position, "Grizzly Bears", "Memnite");
    assert_eq!(end.0, 0, "the Bear dies");
    let mut seen = false;
    cards.play(&position, |state, request| {
        let agent = cards.agent();
        let seat = agent.seat(&asked(state, request)).expect("a net");
        let (_, declared) = seat.andor.all_out_attack(&seat.marking).expect("an attack");
        let none = Default::default();
        let sets = seat
            .andor
            .natural_block_sets(&declared, &none, &seat.andor.blocks);
        assert!(sets.iter().any(|(steps, _)| steps.len() == 2), "{sets:?}");
        seen = true;
        None
    });
    assert!(seen);
}

/// A 2/2 that blocks a 2/1 with first strike dies before it strikes: no good block.
#[test]
fn a_block_into_first_strike_is_not_a_trade() {
    let cards = Match::new(&[KNIGHT], &[BEAR]);
    let position = duel("Youthful Knight", "Grizzly Bears", 1);
    let end = all_block(&cards, &position, "Youthful Knight", "Grizzly Bears");
    assert_eq!(end, (1, 0));
    let mut seen = false;
    cards.play(&position, |state, request| {
        let agent = cards.agent();
        let seat = agent.seat(&asked(state, request)).expect("a net");
        let (_, declared) = seat.andor.all_out_attack(&seat.marking).expect("an attack");
        let block = &seat.andor.able_blocks(&seat.andor.blocks, &declared)[0];
        assert_eq!(seat.andor.block_trade(&declared, block), 0);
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
            assert_eq!(chosen.label, best.label, "{most}");
        }
        seen = true;
        None
    });
    assert!(seen);
}
