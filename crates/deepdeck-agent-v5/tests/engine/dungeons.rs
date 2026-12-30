//! Dungeons, the initiative and Carpet of Flowers: the same moves made in the Engine and in the net, and both positions
//! compared each time the player may act again with nothing on the stack.

use crate::{Match, Printed, answer, at, nothing, read};
use deepdeck_agent_v5::search::repeats::{Effort, repeated_win};
use deepdeck_card_compiler::builtin_dungeon_definitions;
use deepdeck_engine_runtime::engine::{DecisionKind, EngineDecisionRequest, GameState};
use deepdeck_net::build::dungeons::dungeons;
use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::build::turn::set_phase;
use deepdeck_net::zones::{engine_step, phase_place};
use deepdeck_net::{Ir, Live, Marking, Transition, ir, sym};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const ALUREN: Printed = (
    "Aluren",
    "Enchantment",
    "{2}{G}{G}",
    "",
    "Any player may cast creature spells with mana value 3 or less without paying their mana costs and as though they had flash.",
);
const ACERERAK: Printed = (
    "Acererak the Archlich",
    "Legendary Creature — Zombie Wizard",
    "{2}{B}",
    "5/5",
    "When Acererak enters, if you haven't completed Tomb of Annihilation, return Acererak to its owner's hand and venture into the dungeon.\nWhenever Acererak attacks, for each opponent, you create a 2/2 black Zombie creature token unless that player sacrifices a creature.",
);
const CARPET: Printed = (
    "Carpet of Flowers",
    "Enchantment",
    "{G}",
    "",
    "At the beginning of each of your main phases, if you haven't added mana with this ability this turn, you may add X mana of any one color, where X is the number of Islands target opponent controls.",
);
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");

const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");
/// What keeps me asked: without a choice to make, the Engine passes for me.
const ORB: Printed = (
    "Zuran Orb",
    "Artifact",
    "{0}",
    "",
    "Sacrifice a land: You gain 2 life.",
);
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");

/// The net's own copy of the dungeons is the Engine's.
#[test]
fn the_dungeons_are_the_engines() {
    let theirs = read(builtin_dungeon_definitions().expect("the dungeons"));
    assert_eq!(theirs.items(), dungeons());
}

/// What the two positions are compared by.
const COMPARED: [&str; 20] = [
    "hand",
    "lib",
    "gy",
    "exile",
    "bf",
    "tapped",
    "new",
    "perms",
    "creatures",
    "artifacts",
    "lands",
    "room",
    "dungeon",
    "completed",
    "completedDungeons",
    "initiative",
    "mana",
    "playable",
    "playableNext",
    "playableKept",
];
type Board = BTreeMap<String, f64>;

fn board(m: &Marking) -> Board {
    let mut out: Board = m
        .iter()
        .filter(|(p, v)| *v != 0.0 && COMPARED.contains(&p.split(':').next().unwrap_or_default()))
        .map(|(p, v)| (p.to_string(), v))
        .collect();
    for q in ["me", "opponent"] {
        let life =
            m.at(sym!("startLife:{q}")) + m.at(sym!("lifeGained:{q}")) - m.at(sym!("lifeLost:{q}"));
        out.insert(format!("life:{q}"), life);
    }
    out
}

/// Both positions, as I see them, whoever acts.
fn seen(net: &Live, state: &GameState) -> Marking {
    marking_from_decision(
        net.net(),
        &ir!({"playerId": "me", "observation": read(state)}),
        None,
    )
}

/// What is done and chosen in a game: the same in the Engine and in the net.
#[derive(Clone, Default)]
struct Plan<'a> {
    /// Who acts.
    seat: &'a str,
    /// Each action of theirs: a piece of its label in the Engine, and the net's move.
    acts: &'a [(&'a str, &'a str)],
    /// The dungeons and rooms chosen, in order, where there is a choice.
    rooms: &'a [&'a str],
    /// The Engine's other questions: a piece of the prompt, a piece of the option taken (else the first one).
    says: &'a [(&'a str, &'a str)],
    /// Pieces of the names of the net's moves that answer the same (else the first one).
    ways: &'a [&'a str],
}

