//! Opening hands: v5 weighs every one, and the cards it puts on the bottom.

use crate::faces::{TAMIYO, two_faced};
use crate::{Match, Printed, Script, answer, read};
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_engine_runtime::engine::{
    DecisionKind, EngineDecisionRequest, GameEngine, GameSetup, GameState, PlayerDeck,
};
use deepdeck_net::Ir;

const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");
const GIANT: Printed = ("Tall Giant", "Creature — Giant", "{4}{G}", "5/5", "");

/// A game of two decks, before its opening hands are kept.
fn begun(cards: &Match, seed: u64) -> GameEngine {
    let players = ["me", "opponent"].into_iter().zip(&cards.decks);
    let players = players.map(|(id, cards)| PlayerDeck {
        id: id.into(),
        name: id.into(),
        starting_life: 20,
        cards: cards
            .iter()
            .flat_map(|card| vec![card.clone(); crate::COPIES])
            .collect(),
    });
    let setup = GameSetup {
        players: players.collect(),
        opening_hand_size: 7,
        starting_player: 0,
    };
    GameEngine::new(setup, seed).expect("a setup")
}

/// What the agent's record says of its answer: that v5 weighed it.
fn weighed(agent: &TreeAgent, state: &GameState, request: &EngineDecisionRequest) -> usize {
    let taken = answer(agent, state, request);
    let said = agent.explanation.borrow().clone().expect("it is told");
    let plan = said.get("netPlan");
    assert_eq!(plan.get("model").py_str(), "turn-tree-v5", "{said:?}");
    assert!(!plan.get("unread").truthy(), "{said:?}");
    taken
}

/// The deck names a card with two faces "Front // Back", and the hand shows its front.
#[test]
fn a_hand_with_a_two_faced_card_is_weighed() {
    let mut cards = Match::new(&[ISLAND], &[BEAR]);
    cards.decks[0].push(two_faced(TAMIYO));
    // (as a match gives it: one entry for each copy)
    let deck: Vec<Ir> = read(&cards.decks[0])
        .items()
        .iter()
        .flat_map(|c| vec![c.with("section", "main"); crate::COPIES])
        .collect();
    for at_hand in [false, true] {
        let agent = cards.counted_agent(at_hand);
        let (mut hands, mut bottoms) = (0, 0);
        for seed in 1..4 {
            let mut script = Script {
                pick: |state: &GameState, request: &EngineDecisionRequest| {
                    if request.player_id != "me" {
                        return Some(0);
                    }
                    let first = request.id.ends_with(":0");
                    match request.kind {
                        DecisionKind::Mulligan => {
                            hands += 1;
                            let taken = weighed(&agent, state, request);
                            // (one mulligan in each game, for the bottom to be asked)
                            Some(if first { 1 } else { taken })
                        }
                        DecisionKind::MulliganBottom => {
                            bottoms += 1;
                            Some(weighed(&agent, state, request))
                        }
                        _ => Some(0),
                    }
                },
                over: false,
            };
            let mut game = begun(&cards, seed);
            agent.prepare(&read(game.state()), &deck);
            game.run_mulligans_dyn(&mut script, 0, None)
                .expect("the hands are kept");
        }
        assert!(hands >= 6 && bottoms >= 3, "{hands} hands, {bottoms} cards");
    }
}

/// A hand is given up as soon as a mulligan is worth more, by however little, and kept when it is worth as much.
#[test]
fn a_hand_worth_less_than_a_mulligan_is_not_kept() {
    let cards = Match::new(&[FOREST, BEAR, GIANT], &[ISLAND]);
    let deck: Vec<Ir> = read(&cards.decks[0])
        .items()
        .iter()
        .flat_map(|c| vec![c.with("section", "main"); crate::COPIES])
        .collect();
    let agent = cards.counted_agent(false);
    let (mut kept, mut given_up) = (0, 0);
    for seed in 1..25 {
        let mut script = Script {
            pick: |state: &GameState, request: &EngineDecisionRequest| {
                if request.player_id != "me" || request.kind != DecisionKind::Mulligan {
                    return Some(0);
                }
                let taken = weighed(&agent, state, request);
                let said = agent.explanation.borrow().clone().expect("it is told");
                let of = |key: &str| said.get("netPlan").get(key).num();
                let (hand, mulligan) = (of("hand").expect("its worth"), of("mulligan"));
                let keeps = request.options[taken].id.contains("keep");
                // (the figures told are rounded)
                if let Some(other) = mulligan.filter(|other| (other - hand).abs() > 0.001) {
                    assert_eq!(keeps, hand > other, "{said:?}");
                    *(if keeps { &mut kept } else { &mut given_up }) += 1;
                }
                // (the first hand only)
                Some(0)
            },
            over: false,
        };
        let mut game = begun(&cards, seed);
        agent.prepare(&read(game.state()), &deck);
        game.run_mulligans_dyn(&mut script, 0, None)
            .expect("the hands are kept");
    }
    assert!(kept > 0 && given_up > 0, "{kept} kept, {given_up} given up");
}
