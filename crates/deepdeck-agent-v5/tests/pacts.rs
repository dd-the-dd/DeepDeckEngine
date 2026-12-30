//! "At the beginning of your next upkeep, pay ... If you don't, you lose the game": what is owed later counts as the card
//! is cast. The agent plays for one player in the Engine, which says who loses.

use deepdeck_agent_v5::agent::ahead::{Ahead, Brought, Counted, Made, Want};
use deepdeck_agent_v5::agent::decision::{Action, Decision, Table};
use deepdeck_agent_v5::agent::tree::TURNS;
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_agent_v5::outside::Options;
use deepdeck_card_compiler::{PlayableCardInput, compile_playable_card};
use deepdeck_engine_runtime::engine::{
    CardDefinition, DecisionProvider, EngineDecisionRequest, EngineError, GameEngine, GamePosition,
    GameSetup, GameState, PlayerDeck,
};
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Map, Sym, ir};
use deepdeck_oracle::oracle::OracleCardParseRequest;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

/// Name, type line, mana cost, power and toughness ("" for none), Oracle text.
type Printed = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);

const SUMMONER: Printed = (
    "Summoner's Pact",
    "Instant",
    "{0}",
    "",
    "Search your library for a green creature card, reveal it, put it into your hand, then shuffle.\nAt the beginning of your next upkeep, pay {2}{G}{G}. If you don't, you lose the game.",
);
const NEGATION: Printed = (
    "Pact of Negation",
    "Instant",
    "{0}",
    "",
    "Counter target spell.\nAt the beginning of your next upkeep, pay {3}{U}{U}. If you don't, you lose the game.",
);
const SLAUGHTER: Printed = (
    "Slaughter Pact",
    "Instant",
    "{0}",
    "",
    "Destroy target nonblack creature.\nAt the beginning of your next upkeep, pay {2}{B}. If you don't, you lose the game.",
);
const INTERVENTION: Printed = (
    "Intervention Pact",
    "Instant",
    "{0}",
    "",
    "The next time a source of your choice would deal damage to you this turn, prevent that damage. You gain life equal to the damage prevented this way.\nAt the beginning of your next upkeep, pay {1}{W}{W}. If you don't, you lose the game.",
);
const TITAN: Printed = (
    "Pact of the Titan",
    "Instant",
    "{0}",
    "",
    "Create a 4/4 red Giant creature token.\nAt the beginning of your next upkeep, pay {4}{R}. If you don't, you lose the game.",
);
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "({T}: Add {G}.)");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "({T}: Add {U}.)");
const MOUNTAIN: Printed = (
    "Mountain",
    "Basic Land — Mountain",
    "",
    "",
    "({T}: Add {R}.)",
);
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const WURM: Printed = ("Wurm", "Creature — Wurm", "{4}{G}{G}", "6/4", "");
const BOAR: Printed = ("Boar", "Creature — Boar", "{1}{G}", "3/2", "Haste");
const BARGAIN: Printed = (
    "Last Bargain",
    "Instant",
    "{0}",
    "",
    "Draw two cards.\nAt the beginning of your next end step, you lose the game.",
);
const RITUAL: Printed = ("Ritual", "Instant", "{G}", "", "Add {G}{G}{G}.");
const GLIMPSE: Printed = ("Glimpse", "Instant", "{G}", "", "Draw a card.");
const AXE: Printed = (
    "Lava Axe",
    "Sorcery",
    "{4}{R}",
    "",
    "Lava Axe deals 5 damage to target player.",
);