fn resolved(
    net: &Live,
    m: Marking,
    plan: &Plan,
    rooms: &mut usize,
    trace: &mut Vec<String>,
) -> Marking {
    let mut m = net.settle(&m);
    for _ in 0..200 {
        let ways: Vec<_> = net
            .enabled_transitions(&m)
            .into_iter()
            .filter(|t| {
                ![
                    "cast", "land", "activate", "mana", "attack", "block", "pass",
                ]
                .iter()
                .any(|kind| t.is(kind))
            })
            .collect();
        let named = |t: &Transition, word: &str| {
            t.told("room").text() == word || t.told("dungeon").text() == word
        };
        let chosen = if ways.iter().any(|t| t.told("room").truthy()) {
            let word = plan.rooms.get(*rooms).copied().unwrap_or("no room left");
            *rooms += 1;
            ways.iter().find(|t| named(t, word))
        } else {
            ways.iter()
                .find(|t| plan.ways.iter().any(|w| t.id.contains(w)))
                .or(ways.first())
        };
        let Some(t) = chosen else {
            assert!(ways.is_empty(), "no such room: {ways:?}");
            return m;
        };
        trace.push(format!(
            "net {} of {}",
            t.id,
            ways.iter()
                .map(|t| t.id.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
        m = net.settle(&net.fire(&m, t));
    }
    panic!("it never ends: {trace:#?}");
}

/// Plays the plan both ways; the positions the Engine shows between the actions.
fn judged(cards: &Match, position: &Value, plan: &Plan) -> Vec<Board> {
    let net = cards.net();
    let (mut boards, mut mine): (Vec<Board>, Option<Marking>) = (vec![], None);
    let (mut asked_rooms, mut net_rooms) = (0, 0);
    let mut trace: Vec<String> = vec![];
    let mut heard = 0;
    cards.play(position, |state, request: &EngineDecisionRequest| {
        let told = read(&state.events);
        for event in told.items().iter().skip(heard) {
            trace.push(format!(
                "event {} {}",
                event.kind(),
                event.get("detail").py_str()
            ));
        }
        heard = told.items().len();
        let labels: Vec<&str> = request.options.iter().map(|o| o.label.as_str()).collect();
        let find = |word: &str| labels.iter().position(|label| label.contains(word));
        if request.kind != DecisionKind::Priority {
            let prompt = request
                .choice
                .as_ref()
                .map_or(String::new(), |c| serde_json::to_string(c).unwrap());
            trace.push(format!(
                "Engine asks {} {prompt} of {labels:?}",
                request.player_id
            ));
            if let Some(at) = plan.rooms.get(asked_rooms).and_then(|room| find(room)) {
                asked_rooms += 1;
                return Some(at);
            }
            return Some(
                plan.says
                    .iter()
                    .find(|(word, _)| prompt.contains(word))
                    .and_then(|(_, option)| find(option))
                    .unwrap_or_else(|| nothing(request)),
            );
        }
        if request.player_id != plan.seat || !state.stack.is_empty() {
            return Some(nothing(request));
        }
        let shown = board(&seen(&net, state));
        if let Some(m) = &mine {
            assert_eq!(
                board(m),
                shown,
                "after {} actions: {trace:#?}",
                boards.len()
            );
        }
        let m = mine.take().unwrap_or_else(|| seen(&net, state));
        let done = boards.len();
        boards.push(shown);
        let (label, id) = plan.acts.get(done)?;
        trace.push(format!("{label}, of {labels:?}"));
        let t = net.transitions.need((*id).into());
        assert!(net.enabled(&m, &t), "{id}: {trace:#?}\n{t:?}");
        mine = Some(resolved(
            &net,
            net.fire(&m, &t),
            plan,
            &mut net_rooms,
            &mut trace,
        ));
        Some(find(label).unwrap_or_else(|| panic!("no {label} in {labels:?}: {trace:#?}")))
    });
    assert_eq!(boards.len(), plan.acts.len() + 1, "{trace:#?}");
    boards
}

fn position(active: &str, mine: [&[Value]; 2], theirs: [&[Value]; 2]) -> Value {
    json!({
        "turnNumber": 5, "activePlayerId": active, "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": mine[0], "battlefield": mine[1], "library": vec![at("Swamp", json!({})); 12]},
            {"playerId": "opponent", "life": 20, "hand": theirs[0], "battlefield": theirs[1], "library": vec![at("Swamp", json!({})); 12]},
        ],
    })
}

const AGAIN: (&str, &str) = ("Acererak", "cast:me:Acererak the Archlich@free:Aluren");

fn aluren() -> (Match, Value) {
    (
        Match::new(&[ALUREN, ACERERAK, SWAMP], &[ISLAND, SWAMP]),
        position(
            "me",
            [
                &[at("Acererak the Archlich", json!({}))],
                &[at("Aluren", json!({}))],
            ],
            [&[], &[]],
        ),
    )
}

#[test]
fn acererak_goes_through_lost_mine_and_starts_another() {
    let (cards, there) = aluren();
    let boards = judged(
        &cards,
        &there,
        &Plan {
            seat: "me",
            acts: &[AGAIN; 9],
            rooms: &[
                "Lost Mine of Phandelver",
                "Mine Tunnels",
                "Dark Pool",
                "Lost Mine of Phandelver",
                "Goblin Lair",
                "Dark Pool",
                "Dungeon of the Mad Mage",
            ],
            ..Plan::default()
        },
    );
    let last = boards.last().unwrap();
    assert_eq!(last["completedDungeons:me"], 2.0);
    assert_eq!(last["life:opponent"], 18.0);
    assert_eq!(last["life:me"], 23.0);
    assert_eq!(last["hand:me:Acererak the Archlich"], 1.0);
}

#[test]
fn acererak_stays_once_the_tomb_is_completed() {
    let cards = Match::new(&[ALUREN, ACERERAK, SWAMP, ORB], &[ISLAND, SWAMP]);
    let (_, mut there) = aluren();
    let mine = &mut there["players"][0]["battlefield"];
    *mine = json!([
        at("Aluren", json!({})),
        at("Zuran Orb", json!({})),
        at("Swamp", json!({}))
    ]);
    let boards = judged(
        &cards,
        &there,
        &Plan {
            seat: "me",
            acts: &[AGAIN; 5],
            rooms: &["Tomb of Annihilation", "Veils of Fear"],
            says: &[],
            ways: &["unpaid"],
        },
    );
    let last = boards.last().unwrap();
    assert_eq!(last["completed:me:Tomb of Annihilation"], 1.0);
    assert_eq!(last["new:me:Acererak the Archlich"], 1.0);
    assert_eq!(last["new:me:The Atropal"], 1.0);
}

#[test]
fn the_oubliette_takes_one_of_each() {
    let cards = Match::new(&[ALUREN, ACERERAK, SWAMP, ORB, GIANT], &[ISLAND, SWAMP]);
    let mine = ["Aluren", "Zuran Orb", "Swamp", "Hill Giant"].map(|name| at(name, json!({})));
    let hand = ["Acererak the Archlich", "Swamp"].map(|name| at(name, json!({})));
    let there = position("me", [&hand, &mine], [&[], &[]]);
    let boards = judged(
        &cards,
        &there,
        &Plan {
            seat: "me",
            acts: &[AGAIN; 2],
            rooms: &["Tomb of Annihilation", "Oubliette"],
            says: &[("iscard", "Swamp")],
            ways: &["discard:Swamp"],
        },
    );
    let last = boards.last().unwrap();
    assert_eq!(last["perms:me"], 1.0);
    assert_eq!(last["gy:me"], 4.0);
}

#[test]
fn runestone_caverns_exiles_two_cards_to_play() {
    let (cards, mut there) = aluren();
    there["players"][0]["library"] = json!(vec![at("Swamp", json!({})); 12]);
    let mut acts = vec![AGAIN; 5];
    acts.push(("Swamp", "play:me:Swamp@exiled"));
    let boards = judged(
        &cards,
        &there,
        &Plan {
            seat: "me",
            acts: &acts,
            rooms: &[
                "Dungeon of the Mad Mage",
                "Goblin Bazaar",
                "Runestone Caverns",
            ],
            ..Plan::default()
        },
    );
    assert_eq!(boards[5]["playableKept:me:Swamp"], 2.0);
    assert_eq!(boards[6]["playableKept:me:Swamp"], 1.0);
    assert_eq!(boards[6]["exile:me"], 1.0);
}

#[test]
fn the_other_player_has_dungeons_of_their_own() {
    let cards = Match::new(&[ALUREN, ACERERAK, SWAMP], &[ALUREN, ACERERAK, SWAMP]);
    let there = position(
        "opponent",
        [&[], &[]],
        [
            &[at("Acererak the Archlich", json!({}))],
            &[at("Aluren", json!({}))],
        ],
    );
    let boards = judged(
        &cards,
        &there,
        &Plan {
            seat: "opponent",
            acts: &[(
                "Acererak",
                "cast:opponent:Acererak the Archlich@free:Aluren",
            ); 4],
            rooms: &["Lost Mine of Phandelver", "Mine Tunnels", "Dark Pool"],
            ..Plan::default()
        },
    );
    let last = boards.last().unwrap();
    assert_eq!(last["completed:opponent:Lost Mine of Phandelver"], 1.0);
    assert_eq!(last["life:me"], 19.0);
}

/// A room's change of a creature "until your next turn": the same in the Engine as it is made; in the net, past the
/// opponent's turn, over as mine begins.
fn lasting(rooms: &[&str], way: &str, changed: &str) {
    let cards = Match::new(&[ALUREN, ACERERAK, SWAMP], &[GIANT, SWAMP]);
    let there = position(
        "me",
        [
            &[at("Acererak the Archlich", json!({}))],
            &[at("Aluren", json!({}))],
        ],
        [
            &[],
            &[at("Hill Giant", json!({})), at("Hill Giant", json!({}))],
        ],
    );
    let boards = judged(
        &cards,
        &there,
        &Plan {
            seat: "me",
            acts: &[AGAIN; 3],
            rooms,
            says: &[("arget", "Hill Giant")],
            ways: &[way],
        },
    );
    let last = boards.last().unwrap();
    assert_eq!(last.get(changed), Some(&1.0), "{last:#?}");
    let net = cards.net();
    let mut m: Marking = last.iter().map(|(p, v)| (sym!("{p}"), *v)).collect();
    for q in ["me", "opponent"] {
        m.set(sym!("Alive:{q}"), 1.0);
        m.set(sym!("startLife:{q}"), 20.0);
        m.set(sym!("handLimit:{q}"), 7.0);
    }
    set_phase(&mut m, &net.players, "me".into(), "main1".into());
    for (player, held) in [("opponent", 1.0), ("me", 0.0)] {
        for _ in 0..30 {
            let ways = net.enabled_transitions(&m);
            let pass = ways.iter().find(|t| t.is("pass")).expect("a pass");
            m = resolved(
                &net,
                net.fire(&m, pass),
                &Plan::default(),
                &mut 0,
                &mut vec![],
            );
            if m.at(phase_place(player, "main1")) > 0.0 {
                break;
            }
        }
        assert!(m.at(phase_place(player, "main1")) > 0.0);
        assert_eq!(m.at(sym!("{changed}")), held, "{player}'s turn");
    }
    assert_eq!(m.at("bf:opponent:Hill Giant".into()), 2.0);
}

#[test]
fn a_creature_is_weak_until_my_next_turn() {
    lasting(
        &["Lost Mine of Phandelver", "Mine Tunnels", "Fungi Cavern"],
        "5@Hill Giant",
        "bf:opponent:Hill Giant+pump-4+0 until me",
    );
}

#[test]
fn a_creature_cannot_attack_until_my_next_turn() {
    lasting(
        &["Dungeon of the Mad Mage", "Twisted Caverns"],
        "3@Hill Giant",
        "bf:opponent:Hill Giant+cantAttack until me",
    );
}

/// My two main phases with a Carpet, from the draw step: the position in each, and how often the ability triggered.
fn carpets(mine: Value, islands: usize) -> ([(Board, Board); 2], usize) {
    let cards = Match::new(&[CARPET, FOREST, ORB], &[ISLAND, SWAMP]);
    let net = cards.net();
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "draw",
        "players": [
            {"playerId": "me", "life": 20, "battlefield": mine, "library": vec![at("Forest", json!({})); 12]},
            {"playerId": "opponent", "life": 20, "battlefield": vec![at("Island", json!({})); islands],
             "library": vec![at("Swamp", json!({})); 12]},
        ],
    });
    let mut stacked: Vec<String> = vec![];
    let mut boards: Vec<(Board, Board)> = vec![];
    let mut m: Option<Marking> = None;
    cards.play(&there, |state, request| {
        println!(
            "{:?} {} {:?}, {} on the stack: {:?}",
            state.step,
            request.player_id,
            request.kind,
            state.stack.len(),
            request.options.iter().map(|o| &o.label).collect::<Vec<_>>()
        );
        if request.kind != DecisionKind::Priority {
            let green = request
                .options
                .iter()
                .position(|o| o.label.contains("Perform") || o.label.contains("{G}"));
            return Some(green.unwrap_or_else(|| nothing(request)));
        }
        for held in &state.stack {
            let id = read(held).get("id").py_str();
            if !stacked.contains(&id) {
                stacked.push(id);
            }
        }
        if request.player_id != "me" || !state.stack.is_empty() {
            return Some(nothing(request));
        }
        let step = engine_step(read(&state.step).text()).expect("a step");
        let Some(before) = m.take() else {
            m = Some(seen(&net, state));
            return Some(nothing(request));
        };
        if !step.starts_with("main") {
            m = Some(before);
            return Some(nothing(request));
        }
        let mut after = before;
        for _ in 0..12 {
            if after.at(phase_place("me", step)) > 0.0 {
                break;
            }
            let pass = net
                .enabled_transitions(&after)
                .into_iter()
                .find(|t| t.is("pass"))
                .expect("a pass");
            let plan = Plan {
                ways: &[":G"],
                ..Plan::default()
            };
            after = resolved(&net, net.fire(&after, &pass), &plan, &mut 0, &mut vec![]);
        }
        let engine = seen(&net, state);
        for place in ["fired:me:Carpet of Flowers:0"] {
            assert_eq!(
                engine.at(sym!("{place}")),
                after.at(sym!("{place}")),
                "{step}"
            );
        }
        boards.push((board(&engine), board(&after)));
        m = Some(after);
        (boards.len() < 2).then(|| nothing(request))
    });
    (boards.try_into().expect("two main phases"), stacked.len())
}

