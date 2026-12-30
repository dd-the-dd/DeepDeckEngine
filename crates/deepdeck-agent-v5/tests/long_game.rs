//! Two v5 agents play a long game against each other in the Engine: what they hold in memory does not grow with its turns.

use deepdeck_agent_v5::agent::ahead::{Ahead, Brought, Counted, Made, Want};
use deepdeck_agent_v5::agent::decision::{Decision, Table};
use deepdeck_agent_v5::agent::tree::TURNS;
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_agent_v5::outside::Options;
use deepdeck_card_compiler::{PlayableCardInput, compile_playable_card};
use deepdeck_engine_runtime::engine::{
    CardDefinition, DecisionProvider, EngineDecisionRequest, EngineError, GameEngine, GameSetup,
    GameState, PlayerDeck,
};
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Map, Sym, ir};
use deepdeck_oracle::oracle::OracleCardParseRequest;
use serde_json::{Value, json};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The system's allocator, its bytes counted.
struct Counting;
static USED: AtomicUsize = AtomicUsize::new(0);
// SAFETY: each call is the system allocator's.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        USED.fetch_add(layout.size(), Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, held: *mut u8, layout: Layout) {
        USED.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(held, layout) }
    }
}
#[global_allocator]
static MEMORY: Counting = Counting;

/// Name, type line, mana cost, power and toughness ("" for none), Oracle text.
type Printed = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);

const PLAINS: Printed = ("Plains", "Basic Land — Plains", "", "", "({T}: Add {W}.)");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "({T}: Add {U}.)");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "({T}: Add {B}.)");
const COUNTERSPELL: Printed = (
    "Counterspell",
    "Instant",
    "{U}{U}",
    "",
    "Counter target spell.",
);
const SWORDS: Printed = (
    "Swords to Plowshares",
    "Instant",
    "{W}",
    "",
    "Exile target creature. Its controller gains life equal to its power.",
);
const WRATH: Printed = (
    "Wrath of God",
    "Sorcery",
    "{2}{W}{W}",
    "",
    "Destroy all creatures. They can't be regenerated.",
);
const DIVINATION: Printed = ("Divination", "Sorcery", "{2}{U}", "", "Draw two cards.");
const BRAINSTORM: Printed = (
    "Brainstorm",
    "Instant",
    "{U}",
    "",
    "Draw three cards, then put two cards from your hand on top of your library in any order.",
);
const DECOY: Printed = (
    "Master Decoy",
    "Creature — Human Soldier",
    "{1}{W}",
    "1/2",
    "{W}, {T}: Tap target creature.",
);
const BOWMASTERS: Printed = (
    "Orcish Bowmasters",
    "Creature — Orc Archer",
    "{1}{B}",
    "1/1",
    "Flash\nWhen this creature enters and whenever an opponent draws a card except the first one they draw in each of their draw steps, this creature deals 1 damage to any target. Then amass Orcs 1.",
);
const DOOM: Printed = (
    "Doom Blade",
    "Instant",
    "{1}{B}",
    "",
    "Destroy target nonblack creature.",
);
const DURESS: Printed = (
    "Duress",
    "Sorcery",
    "{B}",
    "",
    "Target opponent reveals their hand. You choose a noncreature, nonland card from it. That player discards that card.",
);
const WALL: Printed = (
    "Wall of Air",
    "Creature — Wall",
    "{1}{U}{U}",
    "1/5",
    "Defender, flying",
);
const CONTROL: &[(Printed, usize)] = &[
    (PLAINS, 12),
    (ISLAND, 14),
    (COUNTERSPELL, 6),
    (SWORDS, 6),
    (WRATH, 4),
    (DIVINATION, 6),
    (BRAINSTORM, 4),
    (WALL, 4),
    (DECOY, 4),
];
const TEMPO: &[(Printed, usize)] = &[
    (ISLAND, 12),
    (SWAMP, 14),
    (COUNTERSPELL, 6),
    (DOOM, 6),
    (BOWMASTERS, 4),
    (DIVINATION, 6),
    (BRAINSTORM, 4),
    (DURESS, 4),
    (WALL, 4),
];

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

/// Playbook v2 has no part in these turns: what it is asked is said, and nothing is done.
#[derive(Default)]
struct Quiet(RefCell<Vec<String>>);

