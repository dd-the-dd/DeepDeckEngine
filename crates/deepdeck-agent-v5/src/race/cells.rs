//! Which cards of a list can stand for one another where everybody sees them: two names are of one kind when exchanging them in the
//! graveyard and in exile leaves the moves of the net as they are. It is a symmetry of the game, and reading a card there by its
//! kind is exact, not an average.

use deepdeck_net::expr::Node;
use deepdeck_net::{Expr, PetriNet, Sym, Transition, sym};

/// Where a card everybody sees lies with a name of its own.
const PILES: [&str; 3] = ["gy", "exile", "keeps"];

type Rename<'a> = &'a dyn Fn(Sym) -> Sym;

fn weight(e: Expr, to: Rename) -> String {
    match e.node() {
        Node::Lin(lin) => {
            let terms = lin.terms.iter();
            let mut terms: Vec<String> = terms
                .map(|t| format!("{}*{}{}", t.coef, to(t.place), t.harmful))
                .collect();
            terms.sort_unstable();
            format!("({};{};{})", lin.constant, lin.floor, terms.join("+"))
        }
        Node::Unless(place, inner) => format!("[{}?{}]", to(*place), weight(*inner, to)),
        Node::Least(a, b) => format!("<{},{}>", weight(*a, to), weight(*b, to)),
    }
}

fn pile(place: Sym) -> bool {
    let mut parts = place.as_str().splitn(3, ':');
    let zone = parts.next().unwrap_or("");
    parts.nth(1).is_some() && PILES.contains(&zone)
}

/// All a move asks and does, whatever it is called. A named card it adds to a pile is its own affair: it says nothing of those
/// that lie there already.
fn said(t: &Transition, to: Rename) -> String {
    let takes = t.inputs.iter().any(|(p, _)| pile(*p));
    let arcs = |all: &[(Sym, Expr)], adds: bool| {
        let mut all: Vec<String> = all
            .iter()
            .map(|(p, w)| match adds && !takes && pile(*p) {
                true => weight(*w, to),
                false => format!("{}={}", to(*p), weight(*w, to)),
            })
            .collect();
        all.sort_unstable();
        all.join(",")
    };
    let list = |mut all: Vec<String>| {
        all.sort_unstable();
        all.join(",")
    };
    let guards = t.guards.iter();
    let guards = guards.map(|g| format!("{}{}{}", to(g.place), g.op.text(), weight(g.rhs, to)));
    let moved = t.transfers.iter();
    let moved = moved.map(|(a, b)| format!("{}>{}", to(*a), to(*b)));
    [
        format!(
            "{} {:?} {} {} {:?}",
            t.kind, t.side, t.urgent, t.priority, t.max_fires
        ),
        arcs(&t.inputs, false),
        arcs(&t.reads, false),
        arcs(&t.outputs, true),
        list(guards.collect()),
        list(moved.collect()),
        list(t.resets.iter().map(|p| to(*p).to_string()).collect()),
        t.generic
            .map_or(String::new(), |(q, w)| format!("{q}{}", weight(w, to))),
    ]
    .join("|")
}

/// By name of side `q`, its kind once it lies where everybody sees it. The names of `alone` are each of their own.
pub fn kinds(net: &PetriNet, q: Sym, names: &[Sym], alone: &[Sym]) -> Vec<u8> {
    let places: Vec<[Sym; 3]> = names
        .iter()
        .map(|c| PILES.map(|zone| sym!("{zone}:{q}:{c}")))
        .collect();
    let mut read: Vec<Vec<&Transition>> = vec![vec![]; names.len()];
    let same = |p: Sym| p;
    for t in net.transitions.values() {
        let told = std::cell::RefCell::new(vec![false; names.len()]);
        let marks = |p: Sym| {
            if pile(p)
                && let Some(k) = places.iter().position(|of| of.contains(&p))
            {
                told.borrow_mut()[k] = true;
            }
            p
        };
        said(t, &marks);
        let told = told.into_inner();
        for (k, _) in told.iter().enumerate().filter(|x| *x.1) {
            read[k].push(t);
        }
    }
    let comes = |k: usize, to: Rename| -> Vec<String> {
        let all = net.arrivals.get(&(q, names[k])).into_iter().flatten();
        let mut all: Vec<String> = all
            .map(|(p, w, zone)| format!("{}={}{zone:?}", to(*p), weight(*w, to)))
            .collect();
        all.sort_unstable();
        all
    };
    let alike = |a: usize, b: usize| {
        let swap = |p: Sym| {
            let at = |k: usize| places[k].iter().position(|x| *x == p);
            match (at(a), at(b)) {
                (Some(z), _) => places[b][z],
                (_, Some(z)) => places[a][z],
                _ => p,
            }
        };
        let mut all = read[a].clone();
        let more = read[b]
            .iter()
            .filter(|t| !read[a].iter().any(|s| s.id == t.id));
        all.extend(more);
        let told = |to: Rename| {
            let mut told: Vec<String> = all.iter().map(|t| said(t, to)).collect();
            told.sort_unstable();
            told
        };
        comes(a, &swap) == comes(b, &same) && told(&same) == told(&swap)
    };
    let mut out: Vec<u8> = vec![];
    for k in 0..names.len() {
        let own = alone.contains(&names[k]);
        let first = (0..k).find(|j| {
            !own && usize::from(out[*j]) == *j && !alone.contains(&names[*j]) && alike(*j, k)
        });
        out.push(first.unwrap_or(k) as u8);
    }
    out
}
