//! Study: the legend rule with two Dark Depths, and an attack with an Equipment already on a creature.
use crate::{Match, Printed, answer, at, nothing};
use deepdeck_agent_v5::agent::decision::Decision;
use deepdeck_engine_runtime::engine::{EngineDecisionRequest, GameEngine, GameState};
use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::{Ir, Sym};
use serde_json::{Value, json};

const SAGA: Printed = ("Urza's Saga", "Enchantment Land — Urza's Saga", "", "", "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nI — This Saga gains \"{T}: Add {C}.\"\nII — This Saga gains \"{2}, {T}: Create a 0/0 colorless Construct artifact creature token with 'This token gets +1/+1 for each artifact you control.'\"\nIII — Search your library for an artifact card with mana cost {0} or {1}, put it onto the battlefield, then shuffle.");
const TOMB: Printed = ("Ancient Tomb", "Land", "", "", "{T}: Add {C}{C}. This land deals 2 damage to you.");
const DEPTHS: Printed = ("Dark Depths", "Legendary Snow Land", "", "", "Dark Depths enters with ten ice counters on it.\n{3}: Remove an ice counter from Dark Depths.\nWhen Dark Depths has no ice counters on it, sacrifice it. If you do, create Marit Lage, a legendary 20/20 black Avatar creature token with flying and indestructible.");
const STAGE: Printed = ("Thespian's Stage", "Land", "", "", "{T}: Add {C}.\n{2}, {T}: This land becomes a copy of target land, except it has this ability.");
const YAVIMAYA: Printed = ("Yavimaya, Cradle of Growth", "Legendary Land", "", "", "Each land is a Forest in addition to its other land types.");
const ROTATION: Printed = ("Crop Rotation", "Instant", "{G}", "", "As an additional cost to cast this spell, sacrifice a land.\nSearch your library for a land card, put that card onto the battlefield, then shuffle.");
const EXPLORATION: Printed = ("Exploration", "Enchantment", "{G}", "", "You may play an additional land on each of your turns.");
const SKATEBOARD: Printed = ("Skateboard", "Artifact — Equipment", "{1}", "", "When this Equipment enters, tap target permanent.\nEquipped creature gets +1/+0 and has haste.\nEquip {1}");
const SHUKO: Printed = ("Shuko", "Artifact — Equipment", "{1}", "", "Equipped creature gets +1/+0.\nEquip {0}");
const FLYER: Printed = ("Flying Men", "Creature — Human", "{U}", "1/1", "Flying");
const SOLDIER: Printed = ("Eager Cadet", "Creature — Human Soldier", "{W}", "1/1", "");
const MERFOLK: Printed = ("Merfolk of the Pearl Trident", "Creature — Merfolk", "{U}", "1/1", "");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");

fn seen(state: &GameState, request: &EngineDecisionRequest, stats: bool) -> Decision {
    let mut all = serde_json::to_value(state).expect("a state");
    if stats {
        all["calculatedStats"] = serde_json::to_value(GameEngine::calculated_permanent_stats(state)).expect("stats");
    }
    for player in all["players"].as_array_mut().expect("players") {
        for zone in ["library", "hand"] {
            let n = player[zone].as_array().map_or(0, Vec::len);
            player[format!("{zone}Count")] = json!(n);
            if zone == "library" || player["id"] != json!(request.player_id) {
                player[zone] = json!((0..n).map(|i| json!({"instanceId": format!("hidden:{i}"), "name": "Hidden card"})).collect::<Vec<_>>());
            }
        }
    }
    Decision::new(Sym::new(&request.id), Sym::new(&request.player_id), crate::read(request), Ir::parse(&all.to_string()).expect("JSON"), None)
}

const TEAM: [&str; 5] = ["Flying Men", "Flying Men", "Flying Men", "Eager Cadet", "Merfolk of the Pearl Trident"];

fn team(tapped: bool) -> Vec<Value> {
    let mut out: Vec<Value> = TEAM.iter().enumerate().map(|(i, n)| at(n, json!({"localId": format!("c{i}"), "tapped": tapped}))).collect();
    out.push(at("Shuko", json!({"attachedTo": "c0"})));
    out.push(at("Island", json!({})));
    out
}

