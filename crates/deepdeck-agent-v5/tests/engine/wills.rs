//! Yawgmoth's Will and Gaea's Will: lands played and spells cast from the graveyard for a turn, and the cards exiled instead
//! of going there, in the Engine and in the net.

use crate::storm::{BESEECH, MEMNITE, SWAMP, TENDRILS};
use crate::{Match, Printed, answer, answer_to, asked, asked_unseen, at, compiled, nothing, read};
use deepdeck_agent_v5::search::turn_tree::TurnTree;
use deepdeck_agent_v5::search::win_share::WinShare;
use deepdeck_engine_runtime::engine::{DecisionKind, GameState};
use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::{Ir, Live, Marking, Sym, Transition, ir, sym};
use serde_json::{Value, json};
use std::rc::Rc;

const GAEAS_WILL: Printed = (
    "Gaea's Will",
    "Sorcery",
    "",
    "",
    "Suspend 4—{G} (Rather than cast this card from your hand, pay {G} and exile it with four time counters on it. At the beginning of your upkeep, remove a time counter. When the last is removed, you may cast it without paying its mana cost.)\nUntil end of turn, you may play lands and cast spells from your graveyard.\nIf a card would be put into your graveyard from anywhere this turn, exile that card instead.",
);
const YAWGMOTHS_WILL: Printed = (
    "Yawgmoth's Will",
    "Sorcery",
    "{2}{B}",
    "",
    "Until end of turn, you may play lands and cast spells from your graveyard.\nIf a card would be put into your graveyard from anywhere this turn, exile that card instead.",
);
const RITUAL: Printed = ("Dark Ritual", "Instant", "{B}", "", "Add {B}{B}{B}.");

fn named(names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| at(n, json!({}))).collect()
}

/// The position as I see it.
fn seen(net: &Live, state: &GameState) -> Marking {
    let decision = ir!({"playerId": "me", "observation": read(state)});
    net.settle(&marking_from_decision(net.net(), &decision, None))
}

/// What the test compares: my zones, card by card and counted, the spells cast, and what the Will holds. Not the lands: the
/// Engine taps them for the mana.
fn told(m: &Marking) -> Vec<(String, f64)> {
    let zones = ["gy:me", "hand:me", "stays:me", "bf:me:Memnite", "new:me"];
    let mut out: Vec<(String, f64)> = m
        .iter()
        .filter(|(p, n)| {
            *n != 0.0
                && (zones.iter().any(|zone| p.starts_with(zone))
                    || ["storm:me", "gyExileEot:me", "exile:me", "landDrops:me"]
                        .iter()
                        .any(|place| *p == *place))
        })
        .map(|(p, n)| (p.to_string(), n))
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// After the Will, each card of the graveyard is played from there once and exiled after, in the net as in the Engine.
#[test]
fn a_will_plays_the_graveyard_once() {
    let deck = [YAWGMOTHS_WILL, RITUAL, MEMNITE, SWAMP];
    let cards = Match::new(&deck, &[SWAMP]);
    let net = cards.net();
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": named(&["Yawgmoth's Will"]), "battlefield": named(&["Swamp"; 3]),
         "graveyard": named(&["Dark Ritual", "Dark Ritual", "Memnite", "Swamp"]), "library": named(&["Swamp"; 12])},
        {"playerId": "opponent", "life": 20, "library": named(&["Swamp"; 12])}
    ]});
    // what I do, and the move of the net that does it
    let script = [
        ("Cast Yawgmoth's Will", "cast:me:Yawgmoth's Will"),
        ("Play Swamp", "play:me:Swamp@gy"),
        (
            "Cast Dark Ritual",
            "cast:me:Dark Ritual@fromGraveyard@turn1",
        ),
        ("Cast Memnite", "cast:me:Memnite@fromGraveyard@turn1"),
        (
            "Cast Dark Ritual",
            "cast:me:Dark Ritual@fromGraveyard@turn1",
        ),
    ];
    let mut done = 0;
    let mut expected: Option<Marking> = None;
    let mut failed: Vec<String> = vec![];
    cards.play(&there, |state, request| {
        if request.player_id != "me"
            || request.kind != DecisionKind::Priority
            || !state.stack.is_empty()
        {
            return Some(nothing(request));
        }
        let here = seen(&net, state);
        if let Some(expected) = expected.take()
            && told(&expected) != told(&here)
        {
            failed.push(format!(
                "after {}:\nnet {:?}\nEngine {:?}",
                script[done - 1].0,
                told(&expected),
                told(&here)
            ));
        }
        let (label, id) = *script.get(done)?;
        let offered = asked(state, request).actions();
        let Some(at) = offered
            .iter()
            .position(|a| a.label().as_str().contains(label))
        else {
            // (a land tapped, a pool to empty: nothing of the script)
            return Some(nothing(request));
        };
        // the mana is not compared: the pool is full
        let paid = ["mana:me", "mana:me:B"]
            .into_iter()
            .fold(here.clone(), |m, pool| m.with(Sym::new(pool), 9.0));
        let moves = net.transitions.all();
        let way = moves
            .iter()
            .filter(|t| t.id.starts_with(id))
            .find_map(|t| net.try_fire(&paid, t));
        match way {
            Some(after) => expected = Some(net.settle(&after)),
            None => failed.push(format!("{id} cannot be made in the net: {:?}", told(&here))),
        }
        done += 1;
        Some(at)
    });
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    assert_eq!(done, script.len(), "every step was played");
}

