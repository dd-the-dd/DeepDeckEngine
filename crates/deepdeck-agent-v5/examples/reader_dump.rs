//! The Rust side of the comparison, for v5's readers and its turn tree (`deepdeck-net/compare/run.py` runs it):
//! `reader_dump <pair.json> <folder>` answers `ask.readers.tsv` in `rs.readers.tsv`.

mod canon;

use canon::{Out, answer, delta, guarded, marking, names, records, row, sum_of};
use deepdeck_agent_v5::deck::deck_lines::{DeckLines, MAX_LINES, Potential};
use deepdeck_agent_v5::deck::win::Push;
use deepdeck_agent_v5::search::landmarks::Landmarks;
use deepdeck_agent_v5::search::scenarios::Line;
use deepdeck_agent_v5::search::seat::Seat;
use deepdeck_agent_v5::search::step::{Moved, Step};
use deepdeck_agent_v5::search::turn_tree::{Ordre, TurnTree};
use deepdeck_agent_v5::search::win_share::WinShare;
use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Live, Map, Marking, Set, Sym};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [pair, folder] = args.as_slice() else {
        eprintln!("reader_dump <pair.json> <folder>");
        std::process::exit(2);
    };
    canon::quiet();
    let (a, b) = canon::decks(pair);
    let mut out = Out::new(&format!("{folder}/rs.readers.tsv"));
    let net = match guarded(|| build_petri_net(&a, &b, false, 0, None, &Breath::default())) {
        Ok(net) => Rc::new(Live::new(Arc::new(net))),
        Err(said) => return out.put("!", "build", &Ir::map([("raised", Ir::from(said))]), 0),
    };
    let started = Instant::now();
    let clock = move || started.elapsed().as_secs_f64();
    let main_deck = |deck: &[Ir]| -> Vec<Ir> {
        deck.iter()
            .filter(|c| !c.get("isSideboard").truthy() && c.get("section").text() != "sideboard")
            .cloned()
            .collect()
    };
    let theirs: Vec<Ir> = b
        .iter()
        .filter(|c| c.get("name").truthy())
        .cloned()
        .collect();
    let mut lines: Option<Rc<DeckLines>> = None;
    let mut e: Option<Rc<WinShare>> = None;
    let mut tree: Option<Rc<TurnTree>> = None;
    for asked in records(&format!("{folder}/ask.readers.tsv")) {
        if asked.kind == "O" {
            let seconds = asked.value.get("seconds").num().unwrap_or(60.0);
            match guarded(|| DeckLines::of_deck(&a, MAX_LINES, seconds, &clock)) {
                Ok(found) => {
                    deck_lines(&found, &mut out);
                    lines = Some(found);
                }
                Err(said) => out.put("L", "deck", &Ir::map([("raised", Ir::from(said))]), 0),
            }
            continue;
        }
        if e.is_none() {
            let made = guarded(|| {
                let seat = Rc::new(Seat::new(net.clone(), Sym::new("me"), None, None, None));
                let potential = Rc::new(Potential::new(
                    net.clone(),
                    lines.clone(),
                    Sym::new("me"),
                    0.5,
                    true,
                    true,
                    true,
                ));
                let e = WinShare::new(seat, Some(potential), Rc::new(clock));
                e.block_sets.set(2);
                Rc::new(e)
            });
            match made {
                Ok(made) => e = Some(made),
                Err(said) => {
                    return out.put("!", "readers", &Ir::map([("raised", Ir::from(said))]), 0);
                }
            }
        }
        let e = e.as_ref().expect("made above");
        let m = marking(asked.value.get("m"));
        if asked.kind == "R" {
            out.put("R", &asked.key, &one(e, &m), 0);
            continue;
        }
        if tree.is_none() {
            match guarded(|| TurnTree::new(e, &main_deck(&a), &theirs)) {
                Ok(made) => {
                    made.combats.set(0);
                    tree = Some(made);
                }
                Err(said) => {
                    return out.put("!", "tree", &Ir::map([("raised", Ir::from(said))]), 0);
                }
            }
        }
        let played = answer(|| game(tree.as_ref().expect("made above"), m, &asked.value));
        out.put("X", &asked.key, &played, 0);
    }
}

fn push(p: &Push) -> Ir {
    row([p.life.into(), p.poison.into(), p.mill.into()])
}

fn sorted(items: &Set<Sym>) -> Ir {
    let mut held: Vec<Sym> = items.iter().copied().collect();
    held.sort_unstable();
    names(held)
}