/// The mana of `carpets`, the same in the net as in the Engine.
fn carpet_mana(copies: usize, islands: usize) -> ([f64; 2], usize) {
    let mut mine = vec![at("Carpet of Flowers", json!({})); copies];
    mine.extend([at("Zuran Orb", json!({})), at("Forest", json!({}))]);
    let mine = json!(mine);
    let (boards, triggered) = carpets(mine, islands);
    let mana = boards.map(|(engine, net)| {
        assert_eq!(engine, net);
        engine.get("mana:me:G").copied().unwrap_or(0.0)
    });
    (mana, triggered)
}

#[test]
fn a_carpet_gives_three_mana_once_a_turn() {
    assert_eq!(carpet_mana(1, 3), ([3.0, 0.0], 1));
}

#[test]
fn a_carpet_that_gave_nothing_triggers_again() {
    assert_eq!(carpet_mana(1, 0), ([0.0, 0.0], 2));
}

#[test]
fn each_carpet_gives_its_own() {
    assert_eq!(carpet_mana(2, 3), ([6.0, 0.0], 2));
}

/// The agent plays from Aluren in play and Acererak in hand; the rooms that lead to the drain are chosen for it.
/// `seconds`: on a real clock; None: a counted budget.
fn drained(life: i32, seconds: Option<f64>) {
    let cards = Match::new(&[ALUREN, ACERERAK, SWAMP], &[ISLAND, SWAMP]);
    let (_, mut there) = aluren();
    there["players"][1]["life"] = json!(life);
    // (enough cards for the draws of every dungeon)
    let library = ["Swamp", "Aluren"].map(|name| vec![at(name, json!({})); 16]);
    there["players"][0]["library"] = json!(library.concat());
    let agent = seconds.map_or_else(|| cards.agent(), |s| cards.timed_agent(s));
    let mut casts = 0_i32;
    let mut left = life;
    cards.play(&there, |state, request| {
        left = state.players[1].life;
        println!(
            "{} {left}: {:?}",
            request.player_id,
            request.options.iter().map(|o| &o.label).collect::<Vec<_>>()
        );
        if request.player_id != "me" {
            return Some(nothing(request));
        }
        let rooms = ["Lost Mine of Phandelver", "Mine Tunnels", "Dark Pool"];
        let room = request
            .options
            .iter()
            .position(|o| rooms.iter().any(|room| o.label.contains(room)));
        if request.kind != DecisionKind::Priority || !state.stack.is_empty() {
            return Some(room.unwrap_or_else(|| nothing(request)));
        }
        let taken = answer(&agent, state, request);
        let label = &request.options[taken].label;
        // (a land drawn on the way may be played: it takes nothing from the loop)
        let cast = label.contains("Acererak");
        assert!(
            cast || label.starts_with("Play "),
            "{label} after {casts} casts, {left} life"
        );
        casts += i32::from(cast);
        Some(taken)
    });
    assert_eq!((casts, left), (4 * life - 1, 1));
}