/// The attackers of an exact kill, the Equipment on one of three alike.
#[test]
fn lands_a_exact_attack() {
    let cards = Match::new(&[FLYER, SOLDIER, MERFOLK, SHUKO, ISLAND], &[TOMB]);
    for (stats, life) in [(true, 6), (false, 6), (true, 5)] {
        let there = json!({"turnNumber": 14, "activePlayerId": "me", "step": "precombatMain", "players": [
            {"playerId": "me", "life": 16, "battlefield": team(false), "library": [at("Island", json!({}))]},
            {"playerId": "opponent", "life": life, "battlefield": [at("Ancient Tomb", json!({}))], "library": vec![at("Ancient Tomb", json!({})); 20]}]});
        let agent = cards.agent();
        let mut n = 0;
        cards.play(&there, |state, request| {
            if request.player_id != "me" { return Some(nothing(request)); }
            let decision = seen(state, request, stats);
            let net = cards.net();
            let m = marking_from_decision(&net, &decision.game.raw, None);
            let shown: Vec<String> = m.iter().filter(|(p, v)| *v != 0.0 && ["boost", "carry", "loose", "bf:", "tough"].iter().any(|z| p.starts_with(z))).map(|(p, v)| format!("{p}={v}")).collect();
            println!("A stats={stats} life={life} {:?} {shown:?}", request.kind);
            let took = agent.make_decision(&decision).get("actionId").py_str();
            println!("A   -> {took} | {}", agent.last_decision_explanation().get("reason").py_str());
            n += 1;
            if n > 2 { return None; }
            request.options.iter().position(|o| o.id == took)
        });
    }
}

fn lands(battlefield: Vec<Value>, hand: Vec<Value>, life: i32, their_library: usize, harmless: bool) {
    let mine = [SAGA, TOMB, DEPTHS, STAGE, YAVIMAYA, ROTATION, EXPLORATION, SKATEBOARD];
    let cards = Match::new(&mine, &[FLYER, SOLDIER, MERFOLK, SHUKO, ISLAND]);
    let there = json!({"turnNumber": 13, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": life, "battlefield": battlefield, "hand": hand, "library": vec![at("Exploration", json!({})); 10].into_iter().chain([at("Thespian's Stage", json!({}))]).collect::<Vec<_>>()},
        {"playerId": "opponent", "life": 16, "battlefield": if harmless { vec![at("Island", json!({}))] } else { team(true) }, "library": vec![at("Island", json!({})); their_library]}]});
    let agent = cards.agent();
    let mut n = 0;
    cards.play(&there, |state, request| {
        if request.player_id != "me" { return Some(nothing(request)); }
        let decision = seen(state, request, true);
        let took = agent.make_decision(&decision).get("actionId").py_str();
        if request.options.len() > 1 {
            println!("B {:?} {:?} life {} -> {took}\n    {}", state.step, request.kind, state.players[0].life, agent.last_decision_explanation().get("reason").py_str());
            if let Some(r) = agent.decision_record() {
                println!("    REC {}", r.json(false).chars().take(3500).collect::<String>());
            }
            println!("    BF {:?}", state.players[0].battlefield.iter().map(|c| format!("{} {:?} t{}", c.definition.name, c.counters, c.tapped)).collect::<Vec<_>>());
        }
        n += 1;
        if n > 25 { return None; }
        Some(request.options.iter().position(|o| o.id == took).unwrap_or_else(|| answer(&agent, state, request)))
    });
}

const SPHERE: Printed = ("Sphere of Resistance", "Artifact", "{2}", "", "Spells cost {1} more to cast.");
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");
const RUMBLE: Printed = ("Regrowth", "Sorcery", "{1}{G}", "", "Return target card from your graveyard to your hand.");
const MAP: Printed = ("Expedition Map", "Artifact", "{1}", "", "{2}, {T}, Sacrifice this artifact: Search your library for a land card, reveal it, put it into your hand, then shuffle.");

