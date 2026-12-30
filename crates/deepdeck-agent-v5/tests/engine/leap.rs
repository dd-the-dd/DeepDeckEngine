//! Study: games played ahead in two seconds, by the size of the boards.
use crate::{Match, Printed, answer_to, at, nothing, read};
use deepdeck_agent_v5::agent::decision::Decision;
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_engine_runtime::engine::{EngineDecisionRequest, GameState};
use deepdeck_net::Sym;
use serde_json::{Value, json};
const A: Printed = ("Aa", "Creature — Bear", "{1}{G}", "2/2", "");
const B: Printed = ("Bb", "Creature — Bear", "{1}{G}", "3/3", "");
const C: Printed = ("Cc", "Creature — Bear", "{1}{G}", "1/1", "");
const X: Printed = ("Xx", "Creature — Ogre", "{1}{R}", "2/3", "");
const Y: Printed = ("Yy", "Creature — Ogre", "{1}{R}", "3/2", "");
const Z: Printed = ("Zz", "Creature — Ogre", "{1}{R}", "1/4", "");
const F: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");

/// Both libraries are cards nobody knows, as in a match.
fn answer(agent: &TreeAgent, state: &GameState, request: &EngineDecisionRequest) -> usize {
    let mut shown = serde_json::to_value(state).expect("plain data");
    for player in shown["players"].as_array_mut().expect("players") {
        for (i, card) in player["library"].as_array_mut().expect("cards").iter_mut().enumerate() { *card = json!({"instanceId": format!("hidden:{i}")}); }
    }
    let decision = Decision::new(Sym::new(&request.id), Sym::new(&request.player_id), read(request), read(&shown), None);
    answer_to(agent, &decision, request)
}
fn memory(what: &str) -> i64 {
    let all = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    all.lines().find(|l| l.starts_with(what)).and_then(|l| l.split_whitespace().nth(1)?.parse().ok()).unwrap_or(0) / 1024
}

const BOLT: Printed = ("Big Bolt", "Sorcery", "{R}", "", "Big Bolt deals 5 damage to target player.");
const WALL: Printed = ("Big Wall", "Creature — Wall", "{1}{R}", "0/6", "Defender");
const OGRE: Printed = ("Big Ogre", "Creature — Ogre", "{2}{R}", "5/2", "");
const RAT: Printed = ("Small Rat", "Creature — Rat", "{R}", "1/1", "");
const DRAW: Printed = ("Deep Look", "Sorcery", "{1}{R}", "", "Draw two cards.");
const MOUNT: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");
#[test]
fn zz_many() {
    let cards = Match::new(&[BOLT, WALL, OGRE, RAT, DRAW, MOUNT], &[OGRE, RAT, WALL, MOUNT]);
    let seconds: f64 = std::env::var("SECS").map_or(2.0, |s| s.parse().unwrap());
    for (mine, theirs) in [(vec![], vec!["Big Ogre"]), (vec!["Big Ogre"], vec!["Big Ogre"]), (vec!["Small Rat", "Small Rat"], vec!["Big Wall"]), (vec!["Big Wall"], vec!["Big Ogre", "Small Rat"])] {
      for life in [(12, 12), (5, 10), (10, 6)] { for hand in [vec!["Big Ogre", "Deep Look"], vec!["Big Wall", "Deep Look", "Big Bolt"], vec!["Small Rat", "Big Ogre", "Mountain"]] {
        let row = |names: &[&str], n: usize| -> Vec<Value> { names.iter().map(|c| at(c, json!({}))).chain(vec![at("Mountain", json!({})); n]).collect() };
        let lib = |names: &[&str]| -> Vec<Value> { names.iter().cycle().take(20).map(|c| at(c, json!({}))).collect() };
        let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
            {"playerId": "me", "life": life.0, "hand": row(&hand, 0), "battlefield": row(&mine, 3), "library": lib(&["Big Bolt", "Mountain", "Small Rat", "Big Ogre", "Deep Look", "Big Wall"])},
            {"playerId": "opponent", "life": life.1, "battlefield": row(&theirs, 4), "library": lib(&["Big Ogre", "Mountain", "Small Rat"])}]});
        let agent = cards.timed_agent(seconds);
        let began = std::time::Instant::now();
        cards.play(&there, |state, request| {
            if request.player_id != "me" { return Some(nothing(request)); }
            let taken = answer(&agent, state, request);
            let took = began.elapsed().as_millis();
            let why = format!("{:?}", agent.explanation.borrow());
            let tree = why.find("(\"tree\"").map_or(String::new(), |i| why[i..].to_string());
            let cut = |from: &str, many: usize| tree.find(from).map_or(String::new(), |i| tree[i..].chars().take(many).collect::<String>());
            println!("\nPOS {mine:?} {theirs:?} {life:?} {hand:?} | {} | {took} ms | rss +{} | {} | {}", request.options[taken].label, memory("VmRSS"), cut("(\"playouts\"", 24), cut("(\"moves\"", 900));
            if life == (5, 10) && mine.len() == 2 && hand.len() == 3 && hand[0] == "Big Wall" { println!("REASON {}", why.chars().take(6000).collect::<String>()); }
            None
        });
    } } }
    println!("\nPEAK {} MB", memory("VmHWM"));
}

#[test]
fn zz_many_creatures() {
    let cards = Match::new(&[A, B, C, F], &[X, Y, Z, F]);
    let n = 4;
    let row = |names: [&str; 3]| -> Vec<Value> { names.iter().flat_map(|c| vec![at(c, json!({})); n]).chain(vec![at("Forest", json!({})); 3]).collect() };
    let lib = |names: [&str; 4]| -> Vec<Value> { names.iter().cycle().take(12).map(|c| at(c, json!({}))).collect() };
    let hand: Vec<Value> = ["Aa", "Bb"].iter().map(|c| at(c, json!({}))).collect();
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": hand, "battlefield": row(["Aa", "Bb", "Cc"]), "library": lib(["Aa", "Forest", "Bb", "Cc"])},
        {"playerId": "opponent", "life": 20, "battlefield": row(["Xx", "Yy", "Zz"]), "library": lib(["Xx", "Forest", "Yy", "Zz"])}]});
    for _ in 0..3 {
        let agent = cards.timed_agent(2.0);
        let began = std::time::Instant::now();
        cards.play(&there, |state, request| {
            if request.player_id != "me" { return Some(nothing(request)); }
            let taken = answer(&agent, state, request);
            let why = format!("{:?}", agent.explanation.borrow());
            println!("\nTWELVE {} {} ms rss {} {}", request.options[taken].label, began.elapsed().as_millis(), memory("VmRSS"), why.find("(\"tree\"").map_or("", |i| &why[i..]).chars().take(1300).collect::<String>());
            None
        });
    }
}