#[test]
fn the_agent_drains_the_last_point() {
    drained(1, None);
}

/// Through whole dungeons, whose rooms the replayed line names.
#[test]
fn the_agent_repeats_the_dungeon_until_it_wins() {
    drained(3, None);
}

/// A land drawn on the way, once played, does not end the repetition.
#[test]
fn the_agent_repeats_in_two_seconds_from_three() {
    drained(3, Some(2.0));
}

#[test]
fn the_agent_repeats_in_two_seconds_from_twenty() {
    drained(20, Some(2.0));
}

/// The same phases in the net alone: the green mana of each, and whether a trigger waited in the second.
fn carpet_in_the_net(copies: u32, islands: u32) -> ([f64; 2], bool) {
    let cards = Match::new(&[CARPET, FOREST], &[ISLAND, SWAMP]);
    let net = cards.net();
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": [at("Forest", json!({}))],
             "battlefield": vec![at("Carpet of Flowers", json!({})); copies as usize],
             "library": vec![at("Forest", json!({})); 12]},
            {"playerId": "opponent", "life": 20, "battlefield": vec![at("Island", json!({})); islands as usize],
             "library": vec![at("Swamp", json!({})); 12]},
        ],
    });
    let mut m = Marking::default();
    cards.play(&there, |state, _| {
        m = seen(&net, state);
        None
    });
    set_phase(&mut m, &net.players, "me".into(), "draw".into());
    let plan = Plan {
        ways: &[":G"],
        ..Plan::default()
    };
    let mut waited = false;
    let mana = ["main1", "main2"].map(|step| {
        for _ in 0..12 {
            let ways = net.enabled_transitions(&m);
            let pass = ways.iter().find(|t| t.is("pass")).expect("a pass");
            m = net.fire(&m, pass);
            waited = m.at("trig:me:Carpet of Flowers:0".into()) > 0.0;
            m = resolved(&net, m.clone(), &plan, &mut 0, &mut vec![]);
            if m.at(phase_place("me", step)) > 0.0 {
                return m.at("mana:me:G".into());
            }
        }
        panic!("no {step}")
    });
    (mana, waited)
}

