//! A land that taps another land, and one that untaps an attacker and prevents its combat damage: the Engine does it, the
//! net does the same, and the agent is given the move when the Engine offers it.

use crate::{Match, Printed, asked, at, nothing, read};
use deepdeck_engine_runtime::engine::{
    ActionKind, DecisionKind, EngineDecisionRequest, GameState, LegalAction,
};
use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::{Live, Marking, Sym, Transition, ir};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Write;
use std::sync::Arc;

const WHARF: Printed = (
    "Quiet Wharf",
    "Land",
    "",
    "",
    "{T}: Add {C}.\n{1}, {T}: Tap target land.",
);
const HEDGE: Printed = (
    "Winding Hedge",
    "Land",
    "",
    "",
    "{T}: Untap target attacking creature. Prevent all combat damage that would be dealt to and dealt by that creature this turn.",
);
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");
const WELL: Printed = ("Dry Well", "Land", "", "", "{T}: Add {C}.");
const GIANT: Printed = ("Plain Giant", "Creature — Giant", "{3}{R}", "3/3", "");
const OGRE: Printed = (
    "Thorn Ogre",
    "Creature — Ogre",
    "{3}{R}",
    "4/4",
    "Trample, lifelink",
);
const DUELIST: Printed = (
    "Quick Duelist",
    "Creature — Human",
    "{1}{W}",
    "2/2",
    "Double strike\nWhenever this creature deals combat damage to a player, draw a card.",
);
/// Mine, never cast: a player who can do nothing is not asked.
const PEBBLE: Printed = ("Small Pebble", "Artifact", "{0}", "", "");
const THOUGHT: Printed = ("Slow Thought", "Instant", "{1}{U}", "", "Draw a card.");

fn named(names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| at(n, json!({}))).collect()
}

/// A position: the step of a player's turn, my battlefield, the opponent's and their hand.
fn there(step: &str, active: &str, mine: &[&str], theirs: &[&str], hand: &[&str]) -> Value {
    json!({"turnNumber": 6, "activePlayerId": active, "step": step, "beginStep": step == "declareAttackers", "players": [
        {"playerId": "me", "life": 20, "battlefield": named(mine), "library": named(&["Swamp"; 12])},
        {"playerId": "opponent", "life": 20, "battlefield": named(theirs), "hand": named(hand),
         "library": named(&["Island"; 12])},
    ]})
}

/// The position as I see it, with every move that must be made made.
fn seen(net: &Live, state: &GameState) -> Marking {
    let decision = ir!({"playerId": "me", "observation": read(state)});
    net.settle(&marking_from_decision(net.net(), &decision, None))
}

/// Where every permanent is, and the life lost and gained by each player since `start`. An unblocked attacker that has struck
/// is one that attacks.
fn board(net: &Live, m: &Marking, start: &Marking) -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    for (place, held) in m.iter().filter(|(_, held)| *held != 0.0) {
        let (zone, rest) = place
            .as_str()
            .split_once(':')
            .unwrap_or((place.as_str(), ""));
        let zone = match zone {
            "struck" | "done" => "atk",
            _ => zone,
        };
        let shown = ["bf", "tapped", "new", "atk", "blocking"].contains(&zone);
        if (shown && rest.contains(':')) || net.net().pairs.contains_key(&place) {
            *out.entry(format!("{zone}:{rest}")).or_insert(0.0) += held;
        }
    }
    for player in ["me", "opponent"] {
        let life = |m: &Marking| {
            let of = |zone: &str| m.at(Sym::from(format!("{zone}:{player}")));
            of("startLife") + of("lifeGained") - of("lifeLost")
        };
        out.insert(format!("life:{player}"), life(m) - life(start));
    }
    out
}

/// A permanent of this name, tapped or not.
fn permanent(state: &GameState, player: &str, name: &str, tapped: bool) -> Option<String> {
    let seat = state.players.iter().find(|p| p.id == player)?;
    let mut there = seat.battlefield.iter();
    there
        .find(|c| c.definition.name == name && c.tapped == tapped)
        .map(|c| c.instance_id.clone())
}

