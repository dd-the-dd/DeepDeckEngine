//! Two v5 agents play whole games against each other in the Engine, in one process: what they hold in memory.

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
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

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
fn mb() -> f64 {
    USED.load(Ordering::Relaxed) as f64 / 1048576.0
}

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
const COUNTERSPELL: Printed = ("Counterspell", "Instant", "{U}{U}", "", "Counter target spell.");
const SWORDS: Printed = ("Swords to Plowshares", "Instant", "{W}", "", "Exile target creature. Its controller gains life equal to its power.");
const WRATH: Printed = ("Wrath of God", "Sorcery", "{2}{W}{W}", "", "Destroy all creatures. They can't be regenerated.");
const DIVINATION: Printed = ("Divination", "Sorcery", "{2}{U}", "", "Draw two cards.");
const BRAINSTORM: Printed = ("Brainstorm", "Instant", "{U}", "", "Draw three cards, then put two cards from your hand on top of your library in any order.");
const PEGASUS: Printed = ("Pegasus", "Creature — Pegasus", "{1}{W}", "2/2", "{W}: This creature gains flying until end of turn.");
const DECOY: Printed = ("Master Decoy", "Creature — Human Soldier", "{1}{W}", "1/2", "{W}, {T}: Tap target creature.");
const BOWMASTERS: Printed = ("Orcish Bowmasters", "Creature — Orc Archer", "{1}{B}", "1/1", "Flash\nWhen this creature enters and whenever an opponent draws a card except the first one they draw in each of their draw steps, this creature deals 1 damage to any target. Then amass Orcs 1.");
const DOOM: Printed = ("Doom Blade", "Instant", "{1}{B}", "", "Destroy target nonblack creature.");
const DURESS: Printed = ("Duress", "Sorcery", "{B}", "", "Target opponent reveals their hand. You choose a noncreature, nonland card from it. That player discards that card.");
const WALL: Printed = ("Wall of Air", "Creature — Wall", "{1}{U}{U}", "1/5", "Defender, flying");
const CONTROL: &[(Printed, usize)] = &[(PLAINS, 12), (ISLAND, 14), (COUNTERSPELL, 6), (SWORDS, 6), (WRATH, 4), (DIVINATION, 6), (BRAINSTORM, 4), (WALL, 4), (DECOY, 4)];
const TEMPO: &[(Printed, usize)] = &[(ISLAND, 12), (SWAMP, 14), (COUNTERSPELL, 6), (DOOM, 6), (BOWMASTERS, 4), (DIVINATION, 6), (BRAINSTORM, 4), (DURESS, 4), (WALL, 4)];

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
        static BEGAN: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
        BEGAN.elapsed().as_secs_f64()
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


struct Seats {
    agents: [TreeAgent; 2],
    began: Instant,
    turn: u32,
    decisions: usize,
    asked: usize,
    /// Of every answer, and of the work it took.
    said: rustc_hash::FxHasher,
    /// By decision: the bytes held after it.
    held: Vec<f64>,
    detail: bool,
}

fn index(player: &str) -> usize {
    usize::from(player != "p1")
}

impl DecisionProvider for Seats {
    fn choose(&mut self, state: &GameState, request: &EngineDecisionRequest) -> Result<usize, EngineError> {
        self.asked += 1;
        if request.options.len() == 1 {
            return Ok(0);
        }
        let raw = Ir::parse(&serde_json::to_string(request).expect("a request")).expect("JSON");
        let id = format!("d{}", self.asked);
        let decision = Decision::new(Sym::from(id), Sym::new(&request.player_id), raw, seen(state, &request.player_id), None);
        let agent = &self.agents[index(&request.player_id)];
        let before = mb();
        deepdeck_agent_v5::search::kept::NOW.fetch_add(1, Ordering::Relaxed);
        let t = Instant::now();
        let taken = agent.make_decision(&decision).get("actionId").py_str();
        self.decisions += 1;
        taken.hash(&mut self.said);
        let work: Vec<(String, i64)> = agent.value_counters.borrow().iter().map(|(k, n)| (k.to_string(), *n)).collect();
        work.hash(&mut self.said);
        self.held.push(mb());
        println!("D|{}|T{} {:?}|{} {:?}|{:.1}|{:+.1}|{:.0} ms|{:x}|{taken}", self.decisions, state.turn_number, state.step,
            request.player_id, request.kind, mb(), mb() - before, t.elapsed().as_secs_f64() * 1000.0, self.said.finish());
        if self.detail && state.turn_number / 4 != self.turn / 4 {
            self.turn = state.turn_number;
            let (names, bytes) = deepdeck_net::sym::interned();
            println!("K|T{}|names {names} {:.1} MB|weights {}|{:.0} s", state.turn_number, bytes as f64 / 1048576.0, deepdeck_net::expr::kept(), self.began.elapsed().as_secs_f64());
            for agent in &self.agents { weighed(agent, false); }
        }
        let found = request.options.iter().position(|o| o.id == taken);
        Ok(found.unwrap_or_else(|| panic!("{taken} is not offered")))
    }
    fn requests_explicit_priority_pass(&self, _: &str) -> bool { true }
}

