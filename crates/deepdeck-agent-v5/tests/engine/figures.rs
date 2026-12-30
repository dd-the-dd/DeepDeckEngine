//! Study, never merged: the choices and the games from positions of combo decks (public cards).
use crate::{COPIES, Match, Printed, at, nothing};
use deepdeck_agent_v5::agent::ahead::Counted;
use deepdeck_agent_v5::agent::decision::Decision;
use deepdeck_agent_v5::agent::tree::TURNS;
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_agent_v5::deck::deck_lines::{DeckLines, MAX_LINES, SEARCH_SECONDS};
use deepdeck_agent_v5::outside::Options;
use deepdeck_engine_runtime::engine::{DecisionProvider, EngineDecisionRequest, EngineError, GameEngine, GameState};
use deepdeck_net::{Ir, Map, Sym};
use serde_json::{Value, json};
use std::rc::Rc;
use std::time::Instant;

const P: &[Printed] = &[
    ("Ancient Tomb", "Land", "", "", "{T}: Add {C}{C}. This land deals 2 damage to you."),
    ("Dark Depths", "Legendary Snow Land", "", "", "Dark Depths enters with ten ice counters on it.\n{3}: Remove an ice counter from Dark Depths.\nWhen Dark Depths has no ice counters on it, sacrifice it. If you do, create Marit Lage, a legendary 20/20 black Avatar creature token with flying and indestructible."),
    ("Thespian's Stage", "Land", "", "", "{T}: Add {C}.\n{2}, {T}: This land becomes a copy of target land, except it has this ability."),
    ("Yavimaya, Cradle of Growth", "Legendary Land", "", "", "Each land is a Forest in addition to its other land types."),
    ("Crop Rotation", "Instant", "{G}", "", "As an additional cost to cast this spell, sacrifice a land.\nSearch your library for a land card, put that card onto the battlefield, then shuffle."),
    ("Exploration", "Enchantment", "{G}", "", "You may play an additional land on each of your turns."),
    ("Regrowth", "Sorcery", "{1}{G}", "", "Return target card from your graveyard to your hand."),
    ("Expedition Map", "Artifact", "{1}", "", "{2}, {T}, Sacrifice this artifact: Search your library for a land card, reveal it, put it into your hand, then shuffle."),
    ("Sphere of Resistance", "Artifact", "{2}", "", "Spells cost {1} more to cast."),
    ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}."),
    ("Island", "Basic Land — Island", "", "", "{T}: Add {U}."),
    ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}."),
    ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}."),
    ("Plains", "Basic Land — Plains", "", "", "{T}: Add {W}."),
    ("Flying Men", "Creature — Human", "{U}", "1/1", "Flying"),
    ("Merfolk of the Pearl Trident", "Creature — Merfolk", "{U}", "1/1", ""),
    ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", ""),
    ("Reanimate", "Sorcery", "{B}", "", "Put target creature card from a graveyard onto the battlefield under your control. You lose life equal to its mana value."),
    ("Entomb", "Instant", "{B}", "", "Search your library for a card, put that card into your graveyard, then shuffle."),
    ("Yargle, Glutton of Urborg", "Legendary Creature — Frog Spirit", "{4}{B}", "9/3", ""),
    ("Dark Ritual", "Instant", "{B}", "", "Add {B}{B}{B}."),
    ("Lotus Petal", "Artifact", "{0}", "", "{T}, Sacrifice this artifact: Add one mana of any color."),
    ("Show and Tell", "Sorcery", "{2}{U}", "", "Each player may put an artifact, creature, enchantment, or land card from their hand onto the battlefield."),
    ("Sneak Attack", "Enchantment", "{3}{R}", "", "{R}: You may put a creature card from your hand onto the battlefield. That creature gains haste. Sacrifice the creature at the beginning of the next end step."),
    ("Painter's Servant", "Artifact Creature — Scarecrow", "{2}", "1/3", "As this creature enters, choose a color.\nAll cards that aren't on the battlefield, spells, and permanents are the chosen color in addition to their other colors."),
    ("Grindstone", "Artifact", "{1}", "", "{3}, {T}: Target player mills two cards. If two cards that share a color were milled this way, repeat this process."),
    ("Nomads en-Kor", "Creature — Kor Nomad Soldier", "{W}", "1/1", "{0}: The next 1 damage that would be dealt to this creature this turn is dealt to target creature you control instead."),
    ("Cephalid Illusionist", "Creature — Octopus Wizard", "{1}{U}", "1/1", "Whenever this creature becomes the target of a spell or ability, mill three cards."),
    ("Narcomoeba", "Creature — Illusion", "{1}{U}", "1/1", "Flying\nWhen this creature is put into your graveyard from your library, you may put it onto the battlefield."),
    ("Dread Return", "Sorcery", "{2}{B}{B}", "", "Return target creature card from your graveyard to the battlefield.\nFlashback\u{2014}Sacrifice three creatures. (You may cast this card from your graveyard for its flashback cost. Then exile it.)"),
    ("Thassa's Oracle", "Creature — Merfolk Wizard", "{U}{U}", "1/3", "When this creature enters, look at the top X cards of your library, where X is your devotion to blue. Put up to one of them on top of your library and the rest on the bottom of your library in a random order. If X is greater than or equal to the number of cards in your library, you win the game."),
    ("Aluren", "Enchantment", "{2}{G}{G}", "", "Any player may cast creature spells with mana value 3 or less without paying their mana costs and as though they had flash."),
    ("Acererak the Archlich", "Legendary Creature — Zombie Wizard", "{2}{B}", "5/5", "When Acererak enters, if you haven't completed Tomb of Annihilation, return Acererak to its owner's hand and venture into the dungeon.\nWhenever Acererak attacks, for each opponent, you create a 2/2 black Zombie creature token unless that player sacrifices a creature of their choice."),
    ("Tendrils of Agony", "Sorcery", "{2}{B}{B}", "", "Target player loses 2 life and you gain 2 life.\nStorm (When you cast this spell, copy it for each spell cast before it this turn. You may choose new targets for the copies.)"),
    ("Night's Whisper", "Sorcery", "{1}{B}", "", "You draw two cards and you lose 2 life."),
    ("Divination", "Sorcery", "{2}{U}", "", "Draw two cards."),
];
fn card(name: &str) -> Printed { *P.iter().find(|p| p.0 == name).unwrap_or_else(|| panic!("{name}")) }

