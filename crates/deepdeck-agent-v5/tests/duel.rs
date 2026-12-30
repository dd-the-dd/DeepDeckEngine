//! The agent plays its turn in the Engine, and the opponent answers with everything it may: a turn that wins for sure must
//! win against each of them. What an untapped creature or a card in hand may do before blocks or after them counts.

use deepdeck_agent_v5::agent::ahead::{Ahead, Brought, Counted, Made, Want};
use deepdeck_agent_v5::agent::decision::{Decision, Table};
use deepdeck_agent_v5::agent::tree::TURNS;
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_agent_v5::deck::deck_lines::Potential;
use deepdeck_agent_v5::outside::Options;
use deepdeck_agent_v5::search::scenarios::ScenarioSearch;
use deepdeck_agent_v5::search::seat::Seat;
use deepdeck_agent_v5::search::win_share::{ATTACK, Answer, WinShare};
use deepdeck_card_compiler::{PlayableCardInput, compile_playable_card};
use deepdeck_engine_runtime::engine::{
    ActionKind, CardDefinition, DecisionProvider, EngineDecisionRequest, EngineError, GameEngine,
    GameSetup, GameState, LegalAction, PlayerDeck,
};
use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::build::turn::set_phase;
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Live, Map, Marking, Sym, ir, sym};
use deepdeck_oracle::oracle::OracleCardParseRequest;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// Name, type line, mana cost, power and toughness ("" for none), Oracle text.
type Printed = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);

const PLAINS: Printed = ("Plains", "Basic Land — Plains", "", "", "({T}: Add {W}.)");
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "({T}: Add {G}.)");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "({T}: Add {U}.)");
const HEATH: Printed = (
    "Windswept Heath",
    "Land",
    "",
    "",
    "{T}, Pay 1 life, Sacrifice this land: Search your library for a Forest or Plains card, put it onto the battlefield, then shuffle.",
);
const STIFLE: Printed = (
    "Stifle",
    "Instant",
    "{U}",
    "",
    "Counter target activated or triggered ability. (Mana abilities can't be targeted.)",
);
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const OGRE: Printed = ("Ogre", "Creature — Ogre", "{1}{R}", "2/2", "");
const GIVER: Printed = (
    "Giver of Runes",
    "Creature — Kor Cleric",
    "{W}",
    "1/2",
    "{T}: Another target creature you control gains protection from colorless or from the color of your choice until end of turn.",
);
const MOTHER: Printed = (
    "Mother of Runes",
    "Creature — Human Cleric",
    "{W}",
    "1/1",
    "{T}: Target creature you control gains protection from the color of your choice until end of turn.",
);
const SWORDS: Printed = (
    "Swords to Plowshares",
    "Instant",
    "{W}",
    "",
    "Exile target creature. Its controller gains life equal to its power.",
);
const PATH: Printed = (
    "Path to Exile",
    "Instant",
    "{W}",
    "",
    "Exile target creature. Its controller may search their library for a basic land card, put that card onto the battlefield tapped, then shuffle.",
);
const DECOY: Printed = (
    "Master Decoy",
    "Creature — Human Soldier",
    "{1}{W}",
    "1/2",
    "{W}, {T}: Tap target creature.",
);
const GROWTH: Printed = (
    "Giant Growth",
    "Instant",
    "{G}",
    "",
    "Target creature gets +3/+3 until end of turn.",
);
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "({T}: Add {B}.)");
const BOWMASTERS: Printed = (
    "Orcish Bowmasters",
    "Creature — Orc Archer",
    "{1}{B}",
    "1/1",
    "Flash\nWhen this creature enters and whenever an opponent draws a card except the first one they draw in each of their draw steps, this creature deals 1 damage to any target. Then amass Orcs 1.",
);
const BEAST: Printed = ("Beast", "Creature — Beast", "{2}{G}", "3/3", "");
const LANCER: Printed = (
    "Lancer",
    "Creature — Knight",
    "{2}{W}",
    "3/3",
    "First strike",
);
const PEGASUS: Printed = (
    "Pegasus",
    "Creature — Pegasus",
    "{1}{W}",
    "2/2",
    "{W}: This creature gains flying until end of turn.",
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

/// My turn: the agent answers for me, `path` for the opponent (its first option once `path` is over).
struct Seats<'a> {
    agent: &'a TreeAgent,
    path: &'a [usize],
    /// It is the opponent's turn: it attacks with everything.
    attacks: bool,
    /// The options of each decision the opponent had.
    open: Vec<usize>,
    said: Vec<String>,
}