/// Nothing is played from the graveyard before the Will, nor once its turn is over; the lands it lets be played are not put
/// onto the battlefield by it.
#[test]
fn a_will_lasts_one_turn_in_the_net() {
    let net = Match::new(&[GAEAS_WILL, RITUAL, SWAMP], &[SWAMP]).net();
    let moves = net.transitions.all();
    let from_yard: Vec<_> = moves
        .iter()
        .filter(|t| t.id.contains("@fromGraveyard@turn") || t.id.starts_with("play:me:Swamp@gy"))
        .collect();
    assert!(from_yard.len() >= 2, "{}", from_yard.len());
    let held = |t: &deepdeck_net::Transition| {
        t.reads
            .iter()
            .map(|(p, _)| *p)
            .find(|p| p.starts_with("lasting:me:"))
    };
    let ends: Vec<_> = moves
        .iter()
        .filter(|t| t.is("pass") && t.resets.iter().any(|p| p.starts_with("lasting:me:")))
        .collect();
    assert!(!ends.is_empty());
    for t in from_yard {
        let place = held(t).expect("it waits for the Will");
        for pass in &ends {
            assert!(pass.resets.contains(&place));
            assert!(pass.resets.contains(&sym!("gyExileEot:me")));
        }
    }
    let wills = moves
        .iter()
        .filter(|t| t.is("cast") && t.card == Some("Gaea's Will".into()));
    for t in wills {
        assert!(
            !t.outputs.iter().any(|(p, _)| p.starts_with("lands:")),
            "{} puts a land onto the battlefield",
            t.id
        );
    }
    assert!(!net.unclassified.keys().any(|k| k.starts_with("lasting:")));
}

/// Beseech in hand, five Swamps and two Memnites, two rituals in the graveyard, the opponent at 12.
fn six_spells() -> (Match, Value) {
    let cards = Match::new(
        &[BESEECH, GAEAS_WILL, RITUAL, TENDRILS, MEMNITE, SWAMP],
        &[SWAMP],
    );
    let mut library = named(&["Swamp"; 8]);
    library.extend(named(&["Gaea's Will", "Tendrils of Agony"]));
    let mut table = named(&["Swamp"; 5]);
    table.extend(vec![at("Memnite", json!({"tapped": true})); 2]);
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": named(&["Beseech the Mirror"]), "battlefield": table,
         "graveyard": named(&["Dark Ritual", "Dark Ritual"]), "library": library},
        {"playerId": "opponent", "life": 12, "library": named(&["Swamp"; 12])}
    ]});
    (cards, there)
}

