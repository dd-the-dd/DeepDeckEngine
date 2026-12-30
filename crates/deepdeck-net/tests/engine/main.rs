//! The same moves played by the Engine and by the net, from the same position: what each allows and what each gives.
//! The cards are compiled from their Oracle text, as for a match.

mod attack_limits;
mod cast_facts;
mod combat_rules;
mod compact;
mod counter_tax;
mod damage_watchers;
mod declared;
mod equipment;
mod face_down;
mod falls_and_shroud;
mod granted_mana;
mod graveyard_pick;
mod impending;
mod lasting;
mod mill_until;
mod mobilize;
mod names;
mod new_object;
mod offers;
mod once_a_turn;
mod payments;
mod protection;
#[path = "../shared/same_moves.rs"]
mod same_moves;
mod searches;
mod speed;
mod tapped_costs;
mod tolls;
mod trap_costs;
mod two_moves;
mod unread;
mod walkers;
mod waterbend;
mod whole_cards;

use deepdeck_card_compiler::{
    PlayableCardInput, add_starting_loyalty_marker, compile_playable_card,
};
use deepdeck_engine_runtime::engine::{
    ActionKind, CardDefinition, DecisionProvider, EngineDecisionRequest, EngineError, GameEngine,
    GamePosition, GameSetup, GameState, LegalAction, PlayerDeck, TargetRef,
};
use deepdeck_net::build::builder::{build_net_together, build_petri_net, build_short_net};
use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::stop::{Breath, Stop, catching, raise};
use deepdeck_net::{Ir, Live, Marking, PetriNet, Sym, ir, sym};
use deepdeck_oracle::oracle::OracleCardParseRequest;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::sync::Arc;

