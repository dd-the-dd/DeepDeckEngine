//! "Sacrifice it unless you ...": what the Engine offers as payment and what each answer leaves, against what the net's moves
//! leave. Each way of the Engine is a way of the net, and the other way round.

use super::*;
use deepdeck_engine_runtime::engine::{ActionKind, DecisionKind};
use deepdeck_net::kinds::in_play_places;
use deepdeck_net::{Sym, sym};
use std::collections::BTreeSet;

const DREADNOUGHT: Printed = (
    "Phyrexian Dreadnought",
    "Artifact Creature — Phyrexian Dreadnought",
    "{1}",
    "12/12",
    "Trample\nWhen this creature enters, sacrifice it unless you sacrifice any number of creatures with total power 12 or greater.",
);
const ORB: Printed = (
    "Torpor Orb",
    "Artifact",
    "{2}",
    "",
    "Creatures entering don't cause abilities to trigger.",
);
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");
const OX: Printed = ("Ox", "Creature — Ox", "{3}", "5/5", "");
const WOLF: Printed = ("Wolf", "Creature — Wolf", "{2}", "4/4", "");
const CAT: Printed = ("Cat", "Creature — Cat", "{1}", "3/3", "");
const BOLT: Printed = (
    "Bolt",
    "Instant",
    "{R}",
    "",
    "Bolt deals 3 damage to any target.",
);

/// A creature that asks for this payment as it enters.
fn asking(name: &'static str, cost: &'static str) -> Printed {
    let text = format!("When this creature enters, sacrifice it unless you {cost}.");
    (
        name,
        "Creature — Beast",
        "{1}",
        "4/4",
        Box::leak(text.into_boxed_str()),
    )
}

fn shown(mut names: Vec<String>) -> String {
    names.sort();
    names.join(", ")
}

/// The board, graveyard, hand and life of a player in the Engine.
pub fn left(state: &GameState, seat: usize) -> String {
    let me = &state.players[seat];
    let named = |cards: &[deepdeck_engine_runtime::engine::CardInstance]| {
        shown(cards.iter().map(|c| c.definition.name.clone()).collect())
    };
    let board = me.battlefield.iter().map(|c| {
        let tapped = if c.tapped { " (tapped)" } else { "" };
        format!("{}{tapped}", c.definition.name)
    });
    format!(
        "{} | gy {} | hand {} | exile {} | life {}",
        shown(board.collect()),
        named(&me.graveyard),
        named(&me.hand),
        me.exile.len(),
        me.life
    )
}

/// The same in the net.
pub fn net_left(net: &Live, m: &Marking, cards: &[Printed], me: &str) -> String {
    let mut board = vec![];
    let mut put = |name: String, tapped: bool, n: f64| {
        for _ in 0..n as usize {
            board.push(format!("{name}{}", if tapped { " (tapped)" } else { "" }));
        }
    };
    let me = Sym::new(me);
    for ((side, kind), info) in net.kinds.iter().filter(|((side, _), _)| *side == me) {
        for place in in_play_places(net, *side, *kind) {
            let name = info.card.unwrap_or(*kind).to_string();
            put(name, place.starts_with("tapped:"), m.at(place));
        }
    }
    let names: BTreeSet<&str> = cards.iter().map(|c| c.0).collect();
    let creature = |name: &str| {
        cards
            .iter()
            .any(|c| c.0 == name && c.1.contains("Creature"))
    };
    for name in names.iter().filter(|name| !creature(name)) {
        for zone in ["bf", "tapped"] {
            let held = m.at(sym!("{zone}:{me}:{name}"));
            put(name.to_string(), zone == "tapped", held);
        }
    }
    let cards_in = |zone: &str| {
        let held = names
            .iter()
            .flat_map(|name| vec![name.to_string(); m.at(sym!("{zone}:{me}:{name}")) as usize]);
        shown(held.collect())
    };
    let life =
        m.at(sym!("startLife:{me}")) + m.at(sym!("lifeGained:{me}")) - m.at(sym!("lifeLost:{me}"));
    format!(
        "{} | gy {} | hand {} | exile {} | life {}",
        shown(board),
        cards_in("gy"),
        cards_in("hand"),
        m.at(sym!("exile:{me}")),
        life
    )
}