/// The option that uses this card of mine on this permanent.
fn use_on(request: &EngineDecisionRequest, card: &str, target: &str) -> Option<usize> {
    let names = |o: &LegalAction| {
        o.kind == ActionKind::ActivateAbility
            && o.label.contains(card)
            && serde_json::to_string(&o.targets)
                .expect("plain data")
                .contains(&format!("\"{target}\""))
    };
    request.options.iter().position(names)
}

/// My moves of the net with this card that the position allows, but for its mana.
fn mine(net: &Live, here: &Marking, card: &str) -> Vec<Arc<Transition>> {
    net.transitions
        .all()
        .into_iter()
        .filter(|t| {
            t.is("activate")
                && t.side == Some("me".into())
                && t.card == Some(card.into())
                && net.enabled(here, t)
        })
        .collect()
}

/// The one of them on this permanent, and the position it leaves.
fn made(net: &Live, here: &Marking, card: &str, on: (&str, &str)) -> Option<Marking> {
    let holds = |t: &Transition| {
        t.inputs.iter().chain(&t.reads).any(|(place, _)| {
            place.as_str().ends_with(&format!(":{}:{}", on.0, on.1))
                || place
                    .as_str()
                    .starts_with(&format!("pair:{}:{}:", on.0, on.1))
        })
    };
    let ways = mine(net, here, card);
    let way = ways
        .iter()
        .find(|t| *t.told("target") == *on.1 && holds(t))?;
    net.try_fire(here, way).map(|m| net.resolve_held(&m))
}

/// The steps go by, nobody doing anything more, until this one.
fn passed(net: &Live, from: &Marking, until: &str) -> Marking {
    let until = Sym::from(format!("phase:{until}"));
    let mut here = net.settle(from);
    for _ in 0..64 {
        if here.at(until) >= 1.0 {
            return here;
        }
        let all = net.transitions.all();
        // (a draw step ends once the card is drawn)
        let next = ["pass", "draw"].iter().find_map(|kind| {
            all.iter()
                .filter(|t| t.is(kind))
                .find_map(|t| net.try_fire(&here, t))
        });
        let phase = || {
            here.iter()
                .map(|(p, _)| p)
                .find(|p| p.starts_with("phase:"))
        };
        here = net.settle(&next.unwrap_or_else(|| panic!("{:?} does not end", phase())));
    }
    panic!("{until} never comes");
}

/// What the net says and what the Engine shows, when they differ.
fn agree(
    net: &Live,
    what: &str,
    (found, wanted): (&Marking, &Marking),
    starts: (&Marking, &Marking),
    failed: &mut Vec<String>,
) {
    let (found, wanted) = (board(net, found, starts.0), board(net, wanted, starts.1));
    if found != wanted {
        failed.push(format!("{what}\n  net:    {found:?}\n  Engine: {wanted:?}"));
    }
}