struct Spot { deck: &'static str, name: &'static str, there: &'static [&'static str], hand: &'static [&'static str] }
type Pile = &'static [(&'static str, usize)];
const DECKS: &[(&str, Pile)] = &[
    ("lands", &[("Dark Depths", 2), ("Thespian's Stage", 3), ("Ancient Tomb", 3), ("Yavimaya, Cradle of Growth", 1), ("Crop Rotation", 3), ("Exploration", 3), ("Expedition Map", 2), ("Regrowth", 4), ("Sphere of Resistance", 3), ("Forest", 10)]),
    ("reanimator", &[("Reanimate", 4), ("Entomb", 3), ("Yargle, Glutton of Urborg", 5), ("Dark Ritual", 3), ("Lotus Petal", 3), ("Night's Whisper", 4), ("Swamp", 8), ("Island", 5)]),
    ("sneak", &[("Show and Tell", 4), ("Sneak Attack", 4), ("Yargle, Glutton of Urborg", 6), ("Lotus Petal", 3), ("Divination", 4), ("Ancient Tomb", 4), ("Island", 7), ("Mountain", 4)]),
    ("painter", &[("Painter's Servant", 4), ("Grindstone", 4), ("Ancient Tomb", 4), ("Lotus Petal", 3), ("Hill Giant", 6), ("Sphere of Resistance", 3), ("Mountain", 11)]),
    ("cephalid", &[("Nomads en-Kor", 4), ("Cephalid Illusionist", 4), ("Narcomoeba", 4), ("Dread Return", 2), ("Thassa's Oracle", 2), ("Lotus Petal", 3), ("Divination", 4), ("Island", 7), ("Plains", 6)]),
    ("aluren", &[("Aluren", 4), ("Acererak the Archlich", 4), ("Night's Whisper", 4), ("Regrowth", 3), ("Lotus Petal", 3), ("Forest", 9), ("Swamp", 8)]),
    ("storm", &[("Dark Ritual", 5), ("Lotus Petal", 5), ("Tendrils of Agony", 3), ("Night's Whisper", 8), ("Swamp", 12)]),
];
const SPOTS: &[Spot] = &[
    Spot { deck: "lands", name: "G1", there: &["Thespian's Stage", "Sphere of Resistance", "Yavimaya, Cradle of Growth"], hand: &["Crop Rotation", "Crop Rotation", "Regrowth", "Sphere of Resistance", "Exploration", "Regrowth"] },
    Spot { deck: "lands", name: "G2", there: &["Ancient Tomb"], hand: &["Expedition Map", "Exploration", "Crop Rotation", "Regrowth"] },
    Spot { deck: "lands", name: "Stage+Forest", there: &["Thespian's Stage", "Forest"], hand: &["Crop Rotation", "Exploration", "Forest", "Regrowth"] },
    Spot { deck: "reanimator", name: "both lands", there: &[], hand: &["Swamp", "Island", "Entomb", "Reanimate", "Yargle, Glutton of Urborg", "Night's Whisper"] },
    Spot { deck: "reanimator", name: "Island", there: &["Island"], hand: &["Swamp", "Island", "Entomb", "Reanimate", "Night's Whisper"] },
    Spot { deck: "sneak", name: "red or blue", there: &["Ancient Tomb"], hand: &["Island", "Mountain", "Show and Tell", "Sneak Attack", "Yargle, Glutton of Urborg"] },
    Spot { deck: "sneak", name: "four lands", there: &["Ancient Tomb", "Mountain", "Island"], hand: &["Island", "Mountain", "Sneak Attack", "Yargle, Glutton of Urborg", "Divination"] },
    Spot { deck: "painter", name: "both", there: &["Ancient Tomb", "Mountain"], hand: &["Painter's Servant", "Grindstone", "Mountain", "Hill Giant"] },
    Spot { deck: "painter", name: "in play", there: &["Mountain", "Mountain", "Painter's Servant"], hand: &["Grindstone", "Mountain", "Hill Giant", "Sphere of Resistance"] },
    Spot { deck: "cephalid", name: "colours", there: &["Island"], hand: &["Nomads en-Kor", "Cephalid Illusionist", "Plains", "Island", "Divination"] },
    Spot { deck: "cephalid", name: "one piece", there: &["Island", "Plains", "Nomads en-Kor"], hand: &["Divination", "Narcomoeba", "Island", "Cephalid Illusionist"] },
    Spot { deck: "aluren", name: "three lands", there: &["Forest", "Swamp", "Swamp"], hand: &["Aluren", "Acererak the Archlich", "Swamp", "Forest", "Night's Whisper"] },
    Spot { deck: "aluren", name: "two lands", there: &["Swamp", "Swamp"], hand: &["Aluren", "Acererak the Archlich", "Forest", "Lotus Petal", "Regrowth"] },
    Spot { deck: "storm", name: "two rituals", there: &["Swamp"], hand: &["Swamp", "Dark Ritual", "Dark Ritual", "Lotus Petal", "Night's Whisper", "Tendrils of Agony"] },
    Spot { deck: "storm", name: "draw", there: &["Swamp", "Swamp"], hand: &["Dark Ritual", "Night's Whisper", "Night's Whisper", "Lotus Petal", "Swamp"] },
];
const THEM: [&str; 5] = ["Flying Men", "Merfolk of the Pearl Trident", "Hill Giant", "Island", "Plains"];