/// `subject` is cast from my hand onto `board`: each end the Engine allows, each one the net does.
fn ends(
    subject: Printed,
    others: &[Printed],
    board: &[(&str, Value)],
    hand: &[&str],
    graveyard: &[&str],
) -> [BTreeSet<String>; 2] {
    let cards: Vec<Printed> = [subject]
        .into_iter()
        .chain(others.iter().copied())
        .collect();
    // (three copies of each: a position takes its cards from the deck)
    let table = Table::new(&cards.repeat(3), &[MOUNTAIN]);
    let named = |names: &[&str]| -> Vec<Value> {
        names.iter().map(|n| json!({"definitionId": n})).collect()
    };
    let mut mine = named(&[subject.0]);
    mine.extend(named(hand));
    let there = board.iter().enumerate().map(|(n, (name, more))| {
        let mut card = at(name, more.clone());
        card["localId"] = json!(format!("{name} {n}"));
        card
    });
    let there: Vec<Value> = there.collect();
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": mine, "battlefield": there, "graveyard": named(graveyard), "manaPool": ["C", "C"]},
        {"playerId": "opponent", "life": 20}]});

    let mut engine = BTreeSet::new();
    let (mut way, mut ways) = (0, 1);
    while way < ways {
        let (mut cast, mut asked) = (false, false);
        let (state, _) = table.play(&position, |state, request| {
            if request.kind != DecisionKind::Priority {
                assert!(!asked, "asked twice: {}", request.id);
                asked = true;
                ways = request.options.len();
                return Some(way);
            }
            if cast && state.stack.is_empty() {
                return None;
            }
            let wanted = if cast {
                ActionKind::PassPriority
            } else {
                ActionKind::CastSpell
            };
            cast = true;
            let options = &request.options;
            Some(
                options
                    .iter()
                    .position(|o| {
                        o.kind == wanted
                            && (wanted == ActionKind::PassPriority
                                || o.card_instance_id
                                    .as_ref()
                                    .is_some_and(|id| name_of(state, id) == subject.0))
                    })
                    .expect("the way there"),
            )
        });
        engine.insert(left(&state, 0));
        way += 1;
    }

    let (state, _) = table.play(&position, |_, _| None);
    let net = &table.net;
    let start = table.marking(&state, "me");
    let cast = net
        .enabled_transitions(&start)
        .into_iter()
        .find(|t| t.is("cast") && t.of("me") && t.card.is_some_and(|c| c == *subject.0))
        .expect("the net can cast it");
    let mut open = vec![net.settle(&net.fire(&start, &cast))];
    let mut ended = BTreeSet::new();
    while let Some(m) = open.pop() {
        let waits = m
            .iter()
            .any(|(p, n)| n > 0.0 && (p.starts_with("trig:") || p.starts_with("toll:")));
        if !waits {
            ended.insert(net_left(net, &m, &cards, "me"));
            continue;
        }
        let next: Vec<_> = net
            .enabled_transitions(&m)
            .into_iter()
            .filter(|t| t.is("trigger") || t.told("owes").truthy())
            .collect();
        assert!(!next.is_empty(), "the trigger is stuck");
        open.extend(next.iter().map(|t| net.settle(&net.fire(&m, t))));
    }
    [engine, ended]
}

#[track_caller]
fn same(
    subject: Printed,
    others: &[Printed],
    board: &[(&str, Value)],
    hand: &[&str],
    graveyard: &[&str],
    ways: usize,
) {
    let [engine, net] = ends(subject, others, board, hand, graveyard);
    assert_eq!(net, engine, "{}", subject.0);
    assert_eq!(engine.len(), ways, "{}: {engine:#?}", subject.0);
}