/// A card as printed: name, type line, mana cost, power and toughness or loyalty ("" for none), Oracle text.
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
    let mut compilation = compile_playable_card(PlayableCardInput {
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
    // (an ability the parser refuses gives no rule at all: a card with one would play without a word)
    assert_eq!(compilation.unsupported_ability_count, 0, "{name}");
    let loyalty = (!size.is_empty()).then_some(size);
    add_starting_loyalty_marker(&mut compilation.card.rules, type_line, loyalty);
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

/// The net asked: the one the agent reads, the compact one (`build_short_net`), or the reference of the moves cut in two
/// (`build_net_together`).
#[derive(Clone, Copy, Debug)]
pub enum Form {
    Agent,
    Compact,
    Together,
}

impl Form {
    pub fn net(self, mine: &[Ir], theirs: &[Ir]) -> PetriNet {
        let breath = Breath::default();
        match self {
            Self::Agent => build_petri_net(mine, theirs, false, 0, None, &breath),
            Self::Compact => build_short_net(mine, theirs, false, 0, None, &breath),
            Self::Together => build_net_together(mine, theirs),
        }
    }
}

/// A pair of decks: its net, and what the Engine needs to play it.
pub struct Table {
    decks: [Vec<CardDefinition>; 2],
    pub net: &'static Live,
    /// The net, with the creature states met so far (`whole`).
    grown: Cell<&'static Live>,
}

impl Table {
    /// With the net the agent reads.
    pub fn new(mine: &[Printed], theirs: &[Printed]) -> Self {
        Self::formed(Form::Agent, mine, theirs)
    }
    /// With the net of this form.
    pub fn formed(form: Form, mine: &[Printed], theirs: &[Printed]) -> Self {
        let read = |cards: &[Printed]| cards.iter().map(|c| compiled(*c)).collect();
        Self::made(form, [read(mine), read(theirs)])
    }

    /// The same, of definitions.
    pub fn of(decks: [Vec<CardDefinition>; 2]) -> Self {
        Self::made(Form::Agent, decks)
    }
    fn made(form: Form, decks: [Vec<CardDefinition>; 2]) -> Self {
        let [me, opponent] = decks.each_ref().map(|cards| {
            let json = serde_json::to_string(cards).expect("definitions");
            Ir::parse(&json).expect("definitions").items().to_vec()
        });
        let net = Live::new(Arc::new(form.net(&me, &opponent)));
        let net: &'static Live = Box::leak(Box::new(net));
        Self {
            decks,
            net,
            grown: Cell::new(net),
        }
    }

    pub fn net(&self) -> &'static Live {
        self.grown.get()
    }
    /// What `work` gives, the net written again with each creature state it turns out to need.
    pub fn whole<T>(&self, work: impl Fn() -> T) -> T {
        loop {
            match catching(&work) {
                Ok(done) => return done,
                Err(Stop::Unwritten) => {
                    let grown = self.net().grown();
                    self.grown.set(&*Box::leak(Box::new(grown)));
                }
                Err(stop) => raise(stop),
            }
        }
    }

    /// Plays a position in the Engine, `pick` naming the option taken at each decision, until it names none: the state then,
    /// and the decision left open. When the turn ends before, the state at its end and the last decision.
    pub fn play(
        &self,
        position: &Value,
        pick: impl FnMut(&GameState, &EngineDecisionRequest) -> Option<usize>,
    ) -> (GameState, EngineDecisionRequest) {
        self.play_turns(position, 1, pick)
    }
    /// `play`, for that many turns.
    pub fn play_turns(
        &self,
        position: &Value,
        turns: u32,
        pick: impl FnMut(&GameState, &EngineDecisionRequest) -> Option<usize>,
    ) -> (GameState, EngineDecisionRequest) {
        let played = self.try_turns(position, turns, pick);
        played.expect("a decision is asked")
    }
    /// The Engine at a position, before anyone is asked anything.
    pub fn placed(&self, position: &Value) -> GameState {
        self.engine_at(position).0.state().clone()
    }
    fn engine_at(&self, position: &Value) -> (GameEngine, GamePosition) {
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
        (engine, position)
    }
    /// `play_turns`; None when no player had anything to decide (the Engine passes for a player who can do nothing).
    pub fn try_turns(
        &self,
        position: &Value,
        turns: u32,
        pick: impl FnMut(&GameState, &EngineDecisionRequest) -> Option<usize>,
    ) -> Option<(GameState, EngineDecisionRequest)> {
        let (mut engine, position) = self.engine_at(position);
        let mut script = Script {
            pick,
            left: None,
            last: None,
        };
        let last_turn = position.turn_number + turns - 1;
        let mut ended = engine.run_next_turn_dyn(&mut script, last_turn);
        for _ in 1..turns {
            if ended.is_err() || script.left.is_some() {
                break;
            }
            ended = engine.run_next_turn_dyn(&mut script, last_turn);
        }
        let Script { left, last, .. } = script;
        if left.is_none() {
            assert!(ended.is_ok(), "the game stopped: {ended:?}");
        }
        left.or_else(|| Some((engine.state().clone(), last?)))
    }

    /// The marking the net reads of a decision of the Engine's.
    pub fn marking(&self, state: &GameState, viewer: &str) -> Marking {
        let mut shown = serde_json::to_value(state).expect("a state");
        // what a player sees of it has the power and toughness computed (`calculatedStats`)
        let stats = GameEngine::calculated_permanent_stats(state);
        shown["calculatedStats"] = serde_json::to_value(stats).expect("stats");
        let json = shown.to_string();
        let observation = Ir::parse(&json).expect("a state");
        marking_from_decision(
            self.net(),
            &ir!({"playerId": viewer, "observation": observation}),
            None,
        )
    }
}

/// The cards an open decision of the Engine's lets its player cast or activate.
pub fn offered(state: &GameState, request: &EngineDecisionRequest) -> BTreeSet<String> {
    let cards = request.options.iter().filter_map(|option| {
        let how = match option.kind {
            ActionKind::CastSpell => "cast",
            ActionKind::ActivateAbility => "activate",
            _ => return None,
        };
        if option.decisions.get("manaAbility") == Some(&json!(true)) {
            return None; // the net's own kind of move (`mana`)
        }
        let id = option.card_instance_id.as_ref()?;
        Some(format!("{how} {}", name_of(state, id)))
    });
    cards.collect()
}
/// Those the net lets me cast or activate, my creatures tapped for convoke or to waterbend, or not.
pub fn allowed(net: &Live, marking: &Marking) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut waiting = vec![marking.clone()];
    let mut seen = BTreeSet::new();
    while let Some(marking) = waiting.pop() {
        found.extend(allowed_now(net, &marking));
        for t in net.enabled_transitions(&marking) {
            if ["convoke:me:", "waterbend:me:"]
                .iter()
                .any(|tap| t.id.starts_with(tap))
            {
                let after = net.fire(&marking, &t);
                if seen.insert(format!("{:?}", deepdeck_net::marking::marking_key(&after))) {
                    waiting.push(after);
                }
            }
        }
    }
    found
}
fn allowed_now(net: &Live, marking: &Marking) -> BTreeSet<String> {
    let moves = net.enabled_transitions(marking);
    let mine = moves.iter().filter(|t| t.side == Some("me".into()));
    let cards = mine.filter(|t| t.is("cast") || t.is("activate"));
    cards
        .filter_map(|t| {
            let whole = t.told("faceOf").sym().or(t.card)?;
            let name = whole.split(" (impending ").next().unwrap_or("").to_owned();
            Some(format!("{} {name}", t.kind.as_str()))
        })
        .collect()
}
/// The moves whose name starts so, and what each lacks in this marking: for a test that finds none.
pub fn lacking(net: &Live, marking: &Marking, front: &str) -> Vec<String> {
    let moves = net.transitions.all().into_iter();
    let named = moves.filter(|t| t.id.starts_with(front));
    named
        .map(|t| {
            let short = t.inputs.iter().chain(&t.reads);
            let arcs: Vec<String> = short
                .filter(|(p, w)| marking.at(*p) < w.value(marking))
                .map(|(p, w)| format!("{p}: {} of {}", marking.at(*p), w.value(marking)))
                .collect();
            let guards: Vec<String> = t
                .guards
                .iter()
                .filter(|g| !g.holds(marking))
                .map(|g| format!("{g:?}"))
                .collect();
            format!("{} lacks {arcs:?}, {guards:?}", t.id)
        })
        .collect()
}
/// `marking` with mana of every colour in my pool: what the lands of the position could give.
pub fn with_mana(marking: &Marking) -> Marking {
    let mut rich = marking.clone();
    for colour in ["W", "U", "B", "R", "G", "C"] {
        rich.add(Sym::from(format!("mana:me:{colour}")), 9.0);
        rich.add("mana:me".into(), 9.0);
    }
    rich
}