fn seen(state: &GameState, request: &EngineDecisionRequest) -> Decision {
    let mut all = serde_json::to_value(state).expect("a state");
    all["calculatedStats"] = serde_json::to_value(GameEngine::calculated_permanent_stats(state)).expect("stats");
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

fn deck(cards: &Match, side: usize, pile: &[(&str, usize)]) -> Vec<Ir> {
    crate::read(&cards.decks[side]).items().iter().map(|c| {
        let name = c.get("name").py_str();
        let n = pile.iter().find(|p| p.0 == name).map_or(COPIES, |p| p.1);
        c.with("quantity", n as i64).with("section", "main")
    }).collect()
}

fn agent(deck: &[Ir], work: i64) -> TreeAgent {
    let work = Counted { readings: 200 * work, turns: 40 * work, all_in: 4 * work, positions: 20 * work, hands: 6 };
    let agent = TreeAgent::new(Rc::new(crate::Quiet), Rc::<crate::AtOnce>::default(), &Options::default(), 10.0, "known".into(), TURNS, Some(work));
    agent.face(&Map::default(), vec![], false);
    agent.use_deck(deck);
    agent
}

struct Table { mine: TreeAgent, theirs: TreeAgent, first: Option<String>, stop: bool, spent: Vec<f64>, asked: usize }
impl DecisionProvider for Table {
    fn choose(&mut self, state: &GameState, request: &EngineDecisionRequest) -> Result<usize, EngineError> {
        if request.options.len() == 1 { return Ok(0); }
        self.asked += 1;
        if self.asked > 6000 { return Err(EngineError::new("too long")); }
        let me = request.player_id == "me";
        let agent = if me { &self.mine } else { &self.theirs };
        let start = Instant::now();
        let took = agent.make_decision(&seen(state, request)).get("actionId").py_str();
        if me { self.spent.push(start.elapsed().as_secs_f64()); }
        let at = request.options.iter().position(|o| o.id == took).unwrap_or_else(|| nothing(request));
        if me && self.first.is_none() {
            self.first = Some(request.options[at].label.clone());
            if self.stop {
                println!("  REASON {}", agent.last_decision_explanation().get("reason").py_str());
                if let Some(r) = agent.decision_record() {
                    println!("  BEST {} standing {} playouts {}", r.get("best").json(false), r.get("standing").json(false), r.get("tree").get("playouts").json(false));
                }
                return Err(EngineError::new("seen"));
            }
        }
        Ok(at)
    }
}

fn var(name: &str, default: i64) -> i64 { std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default) }

