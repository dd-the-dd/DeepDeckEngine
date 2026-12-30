//! The moves written on demand (`deepdeck_net::shields`) against those of the net with a kind for each set of protections:
//! the same ones, each with the same arcs, guards, cost and label.

use deepdeck_net::build::builder::{build_short_net, build_written_net};
use deepdeck_net::expr::Node;
use deepdeck_net::kinds::Kind;
use deepdeck_net::shields::{GIVES, Models, written_for};
use deepdeck_net::stop::Breath;
use deepdeck_net::{Expr, Ir, PetriNet, Sym, Transition};
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::sync::{Arc, LazyLock};

/// Read in the log of a test that passes too.
pub fn say(text: &str) {
    let _ = writeln!(std::io::stderr(), "{text}");
}

pub static RUN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:\+protection:[WUBRGC]+)+").expect("a pattern"));

/// A name with the protections of each creature in one order: the whole net names them in the order they were given.
pub fn name(text: &str) -> String {
    RUN.replace_all(text, |found: &regex::Captures<'_>| {
        let held = found[0].replace("+protection:", "");
        let letters: String = "WUBRGC".chars().filter(|c| held.contains(*c)).collect();
        format!("+protection:{letters}")
    })
    .into_owned()
}
/// The most protections one creature has in a name.
pub fn letters(text: &str) -> usize {
    RUN.find_iter(&name(text))
        .map(|m| m.as_str().len() - "+protection:".len())
        .max()
        .unwrap_or(0)
}

fn weight(w: Expr) -> String {
    match w.node() {
        Node::Lin(l) => {
            // (a creature protected from white, then red is the same as from red, then white: one term)
            let terms: BTreeMap<(String, bool), String> = l
                .terms
                .iter()
                .map(|t| ((name(&t.place), t.harmful), t.coef.to_string()))
                .collect();
            format!("{}+{terms:?}^{}", l.constant, l.floor)
        }
        Node::Unless(place, inner) => format!("unless({}, {})", name(place), weight(*inner)),
        Node::Least(a, b) => format!("least({}, {})", weight(*a), weight(*b)),
    }
}

/// A move as text, whatever the order of its lists.
fn text(t: &Transition) -> String {
    let set = |mut held: Vec<String>| {
        held.sort();
        held.dedup();
        held.join("\n      ")
    };
    let arcs = |arcs: &[(deepdeck_net::Sym, Expr)]| {
        set(arcs
            .iter()
            .map(|(p, w)| format!("{} {}", name(p), weight(*w)))
            .collect())
    };
    let guards = set(t
        .guards
        .iter()
        .map(|g| {
            format!(
                "{} {} {} {}",
                name(&g.place),
                g.op.text(),
                weight(g.rhs),
                g.family.text()
            )
        })
        .collect());
    let resets = set(t.resets.iter().map(|p| name(p)).collect());
    let transfers = set(t
        .transfers
        .iter()
        .map(|(a, b)| format!("{} -> {}", name(a), name(b)))
        .collect());
    let paid = t
        .paid
        .as_ref()
        .map(|cost| format!("{} giving {}", arcs(&cost.inputs), arcs(&cost.outputs)));
    format!(
        "{} {:?} urgent {} {} batch {} most {:?} generic {:?} said {}\n   in {}\n   read {}\n   out {}\n   guard {guards}\n   reset {resets}\n   move {transfers}\n   paid {paid:?}",
        t.kind,
        t.side,
        t.urgent,
        t.priority,
        t.batch,
        t.max_fires,
        t.generic.map(|(side, w)| format!("{side} {}", weight(w))),
        name(&t.label),
        arcs(&t.inputs),
        arcs(&t.reads),
        arcs(&t.outputs),
    )
}

/// The end of a name that tells apart moves named alike: a number in the whole net, letters on demand.
static TAIL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:#(?:[0-9]+|[WUBRGC]+))+$").expect("a pattern"));

fn stem(id: &str) -> String {
    name(&TAIL.replace(id, ""))
}

fn by_name<'a>(moves: impl Iterator<Item = &'a Transition>) -> BTreeMap<String, String> {
    let moves: Vec<&Transition> = moves.collect();
    let mut alike: BTreeMap<String, usize> = BTreeMap::new();
    for t in &moves {
        *alike.entry(stem(&t.id)).or_insert(0) += 1;
    }
    // the pieces that keep a new legend from leaving are only numbered: such a move is known by what it does
    moves
        .into_iter()
        .map(|t| match t.id.split_once('!') {
            Some((stem, _)) if t.id.starts_with("legend:") => {
                (format!("{} !{}", name(stem), text(t)), text(t))
            }
            _ if alike[&stem(&t.id)] > 1 => (format!("{} #{}", stem(&t.id), text(t)), text(t)),
            _ => (stem(&t.id), text(t)),
        })
        .collect()
}