/// In my main phase: the land named is tapped, whose ever it is, and the net and the Engine agree on every permanent.
fn taps(owner: &'static str, land: &'static str) {
    let cards = Match::new(
        &[WHARF, WELL, HEDGE, SWAMP, PEBBLE],
        &[ISLAND, GIANT, THOUGHT],
    );
    let (net, agent) = (cards.net(), cards.agent());
    let mut start = there(
        "precombatMain",
        "me",
        &["Quiet Wharf", "Dry Well", "Winding Hedge"],
        &["Island", "Plain Giant"],
        &[],
    );
    start["players"][0]["hand"] = json!(named(&["Small Pebble"]));
    let (mut waiting, mut done, mut failed) = (None, false, vec![]);
    cards.play(&start, |state, request| {
        if request.player_id != "me"
            || request.kind != DecisionKind::Priority
            || !state.stack.is_empty()
        {
            return Some(nothing(request));
        }
        let here = seen(&net, state);
        if let Some((predicted, before)) = waiting.take() {
            agree(
                &net,
                "once tapped",
                (&predicted, &here),
                (&before, &before),
                &mut failed,
            );
            done = true;
            return None;
        }
        // the well pays
        let well = net.transitions.all();
        let paid = well
            .iter()
            .filter(|t| t.is("mana") && t.card == Some("Dry Well".into()))
            .find_map(|t| net.try_fire(&here, t))
            .expect("one mana");
        let target = permanent(state, owner, land, false).expect("untapped");
        let taken = use_on(request, "Quiet Wharf", &target).expect("the Engine offers it");
        let ways = mine(&net, &paid, "Quiet Wharf");
        if ways.iter().any(|t| *t.told("target") == *"Plain Giant") {
            failed.push("a creature is no land".into());
        }
        let decision = asked(state, request);
        let given: Vec<String> = ways
            .iter()
            .filter(|t| *t.told("target") == *land)
            .flat_map(|t| agent.planner.match_actions(&decision, net.net(), t))
            .map(|a| a.id().to_string())
            .collect();
        if !given.contains(&request.options[taken].id) {
            failed.push(format!("the agent is not given it: {given:?}"));
        }
        match made(&net, &paid, "Quiet Wharf", (owner, land)) {
            Some(after) => waiting = Some((after, here)),
            None => failed.push(format!("no move of the net taps {land}")),
        }
        if waiting.is_none() {
            return None;
        }
        Some(taken)
    });
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    assert!(done, "it was tapped");
}

#[test]
fn a_land_of_the_opponent_is_tapped() {
    taps("opponent", "Island");
}

#[test]
fn a_land_of_mine_is_tapped() {
    taps("me", "Winding Hedge");
}

/// Which moves of the net the opponent can make with these lands: every way to take their mana, then their spell.
fn can_cast(net: &Live, here: &Marking, spell: &str) -> bool {
    let all = net.transitions.all();
    let theirs = |kind: &str| -> Vec<&Arc<Transition>> {
        all.iter()
            .filter(|t| t.is(kind) && t.side == Some("opponent".into()))
            .collect()
    };
    let (taps, casts) = (theirs("mana"), theirs("cast"));
    let mut open = vec![here.clone()];
    while let Some(m) = open.pop() {
        if casts
            .iter()
            .any(|t| t.card == Some(spell.into()) && net.enabled(&m, t))
        {
            return true;
        }
        open.extend(taps.iter().filter_map(|t| net.try_fire(&m, t)));
    }
    false
}

/// In the opponent's upkeep one of their two Islands is tapped: their two mana spell is not cast that turn. In mine it is
/// still tapped; it untaps in their next untap step.
#[test]
fn a_tapped_land_pays_for_nothing_until_it_untaps() {
    let cards = Match::new(&[WHARF, WELL, SWAMP], &[ISLAND, GIANT, THOUGHT]);
    let net = cards.net();
    let start = there(
        "upkeep",
        "opponent",
        &["Quiet Wharf", "Dry Well"],
        &["Island", "Island"],
        &["Slow Thought"],
    );
    for tapping in [false, true] {
        let (mut used, mut offered, mut failed) = (false, vec![], vec![]);
        cards.play_turns(&start, 3, |state, request| {
            let step = read(state).get("step").py_str();
            let turn = state.turn_number;
            if request.kind != DecisionKind::Priority || !state.stack.is_empty() {
                return Some(nothing(request));
            }
            if request.player_id == "me" {
                if turn == 6 && step == "upkeep" && tapping && !used {
                    let here = seen(&net, state);
                    let pool = ["mana:me", "mana:me:C"]
                        .into_iter()
                        .fold(here, |m, place| m.with(Sym::new(place), 1.0));
                    match made(&net, &pool, "Quiet Wharf", ("opponent", "Island")) {
                        Some(after) => {
                            let main = passed(&net, &after, "opponent:main1");
                            if can_cast(&net, &main, "Slow Thought") {
                                failed.push("the net still casts it".into());
                            }
                            let mine = passed(&net, &after, "me:main1");
                            if mine.at(Sym::new("tapped:opponent:Island")) != 1.0 {
                                failed.push("untapped before their untap step".into());
                            }
                            let again = passed(&net, &mine, "opponent:upkeep");
                            if again.at(Sym::new("bf:opponent:Island")) != 2.0 {
                                failed.push("not untapped in their untap step".into());
                            }
                        }
                        None => failed.push("no move of the net taps it".into()),
                    }
                    used = true;
                    let island = permanent(state, "opponent", "Island", false)?;
                    return use_on(request, "Quiet Wharf", &island);
                }
                return Some(nothing(request));
            }
            if step == "precombatMain" {
                let casts = request
                    .options
                    .iter()
                    .any(|o| o.label.contains("Cast Slow Thought"));
                let net_casts = can_cast(&net, &seen(&net, state), "Slow Thought");
                offered.push((turn, casts));
                if casts != net_casts {
                    failed.push(format!("turn {turn}: Engine {casts}, net {net_casts}"));
                }
            }
            Some(nothing(request))
        });
        assert!(failed.is_empty(), "{}", failed.join("\n"));
        assert_eq!(used, tapping);
        let on = |turn: u32| offered.iter().any(|(t, casts)| *t == turn && *casts);
        assert_eq!((on(6), on(8)), (!tapping, true), "{offered:?}");
    }
}