fn compiled((name, type_line, cost, size, text): Printed) -> CardDefinition {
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

fn read(value: Value) -> Ir {
    Ir::parse(&value.to_string()).expect("plain data")
}

/// Playbook v2 has no part here but for the questions of a resolution: it pays when it may, and takes the first card.
struct Pays;

impl Table for Pays {
    fn fallback(&self, decision: &Decision) -> Ir {
        assert!(
            !decision.request_id.starts_with("optionalPayment:"),
            "v5 pays for a pact, or not"
        );
        let actions = decision.actions();
        let refuses =
            |a: &Action| a.id().contains("decline") || a.label().as_str() == "Choose no cards";
        let taken = if decision.kind() == "priority" {
            decision.first("passPriority")
        } else {
            actions.iter().find(|a| !refuses(a)).cloned()
        };
        ir!({"actionId": taken.unwrap_or_else(|| actions[0].clone()).id()})
    }
    fn fallback_said(&self) -> Ir {
        Ir::Null
    }
    fn propose(&self, _: &Ir) -> Ir {
        Ir::Null
    }
}

/// Every net is made when it is asked.
#[derive(Default)]
struct AtOnce(RefCell<Vec<Made>>);

impl Ahead for AtOnce {
    fn now(&self) -> f64 {
        0.0
    }
    fn ask(&self, want: Want, _: bool) {
        let net = want.make(&Breath::default());
        self.0.borrow_mut().push(Made {
            key: want.key,
            net,
            ms: 1.0,
            near: want.near,
        });
    }
    fn wait(&self, key: Sym, _: f64) -> bool {
        self.0.borrow().iter().any(|made| made.key == key)
    }
    fn finished(&self) -> Vec<Made> {
        self.0.take()
    }
    fn busy(&self, _: Sym, _: bool) -> bool {
        false
    }
    fn remaining(&self, _: Sym) -> f64 {
        0.0
    }
    fn spent(&self, _: Sym) -> f64 {
        0.0
    }
    fn hold(&self, _: bool) {}
    fn forget(&self) {
        self.0.borrow_mut().clear();
    }
    fn make_now(&self, want: &Want, _: Option<f64>) -> Result<Brought, Sym> {
        want.make(&Breath::default())
    }
    fn rules(&self, _: Sym, _: bool) -> Option<Vec<Ir>> {
        None
    }
}

/// A position, "me" the player of the agent. The libraries hold `LIBRARY` of the first card of each deck, below `next`.
struct Game {
    active: &'static str,
    step: &'static str,
    life: i32,
    /// Land first.
    mine: Vec<Printed>,
    theirs: Vec<Printed>,
    hand: Vec<&'static str>,
    next: Vec<&'static str>,
    lands: usize,
    their_life: i32,
    their_hand: Vec<&'static str>,
    their_lands: usize,
    their_board: Vec<&'static str>,
    turns: u32,
    /// The spell I cast as soon as I may, whatever the agent thinks of it.
    forced: Option<&'static str>,
}

const LIBRARY: usize = 10;
const COPIES: usize = 4;

impl Default for Game {
    fn default() -> Self {
        Self {
            active: "opponent",
            step: "upkeep",
            life: 20,
            mine: vec![FOREST, SUMMONER, BEAR],
            theirs: vec![MOUNTAIN, AXE],
            hand: vec!["Summoner's Pact"],
            next: vec!["Bear", "Bear"],
            lands: 0,
            their_life: 20,
            their_hand: vec![],
            their_lands: 1,
            their_board: vec![],
            turns: 2,
            forced: None,
        }
    }
}

/// What came of it.
struct Played {
    /// What I cast: the turn, the step and the move.
    casts: Vec<(u32, String, String)>,
    winner: Option<String>,
    said: Vec<String>,
}

impl Played {
    fn cast(&self, name: &str) -> bool {
        let begins = format!("Cast {name}");
        self.casts.iter().any(|(_, _, l)| l.starts_with(&begins))
    }
    fn told(&self) -> String {
        format!(
            "winner {:?}, casts {:?}\n{}",
            self.winner,
            self.casts,
            self.said.join("\n")
        )
    }
}

struct Seats<'a> {
    agent: &'a TreeAgent,
    forced: Option<&'static str>,
    out: Played,
}

impl Seats<'_> {
    fn asked(&self, state: &GameState, request: &EngineDecisionRequest) -> Ir {
        let decision = Decision::new(
            Sym::new(&request.id),
            "me".into(),
            read(json!(request)),
            read(json!(state)),
            None,
        );
        self.agent.make_decision(&decision)
    }
}

impl DecisionProvider for Seats<'_> {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let step = format!("{:?}", state.step);
        if request.player_id != "me" {
            // it casts what it may, and does nothing else
            let cast = request
                .options
                .iter()
                .position(|o| o.label.starts_with("Cast "));
            let idle = request.options.iter().position(|o| {
                let label = o.label.to_lowercase();
                ["pass", "finish", "done"]
                    .iter()
                    .any(|w| label.starts_with(w))
            });
            return Ok(cast.or(idle).unwrap_or(0));
        }
        let forced = self.forced.and_then(|name| {
            let begins = format!("Cast {name}");
            request
                .options
                .iter()
                .position(|o| o.label.starts_with(&begins))
        });
        let answer = match forced {
            Some(at) => ir!({"actionId": request.options[at].id.as_str()}),
            None => self.asked(state, request),
        };
        let taken = answer.get("actionId").py_str();
        let at = request.options.iter().position(|o| o.id == taken);
        let at = at.unwrap_or_else(|| panic!("{} is not offered", answer.json(false)));
        let label = &request.options[at].label;
        if request.options.len() > 1 {
            let said = format!("{} {step} {:?}: {label}", state.turn_number, request.kind);
            self.out.said.push(said);
            let why = self.agent.last_decision_explanation().json(false);
            let why: String = why.chars().take(1800).collect();
            self.out.said.push(format!("    {why}"));
        }
        if label.starts_with("Cast ") {
            self.out
                .casts
                .push((state.turn_number, step, label.clone()));
        }
        Ok(at)
    }
    fn choose_card_instance_ids(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        let ids = if request.player_id == "me" {
            self.asked(state, request)
        } else {
            Ir::Null
        };
        if ids.get("cardInstanceIds").is_list() {
            let ids = ids.get("cardInstanceIds").items().iter();
            let ids: Vec<String> = ids.map(|id| id.py_str().to_string()).collect();
            self.out.said.push(format!("took {ids:?}"));
            return Ok(ids);
        }
        let at = self.choose(state, request)?;
        let decisions = request.options[at].decisions.values();
        let ids = decisions.filter_map(Value::as_array).flatten();
        Ok(ids.filter_map(Value::as_str).map(str::to_owned).collect())
    }
    fn requests_explicit_priority_pass(&self, _: &str) -> bool {
        true
    }
}