/// Beseech, bargained, finds Gaea's Will; the rituals of the graveyard pay for Beseech again, and Tendrils, the sixth spell,
/// takes the last twelve points. The line is in the net, move by move, from the position of the Engine.
#[test]
fn a_will_found_by_beseech_is_in_the_net() {
    let (cards, there) = six_spells();
    let net = cards.net();
    let mut m = seen(&net, cards.engine(&there).state());
    let agent = cards.agent();
    let seat = agent.planner.tables(&net);
    let clock: Rc<dyn Fn() -> f64> = Rc::new(|| 0.0);
    let tree = TurnTree::new(&Rc::new(WinShare::new(seat, None, clock)), &[], &[]);
    let root = m.clone();
    println!("NOTE before: {:+.3}", tree.note(&root, &m, "me".into()));
    let gives = |t: &Transition, card: &str| {
        let place = sym!("givenKept:me:{card}");
        t.told("kicked").truthy() && t.outputs.iter().any(|(p, _)| *p == place)
    };
    let given = |t: &Transition, card: &str| {
        let place = sym!("givenKept:me:{card}");
        t.is("cast") && t.inputs.iter().any(|(p, _)| *p == place)
    };
    let yard = |t: &Transition| t.id.contains("@fromGraveyard");
    let ritual = |t: &Transition| t.id.starts_with("cast:me:Dark Ritual") && yard(t);
    let taps = |t: &Transition| t.is("mana") && t.side == Some("me".into());
    let mut line: Vec<(&str, Box<dyn Fn(&Transition) -> bool>)> = vec![];
    for _ in 0..5 {
        line.push(("tap", Box::new(taps)));
    }
    line.push((
        "Beseech, for the Will",
        Box::new(move |t| gives(t, "Gaea's Will") && !yard(t)),
    ));
    line.push(("the Will", Box::new(move |t| given(t, "Gaea's Will"))));
    line.push(("a ritual", Box::new(ritual)));
    line.push(("a ritual", Box::new(ritual)));
    line.push((
        "Beseech, for Tendrils",
        Box::new(move |t| gives(t, "Tendrils of Agony") && yard(t)),
    ));
    line.push((
        "Tendrils",
        Box::new(move |t| {
            given(t, "Tendrils of Agony")
                && t.outputs.iter().any(|(p, _)| *p == "lifeLost:opponent")
        }),
    ));
    for (what, is_it) in &line {
        let moves: Vec<_> = net
            .transitions
            .all()
            .into_iter()
            .filter(|t| is_it(t))
            .collect();
        let after = moves.iter().find_map(|t| net.try_fire(&m, t));
        let after = after.unwrap_or_else(|| {
            let ids: Vec<Sym> = moves.iter().map(|t| t.id).take(8).collect();
            let held: Vec<_> = m.iter().filter(|(_, n)| *n != 0.0).collect();
            panic!("no {what} among {ids:?} from {held:?}")
        });
        m = net.settle(&after);
        println!(
            "NOTE after {what}: {:+.3}",
            tree.note(&root, &m, "me".into())
        );
    }
    let held: Vec<_> = m.iter().filter(|(_, n)| *n != 0.0).collect();
    assert!(m.at("lifeLost:opponent".into()) >= 12.0, "{held:?}");
}

/// The Will, two rituals and Tendrils from the graveyard: the last eight points, and v5 finds them.
#[test]
fn a_will_wins_from_the_graveyard() {
    let cards = Match::new(&[YAWGMOTHS_WILL, RITUAL, TENDRILS, SWAMP], &[SWAMP]);
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": named(&["Yawgmoth's Will"]), "battlefield": named(&["Swamp"; 4]),
         "graveyard": named(&["Dark Ritual", "Dark Ritual", "Tendrils of Agony"]), "library": named(&["Swamp"; 12])},
        {"playerId": "opponent", "life": 8, "library": named(&["Swamp"; 12])}
    ]});
    let agent = cards.agent();
    let mut done: Vec<String> = vec![];
    let winner = cards.outcome(&there, |state, request| {
        if request.player_id != "me" {
            return nothing(request);
        }
        let taken = answer(&agent, state, request);
        done.push(format!(
            "{:?} {} | {:?}",
            request.kind,
            request.options[taken].label,
            request.options.iter().map(|o| &o.label).collect::<Vec<_>>()
        ));
        taken
    });
    assert_eq!(winner.as_deref(), Some("me"), "{done:#?}");
}

/// The same position, played by v5 with so many seconds a decision. It should win this turn.
fn v5_and_the_six_spells(seconds: f64) {
    let (cards, there) = six_spells();
    let agent = cards.timed_agent(seconds);
    // (the cards of the position, no more: v5 believes in no other)
    let counts = [
        (BESEECH, 1),
        (GAEAS_WILL, 1),
        (RITUAL, 2),
        (TENDRILS, 1),
        (MEMNITE, 2),
        (SWAMP, 13),
    ];
    // (an entry a copy: a deck with the same entries is taken for the one before, whatever their `quantity`)
    let list: Vec<Ir> = counts
        .iter()
        .flat_map(|(card, n)| vec![read(&compiled(*card)).with("section", "main"); *n as usize])
        .collect();
    agent.use_deck(&list);
    let mut done: Vec<String> = vec![];
    let winner = cards.outcome(&there, |state, request| {
        if request.player_id != "me" {
            return nothing(request);
        }
        let taken = answer_to(&agent, &asked_unseen(state, request), request);
        let why = agent.last_decision_explanation().json(false);
        println!("V5 {seconds} s: {}", request.options[taken].label);
        println!("WHY {seconds} s: {why:.6000}");
        done.push(request.options[taken].label.clone());
        taken
    });
    assert_eq!(winner.as_deref(), Some("me"), "{seconds} s: {done:?}");
}

#[test]
fn v5_finds_the_six_spells_in_2_seconds() {
    v5_and_the_six_spells(2.0);
}

#[test]
fn v5_finds_the_six_spells_in_10_seconds() {
    v5_and_the_six_spells(10.0);
}

#[test]
fn v5_finds_the_six_spells_in_30_seconds() {
    v5_and_the_six_spells(30.0);
}