impl Table for Quiet {
    fn fallback(&self, decision: &Decision) -> Ir {
        let actions = decision.actions();
        let idle = |id: &str| id.contains("pass") || id.contains("finish") || id.contains("done");
        let taken = actions.iter().find(|a| idle(&a.id().to_string()));
        let taken = taken.or(actions.first()).expect("a move").id();
        let offered: Vec<String> = actions.iter().map(|a| a.name().to_string()).collect();
        let asked = format!("{} {offered:?} -> {taken}", decision.kind());
        self.0.borrow_mut().push(asked);
        ir!({"actionId": taken})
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

/// What `viewer` sees of a state.
fn seen(state: &GameState, viewer: &str) -> Ir {
    let mut all = serde_json::to_value(state).expect("a state");
    let stats = GameEngine::calculated_permanent_stats(state);
    all["calculatedStats"] = serde_json::to_value(stats).expect("stats");
    let hidden = |n: usize| -> Vec<Value> {
        (0..n)
            .map(|i| json!({"instanceId": format!("hidden:{i}"), "name": "Hidden card"}))
            .collect()
    };
    for player in all["players"].as_array_mut().expect("players") {
        let count = |zone: &Value| zone.as_array().map_or(0, Vec::len);
        let (hand, library) = (count(&player["hand"]), count(&player["library"]));
        player["handCount"] = json!(hand);
        player["libraryCount"] = json!(library);
        player["library"] = json!(hidden(library));
        if player["id"] != viewer {
            player["hand"] = json!(hidden(hand));
        }
    }
    Ir::parse(&all.to_string()).expect("JSON")
}

/// Both seats, and the bytes in use after each decision, by turn: the most.
struct Seats {
    agents: [TreeAgent; 2],
    asked: usize,
    held: BTreeMap<u32, usize>,
}

const IDS: [&str; 2] = ["p1", "p2"];

impl Seats {
    fn answer(&mut self, state: &GameState, request: &EngineDecisionRequest) -> Ir {
        self.asked += 1;
        let raw = Ir::parse(&serde_json::to_string(request).expect("a request")).expect("JSON");
        let decision = Decision::new(
            Sym::from(format!("d{}", self.asked)),
            Sym::new(&request.player_id),
            raw,
            seen(state, &request.player_id),
            None,
        );
        let agent = &self.agents[usize::from(request.player_id != IDS[0])];
        let answer = agent.make_decision(&decision);
        let most = self.held.entry(state.turn_number).or_default();
        *most = (*most).max(USED.load(Ordering::Relaxed));
        answer
    }
}

impl DecisionProvider for Seats {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.options.len() == 1 {
            return Ok(0);
        }
        let taken = self.answer(state, request).get("actionId").py_str();
        let found = request.options.iter().position(|o| o.id == taken);
        Ok(found.unwrap_or_else(|| panic!("{taken} is not offered")))
    }
    fn choose_card_instance_ids(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        let answer = self.answer(state, request);
        if answer.get("cardInstanceIds").is_list() {
            let ids = answer.get("cardInstanceIds").items().iter();
            return Ok(ids.map(|id| id.py_str().to_string()).collect());
        }
        let taken = answer.get("actionId").py_str();
        let found = request.options.iter().find(|o| o.id == taken);
        let found = found.unwrap_or_else(|| panic!("{taken} is not offered"));
        let ids = found.decisions.values().filter_map(Value::as_array);
        let ids = ids.flatten().filter_map(Value::as_str);
        Ok(ids.map(str::to_owned).collect())
    }
    fn requests_explicit_priority_pass(&self, _: &str) -> bool {
        true
    }
}

fn play() -> BTreeMap<u32, usize> {
    let decks = [CONTROL, TEMPO].map(|cards| -> Vec<CardDefinition> {
        let copies = |(card, n): &(Printed, usize)| vec![compiled(*card); *n];
        cards.iter().flat_map(copies).collect()
    });
    let list = |i: usize| -> Vec<Ir> {
        let text = serde_json::to_string(&decks[i]).expect("cards");
        let cards = Ir::parse(&text).expect("JSON").items().to_vec();
        let one = |(n, c): (usize, &Ir)| {
            c.with("quantity", 1_i64)
                .with("section", "main")
                .with("id", format!("{}:{n}", IDS[i]))
        };
        cards.iter().enumerate().map(one).collect()
    };
    let player = |i: usize| PlayerDeck {
        id: IDS[i].into(),
        name: IDS[i].into(),
        starting_life: 100,
        cards: decks[i].clone(),
    };
    let setup = GameSetup {
        players: vec![player(0), player(1)],
        opening_hand_size: 7,
        starting_player: 0,
    };
    let mut engine = GameEngine::new(setup, 1).expect("a setup");
    let known: Map<Sym, Vec<Ir>> = (0..2).map(|i| (Sym::new(IDS[i]), list(i))).collect();
    let agents = [0, 1].map(|i| {
        let work = Counted {
            readings: 300,
            turns: 40,
            all_in: 4,
            positions: 20,
            hands: 2,
        };
        let agent = TreeAgent::new(
            Rc::new(Quiet::default()),
            Rc::new(AtOnce::default()),
            &Options::default(),
            10.0,
            "known".into(),
            TURNS,
            Some(work),
        );
        agent.face(&known, vec![], false);
        agent.game_starts(&seen(engine.state(), IDS[i]), IDS[i].into(), &list(i));
        agent
    });
    let (asked, held) = (0, BTreeMap::new());
    let mut seats = Seats {
        agents,
        asked,
        held,
    };
    for _ in 0..LAST {
        let ended = engine.run_next_turn_dyn(&mut seats, LAST);
        assert!(ended.is_ok(), "the game stopped: {:?}", ended.err());
    }
    seats.held
}

const LAST: u32 = 20;

/// The tables of the positions read go with their turn: without that the two agents hold 341 MB at the most and 272 MB on turn
/// 20; with it, 127 MB and 43 MB.
#[test]
fn what_is_held_does_not_grow_with_the_turns() {
    let thread = std::thread::Builder::new().stack_size(256 << 20);
    let held = thread.spawn(play).expect("a thread").join();
    let held = held.expect("the game is played");
    let held: Vec<usize> = held.values().map(|bytes| bytes >> 20).collect();
    println!("MB by turn: {held:?}");
    let most = held.iter().max().expect("a turn was played");
    let last = held.last().expect("a turn was played");
    assert!(*most < 200 && *last < 100, "MB by turn: {held:?}");
}
