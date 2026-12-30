//! A free ability that targets, aimed again and again at a creature that mills when it is targeted: the loop is played as far
//! as it is worth something, and not when it brings nothing.

use crate::flashbacks::RETURN;
use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_agent_v5::agent::ahead::Counted;
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_engine_runtime::engine::{
    DecisionKind, DecisionProvider, EngineDecisionRequest, EngineError, GameState, LegalAction,
};
use serde_json::{Value, json};
use std::rc::Rc;

pub const NOMADS: Printed = (
    "Nomads en-Kor",
    "Creature — Kor Nomad Soldier",
    "{W}",
    "1/1",
    "{0}: The next 1 damage that would be dealt to this creature this turn is dealt to target creature you control instead.",
);
pub const ILLUSIONIST: Printed = (
    "Cephalid Illusionist",
    "Creature — Octopus Wizard",
    "{1}{U}",
    "1/1",
    "Whenever this creature becomes the target of a spell or ability, mill three cards.",
);
pub const NARCOMOEBA: Printed = (
    "Narcomoeba",
    "Creature — Illusion",
    "{1}{U}",
    "1/1",
    "Flying\nWhen this creature is put into your graveyard from your library, you may put it onto the battlefield.",
);
pub const ORACLE: Printed = (
    "Thassa's Oracle",
    "Creature — Merfolk Wizard",
    "{U}{U}",
    "1/3",
    "When this creature enters, look at the top X cards of your library, where X is your devotion to blue. Put up to one of them on top of your library and the rest on the bottom of your library in a random order. If X is greater than or equal to the number of cards in your library, you win the game.",
);
const MEMNITE: Printed = ("Memnite", "Artifact Creature — Construct", "{0}", "1/1", "");
pub const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
pub const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");

/// The agent for me, an opponent that does nothing: each activation of the Nomads, with the cards left in my library.
struct Turn {
    agent: TreeAgent,
    aimed: Vec<(String, usize)>,
}

impl DecisionProvider for Turn {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.player_id != "me" {
            return Ok(nothing(request));
        }
        // (whether a Narcomoeba comes back is not the agent's to say yet: it does)
        let yes = |option: &LegalAction| !option.label.contains("Decline");
        let taken = match request.kind {
            DecisionKind::ResolutionChoice => request.options.iter().position(yes).unwrap_or(0),
            _ => answer(&self.agent, state, request),
        };
        let option = &request.options[taken];
        let left = state.players[0].library.len();
        let source = option.card_instance_id.as_deref().unwrap_or_default();
        if source.contains("Nomads") {
            self.aimed.push((option.label.clone(), left));
        }
        Ok(taken)
    }

    fn choose_number(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        if request.player_id != "me" {
            return Ok(1);
        }
        let said = self
            .agent
            .make_decision(&asked(state, request))
            .get("numberValue")
            .py_str();
        Ok(said.parse().unwrap_or(1)) // (a number the agent does not say: once more)
    }
}

/// The game after some turns from a main phase of `active`: what the Nomads aimed at, and the state.
fn play(
    cards: &Match,
    active: &str,
    turns: u32,
    mine: &[&str],
    hand: &[&str],
    library: &[&str],
) -> (Vec<(String, usize)>, GameState) {
    play_with(cards.agent(), cards, active, turns, mine, hand, library)
}

/// The same with this agent.
fn play_with(
    agent: TreeAgent,
    cards: &Match,
    active: &str,
    turns: u32,
    mine: &[&str],
    hand: &[&str],
    library: &[&str],
) -> (Vec<(String, usize)>, GameState) {
    let row = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    let there = json!({
        "turnNumber": 5, "activePlayerId": active, "step": "precombatMain",
        "players": [
            {
                "playerId": "me", "life": 12,
                "battlefield": row(mine), "hand": row(hand), "library": row(library),
            },
            {
                "playerId": "opponent", "life": 20,
                "battlefield": row(&["Hill Giant"; 2]), "library": row(&["Hill Giant"; 12]),
            },
        ],
    });
    let mut engine = cards.engine(&there);
    let mut turn = Turn {
        agent,
        aimed: vec![],
    };
    for _ in 0..turns {
        let ended = engine.run_next_turn_dyn(&mut turn, 4 + turns);
        assert!(ended.is_ok(), "the game stopped: {:?}", ended.err());
    }
    (turn.aimed, engine.state().clone())
}