#[test]
fn a_carpet_adds_mana_in_one_main_phase() {
    assert_eq!(carpet_in_the_net(1, 3), ([3.0, 0.0], false));
    assert_eq!(carpet_in_the_net(2, 3), ([6.0, 0.0], false));
}

#[test]
fn a_carpet_that_added_none_may_again() {
    assert_eq!(carpet_in_the_net(1, 0), ([0.0, 0.0], true));
}

/// The line of the net that repeats Acererak until the opponent has lost, played in the Engine to its end.
fn repeated(life: i32, casts: usize) {
    let cards = Match::new(&[ALUREN, ACERERAK, SWAMP, GIANT], &[ISLAND, SWAMP]);
    let net = cards.net();
    let (_, mut there) = aluren();
    // (a card drawn for each dungeon)
    let mut library = vec![at("Swamp", json!({})); 18];
    library.extend(vec![at("Hill Giant", json!({})); 18]);
    there["players"][0]["library"] = json!(library);
    there["players"][1]["life"] = json!(life);
    let mut m = Marking::default();
    cards.play(&there, |state, _| {
        m = seen(&net, state);
        None
    });
    let began = std::time::Instant::now();
    let found = repeated_win(&net, &m, "me".into(), Effort::default(), &|| true)
        .expect("a round trip that wins");
    println!(
        "{} casts by {} in {:?}",
        found.line.len(),
        found.trip,
        began.elapsed()
    );
    assert_eq!(found.line.len(), casts);
    let mut rooms = found
        .line
        .iter()
        .flatten()
        .map(|id| net.transitions.need(*id))
        .filter(|t| t.told("choice").truthy())
        .map(|t| t.told("room").text().to_string());
    let (mut played, mut left) = (0, life);
    let mut asked: Vec<String> = vec![];
    cards.play(&there, |state, request| {
        left = state.players[1].life;
        if request.player_id != "me" {
            return Some(nothing(request));
        }
        let find = |word: &str| request.options.iter().position(|o| o.label.contains(word));
        if request.kind != DecisionKind::Priority {
            let prompt = read(&request.choice).get("prompt").text().to_string();
            asked.push(format!("{prompt} {left}"));
            if prompt.contains("a Dungeon to enter") {
                let first = rooms.next().expect("a room");
                let dungeon = dungeons()
                    .iter()
                    .find(|d| {
                        d.get("rules")
                            .walk()
                            .iter()
                            .any(|r| r.get("room").text() == first)
                    })
                    .expect("its dungeon");
                return find(dungeon.get("name").text());
            }
            if prompt.contains("next Dungeon room") {
                return find(&rooms.next().expect("a room"));
            }
            return Some(nothing(request));
        }
        if !state.stack.is_empty() {
            return Some(nothing(request));
        }
        played += 1;
        find("Acererak")
    });
    assert_eq!((played, left), (casts, 1), "{asked:#?}");
}