impl Game {
    fn play(&self) -> Played {
        let compile = |cards: &[Printed]| -> Vec<CardDefinition> {
            cards.iter().map(|c| compiled(*c)).collect()
        };
        let (mine, theirs) = (compile(&self.mine), compile(&self.theirs));
        let work = Counted {
            readings: 200,
            turns: 160,
            all_in: 6,
            positions: 20,
            hands: 6,
        };
        let agent = TreeAgent::new(
            Rc::new(Pays),
            Rc::<AtOnce>::default(),
            &Options::default(),
            10.0,
            "known".into(),
            TURNS,
            Some(work),
        );
        agent.face(&Map::default(), vec![], false);
        let deck: Vec<Ir> = read(json!(mine))
            .items()
            .iter()
            .map(|c| c.with("quantity", COPIES as i64).with("section", "main"))
            .collect();
        agent.use_deck(&deck);

        let cards = |names: &[&str]| -> Vec<Value> {
            names.iter().map(|n| json!({"definitionId": n})).collect()
        };
        let library = |next: &[&str], land: &str| cards(&[next, &[land; LIBRARY]].concat());
        let (land, theirs_land) = (self.mine[0].0, self.theirs[0].0);
        let position = json!({
            "turnNumber": 3, "activePlayerId": self.active, "step": self.step,
            "players": [
                {"playerId": "me", "life": self.life, "battlefield": cards(&vec![land; self.lands]),
                 "hand": cards(&self.hand), "library": library(&self.next, land)},
                {"playerId": "opponent", "life": self.their_life, "battlefield": cards(&[&vec![theirs_land; self.their_lands][..], &self.their_board].concat()),
                 "hand": cards(&self.their_hand), "library": library(&[], theirs_land)},
            ],
        });
        let position: GamePosition = serde_json::from_value(position).expect("a position");
        let player = |id: &str, cards: &[CardDefinition]| PlayerDeck {
            id: id.into(),
            name: id.into(),
            starting_life: 20,
            cards: cards
                .iter()
                .flat_map(|card| vec![card.clone(); LIBRARY + 12])
                .collect(),
        };
        let setup = GameSetup {
            players: vec![player("me", &mine), player("opponent", &theirs)],
            opening_hand_size: 0,
            starting_player: 0,
        };
        let mut engine = GameEngine::new(setup, 1).expect("a setup");
        engine
            .configure_game_position(&position)
            .expect("a legal position");
        let out = Played {
            casts: vec![],
            winner: None,
            said: vec![],
        };
        let mut seats = Seats {
            agent: &agent,
            forced: self.forced,
            out,
        };
        for _ in 0..self.turns {
            engine
                .run_next_turn_dyn(&mut seats, 60)
                .expect("the turn is played");
        }
        let state = serde_json::to_value(engine.state()).expect("a state");
        let winner = &state["outcome"]["winner"];
        seats.out.winner = winner.as_str().map(str::to_owned);
        if !state["outcome"].is_null() {
            seats.out.said.push(state["outcome"].to_string());
        }
        println!("{}\n", seats.out.told());
        seats.out
    }
}

#[test]
fn a_pact_is_not_cast_when_no_mana_can_pay_for_it() {
    // their upkeep, no land of mine: I have no land before my own upkeep, whatever I draw
    for hand in [
        vec!["Summoner's Pact"],
        vec!["Summoner's Pact", "Forest", "Bear"],
    ] {
        let played = Game {
            hand,
            ..Game::default()
        }
        .play();
        assert!(!played.cast("Summoner's Pact"), "{}", played.told());
        assert_eq!(played.winner, None, "{}", played.told());
    }
    // three lands are one too few
    let short = Game {
        lands: 3,
        ..Game::default()
    }
    .play();
    assert!(!short.cast("Summoner's Pact"), "{}", short.told());
}