fn mills_then_wins(active: &str, turns: u32) {
    let cards = Match::new(&[NOMADS, ILLUSIONIST, NARCOMOEBA, ORACLE, ISLAND], &[GIANT]);
    let library = [
        "Island",
        "Narcomoeba",
        "Island",
        "Island",
        "Island",
        "Island",
    ]
    .repeat(3);
    let mine = ["Nomads en-Kor", "Cephalid Illusionist", "Island", "Island"];
    let (aimed, after) = play(&cards, active, turns, &mine, &["Thassa's Oracle"], &library);
    // (the Oracle wins with no more cards left than what my permanents ask of blue)
    assert!(aimed.len() >= 4, "{aimed:?}");
    let won = after.outcome.and_then(|outcome| outcome.winner);
    assert_eq!(won.as_deref(), Some("me"), "{aimed:?}");
}

#[test]
fn the_loop_mills_the_library_then_the_oracle_wins() {
    mills_then_wins("me", 1);
}

#[test]
fn the_loop_mills_the_library_in_their_turn_then_the_oracle_wins() {
    mills_then_wins("opponent", 2);
}

#[test]
fn the_loop_mills_the_spell_that_returns_the_oracle() {
    let cards = Match::new(
        &[NOMADS, ILLUSIONIST, NARCOMOEBA, ORACLE, ISLAND, RETURN],
        &[GIANT],
    );
    let library = [
        "Island",
        "Narcomoeba",
        "Island",
        "Dread Return",
        "Narcomoeba",
        "Island",
        "Thassa's Oracle",
        "Island",
        "Narcomoeba",
        "Island",
        "Island",
        "Island",
        "Island",
    ];
    let mine = ["Nomads en-Kor", "Cephalid Illusionist"];
    let (aimed, after) = play(&cards, "me", 1, &mine, &[], &library);
    let won = after.outcome.and_then(|outcome| outcome.winner);
    assert_eq!(won.as_deref(), Some("me"), "{aimed:?}");
}

#[test]
fn the_loop_is_not_played_when_a_target_brings_nothing() {
    let cards = Match::new(&[NOMADS, MEMNITE, ISLAND], &[GIANT]);
    let (aimed, _) = play(
        &cards,
        "me",
        1,
        &["Nomads en-Kor", "Memnite"],
        &[],
        &["Island"; 18],
    );
    assert!(aimed.is_empty(), "{aimed:?}");
}

#[test]
fn the_loop_does_not_empty_a_library_that_brings_nothing() {
    let cards = Match::new(&[NOMADS, ILLUSIONIST, ISLAND], &[GIANT]);
    let mine = ["Nomads en-Kor", "Cephalid Illusionist"];
    let (aimed, after) = play(&cards, "me", 1, &mine, &[], &["Island"; 18]);
    assert!(after.players[0].library.len() >= 12, "{aimed:?}");
}

/// The turn found once is tried again first, whatever the loop has milled: with one game of it a decision, the search loses
/// no win it had found.
#[test]
fn a_turn_that_won_is_tried_again() {
    let cards = Match::new(&[NOMADS, ILLUSIONIST, NARCOMOEBA, ORACLE, ISLAND], &[GIANT]);
    let mut lost = vec![];
    for left in (9..=18).rev() {
        for first in 0..3 {
            let names = ["Narcomoeba", "Island", "Island"];
            let library: Vec<&str> = (0..left).map(|n| names[(n + first) % 3]).collect();
            let work = Counted {
                readings: 200,
                turns: 40,
                all_in: 1,
                positions: 20,
                hands: 6,
            };
            let agent = cards.agent_with(Rc::new(crate::AtOnce::default()), 10.0, Some(work));
            let mine = ["Nomads en-Kor", "Cephalid Illusionist", "Island", "Island"];
            let hand = ["Thassa's Oracle"];
            let (aimed, after) = play_with(agent, &cards, "me", 1, &mine, &hand, &library);
            let won = after.outcome.and_then(|outcome| outcome.winner);
            if won.as_deref() != Some("me") {
                lost.push((left, first, aimed));
            }
        }
    }
    assert!(lost.is_empty(), "{} lost: {lost:?}", lost.len());
}
