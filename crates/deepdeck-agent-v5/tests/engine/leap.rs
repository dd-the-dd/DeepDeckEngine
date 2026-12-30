//! Study: games played ahead in two seconds, by the size of the boards.
use crate::{Match, Printed, answer, at, nothing};
use serde_json::{Value, json};
const A: Printed = ("Aa", "Creature — Bear", "{1}{G}", "2/2", "");
const B: Printed = ("Bb", "Creature — Bear", "{1}{G}", "3/3", "");
const C: Printed = ("Cc", "Creature — Bear", "{1}{G}", "1/1", "");
const X: Printed = ("Xx", "Creature — Ogre", "{1}{R}", "2/3", "");
const Y: Printed = ("Yy", "Creature — Ogre", "{1}{R}", "3/2", "");
const Z: Printed = ("Zz", "Creature — Ogre", "{1}{R}", "1/4", "");
const F: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");
#[test]
fn zz_speed() {
    let cards = Match::new(&[A, B, C, F], &[X, Y, Z, F]);
    for n in [0usize, 1, 2, 4] {
        for round in 0..3 {
            let row = |names: [&str; 3], n: usize| -> Vec<Value> { names.iter().flat_map(|c| vec![at(c, json!({})); n]).chain(vec![at("Forest", json!({})); 3]).collect() };
            let hand: Vec<Value> = ["Aa", "Bb"].iter().map(|c| at(c, json!({}))).collect();
            let lib: Vec<Value> = ["Aa", "Forest", "Bb", "Cc"].iter().cycle().take(8).map(|c| at(c, json!({}))).collect();
            let lob: Vec<Value> = ["Xx", "Forest", "Yy", "Zz"].iter().cycle().take(8).map(|c| at(c, json!({}))).collect();
            let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
                {"playerId": "me", "life": 20, "hand": hand, "battlefield": row(["Aa", "Bb", "Cc"], n), "library": lib},
                {"playerId": "opponent", "life": 20, "battlefield": row(["Xx", "Yy", "Zz"], n), "library": lob}]});
            let agent = cards.timed_agent(2.0);
            let began = std::time::Instant::now();
            cards.play(&there, |state, request| {
                if request.player_id != "me" { return Some(nothing(request)); }
                let taken = answer(&agent, state, request);
                let why = format!("{:?}", agent.explanation.borrow());
                let tree = why.find("(\"tree\"").map_or(String::new(), |i| why[i..].chars().take(420).collect());
                println!("SPEED {n} each, round {round}: {} in {:?} | {tree}", request.options[taken].label, began.elapsed());
                None
            });
        }
    }
}