/// The opponent attacks with all of these; in this step I stop the one named. The creatures of mine that block, each its own
/// attacker (or all of them the first one).
struct Stop {
    attackers: &'static [&'static str],
    stopped: &'static str,
    step: &'static str,
    blockers: &'static [&'static str],
    together: bool,
}

/// The net and the Engine agree once it is stopped, once the combat is over and in the next turn. The life I have left, and
/// the creatures of the opponent then.
fn stops(stop: &Stop) -> (f64, f64, Vec<String>) {
    let cards = Match::new(
        &[HEDGE, GIANT, OGRE, SWAMP],
        &[GIANT, OGRE, DUELIST, ISLAND],
    );
    let (net, agent) = (cards.net(), cards.agent());
    let mut lands = vec!["Winding Hedge"];
    lands.extend(stop.blockers);
    let start = there("declareAttackers", "opponent", &lands, stop.attackers, &[]);
    let (mut waiting, mut stopped, mut failed) = (None, None, Vec::<String>::new());
    let mut last = None;
    let mut blocked = vec![];
    cards.play_turns(&start, 2, |state, request| {
        let turn = state.turn_number;
        if turn > 6 {
            // (the first time I am asked in my turn)
            if request.player_id != "me" {
                return Some(nothing(request));
            }
            let theirs = &state.players[1];
            let left = theirs.battlefield.iter();
            last = Some((
                f64::from(state.players[0].life),
                f64::from(theirs.life),
                left.map(|c| {
                    let tapped = if c.tapped { " (tapped)" } else { "" };
                    format!("{}{tapped}", c.definition.name)
                })
                .collect::<Vec<_>>(),
            ));
            if let Some((after, before)) = &stopped {
                let later = passed(&net, after, "me:upkeep");
                let here = seen(&net, state);
                // (the untap step of mine is the Engine's business: only their creatures are compared)
                let only = |m: &Marking, start: &Marking| -> Vec<(String, f64)> {
                    let all = board(&net, m, start).into_iter();
                    all.filter(|(place, _)| place.contains(":opponent:"))
                        .collect()
                };
                let (found, wanted) = (only(&later, before), only(&here, before));
                if found != wanted {
                    failed.push(format!(
                        "the turn after\n  net:    {found:?}\n  Engine: {wanted:?}"
                    ));
                }
            }
            return None;
        }
        let of = |kind: ActionKind| request.options.iter().position(|o| o.kind == kind);
        if request.kind == DecisionKind::Attackers {
            return Some(of(ActionKind::DeclareAttacker).unwrap_or_else(|| nothing(request)));
        }
        if request.kind == DecisionKind::Blockers {
            let fits = |o: &LegalAction| {
                let (Some(a), Some(b)) = (&o.attacker_id, &o.blocker_id) else {
                    return false;
                };
                let taken = blocked.iter().any(|(x, _): &(String, String)| x == a);
                let used = blocked.iter().any(|(_, y): &(String, String)| y == b);
                !used
                    && if stop.together {
                        blocked.is_empty() || taken
                    } else {
                        !taken
                    }
            };
            let found = request.options.iter().position(fits);
            if let Some(found) = found {
                let o = &request.options[found];
                blocked.push((
                    o.attacker_id.clone().expect("said"),
                    o.blocker_id.clone().expect("said"),
                ));
            }
            return Some(found.unwrap_or_else(|| nothing(request)));
        }
        if request.kind != DecisionKind::Priority
            || request.player_id != "me"
            || !state.stack.is_empty()
        {
            return Some(nothing(request));
        }
        let step = read(state).get("step").py_str();
        let here = seen(&net, state);
        if let Some((predicted, before)) = waiting.take() {
            agree(
                &net,
                "once stopped",
                (&predicted, &here),
                (&before, &before),
                &mut failed,
            );
            stopped = Some((predicted, before));
            return Some(nothing(request));
        }
        if let Some((after, before)) = &stopped {
            if step == "postcombatMain" {
                let over = passed(&net, after, "opponent:main2");
                agree(
                    &net,
                    "after the combat",
                    (&over, &here),
                    (before, before),
                    &mut failed,
                );
                if !mine(&net, &here, "Winding Hedge").is_empty() {
                    failed.push("offered after the combat".into());
                }
            }
            return Some(nothing(request));
        }
        if step != stop.step {
            return Some(nothing(request));
        }
        let target = permanent(state, "opponent", stop.stopped, true).expect("it attacks");
        let taken = use_on(request, "Winding Hedge", &target).expect("the Engine offers it");
        let decision = asked(state, request);
        let given: Vec<String> = mine(&net, &here, "Winding Hedge")
            .iter()
            .filter(|t| *t.told("target") == *stop.stopped)
            .flat_map(|t| agent.planner.match_actions(&decision, net.net(), t))
            .map(|a| a.id().to_string())
            .collect();
        if !given.contains(&request.options[taken].id) {
            failed.push(format!("the agent is not given it: {given:?}"));
        }
        match made(&net, &here, "Winding Hedge", ("opponent", stop.stopped)) {
            Some(after) => waiting = Some((after, here)),
            None => {
                failed.push(format!("no move of the net stops {}", stop.stopped));
                return None;
            }
        }
        Some(taken)
    });
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    last.expect("the next turn came")
}