impl DecisionProvider for Seats<'_> {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.player_id != "me" {
            let taken = self.path.get(self.open.len()).copied().unwrap_or(0);
            if self.attacks {
                // (it attacks with everything, and does nothing else)
                let attack = |o: &&LegalAction| o.kind == ActionKind::DeclareAttacker;
                let idle = |o: &&LegalAction| {
                    let id = o.id.to_lowercase();
                    ["pass", "finish", "done"].iter().any(|w| id.contains(w))
                };
                let options = &request.options;
                let cracks =
                    |o: &&LegalAction| o.id.starts_with("activate") && !o.id.contains("mana");
                let wanted = options.iter().find(cracks).or(options.iter().find(attack));
                let taken = wanted.or(options.iter().find(idle)).unwrap_or(&options[0]);
                if options.len() > 1 {
                    let said = format!("  them {:?}: {}", request.kind, taken.id);
                    self.said.push(said);
                }
                let at = options.iter().position(|o| o.id == taken.id);
                return Ok(at.expect("an option"));
            }
            if request.options.len() > 1 {
                self.open.push(request.options.len());
                let said = format!("  them {:?}: {}", request.kind, request.options[taken].id);
                self.said.push(said);
                return Ok(taken);
            }
            return Ok(0);
        }
        let raw = Ir::parse(&serde_json::to_string(request).expect("a request")).expect("JSON");
        let (id, state_seen) = (format!("d{}", self.said.len()), seen(state, "me"));
        let decision = Decision::new(Sym::from(id), "me".into(), raw, state_seen, None);
        let taken = self.agent.make_decision(&decision).get("actionId").py_str();
        if request.options.len() > 1 {
            let said = format!("  me {:?} {:?}: {taken}", state.step, request.kind);
            self.said.push(said);
            if let Some(record) = self.agent.decision_record() {
                let text: String = record.json(false).chars().take(1500).collect();
                self.said.push(format!("     {text}"));
            }
        }
        let found = request.options.iter().position(|o| o.id == taken);
        Ok(found.unwrap_or_else(|| panic!("{taken} is not offered")))
    }
    fn requests_explicit_priority_pass(&self, _: &str) -> bool {
        true
    }
}

struct Turn {
    name: &'static str,
    active: &'static str,
    life: i32,
    mine: Vec<Printed>,
    hand: Vec<Printed>,
    theirs: Vec<Printed>,
    /// The cards of the opponent's hand.
    held: Vec<Printed>,
}

impl Turn {
    /// The opponent's answers that my turn does not win against, each with what was played.
    fn lost(&self) -> Vec<String> {
        self.failed(&|state| state.players[1].life <= 0 && state.players[0].life > 0)
    }

