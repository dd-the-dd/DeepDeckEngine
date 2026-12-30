//! Study, never merged: what the agent decides at positions given in a file, its library counted as now or as a chance.
//! etude <positions.jsonl> <answers.jsonl> <variant,variant..>

use deepdeck_agent_v5::agent::ahead::{Ahead, Brought, Counted, Made, Packed, Want};
use deepdeck_agent_v5::agent::decision::{Decision, Table};
use deepdeck_agent_v5::agent::tree::TURNS;
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_agent_v5::outside::Options;
use deepdeck_agent_v5::search::win_share::TRACE;
use deepdeck_card_compiler::{PlayableCardInput, compile_playable_card};
use deepdeck_engine_runtime::engine::{
    CardDefinition, DecisionProvider, EngineDecisionRequest, EngineError, GameEngine, GamePosition,
    GameSetup, GameState, PlayerDeck,
};
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Live, Map, Sym};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Write;
use std::rc::Rc;
use std::time::Instant;

struct Quiet;
impl Table for Quiet {
    fn fallback(&self, decision: &Decision) -> Ir {
        decision.choose(decision.actions().first().expect("a way"))
    }
    fn fallback_said(&self) -> Ir {
        Ir::Null
    }
    fn propose(&self, _: &Ir) -> Ir {
        Ir::Null
    }
}

type Nets = Rc<RefCell<HashMap<String, (Live, Option<i64>)>>>;

/// Every net is made when it is asked, once for the variants of a position.
struct AtOnce {
    done: RefCell<Vec<Made>>,
    nets: Nets,
    began: Instant,
    paused: std::cell::Cell<f64>,
}
impl AtOnce {
    fn made(&self, want: &Want) -> Result<Brought, Sym> {
        let names = |cards: &[Ir]| -> String {
            cards.iter().map(|c| c.get("name").py_str() + "|").collect()
        };
        let theirs: String = want.ways.iter().map(|w| names(&w.theirs) + "/").collect();
        let key = format!("{}#{}#{}#{}", want.key, names(&want.mine), theirs, want.depth);
        if let Some((net, limit)) = self.nets.borrow().get(&key) {
            return Ok((Packed::pack(net.fork()), *limit));
        }
        let making = Instant::now();
        let (packed, limit) = want.make(&Breath::default())?;
        let net = packed.open().net;
        let out = Packed::pack(net.fork());
        self.nets.borrow_mut().insert(key, (net.fork(), limit));
        self.paused.set(self.paused.get() + making.elapsed().as_secs_f64());
        Ok((out, limit))
    }
}
impl Ahead for AtOnce {
    fn now(&self) -> f64 {
        self.began.elapsed().as_secs_f64() - self.paused.get()
    }
    fn ask(&self, want: Want, _: bool) {
        let net = self.made(&want);
        self.done.borrow_mut().push(Made {
            key: want.key,
            net,
            ms: 1.0,
            near: want.near,
        });
    }
    fn wait(&self, key: Sym, _: f64) -> bool {
        self.done.borrow().iter().any(|made| made.key == key)
    }
    fn finished(&self) -> Vec<Made> {
        self.done.take()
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
        self.done.borrow_mut().clear();
    }
    fn make_now(&self, want: &Want, _: Option<f64>) -> Result<Brought, Sym> {
        self.made(want)
    }
    fn rules(&self, _: Sym, _: bool) -> Option<Vec<Ir>> {
        None
    }
}

fn read<T: serde::Serialize + ?Sized>(value: &T) -> Ir {
    Ir::parse(&serde_json::to_string(value).expect("plain data")).expect("plain data")
}

struct Script<F>(F);
impl<F: FnMut(&GameState, &EngineDecisionRequest) -> Option<usize>> DecisionProvider for Script<F> {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        (self.0)(state, request).ok_or_else(|| EngineError::new("the script is over"))
    }
    fn requests_explicit_priority_pass(&self, _: &str) -> bool {
        true
    }
}