#[test]
fn an_unblocked_attacker_deals_no_damage() {
    let (mine, _, left) = stops(&Stop {
        attackers: &["Plain Giant", "Thorn Ogre"],
        stopped: "Thorn Ogre",
        step: "declareAttackers",
        blockers: &[],
        together: false,
    });
    assert_eq!(mine, 17.0, "the Giant alone hits");
    assert_eq!(left, ["Plain Giant (tapped)", "Thorn Ogre"]);
}

/// Neither strike of it lands, and what its damage would trigger does not happen.
#[test]
fn a_double_striker_strikes_twice_for_nothing() {
    let (mine, _, left) = stops(&Stop {
        attackers: &["Quick Duelist"],
        stopped: "Quick Duelist",
        step: "declareAttackers",
        blockers: &[],
        together: false,
    });
    assert_eq!((mine, left), (20.0, vec!["Quick Duelist".to_string()]));
}

/// Stopped, then blocked: both live, and nothing tramples over.
#[test]
fn a_stopped_attacker_is_blocked_for_nothing() {
    let (mine, theirs, left) = stops(&Stop {
        attackers: &["Thorn Ogre"],
        stopped: "Thorn Ogre",
        step: "declareAttackers",
        blockers: &["Plain Giant"],
        together: false,
    });
    assert_eq!((mine, theirs), (20.0, 20.0));
    assert_eq!(left, ["Thorn Ogre"]);
}