fn ready(names: &[&'static str]) -> Vec<(&'static str, Value)> {
    names.iter().map(|n| (*n, json!({}))).collect()
}

#[test]
fn a_total_power_is_reached_or_the_creature_goes() {
    // 5 + 4 + 3, or Dreadnought itself among them
    let board = ready(&["Ox", "Wolf", "Cat"]);
    same(DREADNOUGHT, &[OX, WOLF, CAT], &board, &[], &[], 9);
    // eleven is not enough: only Dreadnought pays, and refusing leaves the same without the others
    let board = ready(&["Wolf", "Wolf", "Cat"]);
    same(DREADNOUGHT, &[WOLF, CAT], &board, &[], &[], 6);
    same(DREADNOUGHT, &[], &[], &[], &[], 1);
}

#[test]
fn the_power_is_counted_before_anything_leaves() {
    let lord: Printed = (
        "Lord",
        "Creature — Soldier",
        "{2}",
        "2/2",
        "Other creatures you control get +1/+1.",
    );
    // 2 + 5 + 5: the Lord counts for the others while all are chosen
    let board = ready(&["Lord", "Wolf", "Wolf"]);
    same(DREADNOUGHT, &[lord, WOLF], &board, &[], &[], 7);
}

#[test]
fn nothing_is_asked_while_its_trigger_is_stopped() {
    same(DREADNOUGHT, &[ORB], &ready(&["Torpor Orb"]), &[], &[], 1);
    let [_, net] = ends(DREADNOUGHT, &[ORB], &ready(&["Torpor Orb"]), &[], &[]);
    assert!(
        net.iter()
            .all(|end| end.starts_with("Phyrexian Dreadnought"))
    );
}

#[test]
fn permanents_are_given_up() {
    let mountains = [
        ("Mountain", json!({})),
        ("Mountain", json!({"tapped": true})),
        ("Mountain", json!({})),
    ];
    let rathi = asking("Rathi", "sacrifice two Mountains");
    same(rathi, &[MOUNTAIN], &mountains, &[], &[], 3);
    same(rathi, &[MOUNTAIN], &mountains[..1], &[], &[], 1);
    let another = asking("Taskmaster", "sacrifice another creature");
    same(another, &[OX], &ready(&["Ox"]), &[], &[], 2);
    same(another, &[OX], &ready(&["Taskmaster"]), &[], &[], 1);
    same(another, &[OX], &[], &[], &[], 1);
    let land = asking("Eater", "sacrifice a land");
    same(
        land,
        &[MOUNTAIN, FOREST],
        &ready(&["Mountain", "Forest"]),
        &[],
        &[],
        3,
    );
    let elephant = asking(
        "Elephant",
        "return two Forests you control to their owner's hand",
    );
    same(
        elephant,
        &[FOREST],
        &ready(&["Forest", "Forest"]),
        &[],
        &[],
        2,
    );
    let tapper = asking("Tapper", "tap two untapped creatures you control");
    same(tapper, &[OX, CAT], &ready(&["Ox", "Cat"]), &[], &[], 4);
}

#[test]
fn cards_are_given_up() {
    let avatar = asking("Avatar", "discard two cards");
    same(avatar, &[BOLT, OX], &[], &["Bolt", "Bolt", "Ox"], &[], 3);
    same(avatar, &[BOLT, OX], &[], &["Bolt"], &[], 1);
    let picky = asking("Drekavac", "discard a noncreature card");
    same(picky, &[BOLT, OX], &[], &["Bolt", "Ox"], &[], 2);
    let grave = asking("Grave", "exile two cards from your graveyard");
    same(grave, &[BOLT, OX], &[], &[], &["Bolt", "Ox", "Ox"], 3);
}

#[test]
fn mana_and_life_are_paid_as_it_enters() {
    same(asking("Spire", "pay {1}"), &[], &[], &[], &[], 2);
    same(asking("Dear", "pay {3}"), &[], &[], &[], &[], 1);
    same(asking("Bleeder", "pay 3 life"), &[], &[], &[], &[], 2);
}