/// The agent's answer at one position: the label of its action and its own record.
fn answer(entry: &Value, variant: &str, nets: &Nets) -> Result<Value, String> {
    let amount: f64 = variant[1..].parse().map_err(|_| "variant")?;
    let clock = variant.starts_with('t');
    TRACE.with(|t| *t.borrow_mut() = Some(Map::default()));
    let mut decks: Vec<Vec<(CardDefinition, usize)>> = vec![];
    for cards in entry["cards"].as_array().ok_or("no cards")? {
        let mut deck = vec![];
        for card in cards.as_array().ok_or("no list")? {
            let count = card["quantity"].as_u64().unwrap_or(1) as usize;
            let mut input = card.clone();
            input.as_object_mut().ok_or("no card")?.remove("quantity");
            let input: PlayableCardInput = serde_json::from_value(input).map_err(|e| e.to_string())?;
            deck.push((compile_playable_card(input).map_err(|e| format!("{e}"))?.card, count));
        }
        decks.push(deck);
    }
    let lists: Vec<Vec<Ir>> = decks
        .iter()
        .map(|deck| {
            deck.iter()
                .map(|(c, n)| read(c).with("quantity", *n as i64).with("section", "main"))
                .collect()
        })
        .collect();
    let work = Counted {
        readings: amount as i64,
        turns: 40,
        all_in: 4,
        positions: 20,
        hands: 6,
    };
    let ahead = AtOnce {
        done: RefCell::default(),
        nets: nets.clone(),
        began: Instant::now(),
        paused: Default::default(),
    };
    let agent = TreeAgent::new(
        Rc::new(Quiet),
        Rc::new(ahead),
        &Options::default(),
        if clock { amount } else { 10.0 },
        "known".into(),
        TURNS,
        (!clock).then_some(work),
    );
    let mut known: Map<Sym, Vec<Ir>> = Map::default();
    known.insert("me".into(), lists[0].clone());
    known.insert("opponent".into(), lists[1].clone());
    agent.face(&known, vec![], false);
    agent.use_deck(&lists[0]);
    let position: GamePosition =
        serde_json::from_value(entry["position"].clone()).map_err(|e| e.to_string())?;
    let setup = GameSetup {
        players: ["me", "opponent"]
            .iter()
            .zip(&decks)
            .map(|(id, cards)| PlayerDeck {
                id: (*id).into(),
                name: (*id).into(),
                starting_life: 20,
                cards: cards
                    .iter()
                    .flat_map(|(card, n)| vec![card.clone(); *n])
                    .collect(),
            })
            .collect(),
        opening_hand_size: 0,
        starting_player: 0,
    };
    let mut engine = GameEngine::new(setup, 1).map_err(|e| format!("{e:?}"))?;
    engine
        .configure_game_position(&position)
        .map_err(|e| format!("{e:?}"))?;
    let cracks = entry["cracks"].as_str();
    let mut cracked = false;
    let mut out = None;
    let mut script = Script(|state: &GameState, request: &EngineDecisionRequest| {
        if request.player_id != "me" || cracks.is_some() && state.stack.is_empty() {
            let label = |word: &str| {
                request
                    .options
                    .iter()
                    .position(|o| o.label.contains(word) && !o.label.to_lowercase().starts_with("pass"))
            };
            if let Some(found) = cracks.filter(|_| !cracked && request.player_id != "me").and_then(label) {
                cracked = true;
                return Some(found);
            }
            let idle = request.options.iter().position(|o| o.label.to_lowercase().starts_with("pass"));
            return if cracked && state.stack.is_empty() { None } else { Some(idle.unwrap_or(0)) };
        }
        let mut raw = serde_json::to_value(state).expect("a state");
        let stats = GameEngine::calculated_permanent_stats(state);
        raw["calculatedStats"] = serde_json::to_value(stats).expect("stats");
        for player in raw["players"].as_array_mut().expect("players") {
            let hidden = |n: usize| -> Vec<Value> {
                (0..n).map(|i| json!({"instanceId": format!("hidden:{i}"), "name": "Hidden card"})).collect()
            };
            let count = |zone: &Value| zone.as_array().map_or(0, Vec::len);
            let (hand, library) = (count(&player["hand"]), count(&player["library"]));
            player["handCount"] = json!(hand);
            player["libraryCount"] = json!(library);
            player["library"] = json!(hidden(library));
            if player["id"] != "me" {
                player["hand"] = json!(hidden(hand));
            }
        }
        let decision = Decision::new(
            Sym::new(&request.id),
            "me".into(),
            read(request),
            Ir::parse(&raw.to_string()).expect("JSON"),
            None,
        );
        let wanted = entry["kind"].as_str().unwrap_or("attackers");
        if json!(request.kind) != wanted {
            return Some(request.options.iter().position(|o| {
                let l = o.label.to_lowercase();
                l.starts_with("pass") || l.starts_with("finish")
            }).unwrap_or(0));
        }
        let taken = agent.make_decision(&decision).get("actionId").py_str();
        let label = request.options.iter().find(|o| o.id == taken).map(|o| o.label.clone());
        let record = agent.decision_record().map(|r| r.json(false).to_string());
        let record: Value = record.and_then(|r| serde_json::from_str(&r).ok()).unwrap_or(Value::Null);
        let options: Vec<&String> = request.options.iter().map(|o| &o.label).collect();
        let plan: Value = serde_json::from_str(&agent.last_decision_explanation().json(false).to_string()).unwrap_or(Value::Null);
        let lines: Vec<Value> = agent.choice.borrow().iter().flat_map(|c| c.lines.iter()).map(|l| {
            let told: Vec<Value> = l.scenarios.iter().map(|s| {
                let v = s.reading.value;
                let why = TRACE.with(|t| t.borrow().as_ref().and_then(|t| {
                    t.get(&((v * 1e6).round() as i64)).cloned()
                }));
                let events: Vec<String> = s.reading.events.iter().map(|e| format!("{} {} {}", e.side, e.what, e.label)).collect();
                json!({"p": s.probability, "v": v, "events": events, "why": why})
            }).collect();
            json!({"line": l.label.to_string(), "value": l.value, "scenarios": told})
        }).collect();
        out = Some(json!({"taken": label, "options": options, "record": record, "reason": plan["reason"], "lines": lines}));
        None
    });
    let _ = engine.run_next_turn_dyn(&mut script, position.turn_number);
    out.ok_or_else(|| "the agent was not asked".into())
}