/// Two Giants attack, a Giant blocks each: the one stopped lives, with its blocker; the others kill each other.
#[test]
fn a_blocked_attacker_is_stopped_alone() {
    let (mine, _, left) = stops(&Stop {
        attackers: &["Plain Giant", "Plain Giant"],
        stopped: "Plain Giant",
        step: "declareBlockers",
        blockers: &["Plain Giant", "Plain Giant"],
        together: false,
    });
    assert_eq!((mine, left), (20.0, vec!["Plain Giant".to_string()]));
}

/// Two creatures block one attacker: once stopped, all three live.
#[test]
fn an_attacker_blocked_by_two_is_stopped() {
    let (mine, theirs, left) = stops(&Stop {
        attackers: &["Thorn Ogre"],
        stopped: "Thorn Ogre",
        step: "declareBlockers",
        blockers: &["Plain Giant", "Thorn Ogre"],
        together: true,
    });
    assert_eq!((mine, theirs), (20.0, 20.0));
    assert_eq!(left, ["Thorn Ogre"]);
}

/// Without an attacker, the land that stops one does nothing: no move of it, in a main phase of mine or of theirs.
#[test]
fn nothing_is_stopped_outside_a_combat() {
    let cards = Match::new(&[HEDGE, GIANT, SWAMP], &[GIANT, ISLAND]);
    let net = cards.net();
    let all = net.transitions.all();
    let made = all
        .iter()
        .filter(|t| t.is("activate") && t.card == Some("Winding Hedge".into()));
    assert!(
        made.clone().all(|t| !t.told("target").is_null()),
        "each aims at an attacker: {:?}",
        made.map(|t| t.id).collect::<Vec<_>>()
    );
    for active in ["me", "opponent"] {
        let start = there(
            "precombatMain",
            active,
            &["Winding Hedge", "Plain Giant"],
            &["Plain Giant"],
            &[],
        );
        cards.play(&start, |state, request| {
            if request.player_id != "me" {
                return Some(nothing(request));
            }
            let ways = mine(&net, &seen(&net, state), "Winding Hedge");
            assert!(ways.is_empty(), "{ways:?}");
            None
        });
    }
}

/// How many moves these two lands make in a whole net: one per name of land a player has, and per kind of attacker and place
/// it attacks from. (The size of the net is printed, to follow it.)
#[test]
fn the_moves_they_add_are_counted() {
    let mine = [WHARF, HEDGE, WELL, SWAMP, GIANT];
    let theirs = [ISLAND, WELL, GIANT, OGRE, DUELIST, THOUGHT];
    let net = Match::new(&mine, &theirs).net();
    let all = net.transitions.all();
    let of = |card: &str| {
        all.iter()
            .filter(|t| t.card == Some(card.into()) && !t.told("target").is_null())
            .count()
    };
    // (written past the harness, which shows what a test prints only when it fails)
    let _ = writeln!(
        std::io::stderr(),
        "moves: {} in all, {} tap a land, {} stop an attacker",
        all.len(),
        of("Quiet Wharf"),
        of("Winding Hedge")
    );
    let taps: Vec<Sym> = all
        .iter()
        .filter(|t| t.card == Some("Quiet Wharf".into()) && *t.told("effect") == *"tapPermanent")
        .filter_map(|t| t.told("target").sym())
        .collect();
    for land in [
        "Island",
        "Dry Well",
        "Swamp",
        "Quiet Wharf",
        "Winding Hedge",
    ] {
        assert!(taps.iter().any(|t| *t == *land), "{land}: {taps:?}");
    }
    assert!(!taps.iter().any(|t| t.contains("Giant")), "{taps:?}");
    assert!(of("Winding Hedge") > 0);
}