    /// The same, for the ends that are not `good`.
    fn failed(&self, good: &dyn Fn(&GameState) -> bool) -> Vec<String> {
        const LIBRARY: usize = 12;
        let deck = |cards: Vec<Printed>, land: Printed| -> Vec<CardDefinition> {
            cards
                .into_iter()
                .chain(vec![land; LIBRARY])
                .map(compiled)
                .collect()
        };
        let mine = deck([&self.mine[..], &self.hand[..]].concat(), PLAINS);
        let theirs = deck([&self.theirs[..], &self.held[..]].concat(), FOREST);
        let list = |cards: &[CardDefinition]| -> Vec<Ir> {
            let text = serde_json::to_string(cards).expect("definitions");
            let cards = Ir::parse(&text).expect("JSON").items().to_vec();
            let one = |c: &Ir| c.with("quantity", 1_i64).with("section", "main");
            cards.iter().map(one).collect()
        };
        let cards = |names: &[Printed]| -> Vec<Value> {
            names.iter().map(|c| json!({"definitionId": c.0})).collect()
        };
        let library = |land: Printed| cards(&vec![land; LIBRARY]);
        let position = json!({"turnNumber": 5, "activePlayerId": self.active, "step": "precombatMain", "players": [
            {"playerId": "me", "life": 20, "battlefield": cards(&self.mine), "hand": cards(&self.hand), "library": library(PLAINS)},
            {"playerId": "opponent", "life": self.life, "battlefield": cards(&self.theirs), "hand": cards(&self.held), "library": library(FOREST)}]});
        let position = serde_json::from_value(position).expect("a position");
        let mut path: Vec<usize> = vec![];
        let mut out = vec![];
        loop {
            let player = |id: &str, cards: &[CardDefinition]| PlayerDeck {
                id: id.into(),
                name: id.into(),
                starting_life: 20,
                cards: cards.to_vec(),
            };
            let setup = GameSetup {
                players: vec![player("me", &mine), player("opponent", &theirs)],
                opening_hand_size: 0,
                starting_player: usize::from(self.active != "me"),
            };
            let mut engine = GameEngine::new(setup, 1).expect("a setup");
            engine
                .configure_game_position(&position)
                .expect("a legal position");
            let table = Rc::new(Quiet::default());
            let work = Counted {
                readings: 400,
                turns: 80,
                all_in: 4,
                positions: 20,
                hands: 6,
            };
            let agent = TreeAgent::new(
                table.clone(),
                Rc::new(AtOnce::default()),
                &Options::default(),
                10.0,
                "known".into(),
                TURNS,
                Some(work),
            );
            let known = [("me", &mine), ("opponent", &theirs)];
            let known: Map<Sym, Vec<Ir>> = known
                .into_iter()
                .map(|(id, cards)| (Sym::from(id), list(cards)))
                .collect();
            agent.face(&known, vec![], false);
            agent.use_deck(&list(&mine));
            let mut seats = Seats {
                agent: &agent,
                path: &path,
                attacks: self.active != "me",
                open: vec![],
                said: vec![],
            };
            let ended = engine.run_next_turn_dyn(&mut seats, 5);
            let won = good(engine.state());
            let Seats { open, mut said, .. } = seats;
            said.extend(table.0.borrow().iter().map(|a| format!("  v2 {a}")));
            println!(
                "DUEL|{}|{path:?}|{open:?}|won {won}|{:?}",
                self.name,
                ended.err()
            );
            if !won {
                out.push(format!("{} {path:?}\n{}", self.name, said.join("\n")));
            }
            // the opponent's next answers: the last decision with an option left takes it
            let mut next: Vec<usize> = (0..open.len())
                .map(|i| path.get(i).copied().unwrap_or(0))
                .collect();
            while let Some(last) = next.pop() {
                if last + 1 < open[next.len()] {
                    next.push(last + 1);
                    break;
                }
            }
            if next.is_empty() {
                return out;
            }
            path = next;
        }
    }
}

fn won(turns: Vec<Turn>) {
    let play = move || turns.iter().flat_map(Turn::lost).collect::<Vec<_>>();
    let thread = std::thread::Builder::new().stack_size(256 << 20);
    let lost = thread.spawn(play).expect("a thread").join();
    let lost = lost.expect("the turns are played");
    assert!(lost.is_empty(), "\n{}", lost.join("\n"));
}

fn turn(
    name: &'static str,
    life: i32,
    mine: &[Printed],
    hand: &[Printed],
    theirs: &[Printed],
) -> Turn {
    let [mine, hand, theirs] = [mine, hand, theirs].map(<[Printed]>::to_vec);
    Turn {
        name,
        active: "me",
        life,
        mine,
        hand,
        theirs,
        held: vec![],
    }
}

#[test]
fn protection_is_given_before_blocks() {
    won(vec![
        turn("giver", 2, &[BEAR, GIVER], &[], &[OGRE]),
        turn("mother", 2, &[BEAR, MOTHER], &[], &[OGRE]),
    ]);
}

#[test]
fn the_only_blocker_is_removed() {
    won(vec![
        turn("swords", 2, &[BEAR, BEAR, PLAINS], &[SWORDS], &[OGRE]),
        turn("path", 2, &[BEAR, PLAINS], &[PATH], &[OGRE]),
    ]);
}

#[test]
fn the_only_blocker_is_tapped() {
    won(vec![turn(
        "tapper",
        2,
        &[BEAR, DECOY, PLAINS],
        &[],
        &[OGRE],
    )]);
}

#[test]
fn an_attacker_gains_evasion() {
    won(vec![turn("evasion", 2, &[PEGASUS, PLAINS], &[], &[OGRE])]);
}

#[test]
fn the_unblocked_attacker_is_pumped() {
    let two = [BEAR, BEAR, FOREST];
    won(vec![turn("pump", 5, &two, &[GROWTH], &[OGRE])]);
}

