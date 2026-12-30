//! Temporary: whole games of v5 against itself on lists of well-known public cards, and what its nets were for each decision.
//! `match_nets <mine> <theirs> <both|whole|near> <known|discover> <seed> <seconds of play>`
use deepdeck_agent_v5::agent::ahead::{Ahead, Brought, Counted, Made, Want};
use deepdeck_agent_v5::agent::decision::{Decision, Table};
use deepdeck_agent_v5::agent::foreseen;
use deepdeck_agent_v5::agent::tree::{DeckList, TURNS};
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_agent_v5::native::beside::{Beside, Loads};
use deepdeck_agent_v5::native::line::{Failures, First, TOLD, owned_by};
use deepdeck_agent_v5::outside::Options;
use deepdeck_engine_runtime::engine::{
    CardDefinition, DecisionProvider, EngineDecisionRequest, EngineError, GameEngine, GameSetup,
    GameState, PlayerDeck,
};
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Map, Sym, ir};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

struct Quiet;

/// Nets that arrive after so many times they were looked for, never after so many seconds: the same game each time it is played.
struct Steady {
    asked: RefCell<Vec<(usize, Want)>>,
    tick: Cell<usize>,
    lists: Ir,
}

impl Ahead for Steady {
    fn now(&self) -> f64 {
        0.0
    }
    fn ask(&self, want: Want, _: bool) {
        let mut asked = self.asked.borrow_mut();
        if !asked.iter().any(|(_, w)| w.key == want.key) {
            let after = if want.near { 6 } else { 60 };
            asked.push((self.tick.get() + after, want));
        }
    }
    fn wait(&self, _: Sym, _: f64) -> bool {
        false
    }
    fn finished(&self) -> Vec<Made> {
        self.tick.set(self.tick.get() + 1);
        let mut out = vec![];
        self.asked.borrow_mut().retain(|(due, want)| {
            if *due > self.tick.get() {
                return true;
            }
            out.push(Made {
                key: want.key,
                net: want.make(&Breath::default()),
                ms: 1.0,
                near: want.near,
            });
            false
        });
        out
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
        self.asked.borrow_mut().clear();
    }
    fn make_now(&self, want: &Want, _: Option<f64>) -> Result<Brought, Sym> {
        want.make(&Breath::default())
    }
    fn rules(&self, deck: Sym, _: bool) -> Option<Vec<Ir>> {
        Some(self.lists.get(&deck).items().to_vec())
    }
}

/// The MB this process has asked for and holds.
fn held_mb() -> f64 {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> isize;
            fn K32GetProcessMemoryInfo(process: isize, out: *mut [usize; 9], size: u32) -> i32;
        }
        let mut out = [0usize; 9];
        // SAFETY: `out` is as large as the structure (72 bytes), whose eighth word is `PagefileUsage`.
        unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut out, 72) };
        out[7] as f64 / 1e6
    }
    #[cfg(not(windows))]
    0.0
}

fn idle(actions: &[(String, String)]) -> String {
    let calm = |id: &str| {
        ["pass", "finish", "done", "keep"]
            .iter()
            .any(|w| id.to_lowercase().contains(w))
    };
    let taken = actions.iter().find(|(id, _)| calm(id)).or(actions.first());
    taken.map_or_else(String::new, |(id, _)| id.clone())
}

