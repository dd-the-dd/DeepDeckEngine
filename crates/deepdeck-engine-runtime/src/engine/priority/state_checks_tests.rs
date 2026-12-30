//! State-based actions are performed, with their choices, before a player
//! receives priority (CR 117.5, 704.3), whatever happened just before.

use super::super::*;
use crate::model::{PlayableCardInput, compile_playable_card};
use crate::oracle::OracleCardParseRequest;

fn compiled(name: &str, type_line: &str, mana: &str, text: &str) -> CardDefinition {
    let size = type_line.contains("Creature").then(|| "2".to_string());
    compile_playable_card(PlayableCardInput {
        id: name.to_string(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: size.clone(),
        toughness: size,
        oracle: OracleCardParseRequest {
            card_name: name.into(),
            type_line: type_line.into(),
            mana_cost: (!mana.is_empty()).then(|| mana.into()),
            oracle_text: Some(text.into()),
            layout: None,
            faces: Vec::new(),
        },
    })
    .unwrap_or_else(|error| panic!("{name}: {error}"))
    .card
}

/// Player 0's main phase with these permanents and this hand.
fn board(battlefield: &[&CardDefinition], hand: &[&CardDefinition]) -> GameEngine {
    let filler = compiled("Wastes", "Basic Land", "", "({T}: Add {C}.)");
    let mut engine = GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|n| PlayerDeck {
                    id: format!("player-{n}"),
                    name: format!("Player {n}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 20],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        7,
    )
    .unwrap();
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    let cards = |definitions: &[&CardDefinition], first: usize| {
        let numbered = definitions.iter().enumerate();
        numbered
            .map(|(index, card)| card_instance("player-0", card, first + index))
            .collect::<Vec<_>>()
    };
    engine.state.players[0].battlefield = cards(battlefield, 100);
    engine.state.players[0].hand = cards(hand, 200);
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// What player 0 was asked: the kind of the decision, the actions offered
/// and the names of its permanents at that moment.
struct Asked {
    kind: DecisionKind,
    labels: Vec<String>,
    actions: Vec<ActionKind>,
    battlefield: Vec<String>,
}

/// Player 0 plays a land when it can, else casts, else passes. It keeps the
/// last of the legendary permanents.
#[derive(Default)]
struct Player {
    asked: Vec<Asked>,
}

impl DecisionProvider for Player {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.player_id == "player-0" {
            let options = || request.options.iter();
            let battlefield = state.players[0].battlefield.iter();
            self.asked.push(Asked {
                kind: request.kind.clone(),
                labels: options().map(|option| option.label.clone()).collect(),
                actions: options().map(|option| option.kind.clone()).collect(),
                battlefield: battlefield
                    .map(|card| card.definition.name.clone())
                    .collect(),
            });
        }
        let preferred = [ActionKind::PlayLand, ActionKind::CastSpell];
        let index = preferred
            .iter()
            .chain([&ActionKind::PassPriority])
            .find_map(|kind| request.options.iter().position(|o| &o.kind == kind));
        Ok(index.unwrap_or(request.options.len() - 1))
    }
}

fn run(mut engine: GameEngine) -> (GameEngine, Vec<Asked>) {
    let mut player = Player::default();
    engine.run_priority_window(&mut player).unwrap();
    (engine, player.asked)
}

fn copies(names: &[String], name: &str) -> usize {
    names.iter().filter(|held| *held == name).count()
}

fn casts(asked: &Asked) -> bool {
    asked.actions.contains(&ActionKind::CastSpell)
}

/// The first decision after the action is the legend rule's, with nothing
/// else to do, and no priority was given with both copies there.
fn assert_legend_choice_comes_first(engine: &GameEngine, asked: &[Asked], name: &str) {
    let choice = &asked[1];
    assert_eq!(choice.kind, DecisionKind::ResolutionChoice);
    assert_eq!(choice.labels, vec![format!("Keep {name}"); 2]);
    assert_eq!(copies(&choice.battlefield, name), 2);
    for priority in asked.iter().filter(|a| a.kind == DecisionKind::Priority) {
        assert!(copies(&priority.battlefield, name) < 2);
    }
    let kept = &engine.state.players[0].battlefield;
    let kept = kept.iter().filter(|card| card.definition.name == name);
    assert_eq!(kept.count(), 1);
}

#[test]
fn a_second_copy_of_a_legendary_land_is_settled_before_anything_else() {
    let grove = compiled("Twin Grove", "Legendary Land", "", "{T}: Add {G}.");
    let bear = compiled("Bear", "Creature — Bear", "{G}{G}", "");
    let (engine, asked) = run(board(&[&grove], &[&grove, &bear]));

    assert_eq!(
        asked[0]
            .labels
            .iter()
            .filter(|l| l.contains("Twin Grove as land"))
            .count(),
        1
    );
    assert_legend_choice_comes_first(&engine, &asked, "Twin Grove");
    // The mana of both copies never pays for one spell.
    assert!(!asked.iter().any(casts));
    assert_eq!(engine.state.players[0].hand.len(), 1);
}

#[test]
fn a_second_copy_of_a_legendary_creature_is_settled_as_it_resolves() {
    let hero = compiled("Lone Hero", "Legendary Creature — Human", "{0}", "");
    let (engine, asked) = run(board(&[&hero], &[&hero]));

    assert!(casts(&asked[0]));
    assert_legend_choice_comes_first(&engine, &asked, "Lone Hero");
}

#[test]
fn a_second_copy_of_an_ordinary_land_asks_nothing() {
    let grove = compiled("Plain Grove", "Land", "", "{T}: Add {G}.");
    let bear = compiled("Bear", "Creature — Bear", "{G}{G}", "");
    let (engine, asked) = run(board(&[&grove], &[&grove, &bear]));

    assert!(asked.iter().all(|a| a.kind == DecisionKind::Priority));
    assert_eq!(copies(&asked[1].battlefield, "Plain Grove"), 2);
    assert!(casts(&asked[1]));
    let battlefield = &engine.state.players[0].battlefield;
    assert_eq!(battlefield.len(), 3);
}

/// The legend rule is not the only one a land play can call for.
#[test]
fn a_creature_that_a_land_leaves_without_toughness_dies_first() {
    let blight = compiled("Blighted Fen", "Land", "", "All creatures get -2/-2.");
    let bear = compiled("Bear", "Creature — Bear", "{G}{G}", "");
    let relic = compiled("Relic", "Artifact", "{0}", "");
    let (_, asked) = run(board(&[&bear], &[&blight, &relic]));

    assert!(asked[0].actions.contains(&ActionKind::PlayLand));
    assert_eq!(copies(&asked[0].battlefield, "Bear"), 1);
    assert!(casts(&asked[1]));
    assert_eq!(copies(&asked[1].battlefield, "Bear"), 0);
}

/// Nor is a land play the only moment: what a step's beginning left on the
/// battlefield is settled before the first priority of the step.
#[test]
fn what_precedes_a_priority_window_is_settled_before_it_opens() {
    let bear = compiled("Bear", "Creature — Bear", "{G}{G}", "");
    let relic = compiled("Relic", "Artifact", "{0}", "");
    let mut engine = board(&[&bear], &[&relic]);
    engine.state.players[0].battlefield[0].damage_marked = 2;
    let (_, asked) = run(engine);

    assert!(casts(&asked[0]));
    assert_eq!(copies(&asked[0].battlefield, "Bear"), 0);
}