#[test]
fn everything_attacks_when_that_wins() {
    won(vec![
        turn("all", 3, &[BEAR, GIVER], &[], &[]),
        turn("all but one blocked", 1, &[BEAR, GIVER], &[], &[OGRE]),
    ]);
}

/// The opponent's turn: it attacks with everything, and I hold Orcish Bowmasters and two lands.
fn attacked(name: &'static str, theirs: &[Printed]) -> Turn {
    Turn {
        active: "opponent",
        ..turn(name, 20, &[SWAMP, SWAMP], &[BOWMASTERS], theirs)
    }
}

fn there(state: &GameState, player: usize, name: &str) -> bool {
    let mut cards = state.players[player].battlefield.iter();
    cards.any(|c| c.definition.name == name)
}

/// 1 damage as it enters, then it and its Orc Army both block: the attacker of toughness 3 dies.
#[test]
fn bowmasters_waits_for_the_attack_and_blocks() {
    let thread = std::thread::Builder::new().stack_size(256 << 20);
    let play = || {
        let dies = |state: &GameState| !there(state, 1, "Beast");
        let mut out = attacked("bowmasters", &[BEAST]).failed(&dies);
        // its first strike kills one blocker first, and it lives: they do not both block it
        let lives = |state: &GameState| {
            there(state, 0, "Orcish Bowmasters") || !state.players[0].hand.is_empty()
        };
        out.extend(attacked("first strike", &[LANCER]).failed(&lives));
        out
    };
    let lost = thread
        .spawn(play)
        .expect("a thread")
        .join()
        .expect("played");
    assert!(lost.is_empty(), "\n{}", lost.join("\n"));
}