impl Table for Quiet {
    fn fallback(&self, decision: &Decision) -> Ir {
        let actions: Vec<(String, String)> = decision
            .actions()
            .iter()
            .map(|a| (a.id().to_string(), a.name().to_string()))
            .collect();
        ir!({"actionId": idle(&actions)})
    }
    fn fallback_said(&self) -> Ir {
        Ir::Null
    }
    fn propose(&self, _: &Ir) -> Ir {
        Ir::Null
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
    most: f64,
    asked: usize,
    read: BTreeMap<String, i64>,
    ms: Vec<f64>,
    net_wait: f64,
    net_here: f64,
    /// By seat: when it last answered, and the ms it had to itself since its last search.
    free: [(Instant, f64); 2],
}

impl Seats {
    fn answer(&mut self, state: &GameState, request: &EngineDecisionRequest) -> Ir {
        let seat = usize::from(request.player_id != "me");
        let agent = &self.agents[seat];
        let raw = Ir::parse(&serde_json::to_string(request).expect("a request")).expect("JSON");
        self.asked += 1;
        let decision = Decision::new(
            Sym::from(format!("d{}", self.asked)),
            Sym::from(request.player_id.as_str()),
            raw,
            seen(state, &request.player_id),
            None,
        );
        let began = Instant::now();
        self.free[seat].1 += 1000.0 * (began - self.free[seat].0).as_secs_f64();
        let mb = held_mb();
        let counted = agent.value_counters.borrow().clone();
        let answer = agent.make_decision(&decision);
        self.free[seat].0 = Instant::now();
        let more: Vec<String> = agent
            .value_counters
            .borrow()
            .iter()
            .map(|(k, n)| (k, n - counted.get(k).copied().unwrap_or(0)))
            .filter(|(_, n)| *n != 0)
            .map(|(k, n)| format!("{k}={n}"))
            .collect();
        println!("DETAIL|{} {}", self.asked, more.join(" "));
        println!(
            "ANSWER|{} {} {}",
            self.asked,
            state.turn_number,
            answer.get("actionId").py_str()
        );
        let told = foreseen::told();
        if !told.is_empty() {
            let free = std::mem::take(&mut self.free[seat].1).round();
            println!(
                "FORESEEN|{}",
                json!({"seat": seat, "turn": state.turn_number, "freeMs": free, "searches": told, "mb": [mb.round(), held_mb().round()]})
            );
        }
        self.ms.push(1000.0 * began.elapsed().as_secs_f64());
        if let Some(record) = agent.decision_record() {
            let n = |key: &str| record.get(key).num().unwrap_or(0.0);
            self.net_wait += n("netWaitMs");
            self.net_here += n("netMs");
            let mut how: Vec<String> = record
                .get("net")
                .items()
                .iter()
                .map(|k| k.py_str().to_string())
                .collect();
            how.sort();
            let name = if record.get("without").truthy() {
                format!("without:{}", record.get("without").items()[0].py_str())
            } else if how.is_empty() {
                "full net".into()
            } else {
                how.join("+")
            };
            *self.read.entry(name).or_default() += 1;
        }
        answer
    }
}

impl DecisionProvider for Seats {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.options.len() < 2 {
            return Ok(0);
        }
        let answer = self.answer(state, request);
        let id = answer.get("actionId").py_str();
        if let Some(at) = request.options.iter().position(|o| o.id == id) {
            return Ok(at);
        }
        *self.read.entry("(not offered)".into()).or_default() += 1;
        let options: Vec<(String, String)> = request
            .options
            .iter()
            .map(|o| (o.id.clone(), String::new()))
            .collect();
        let calm = idle(&options);
        Ok(request
            .options
            .iter()
            .position(|o| o.id == calm)
            .unwrap_or(0))
    }
    fn is_cancelled(&self) -> bool {
        self.began.elapsed().as_secs_f64() > self.most
    }
    fn requests_explicit_priority_pass(&self, _: &str) -> bool {
        true
    }
}