#[test]
fn no_pact_of_the_cycle_is_cast_for_nothing_when_it_cannot_be_paid() {
    for pact in [SLAUGHTER, INTERVENTION, TITAN] {
        let played = Game {
            mine: vec![FOREST, pact, BEAR],
            theirs: vec![MOUNTAIN, AXE, BEAR],
            hand: vec![pact.0],
            their_board: vec!["Bear"],
            ..Game::default()
        }
        .play();
        assert!(!played.cast(pact.0), "{}", played.told());
        assert_eq!(played.winner, None, "{}", played.told());
    }
}

#[test]
fn a_pact_is_cast_when_its_mana_will_be_there() {
    let played = Game {
        active: "me",
        step: "precombatMain",
        mine: vec![FOREST, SUMMONER, WURM],
        next: vec!["Forest", "Wurm"],
        lands: 6,
        turns: 3,
        ..Game::default()
    }
    .play();
    assert!(played.cast("Summoner's Pact"), "{}", played.told());
    assert!(played.cast("Wurm"), "{}", played.told());
    assert_ne!(
        played.winner.as_deref(),
        Some("opponent"),
        "{}",
        played.told()
    );
}

#[test]
fn a_pact_that_wins_this_turn_is_cast_whatever_it_costs_later() {
    let played = Game {
        active: "me",
        step: "precombatMain",
        mine: vec![FOREST, SUMMONER, BOAR],
        next: vec!["Forest", "Boar"],
        lands: 2,
        their_life: 3,
        turns: 1,
        ..Game::default()
    }
    .play();
    assert_eq!(played.winner.as_deref(), Some("me"), "{}", played.told());
}

/// My main phase, a pact in hand.
fn mine(lands: usize, others: Vec<&'static str>) -> Played {
    Game {
        active: "me",
        step: "precombatMain",
        mine: vec![FOREST, SUMMONER, BEAR, RITUAL, GLIMPSE],
        hand: [vec!["Summoner's Pact"], others].concat(),
        next: vec!["Bear", "Bear", "Bear"],
        lands,
        turns: 3,
        ..Game::default()
    }
    .play()
}

#[test]
fn a_debt_is_remembered_until_it_is_paid() {
    // on my own turn, with too few lands: the debt is two turns away
    let short = mine(2, vec![]);
    assert!(!short.cast("Summoner's Pact"), "{}", short.told());
    // whatever I do with it, I do not lose: a land to play, a spell that makes the mana, one that would spend it
    for (lands, others) in [
        (3, vec!["Forest"]),
        (2, vec!["Ritual"]),
        (4, vec!["Glimpse", "Glimpse"]),
    ] {
        let played = mine(lands, others);
        assert_eq!(played.winner, None, "{}", played.told());
    }
}

#[test]
fn a_pact_is_paid_when_it_can_be_and_the_game_is_lost_when_it_cannot() {
    let cast = |lands: usize| {
        Game {
            lands,
            forced: Some("Summoner's Pact"),
            ..Game::default()
        }
        .play()
    };
    for (lands, winner) in [(4, None), (6, None), (0, Some("opponent"))] {
        let played = cast(lands);
        assert!(played.cast("Summoner's Pact"), "{}", played.told());
        assert_eq!(played.winner.as_deref(), winner, "{}", played.told());
    }
}

#[test]
fn a_loss_that_nothing_pays_for_is_seen_too() {
    for active in ["me", "opponent"] {
        let played = Game {
            active,
            step: "precombatMain",
            mine: vec![FOREST, BARGAIN, BEAR],
            hand: vec!["Last Bargain"],
            lands: 6,
            ..Game::default()
        }
        .play();
        assert!(!played.cast("Last Bargain"), "{}", played.told());
        assert_eq!(played.winner, None, "{}", played.told());
    }
}

/// Their Lava Axe, my Pact of Negation.
fn axe(life: i32, lands: usize) -> Played {
    Game {
        step: "precombatMain",
        life,
        mine: vec![ISLAND, NEGATION, BEAR],
        hand: vec!["Pact of Negation"],
        next: vec!["Island", "Island"],
        lands,
        their_hand: vec!["Lava Axe"],
        their_lands: 5,
        turns: 2,
        ..Game::default()
    }
    .play()
}

#[test]
fn a_counterspell_to_pay_for_later_is_weighed_with_its_price() {
    // it kills me: countered when I can pay
    let saved = axe(5, 5);
    assert!(saved.cast("Pact of Negation"), "{}", saved.told());
    assert_eq!(saved.winner, None, "{}", saved.told());
    // it does not kill me, and I cannot pay
    let spared = axe(20, 0);
    assert!(!spared.cast("Pact of Negation"), "{}", spared.told());
    assert_eq!(spared.winner, None, "{}", spared.told());
    // I lose either way
    let lost = axe(5, 0);
    assert_eq!(lost.winner.as_deref(), Some("opponent"), "{}", lost.told());
}