/// The opponent's main phase, a 3/3 of its own on the battlefield, and I hold Orcish Bowmasters with its mana: what casting it
/// now is worth, and what holding it is, by what the opponent knows of my hand (printed).
#[test]
fn what_a_card_unseen_is_worth() {
    let mine = [SWAMP, SWAMP, BOWMASTERS].map(compiled);
    let theirs = [BEAST, FOREST].map(compiled);
    let list = |cards: &[CardDefinition]| {
        let text = serde_json::to_string(cards).expect("definitions");
        Ir::parse(&text).expect("JSON").items().to_vec()
    };
    let (mine, theirs) = (list(&mine), list(&theirs));
    let net = build_petri_net(&mine, &theirs, false, 0, None, &Breath::default());
    let net = Rc::new(Live::new(Arc::new(net)));
    for step in ["main1", "declareAttackers"] {
        let mut at = Marking::new();
        for p in &net.players {
            let places = [
                ("Alive", 1.0),
                ("startLife", 20.0),
                ("libSize", 12.0),
                ("lib", 12.0),
                ("handLimit", 7.0),
            ];
            for (place, n) in places {
                at.set(sym!("{place}:{p}"), n);
            }
            if net.has(sym!("startTotal:{p}")) {
                at.set(sym!("startTotal:{p}"), 20.0);
            }
        }
        at.set(sym!("lib:me:Swamp"), 12.0);
        at.set(sym!("lib:opponent:Forest"), 12.0);
        for (place, n) in [
            ("bf:me:Swamp", 2.0),
            ("lands:me", 2.0),
            ("perms:me", 2.0),
            ("hand:me", 1.0),
            ("hand:me:Orcish Bowmasters", 1.0),
            ("bf:opponent:Beast", 1.0),
            ("creatures:opponent", 1.0),
            ("perms:opponent", 1.0),
            ("attacks:opponent", 1.0),
        ] {
            at.set(Sym::new(place), n);
        }
        set_phase(&mut at, &net.players, "opponent".into(), step.into());
        let at = net.settle(&at);
        let seat = |side: &str| Rc::new(Seat::new(net.clone(), side.into(), None, None, None));
        for whole in [false, true] {
            let worth = |net: &Rc<Live>| {
                Rc::new(Potential::new(
                    net.clone(),
                    None,
                    "me".into(),
                    0.5,
                    true,
                    true,
                    true,
                ))
            };
            let e = Rc::new(WinShare::new(
                seat("me"),
                whole.then(|| worth(&net)),
                Rc::new(|| 0.0),
            ));
            e.divides.set(true);
            let head = format!(
                "SURPRISE|{step}|{}",
                if whole { "whole" } else { "damage only" }
            );
            let says = |what: &str, marking: &Marking, script: &[Answer]| {
                let r = e.read(marking, Some(&at), script, false);
                let line: Vec<String> = r.line().iter().map(|l| format!("{l:?}")).collect();
                println!("{head}|{what}|{:.4}|{line:?}", r.value);
            };
            let ends = |what: &str, marking: &Marking| {
                let (end, start) = e.stable(marking, &at);
                let kept = |(p, n): &(Sym, f64)| {
                    let p = p.as_str();
                    *n > 0.0
                        && ["bf:", "tapped:", "new:", "hand:", "gy:", "lifeLost:"]
                            .iter()
                            .any(|z| p.starts_with(z))
                };
                let there: Vec<String> = end
                    .iter()
                    .filter(kept)
                    .map(|(p, n)| format!("{p}={n}"))
                    .collect();
                let p = worth(&net);
                println!(
                    "{head}|END {what}|now {:.4}|mine {:.4} theirs {:.4}|{there:?}|{:?}|{:?}",
                    e.signed(&start, &end, "me".into()),
                    e.side_share(&start, &end, "me".into()),
                    e.side_share(&start, &end, "opponent".into()),
                    p.worths(&end, &start, "me".into()),
                    p.worths(&end, &start, "opponent".into()),
                );
            };
            says("I do nothing", &at, &[]);
            let lines = ScenarioSearch::new(e.clone(), 2, 64, 32, 6, true);
            let answers: Vec<Answer> = lines
                .answers("me".into(), &at, None, &[ATTACK])
                .iter()
                .flat_map(|g| g.answers.to_vec())
                .collect();
            for answer in &answers {
                says("held, it knows", &at, std::slice::from_ref(answer));
                for (steps, child) in e.ways(answer, &at) {
                    let how = e.label(&steps);
                    says(&format!("now {how}"), &child, &[]);
                    ends(&format!("now {how}"), &child);
                }
                if step != "declareAttackers" {
                    continue;
                }
                let (_, all) = seat("opponent").all_out_attack(&at).expect("an attack");
                says("held, it attacks", &all, std::slice::from_ref(answer));
                for (steps, child) in e.ways(answer, &all) {
                    let how = e.label(&steps);
                    says(&format!("held, it attacks, {how}"), &child, &[]);
                    let mut child = child;
                    while child.at(sym!("phase:opponent:declareBlockers")) < 1.0 {
                        let Some(next) = e.advanced(&child) else {
                            break;
                        };
                        child = next.1.clone();
                    }
                    let child = e.blockers_ready("me".into(), &child);
                    let them = seat("opponent");
                    let mut sets = vec![(vec![], child.clone())];
                    sets.extend(
                        them.every_block_set(&child, &them.blocks, Some(64))
                            .expect("few"),
                    );
                    for (block, m) in sets {
                        let (end, start) = e.fight("opponent".into(), &m, &at);
                        let after = e.after("opponent".into(), &end, &start, 2, &[]);
                        let block = e.label(&block);
                        println!("{head}|BLOCK {how} / {block}|{:.4}", -after.0);
                        ends(&format!("{how} / {block}"), &end);
                    }
                }
            }
        }
    }
}

/// My main phase, two lands and Orcish Bowmasters: the agent's choice (printed).
#[test]
fn bowmasters_now_or_later() {
    let thread = std::thread::Builder::new().stack_size(256 << 20);
    let play = || {
        let hold = turn("hold", 20, &[SWAMP, SWAMP], &[BOWMASTERS], &[BEAST]);
        hold.failed(&|_| false)
    };
    let said = thread
        .spawn(play)
        .expect("a thread")
        .join()
        .expect("played");
    println!("HOLD|{}", said.join("\n"));
}

/// The opponent cracks a fetch land, and I hold Stifle with an Island (printed).
#[test]
fn stifle_on_a_fetch_land() {
    let thread = std::thread::Builder::new().stack_size(256 << 20);
    let play = || {
        let lands = [HEATH, FOREST, FOREST, FOREST, FOREST, FOREST];
        [("only land", 1), ("second land", 2), ("sixth land", 6)].map(|(name, n)| {
            let turn = Turn {
                active: "opponent",
                held: vec![BEAR, BEAR, BEAST],
                ..turn(name, 20, &[ISLAND], &[STIFLE], &lands[..n])
            };
            turn.failed(&|_| false)
        })
    };
    let said = thread
        .spawn(play)
        .expect("a thread")
        .join()
        .expect("played");
    said.iter()
        .flatten()
        .for_each(|said| println!("STIFLE|{said}"));
}
