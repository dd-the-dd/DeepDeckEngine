//! The same moves played by the Engine and by the net, from the same position: what each allows and what each gives.
//! The cards are compiled from their Oracle text, as for a match.

mod graveyard_pick;
mod names;
mod protection;

use deepdeck_card_compiler::{PlayableCardInput, compile_playable_card};
use deepdeck_engine_runtime::engine::{
    CardDefinition, DecisionProvider, EngineDecisionRequest, EngineError, GameEngine, GamePosition,
    GameSetup, GameState, LegalAction, PlayerDeck, TargetRef,
};
use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Live, Marking, ir};
use deepdeck_oracle::oracle::{OracleCardFace, OracleCardParseRequest};
use serde_json::{Value, json};
use std::sync::Arc;

/// A card as printed: name, type line, mana cost, power and toughness ("" for none), Oracle text.
pub type Printed = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);

pub fn compiled((name, type_line, cost, size, text): Printed) -> CardDefinition {
    let (power, toughness) = size
        .split_once('/')
        .map_or((None, None), |(p, t)| (Some(p.into()), Some(t.into())));
    let compilation = compile_playable_card(PlayableCardInput {
        id: name.into(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power,
        toughness,
        oracle: OracleCardParseRequest {
            card_name: name.into(),
            type_line: type_line.into(),
            mana_cost: Some(cost.into()),
            oracle_text: Some(text.into()),
            layout: None,
            faces: vec![],
        },
    })
    .unwrap_or_else(|error| panic!("{name}: {error}"));
    assert_eq!(compilation.unexecutable_rule_count, 0, "{name}");
    compilation.card
}

/// A transforming card, by its two faces as printed.
pub fn transforming(name: &str, faces: [Printed; 2]) -> CardDefinition {
    let size = |size: &str| -> (Option<String>, Option<String>) {
        size.split_once('/')
            .map_or((None, None), |(p, t)| (Some(p.into()), Some(t.into())))
    };
    let [front, back] = faces;
    let (power, toughness) = size(front.3);
    let compilation = compile_playable_card(PlayableCardInput {
        id: name.into(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power,
        toughness,
        oracle: OracleCardParseRequest {
            card_name: name.into(),
            type_line: format!("{} // {}", front.1, back.1),
            mana_cost: Some(front.2.into()),
            oracle_text: None,
            layout: Some("transform".into()),
            faces: faces
                .iter()
                .map(|(name, type_line, cost, printed, text)| {
                    let (power, toughness) = size(printed);
                    OracleCardFace {
                        id: (*name).into(),
                        name: (*name).into(),
                        type_line: (*type_line).into(),
                        mana_cost: Some((*cost).into()),
                        oracle_text: (*text).into(),
                        power,
                        toughness,
                        loyalty: None,
                    }
                })
                .collect(),
        },
    })
    .unwrap_or_else(|error| panic!("{name}: {error}"));
    assert_eq!(compilation.unexecutable_rule_count, 0, "{name}");
    compilation.card
}

/// Whether the Engine plays every line of this card.
pub fn playable((name, type_line, cost, _, text): Printed) -> bool {
    let card = PlayableCardInput {
        id: name.into(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: None,
        toughness: None,
        oracle: OracleCardParseRequest {
            card_name: name.into(),
            type_line: type_line.into(),
            mana_cost: Some(cost.into()),
            oracle_text: Some(text.into()),
            layout: None,
            faces: vec![],
        },
    };
    compile_playable_card(card).is_ok_and(|c| c.unexecutable_rule_count == 0)
}

/// A pair of decks: its net, and what the Engine needs to play it.
pub struct Table {
    decks: [Vec<CardDefinition>; 2],
    pub net: Live,
}

impl Table {
    pub fn new(mine: &[Printed], theirs: &[Printed]) -> Self {
        Self::of([mine, theirs].map(|cards| cards.iter().map(|c| compiled(*c)).collect()))
    }

    pub fn of(decks: [Vec<CardDefinition>; 2]) -> Self {
        let [me, opponent] = decks.each_ref().map(|cards| {
            let json = serde_json::to_string(cards).expect("definitions");
            Ir::parse(&json).expect("definitions").items().to_vec()
        });
        let net = build_petri_net(&me, &opponent, false, 0, None, &Breath::default());
        Self {
            decks,
            net: Live::new(Arc::new(net)),
        }
    }

    /// Plays a position in the Engine, `pick` naming the option taken at each decision, until it names none: the state then,
    /// and the decision left open. When the turn ends before, the state at its end and the last decision.
    pub fn play(
        &self,
        position: &Value,
        pick: impl FnMut(&GameState, &EngineDecisionRequest) -> Option<usize>,
    ) -> (GameState, EngineDecisionRequest) {
        let position: GamePosition = serde_json::from_value(position.clone()).expect("a position");
        let players = ["me", "opponent"].into_iter().zip(&self.decks);
        let setup = GameSetup {
            players: players
                .map(|(id, cards)| PlayerDeck {
                    id: id.into(),
                    name: id.into(),
                    starting_life: 20,
                    cards: cards.clone(),
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        };
        let mut engine = GameEngine::new(setup, 1).expect("a setup");
        engine
            .configure_game_position(&position)
            .expect("a legal position");
        let mut script = Script {
            pick,
            left: None,
            last: None,
        };
        let ended = engine.run_next_turn_dyn(&mut script, position.turn_number);
        let Script { left, last, .. } = script;
        left.unwrap_or_else(|| {
            assert!(ended.is_ok(), "the game stopped: {ended:?}");
            let step = engine.state().step.clone();
            let last = last.unwrap_or_else(|| panic!("no decision was asked: {ended:?}, {step:?}"));
            (engine.state().clone(), last)
        })
    }

    /// The marking the net reads of a decision of the Engine's.
    pub fn marking(&self, state: &GameState, viewer: &str) -> Marking {
        let json = serde_json::to_string(state).expect("a state");
        let observation = Ir::parse(&json).expect("a state");
        marking_from_decision(
            &self.net,
            &ir!({"playerId": viewer, "observation": observation}),
            None,
        )
    }
}

struct Script<F> {
    pick: F,
    left: Option<(GameState, EngineDecisionRequest)>,
    last: Option<EngineDecisionRequest>,
}
impl<F: FnMut(&GameState, &EngineDecisionRequest) -> Option<usize>> DecisionProvider for Script<F> {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.last = Some(request.clone());
        (self.pick)(state, request).ok_or_else(|| {
            self.left = Some((state.clone(), request.clone()));
            EngineError::new("the script is over")
        })
    }
    /// Every pass is asked, by a player with nothing to do too.
    fn requests_explicit_priority_pass(&self, _player_id: &str) -> bool {
        true
    }
}

/// A place of a card in a position, with its fields.
pub fn at(name: &str, fields: Value) -> Value {
    let mut card = json!({"definitionId": name, "localId": name, "noEnterTriggers": true});
    let more = fields.as_object().expect("fields").clone();
    card.as_object_mut().expect("a card").extend(more);
    card
}

/// The name of the card an instance id names.
pub fn name_of(state: &GameState, id: &str) -> String {
    let zones = state.players.iter().flat_map(|p| {
        p.battlefield
            .iter()
            .chain(&p.hand)
            .chain(&p.graveyard)
            .chain(&p.exile)
    });
    zones
        .filter(|card| card.instance_id == id)
        .map(|card| card.definition.name.clone())
        .next()
        .unwrap_or_default()
}

/// The names of the permanents an action targets.
pub fn targeted(state: &GameState, action: &LegalAction) -> Vec<String> {
    action
        .targets
        .values()
        .filter_map(|target| match target {
            TargetRef::Permanent { instance_id } => Some(name_of(state, instance_id)),
            _ => None,
        })
        .collect()
}