#[test]
fn the_loop_wins_from_two() {
    repeated(2, 2); // (the first two rooms of the Tomb of Annihilation)
}

#[test]
fn the_loop_wins_from_twenty() {
    repeated(20, 79);
}

#[test]
fn the_loop_goes_on_from_a_room_to_choose() {
    let (cards, mut there) = aluren();
    // (a library of twelve: each Lost Mine draws a card)
    there["players"][1]["life"] = json!(5);
    let net = cards.net();
    let mut m = Marking::default();
    cards.play(&there, |state, _| {
        m = seen(&net, state);
        None
    });
    m.set("trig:me:venture".into(), 1.0);
    let win = |m: &Marking| repeated_win(&net, m, "me".into(), Effort::default(), &|| true);
    let line = win(&m).expect("a round trip that wins").line;
    let first = net.transitions.need(line[0][0]);
    assert!(first.told("choice").truthy() && first.told("room").truthy());
    assert!(line[1][0].starts_with("cast:me:Acererak"));
    // nothing to repeat, nothing found
    let mut without = m.clone();
    without.set("trig:me:venture".into(), 0.0);
    without.set("hand:me".into(), 0.0);
    without.set("hand:me:Acererak the Archlich".into(), 0.0);
    let began = std::time::Instant::now();
    assert!(win(&without).is_none());
    println!("no loop: 0 casts by 0 in {:?}", began.elapsed());
}
