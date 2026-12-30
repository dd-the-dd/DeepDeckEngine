//! Cards that enter as a copy of a creature: each X and each creature the Engine offers, and what is there afterwards, against
//! the net's casts. Each position is played with either player as the one who casts.

use super::*;
use deepdeck_engine_runtime::engine::{ActionKind, DecisionKind};
use deepdeck_net::kinds::{in_play_places, shown_name};
use deepdeck_net::{Transition, sym};
use std::collections::BTreeSet;

const BIRD: &str = "Mockingbird";
pub const CARDS: [Printed; 8] = [
    (
        BIRD,
        "Creature — Bird Bard",
        "{X}{U}",
        "1/1",
        "Flying\nYou may have this creature enter as a copy of any creature on the battlefield with mana value less than or equal to the amount of mana spent to cast this creature, except it's a Bird in addition to its other types and it has flying.",
    ),
    (
        "Soul Guide",
        "Creature — Human Cleric",
        "{W}",
        "1/2",
        "Whenever another creature you control enters, you gain 1 life and get {E}.",
    ),
    (
        "Marauder",
        "Creature — Orc Archer",
        "{1}{B}",
        "1/1",
        "When Marauder enters, it deals 1 damage to target opponent.",
    ),
    (
        "Goyf",
        "Creature — Lhurgoyf",
        "{2}{B}",
        "3/4",
        "Deathtouch, lifelink",
    ),
    (
        "Thalia",
        "Legendary Creature — Human Soldier",
        "{1}{W}",
        "2/1",
        "First strike",
    ),
    (
        "Image",
        "Creature — Illusion",
        "{1}{U}",
        "0/0",
        "You may have this creature enter as a copy of any creature on the battlefield, except it's an Illusion in addition to its other types and it has \"When this creature becomes the target of a spell or ability, sacrifice it.\"",
    ),
    (
        "Mirror",
        "Creature — Shapeshifter",
        "{3}{U}",
        "0/0",
        "You may have this creature enter as a copy of any creature on the battlefield, except it's 7/7.",
    ),
    ("Island", "Basic Land — Island", "", "", ""),
];

fn table() -> Table {
    Table::new(&CARDS, &CARDS)
}

struct Case {
    what: &'static str,
    card: &'static str,
    mana: usize,
    mine: &'static [&'static str],
    theirs: &'static [&'static str],
}

fn position(case: &Case, seat: &str) -> Value {
    let foe = if seat == "me" { "opponent" } else { "me" };
    let there = |side: &str, names: &[&str]| -> Vec<Value> {
        names
            .iter()
            .map(|n| at(n, json!({"localId": format!("{side} {n}")})))
            .collect()
    };
    let caster = json!({"playerId": seat, "life": 20, "manaPool": vec!["U"; case.mana],
        "hand": [{"definitionId": case.card}], "battlefield": there(seat, case.mine)});
    let other = json!({"playerId": foe, "life": 20, "battlefield": there(foe, case.theirs)});
    let players = if seat == "me" {
        [caster, other]
    } else {
        [other, caster]
    };
    json!({"turnNumber": 3, "activePlayerId": seat, "step": "precombatMain", "players": players})
}

fn x_of(option: &LegalAction) -> i64 {
    option
        .decisions
        .get("xValue")
        .and_then(Value::as_i64)
        .unwrap_or(0)
}

/// Whom a choice copies: the names of the permanents of its `entryCopy`, with whose they are.
fn copies(state: &GameState, option: &LegalAction, seat: &str) -> String {
    let chosen = option.decisions.get("entryCopy").and_then(Value::as_array);
    let id = chosen.and_then(|ids| ids.first()).and_then(Value::as_str);
    let Some(id) = id else {
        return "nothing".into();
    };
    let holder = state
        .players
        .iter()
        .find(|p| p.battlefield.iter().any(|c| c.instance_id == id))
        .expect("a permanent");
    let whose = if holder.id == seat { "own" } else { "their" };
    format!("{whose} {}", name_of(state, id))
}