fn deck_lines(found: &DeckLines, out: &mut Out) {
    for (i, line) in found.lines.iter().enumerate() {
        let needs = line.needs.iter().map(|need| {
            let ways = need.ways.iter().map(|w| {
                row([
                    Ir::Str(w.card),
                    w.mana.into(),
                    w.delay.into(),
                    w.finds.into(),
                ])
            });
            row([
                Ir::list(ways),
                need.stays.into(),
                sorted(&need.binned.iter().copied().collect()),
            ])
        });
        let body = line.body.as_ref().map_or(Ir::Null, |b| {
            row([
                Ir::Str(b.card),
                b.power.into(),
                b.infect.into(),
                b.toxic.into(),
            ])
        });
        out.put(
            "L",
            &format!("{i:04}"),
            &Ir::map([
                ("goal", names(line.goal.iter().copied())),
                ("impact", line.impact.into()),
                ("family", Ir::Str(line.family)),
                ("once", line.once.as_ref().map_or(Ir::Null, push)),
                ("perTurn", line.per_turn.as_ref().map_or(Ir::Null, push)),
                ("body", body),
                ("needs", Ir::list(needs)),
            ]),
            0,
        );
    }
    let tutors = found.tutors.iter().map(|t| {
        row([
            Ir::Str(t.card),
            sorted(&t.finds),
            t.to_play.into(),
            t.mana.into(),
            t.chapter.into(),
            t.waits.into(),
        ])
    });
    out.put(
        "L",
        "deck",
        &Ir::map([
            ("lands", sorted(&found.lands)),
            ("costs", Ir::map(found.costs.iter().map(|(k, n)| (*k, *n)))),
            ("cardCost", found.card_cost.into()),
            ("cardWorth", found.card_worth.into()),
            (
                "finders",
                Ir::map(found.finders.iter().map(|(k, held)| (*k, sorted(held)))),
            ),
            ("tutors", Ir::list(tutors)),
        ]),
        0,
    );
}

fn moved(moves: &[Moved]) -> Ir {
    Ir::list(moves.iter().map(|(steps, end)| {
        row([
            Ir::list(
                steps
                    .iter()
                    .map(|s| row([Ir::Str(s.transition), s.times.into()])),
            ),
            sum_of(end),
        ])
    }))
}

fn one(e: &Rc<WinShare>, m: &Marking) -> Ir {
    let (me, opponent) = (Sym::new("me"), Sym::new("opponent"));
    let potential = e.potential.as_ref().expect("given above");
    let zone = |held: &Map<Sym, i64>| {
        Ir::map(held.iter().filter(|(_, n)| **n != 0).map(|(k, n)| (*k, *n)))
    };
    Ir::map([
        (
            "moves",
            answer(|| moved(&e.s.all_my_moves.moves(m, None, true, None, false, true))),
        ),
        (
            "replies",
            answer(|| moved(&e.replies(opponent).moves(m, None, true, None, false, true))),
        ),
        (
            "allOut",
            answer(|| moved(&e.s.all_out_attack(m).into_iter().collect::<Vec<_>>())),
        ),
        (
            "blocks",
            answer(|| moved(&e.s.block_sets(m, &Landmarks::default()))),
        ),
        (
            "seen",
            answer(|| {
                let s = potential.seen(m);
                Ir::map([
                    ("play", zone(&s.play)),
                    ("hand", zone(&s.hand)),
                    ("graveyard", zone(&s.graveyard)),
                    ("library", zone(&s.library)),
                    ("lore", zone(&s.lore)),
                    ("unseen", s.unseen.into()),
                    ("unknown", s.unknown.into()),
                    ("mana", s.mana.into()),
                ])
            }),
        ),
        (
            "share",
            answer(|| Ir::list([me, opponent].map(|q| potential.share(m, m, q)))),
        ),
        (
            "read",
            answer(|| {
                let r = e.read(m, None, &[], false);
                let line = r
                    .line()
                    .iter()
                    .map(|told| Ir::map(told.iter().map(|(k, v)| (*k, *v))))
                    .collect::<Vec<_>>();
                Ir::map([
                    ("value", Ir::from(r.value)),
                    ("taken", r.taken.into()),
                    ("bounded", r.bounded.into()),
                    ("line", Ir::list(line)),
                ])
            }),
        ),
    ])
}

fn game(tree: &Rc<TurnTree>, root: Marking, asked: &Ir) -> Ir {
    let order: Ordre = asked
        .get("order")
        .entries()
        .iter()
        .map(|(side, held)| (*side, held.items().iter().filter_map(Ir::sym).collect()))
        .collect();
    let deal = Rc::new((marking(asked.get("hidden")), order));
    let steps: Vec<Step> = asked
        .get("steps")
        .items()
        .iter()
        .map(|s| Step {
            transition: s.items()[0].sym().expect("a move's id"),
            times: s.items()[1].num().expect("a count") as i64,
        })
        .collect();
    let root = Rc::new(root);
    let line = Line::new(steps, (*root).clone(), Sym::new(""));
    let turns = asked.get("turns").num().unwrap_or(3.0) as usize;
    let played = tree.suite(&line, &root, &deal, turns, false);
    while played.avance() {}
    let orders = played
        .ordres
        .borrow()
        .iter()
        .map(|o| Ir::map(o.iter().map(|(q, held)| (*q, names(held.iter().copied())))))
        .collect::<Vec<_>>();
    Ir::map([
        ("values", Ir::list(played.valeurs())),
        (
            "ends",
            Ir::list(played.bouts.borrow().iter().map(|end| delta(&root, end))),
        ),
        ("orders", Ir::list(orders)),
        ("steps", Ir::list(played.etapes.borrow().iter().map(sum_of))),
    ])
}