#[test]
fn figures() {
    let only = std::env::var("DECK").unwrap_or_default();
    let slow = std::env::var("FOE").is_ok_and(|foe| foe == "slow");
    let (games, shard, work, first) = (var("GAMES", 0), var("SHARD", 0), var("WORK", 1), var("FIRST", 10));
    for (name, pile) in DECKS.iter().filter(|d| only.is_empty() || d.0 == only) {
        let printed: Vec<Printed> = pile.iter().map(|(n, _)| card(n)).collect();
        let cards = Match::new(&printed, &THEM.map(card));
        let mine = deck(&cards, 0, pile);
        let theirs = deck(&cards, 1, &[]);
        if shard == 0 {
            let lines = DeckLines::of_deck(&mine, MAX_LINES, SEARCH_SECONDS, &|| 0.0);
            for line in &lines.lines { println!("LINE {name} {} {:?} {:.3} needs {:?}", line.family, line.goal, line.impact, line.needs.iter().map(|n| n.ways.iter().map(|w| w.card.as_str()).collect::<Vec<_>>()).collect::<Vec<_>>()); }
        }
        for spot in SPOTS.iter().filter(|s| s.deck == *name) {
            let play = |seed: u64, stop: bool, work: i64| {
                let mut library: Vec<&str> = pile.iter().flat_map(|(n, k)| vec![*n; *k]).collect();
                for used in spot.there.iter().chain(spot.hand) { if let Some(i) = library.iter().position(|c| c == used) { library.remove(i); } }
                let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
                let mut roll = |n: usize| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x % n as u64) as usize };
                for i in (1..library.len()).rev() { library.swap(i, roll(i + 1)); }
                let mut other: Vec<&str> = THEM.iter().enumerate().flat_map(|(i, n)| vec![*n; if slow { [3, 3, 1, 16, 13] } else { [8, 8, 6, 14, 0] }[i]]).collect();
                for i in (1..other.len()).rev() { other.swap(i, roll(i + 1)); }
                let c = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
                let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
                    {"playerId": "me", "life": 18, "battlefield": c(spot.there), "hand": c(spot.hand), "library": c(&library)},
                    {"playerId": "opponent", "life": 20, "battlefield": if slow { c(&["Island", "Island"]) } else { c(&["Island", "Island", "Flying Men"]) }, "hand": c(&other[..4]), "library": c(&other[4..])}]});
                let mut engine = cards.engine(&there);
                let mut table = Table { mine: agent(&mine, work), theirs: agent(&theirs, 1), first: None, stop, spent: vec![], asked: 0 };
                let last = engine.state().turn_number + 14;
                let mut why = String::new();
                while engine.state().outcome.is_none() && engine.state().turn_number < last {
                    if let Err(e) = engine.run_next_turn_dyn(&mut table, last) { why = format!("{e:?}"); break; }
                }
                let state = engine.state();
                let won = state.outcome.as_ref().map(|o| o.winner.clone().unwrap_or_default());
                (table, won, state.turn_number, why)
            };
            if shard == 0 {
                println!("SPOT {name} / {}", spot.name);
                let start = Instant::now();
                let (table, ..) = play(1, true, first);
                println!("  FIRST {:?} in {:.2}s", table.first, start.elapsed().as_secs_f64());
            }
            for game in 0..games {
                let seed = (shard * games + game + 1) as u64;
                let (table, won, turn, why) = play(seed, false, work);
                let n = table.spent.len().max(1) as f64;
                let mut spent = table.spent.clone();
                spent.sort_by(f64::total_cmp);
                println!("GAME {name} / {} / {seed} won {won:?} turn {turn} decisions {n} mean {:.3} median {:.3} max {:.3} first {:?} {}", spot.name,
                    spent.iter().sum::<f64>() / n, spent.get(spent.len() / 2).unwrap_or(&0.0), spent.last().unwrap_or(&0.0), table.first, why.chars().take(120).collect::<String>());
            }
        }
    }
}