/// The X the Engine offers for the cast.
fn announced(table: &Table, position: &Value, case: &Case, seat: &str) -> Vec<i64> {
    let (state, request) = table.play(position, |_, request| {
        assert!(request.kind == DecisionKind::Priority && request.player_id == seat);
        None
    });
    let mut out: Vec<i64> = request
        .options
        .iter()
        .filter(|o| o.kind == ActionKind::CastSpell)
        .filter(|o| {
            o.card_instance_id
                .as_ref()
                .is_some_and(|id| name_of(&state, id) == case.card)
        })
        .map(x_of)
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The cast for `x`, then the copy `wanted`: what may be copied, and the game once all has resolved. Any other choice takes
/// the option `tail`.
fn engine_plays(
    table: &Table,
    position: &Value,
    case: &Case,
    seat: &str,
    (x, wanted, tail): (i64, Option<&str>, usize),
) -> (BTreeSet<String>, GameState) {
    let (mut offered, mut cast) = (BTreeSet::from(["nothing".to_owned()]), false);
    let (state, _) = table.play(position, |state, request| {
        let find = |test: &dyn Fn(&LegalAction) -> bool| request.options.iter().position(test);
        if request.kind == DecisionKind::Priority {
            if !cast {
                cast = true;
                return find(&|o| {
                    o.kind == ActionKind::CastSpell
                        && x_of(o) == x
                        && o.card_instance_id
                            .as_ref()
                            .is_some_and(|id| name_of(state, id) == case.card)
                });
            }
            if state.stack.is_empty() {
                return None;
            }
            return find(&|o| o.kind == ActionKind::PassPriority);
        }
        if request
            .options
            .iter()
            .any(|o| o.decisions.contains_key("entryCopy"))
        {
            offered.extend(request.options.iter().map(|o| copies(state, o, seat)));
            return Some(
                wanted
                    .and_then(|w| find(&|o| copies(state, o, seat) == w))
                    .unwrap_or(0),
            );
        }
        Some(tail.min(request.options.len() - 1))
    });
    (offered, state)
}

/// What each player has: life, energy, cards in hand and graveyard, and each creature with its size and its keywords.
fn there(table: &Table, marking: &Marking) -> String {
    let net = &table.net;
    let mut out = vec![];
    for side in ["me", "opponent"] {
        let life = marking.at(sym!("startLife:{side}")) + marking.at(sym!("lifeGained:{side}"))
            - marking.at(sym!("lifeLost:{side}"));
        let counts = ["counters", "hand", "gy", "perms", "creatures"]
            .map(|what| format!("{what} {}", marking.at(sym!("{what}:{side}"))));
        out.push(format!("{side}: life {life}, {}", counts.join(", ")));
        for (_, card) in CARDS.iter().enumerate() {
            let buried = marking.at(sym!("gy:{side}:{}", card.0));
            if buried > 0.0 {
                out.push(format!("{side} graveyard {} {buried}", card.0));
            }
        }
    }
    let mut creatures = vec![];
    for ((side, kind), info) in net.kinds.iter() {
        let held: f64 = in_play_places(net, *side, *kind)
            .iter()
            .map(|p| marking.at(*p))
            .sum();
        if held > 0.0 {
            let more = |what: &str| marking.at(sym!("{what}:{side}:{kind}"));
            let mut keywords: Vec<String> = info.keywords.iter().map(|k| k.to_string()).collect();
            keywords.sort_unstable();
            creatures.push(format!(
                "{side} {held} {kind} {}/{} {}",
                info.power + more("boost"),
                info.toughness + more("tough"),
                keywords.join(" ")
            ));
        }
    }
    creatures.sort_unstable();
    out.extend(creatures);
    out.join("\n")
}

/// The cast's X, whom it copies, and the move.
fn net_casts(
    table: &Table,
    marking: &Marking,
    card: &str,
) -> Vec<((i64, String), Arc<Transition>)> {
    let casts = table.net.enabled_transitions(marking).into_iter();
    casts
        .filter(|t| t.is("cast") && t.card.is_some_and(|c| c == *card))
        .map(|t| {
            let x = t.told("x").num().unwrap_or(0.0) as i64;
            let side = t.side.expect("a caster");
            let copied = t.told("copies").sym().map_or("nothing".into(), |name| {
                let own = t.told("copiesOf").sym().is_none_or(|q| q == side);
                format!("{} {name}", if own { "own" } else { "their" })
            });
            ((x, copied), t)
        })
        .collect()
}

/// Every end of what the cast sets off.
fn net_ends(table: &Table, marking: &Marking, t: &Transition) -> BTreeSet<String> {
    let net = &table.net;
    let mut open = vec![net.resolve_held(&net.fire(marking, t))];
    let mut out = BTreeSet::new();
    for _ in 0..200 {
        let Some(at) = open.pop() else {
            return out;
        };
        let next: Vec<_> = net
            .enabled_transitions(&at)
            .into_iter()
            .filter(|t| matches!(t.kind.as_str(), "trigger" | "resolve"))
            .collect();
        if next.is_empty() {
            out.insert(there(table, &at));
        }
        open.extend(next.iter().map(|t| net.resolve_held(&net.fire(&at, t))));
    }
    panic!("the triggers do not end");
}

const CASES: [Case; 9] = [
    Case {
        what: "nothing to copy",
        card: BIRD,
        mana: 3,
        mine: &[],
        theirs: &[],
    },
    Case {
        what: "Soul Guide on its side, one mana",
        card: BIRD,
        mana: 1,
        mine: &["Soul Guide"],
        theirs: &[],
    },
    Case {
        what: "both sides, four mana",
        card: BIRD,
        mana: 4,
        mine: &["Soul Guide"],
        theirs: &["Goyf", "Marauder"],
    },
    Case {
        what: "one mana short",
        card: BIRD,
        mana: 2,
        mine: &[],
        theirs: &["Goyf"],
    },
    Case {
        what: "the same creature on both sides",
        card: BIRD,
        mana: 2,
        mine: &["Marauder"],
        theirs: &["Marauder", "Soul Guide"],
    },
    Case {
        what: "a legend on its side",
        card: BIRD,
        mana: 2,
        mine: &["Thalia"],
        theirs: &[],
    },
    Case {
        what: "a legend across",
        card: BIRD,
        mana: 2,
        mine: &["Soul Guide"],
        theirs: &["Thalia"],
    },
    Case {
        what: "Image",
        card: "Image",
        mana: 2,
        mine: &["Soul Guide"],
        theirs: &["Goyf"],
    },
    Case {
        what: "Mirror",
        card: "Mirror",
        mana: 4,
        mine: &["Marauder"],
        theirs: &["Goyf"],
    },
];

#[test]
fn it_copies_what_the_engine_lets_it_copy_and_becomes_it() {
    let table = table();
    let mut wrong = vec![];
    for case in &CASES {
        for seat in ["me", "opponent"] {
            let position = position(case, seat);
            let start = table.play(&position, |_, _| None).0;
            let marking = table.marking(&start, "me");
            let casts = net_casts(&table, &marking, case.card);
            let read: BTreeSet<(i64, String)> = casts.iter().map(|(key, _)| key.clone()).collect();
            let mut allowed = BTreeSet::new();
            for x in announced(&table, &position, case, seat) {
                let (offered, _) = engine_plays(&table, &position, case, seat, (x, None, 0));
                allowed.extend(offered.into_iter().map(|name| (x, name)));
            }
            let title = format!("{} ({seat})", case.what);
            println!("COPIES|{title}|Engine {allowed:?}|net {read:?}");
            if allowed != read {
                wrong.push(format!("{title}: Engine {allowed:?}, net {read:?}"));
            }
            for ((x, copied), t) in casts.iter().filter(|(key, _)| allowed.contains(key)) {
                let ends = net_ends(&table, &marking, t);
                for tail in 0..2 {
                    let how = (*x, Some(copied.as_str()), tail);
                    let state = engine_plays(&table, &position, case, seat, how).1;
                    let after = there(&table, &table.marking(&state, "me"));
                    if !ends.contains(&after) {
                        wrong.push(format!(
                            "{title}, X = {x}, {copied}, choice {tail}\nEngine:\n{after}\nnet:\n{}",
                            ends.iter().cloned().collect::<Vec<_>>().join("\nor\n")
                        ));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

/// A creature in play that shows another's name is read as what it entered as, and it dies as the card it is.
#[test]
fn it_is_read_in_play_and_dies_as_its_card() {
    let table = table();
    let case = &CASES[1];
    let position = position(case, "me");
    let how = (0, Some("own Soul Guide"), 0);
    let state = engine_plays(&table, &position, case, "me", how).1;
    let marking = table.marking(&state, "me");
    let form = table
        .net
        .kinds
        .iter()
        .find(|((side, _), info)| {
            *side == *"me"
                && info
                    .form
                    .is_some_and(|f| f.card == *BIRD && f.copied == *"Soul Guide")
        })
        .map(|((_, kind), _)| *kind)
        .expect("what it becomes");
    assert_eq!(shown_name(&form), "Soul Guide");
    let there: f64 = in_play_places(&table.net, "me".into(), form)
        .iter()
        .map(|p| marking.at(*p))
        .sum();
    assert_eq!(there, 1.0);
    // no move puts it anywhere but on the battlefield under the copied name
    for t in table.net.transitions.values() {
        for (p, _) in &t.outputs {
            let zone = p.as_str().split(':').next().unwrap_or("");
            assert!(
                !(["hand", "gy", "lib", "exile"].contains(&zone) && p.ends_with(form.as_str())),
                "{}: {p}",
                t.id
            );
        }
    }
}