fn play() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [mine, theirs, first, knows, seed, most] = &args[..] else {
        panic!("six arguments")
    };
    let steady = first == "steady";
    let first = match first.as_str() {
        "both" => First::Both,
        "whole" => First::Whole,
        _ => First::Near,
    };
    let text = include_str!("lists.json");
    let lists: Value = serde_json::from_str(text).expect("JSON");
    let lists_ir = Ir::parse(text).expect("JSON");
    let deck = |name: &str| -> Vec<CardDefinition> {
        let mut out = vec![];
        for card in lists[name].as_array().expect("a list") {
            let one: CardDefinition = serde_json::from_value(card.clone()).expect("a card");
            out.extend(std::iter::repeat_n(
                one,
                card["quantity"].as_u64().unwrap_or(1) as usize,
            ));
        }
        out
    };
    let player = |id: &str, name: &str| PlayerDeck {
        id: id.into(),
        name: id.into(),
        starting_life: 20,
        cards: deck(name),
    };
    let setup = GameSetup {
        players: vec![player("me", mine), player("opponent", theirs)],
        opening_hand_size: 7,
        starting_player: 0,
    };
    let mut engine = GameEngine::new(setup, seed.parse().expect("a seed")).expect("a setup");
    let failures = Failures::default();
    owned_by(&failures);
    let known: Map<Sym, Vec<Ir>> = [("me", mine), ("opponent", theirs)]
        .into_iter()
        .map(|(id, name)| (Sym::from(id), lists_ir.get(name).items().to_vec()))
        .collect();
    let agents = [("me", mine), ("opponent", theirs)].map(|(id, name)| {
        let all = lists_ir.clone();
        let loads: Loads = Arc::new(move |deck| Some(all.get(&deck).items().to_vec()));
        let beside = Beside::new(&failures, || true, first, false, Some(loads));
        let beside: Rc<dyn Ahead> = if steady {
            Rc::new(Steady {
                asked: RefCell::default(),
                tick: Cell::new(0),
                lists: lists_ir.clone(),
            })
        } else {
            Rc::new(beside)
        };
        let agent = TreeAgent::new(
            Rc::new(Quiet),
            beside,
            &Options::default(),
            2.0,
            knows.as_str().into(),
            TURNS,
            steady.then_some(Counted {
                readings: 200,
                turns: 40,
                all_in: 4,
                positions: 20,
                hands: 6,
            }),
        );
        let library = lists_ir
            .entries()
            .iter()
            .map(|(k, cards)| Rc::new(DeckList::of(*k, cards.items(), true, false)))
            .collect();
        agent.face(&known, library, false);
        let deck = lists_ir.get(name).items().to_vec();
        let raw = seen(engine.state(), id);
        agent.prepare(&raw, &deck);
        agent.game_starts(&raw, id.into(), &deck);
        agent
    });
    TOLD.lock().expect("told").clear();
    let mut seats = Seats {
        agents,
        began: Instant::now(),
        most: most.parse().expect("seconds"),
        asked: 0,
        read: BTreeMap::new(),
        ms: vec![],
        net_wait: 0.0,
        net_here: 0.0,
        free: [(Instant::now(), 0.0); 2],
    };
    foreseen::forget();
    let mut ended = engine.run_mulligans_dyn(&mut seats, 0, Some(2)).err();
    while ended.is_none() && engine.state().outcome.is_none() && engine.state().turn_number <= 30 {
        ended = engine.run_next_turn_dyn(&mut seats, 30).err();
    }
    let secs = seats.began.elapsed().as_secs_f64();
    let told = TOLD.lock().expect("told").clone();
    seats.ms.sort_by(f64::total_cmp);
    let at = |q: f64| {
        seats
            .ms
            .get((q * seats.ms.len() as f64) as usize)
            .copied()
            .unwrap_or(0.0)
    };
    let part = |line: usize| {
        let all: Vec<_> = told.iter().filter(|t| t.0 == line).collect();
        let mut late: Vec<f64> = all.iter().map(|t| t.1).collect();
        late.sort_by(f64::total_cmp);
        let mean = |x: Vec<f64>| {
            if x.is_empty() {
                0.0
            } else {
                x.iter().sum::<f64>() / x.len() as f64
            }
        };
        json!({"nets": all.len(), "readyMs": mean(late.clone()).round(), "readyMedianMs": late.get(late.len() / 2).copied().unwrap_or(0.0).round(), "workMs": mean(all.iter().map(|t| t.2).collect()).round()})
    };
    let out = json!({
        "mine": mine, "theirs": theirs, "first": format!("{first:?}"), "knows": knows, "seed": seed, "seconds": secs.round(), "turn": engine.state().turn_number,
        "over": engine.state().outcome.is_some(), "ended": ended.map(|e| format!("{e:?}").chars().take(160).collect::<String>()),
        "decisions": seats.ms.len(), "ms": [at(0.5).round(), at(0.95).round(), at(0.9999).round()], "read": seats.read,
        "netWaitMs": seats.net_wait.round(), "netHereMs": seats.net_here.round(), "whole": part(0), "near": part(1),
        "failures": failures.lock().expect("failures").iter().take(3).collect::<Vec<_>>(),
    });
    println!("MATCH|{out}");
}

fn main() {
    let thread = std::thread::Builder::new().stack_size(256 << 20);
    thread
        .spawn(play)
        .expect("a thread")
        .join()
        .expect("played");
}