/// What `read` says of each position the net may come to once `until` is marked, nobody casting nor activating anything:
/// every choice of what happens by itself is followed.
pub fn outcomes(
    net: &Live,
    start: &Marking,
    until: &str,
    read: impl Fn(&Marking) -> Vec<String>,
) -> BTreeSet<Vec<String>> {
    let mut found = BTreeSet::new();
    let mut waiting = vec![start.clone()];
    let mut seen = BTreeSet::new();
    while let Some(marking) = waiting.pop() {
        assert!(seen.len() < 20_000, "the net does not come to {until}");
        let played = ["cast", "activate", "mana", "land", "attack", "block"];
        let there = marking.of(until) > 0.0;
        let next: Vec<_> = net
            .enabled_transitions(&marking)
            .into_iter()
            .filter(|t| !played.iter().any(|kind| t.is(kind)) && !(there && t.is("pass")))
            .collect();
        // (what triggered as the step began resolves first)
        if there && next.is_empty() {
            found.insert(read(&marking));
        }
        for t in next {
            let after = net.resolve_held(&net.fire(&marking, &t));
            if seen.insert(format!("{:?}", deepdeck_net::marking::marking_key(&after))) {
                waiting.push(after);
            }
        }
    }
    found
}
/// What these places hold; `life:<player>` is a player's life.
pub fn held(marking: &Marking, places: &[&str]) -> Vec<String> {
    let value = |p: &str| {
        p.strip_prefix("life:")
            .map_or_else(|| marking.of(p), |player| life(marking, player))
    };
    places.iter().map(|p| format!("{p}={}", value(p))).collect()
}
/// A player's life: the Engine gives it whole, the net counts what was lost and gained since.
pub fn life(marking: &Marking, player: &str) -> f64 {
    marking.at(sym!("startLife:{player}")) + marking.at(sym!("lifeGained:{player}"))
        - marking.at(sym!("lifeLost:{player}"))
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