/// What the Depths line is credited with, its activation charged (`DD_CHARGE`) or not.
#[test]
fn lands_d_rush() {
    let mine = [TOMB, DEPTHS, STAGE, YAVIMAYA, ROTATION, EXPLORATION, SPHERE, FOREST, RUMBLE, MAP];
    let cards = Match::new(&mine, &[FLYER, SOLDIER, MERFOLK, SHUKO, ISLAND]);
    let c = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    let mut library = c(&["Dark Depths", "Thespian's Stage", "Ancient Tomb", "Yavimaya, Cradle of Growth"]);
    library.extend(c(&["Forest"; 14])); library.extend(c(&["Regrowth"; 16])); library.extend(c(&["Sphere of Resistance"; 8]));
    let places = [
        ("wait", c(&["Thespian's Stage", "Sphere of Resistance", "Yavimaya, Cradle of Growth"]), c(&["Crop Rotation", "Crop Rotation", "Regrowth", "Sphere of Resistance", "Exploration", "Regrowth"])),
        ("Depths-Yavimaya", c(&["Thespian's Stage", "Sphere of Resistance", "Dark Depths"]), c(&["Crop Rotation", "Regrowth", "Sphere of Resistance", "Exploration", "Regrowth"])),
        ("Depths-Stage", c(&["Yavimaya, Cradle of Growth", "Sphere of Resistance", "Dark Depths"]), c(&["Crop Rotation", "Regrowth", "Sphere of Resistance", "Exploration", "Regrowth"])),
        ("Tomb-Yavimaya", c(&["Thespian's Stage", "Sphere of Resistance", "Ancient Tomb"]), c(&["Crop Rotation", "Regrowth", "Sphere of Resistance", "Exploration", "Regrowth"])),
        ("Depths+2 lands", c(&["Thespian's Stage", "Sphere of Resistance", "Dark Depths", "Forest", "Forest"]), c(&["Crop Rotation", "Regrowth", "Sphere of Resistance", "Exploration", "Regrowth"])),
        ("Tomb+2 lands", c(&["Thespian's Stage", "Sphere of Resistance", "Ancient Tomb", "Forest", "Forest"]), c(&["Crop Rotation", "Regrowth", "Sphere of Resistance", "Exploration", "Regrowth"])),
        ("G2 Depths", c(&["Ancient Tomb", "Dark Depths"]), c(&["Exploration", "Crop Rotation", "Regrowth"])),
        ("G2 Stage", c(&["Ancient Tomb", "Thespian's Stage"]), c(&["Exploration", "Crop Rotation", "Regrowth"])),
        ("G2 Yavimaya", c(&["Ancient Tomb", "Yavimaya, Cradle of Growth"]), c(&["Exploration", "Crop Rotation", "Regrowth"])),
    ];
    for (name, battlefield, hand) in places {
        let there = json!({"turnNumber": 7, "activePlayerId": "me", "step": "precombatMain", "players": [
            {"playerId": "me", "life": 18, "battlefield": battlefield, "hand": hand, "library": library},
            {"playerId": "opponent", "life": 19, "battlefield": c(&["Island", "Island", "Flying Men", "Shuko"]), "hand": c(&["Eager Cadet"; 5]), "library": c(&["Island", "Merfolk of the Pearl Trident", "Eager Cadet"].repeat(12))}]});
        for charge in [false, true] {
            // (one test at a time)
            unsafe { if charge { std::env::set_var("DD_CHARGE", "1"); } else { std::env::remove_var("DD_CHARGE"); } }
            let agent = cards.agent();
            let mut n = 0;
            cards.play(&there, |state, request| {
                if request.player_id != "me" { return Some(nothing(request)); }
                let decision = seen(state, request, true);
                let took = agent.make_decision(&decision).get("actionId").py_str();
                if request.options.len() > 1 {
                    println!("D {name} charge={charge} {:?} {:?} -> {took}\n    {}", state.step, request.kind, agent.last_decision_explanation().get("reason").py_str());
                    if n < 1 && let Some(r) = agent.decision_record() { println!("    REC {}", r.json(false).chars().take(6000).collect::<String>()); }
                    println!("    BF {:?}", state.players[0].battlefield.iter().map(|c| format!("{} t{}", c.definition.name, c.tapped)).collect::<Vec<_>>());
                }
                n += 1;
                if n > 0 { return None; }
                Some(request.options.iter().position(|o| o.id == took).unwrap_or_else(|| nothing(request)))
            });
        }
    }
    unsafe { std::env::remove_var("DD_CHARGE"); }
}

#[test]
fn lands_b_legend() {
    let row = vec![at("Ancient Tomb", json!({})), at("Dark Depths", json!({"counters": {"ice": 9}})), at("Skateboard", json!({})), at("Yavimaya, Cradle of Growth", json!({})), at("Thespian's Stage", json!({}))];
    println!("== with haste"); lands(row.clone(), vec![at("Exploration", json!({}))], 6, 1, false);
    println!("== harmless"); lands(row.clone(), vec![], 6, 0, true);
    println!("== harmless, one card"); lands(row.clone(), vec![], 6, 1, true);
    let mut bare = row; bare.remove(2);
    println!("== without"); lands(bare, vec![], 6, 12, false);
}

#[test]
fn lands_c_construct() {
    let row = vec![at("Ancient Tomb", json!({})), at("Dark Depths", json!({"counters": {"ice": 9}})), at("Skateboard", json!({})), at("Urza's Saga", json!({"counters": {"lore": 2}}))];
    lands(row, vec![at("Exploration", json!({})), at("Crop Rotation", json!({})), at("Yavimaya, Cradle of Growth", json!({}))], 6, 1, false);
}