/// What the tables of `made`, written for some states, lack of those of the whole net, or name of a model kind.
fn tables(made: &PetriNet, full: &PetriNet, most: usize) -> Vec<String> {
    let mut out = vec![];
    let fits = |text: &str| letters(text) <= most;
    let kinds = |net: &PetriNet| -> BTreeMap<String, String> {
        let of = |((side, kind), info): (&(Sym, Sym), &Kind)| {
            let held: Vec<Sym> = info.keywords.iter().collect();
            let parents: Vec<String> = info.parents.iter().map(|p| name(p)).collect();
            let body = format!(
                "{} {} {held:?} root {:?}",
                info.power,
                info.toughness,
                parents.last()
            );
            (format!("{side} {}", name(kind)), body)
        };
        net.kinds.iter().map(of).collect()
    };
    let pairs = |net: &PetriNet| -> BTreeMap<String, String> {
        let of = |(pair, (side, kind)): (&Sym, &(Sym, Sym))| {
            (name(pair), format!("{side} {}", name(kind)))
        };
        net.pairs.iter().map(of).collect()
    };
    let steps = |net: &PetriNet| -> BTreeMap<String, String> {
        let of = |(mark, ids): (&Sym, &Vec<Sym>)| {
            let mut ids: Vec<String> = ids.iter().map(|id| stem(id)).collect();
            ids.sort();
            (name(mark), ids.join(" | "))
        };
        net.resolvers.iter().map(of).collect()
    };
    for (what, a, b) in [
        ("kind", kinds(made), kinds(full)),
        ("pair", pairs(made), pairs(full)),
        ("resolver", steps(made), steps(full)),
    ] {
        for (key, held) in b.iter().filter(|(key, _)| fits(key)) {
            match a.get(key) {
                Some(mine) if mine == held => {}
                mine => out.push(format!(
                    "  {what} {key}\n    made {mine:?}\n    whole {held}"
                )),
            }
        }
    }
    let places: BTreeSet<String> = made.places.keys().map(|p| name(p)).collect();
    let lost = full.places.keys().map(|p| name(p));
    let lost = lost.filter(|p| fits(p) && !places.contains(p));
    out.extend(lost.map(|p| format!("  place {p}")));
    let named = |what: &str, text: String| {
        let at = text.find(deepdeck_net::kinds::ANY)?;
        let from = (0..=at.saturating_sub(80))
            .rev()
            .find(|i| text.is_char_boundary(*i))?;
        let shown: String = text[from..].chars().take(160).collect();
        Some(format!("  a model kind left in {what}: {shown}"))
    };
    out.extend(made.transitions.values().filter_map(|t| {
        named(
            "a move",
            format!("{} {:?}", t.to_ir().repr(), t.last_resort),
        )
    }));
    let rest = [
        ("places", format!("{:?}", made.places.keys())),
        ("cards", format!("{:?}", made.cards)),
        (
            "counted",
            format!(
                "{:?} {:?} {:?}",
                made.counted, made.counted_per, made.count_unborn
            ),
        ),
        ("arrivals", format!("{:?}", made.arrivals)),
        (
            "asks",
            format!("{:?} {:?} {:?}", made.asks, made.aimless, made.needs_stack),
        ),
        (
            "per cast",
            format!("{:?} {:?}", made.per_cast, made.cast_counts),
        ),
        (
            "the rest",
            format!(
                "{:?} {:?} {:?} {:?}",
                made.shields, made.fired_once, made.equipment, made.poison_keywords
            ),
        ),
    ];
    out.extend(
        rest.into_iter()
            .filter_map(|(what, text)| named(what, text)),
    );
    out
}

/// The moves written on demand against those of the whole net, with at most `most` protections on one creature.
pub fn compare(what: &str, mine: &[Ir], theirs: &[Ir], most: usize) -> usize {
    let short = Arc::new(build_short_net(
        mine,
        theirs,
        false,
        0,
        None,
        &Breath::default(),
    ));
    let models = Arc::new(Models::new(&short).expect("a protection is given"));
    let made = written_for(&short, &models, &models.every(most as u32));
    let written = &made.transitions;
    let full = build_written_net(mine, theirs, most);
    // left out: one more protection than the whole net has, and one the creature has already (it changes nothing)
    let useless = |t: &Transition| {
        let gives = t.told(GIVES).text();
        let had = name(t.told("kind").text());
        !gives.is_empty()
            && RUN
                .find(&had)
                .is_some_and(|m| gives.chars().all(|c| m.as_str()[12..].contains(c)))
    };
    let kept = |t: &&Transition| {
        !useless(t) && letters(&t.id) <= most && t.outputs.iter().all(|(p, _)| letters(p) <= most)
    };
    let (a, b) = (
        by_name(written.values().map(|t| &**t).filter(kept)),
        by_name(full.transitions.values().map(|t| &**t)),
    );
    let mut wrong = 0;
    // by family: a sample of each
    let mut families: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let mut tell = |line: String| {
        wrong += 1;
        let head = line.lines().next().unwrap_or("").replace("opponent", "me");
        let family = RUN.replace_all(&head, "+P").into_owned();
        families.entry(family).or_insert((0, line)).0 += 1;
    };
    for (id, held) in &b {
        match a.get(id) {
            None => tell(format!("  missing {id}\n   {held}")),
            Some(other) if other != held => {
                let (x, y): (Vec<&str>, Vec<&str>) =
                    (other.lines().collect(), held.lines().collect());
                tell(format!(
                    "  differs {id}\n    on demand: {:#?}\n    whole net: {:#?}",
                    x.iter().filter(|l| !y.contains(l)).collect::<Vec<_>>(),
                    y.iter().filter(|l| !x.contains(l)).collect::<Vec<_>>(),
                ));
            }
            _ => {}
        }
    }
    for (id, held) in &a {
        if !b.contains_key(id) {
            tell(format!("  too many {id}\n   {held}"));
        }
    }
    for line in tables(&made, &full, most) {
        tell(line);
    }
    let mut families: Vec<_> = families.into_values().collect();
    families.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    for (n, line) in families.iter().take(40) {
        say(&format!(
            "[{n}]{}",
            line.chars().take(4000).collect::<String>()
        ));
    }
    say(&format!(
        "{what}, {most} protections: {} moves in the net, {} with the states, {} in the whole net, {wrong} differ",
        short.transitions.len(),
        a.len(),
        b.len()
    ));
    wrong
}