fn run() {
    let args: Vec<String> = std::env::args().collect();
    let entries = std::fs::read_to_string(&args[1]).expect("the positions");
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&args[2])
        .expect("the answers");
    for line in entries.lines().filter(|l| !l.is_empty()) {
        let entry: Value = serde_json::from_str(line).expect("JSON");
        let nets = Nets::default();
        for variant in args[3].split(',') {
            let began = Instant::now();
            let said = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                answer(&entry, variant, &nets)
            }))
            .unwrap_or_else(|_| Err("it broke".into()));
            let moves = nets.borrow().values().map(|(n, _)| n.transitions.len()).max();
            let said = match said {
                Ok(said) => said,
                Err(error) => json!({"error": error}),
            };
            let line = json!({"id": entry["id"], "variant": variant, "seconds": began.elapsed().as_secs_f64(),
                "moves": moves, "said": said});
            writeln!(out, "{line}").expect("written");
            println!("{} {variant} {:.1} s {moves:?} {}", entry["id"], began.elapsed().as_secs_f64(),
                said.get("taken").or(said.get("error")).unwrap_or(&Value::Null));
        }
    }
}

fn main() {
    let thread = std::thread::Builder::new().stack_size(256 << 20).spawn(run);
    thread.expect("a thread").join().expect("played");
}