fn weighed(agent: &TreeAgent, shed: bool) {
    let (mut last, mut all) = (mb(), BTreeMap::<String, (usize, f64)>::new());
    agent.holds_now(shed, &mut |name, n| {
        let now = mb();
        let held = all.entry(name.to_owned()).or_default();
        held.0 += n;
        held.1 += last - now;
        last = mb();
    });
    let mut all: Vec<_> = all.into_iter().collect();
    all.sort_by(|a, b| b.1.1.total_cmp(&a.1.1));
    let told: Vec<String> = all.iter().map(|(k, (n, mb))| if shed { format!("{k} {n} = {mb:.1} MB") } else { format!("{k} {n}") }).collect();
    println!("{}|{}", if shed { "SHED" } else { "N" }, told.join(" | "));
}

fn env(name: &str, or: i64) -> i64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or)
}

#[test]
fn a_long_game() {
    let play = || {
        let decks = [CONTROL, TEMPO].map(|cards| {
            let mut out: Vec<CardDefinition> = vec![];
            for (card, n) in cards { out.extend(vec![compiled(*card); *n]); }
            out
        });
        let ids = ["p1", "p2"];
        let list = |i: usize| -> Vec<Ir> {
            decks[i].iter().enumerate().map(|(n, c)| {
                let c = Ir::parse(&serde_json::to_string(c).expect("a card")).expect("JSON");
                c.with("quantity", 1_i64).with("section", "main").with("id", format!("{}:{n}", ids[i]))
            }).collect()
        };
        let work = Counted { readings: env("READINGS", 1500), turns: env("TURNS", 200), all_in: env("ALL_IN", 8), positions: env("POSITIONS", 60), hands: 2 };
        let timed = env("TIMED", 0) as f64;
        deepdeck_agent_v5::search::kept::KEEP.store(env("KEEP", 1000) as u32, Ordering::Relaxed);
        let known: Map<Sym, Vec<Ir>> = (0..2).map(|i| (Sym::new(ids[i]), list(i))).collect();
        let setup = GameSetup {
            players: (0..2).map(|i| PlayerDeck { id: ids[i].into(), name: ids[i].into(), starting_life: env("LIFE", 20) as i32, cards: decks[i].clone() }).collect(),
            opening_hand_size: 7,
            starting_player: 0,
        };
        let mut engine = GameEngine::new(setup, env("SEED", 1) as _).expect("a setup");
        let agents = [0, 1].map(|i| {
            let agent = TreeAgent::new(Rc::new(Quiet::default()), Rc::new(AtOnce::default()), &Options::default(), if timed > 0.0 { timed } else { 10.0 }, "known".into(), TURNS, (timed == 0.0).then_some(work));
            agent.face(&known, vec![], false);
            agent.game_starts(&seen(engine.state(), ids[i]), ids[i].into(), &list(i));
            agent
        });
        let mut seats = Seats { agents, began: Instant::now(), turn: 0, decisions: 0, asked: 0, said: Default::default(), held: vec![], detail: true };
        println!("START {:.1} MB", mb());
        let last = env("LAST", 40) as u32;
        while engine.state().turn_number < last && engine.state().players.iter().all(|p| p.life > 0) && seats.began.elapsed().as_secs() < 1500 {
            if let Err(error) = engine.run_next_turn_dyn(&mut seats, last) {
                println!("STOPPED {error:?}");
                break;
            }
        }
        println!("END|T{}|{} decisions|most {:.1} MB|{:.1} MB|hash {:x}", engine.state().turn_number, seats.decisions, seats.held.iter().copied().fold(0.0, f64::max), mb(), seats.said.finish());
        for agent in &seats.agents { println!("C|{:?}", agent.value_counters.borrow()); weighed(agent, true); }
        for (table, name) in ["settled", "turns", "steps", "leaves", "memo", "line_worths", "vus"].iter().enumerate() {
            println!("AGES|{name}|{:?}|made {:?}|by decision {:?}", deepdeck_agent_v5::search::kept::HITS[table], deepdeck_agent_v5::search::kept::MADE[table], deepdeck_agent_v5::search::kept::BY[table]);
        }
        println!("LEFT {:.1} MB", mb());
        drop(seats);
        println!("GONE {:.1} MB", mb());
    };
    std::thread::Builder::new().stack_size(256 << 20).spawn(play).expect("a thread").join().expect("played");
}
