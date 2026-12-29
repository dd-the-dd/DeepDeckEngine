//! One text for one value, the same as `compare/canon.py` writes.
#![allow(dead_code)]

use deepdeck_net::expr::Node;
use deepdeck_net::pynum::{crc32, float_repr, json_str};
use deepdeck_net::{Expr, Guard, Ir, Marking, Sym, Transition};
use std::cell::RefCell;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};

pub fn number(x: f64) -> String {
    let x = x + 0.0;
    if x.is_nan() {
        "NaN".into()
    } else if x.is_infinite() {
        if x > 0.0 {
            "Infinity".into()
        } else {
            "-Infinity".into()
        }
    } else {
        float_repr(x)
    }
}

pub fn weight(e: Expr) -> String {
    match e.node() {
        Node::Lin(lin) => {
            let mut parts = Vec::new();
            if lin.constant != 0.0 || lin.terms.is_empty() {
                parts.push(number(lin.constant));
            }
            parts.extend(lin.terms.iter().map(|t| {
                format!(
                    "{}*[{}]{}",
                    number(t.coef),
                    t.place,
                    if t.harmful { "!" } else { "" }
                )
            }));
            let floor = if lin.floor == 0.0 {
                String::new()
            } else {
                format!(" (floor {})", number(lin.floor))
            };
            parts.join(" + ") + &floor
        }
        Node::Unless(place, inner) => format!("unless [{place}] then ({})", weight(*inner)),
        Node::Least(a, b) => format!("least({} | {})", weight(*a), weight(*b)),
    }
}

pub fn write(v: &Ir, out: &mut String) {
    match v {
        Ir::Null => out.push_str("null"),
        Ir::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Ir::Int(n) => out.push_str(&number(*n as f64)),
        Ir::Float(x) => out.push_str(&number(*x)),
        Ir::Str(s) => out.push_str(&json_str(s)),
        Ir::Expr(e) => out.push_str(&json_str(&weight(*e))),
        Ir::List(items) | Ir::Tuple(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(item, out);
            }
            out.push(']');
        }
        Ir::Map(entries) => {
            let mut held: Vec<&(Sym, Ir)> = entries.iter().collect();
            held.sort_by_key(|(key, _)| *key);
            out.push('{');
            for (i, (key, value)) in held.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&json_str(key));
                out.push(':');
                write(value, out);
            }
            out.push('}');
        }
    }
}

/// `[a, b, ...]` of values of several types.
pub fn row<const N: usize>(items: [Ir; N]) -> Ir {
    Ir::list(items)
}

pub fn text(e: Expr) -> Ir {
    weight(e).into()
}

pub fn arcs(held: &[(Sym, Expr)]) -> Ir {
    Ir::list(
        held.iter()
            .map(|(place, w)| row([Ir::Str(*place), text(*w)])),
    )
}

pub fn guard(g: &Guard) -> Ir {
    row([
        Ir::Str(g.place),
        g.op.text().into(),
        text(g.rhs),
        g.family.text().into(),
    ])
}

pub fn a_move(t: &Transition) -> Ir {
    let mut out: Vec<(&str, Ir)> = vec![("kind", Ir::Str(t.kind)), ("label", Ir::Str(t.label))];
    if let Some(side) = t.side {
        out.push(("side", Ir::Str(side)));
    }
    if let Some(card) = t.card {
        out.push(("card", Ir::Str(card)));
    }
    for (key, held) in [
        ("inputs", &t.inputs),
        ("reads", &t.reads),
        ("outputs", &t.outputs),
    ] {
        if !held.is_empty() {
            out.push((key, arcs(held)));
        }
    }
    if let Some((side, amount)) = t.generic {
        out.push(("generic", row([Ir::Str(side), text(amount)])));
    }
    if !t.guards.is_empty() {
        out.push(("guards", Ir::list(t.guards.iter().map(guard))));
    }
    if !t.resets.is_empty() {
        out.push(("resets", names(t.resets.iter().copied())));
    }
    if !t.transfers.is_empty() {
        out.push((
            "transfers",
            Ir::list(
                t.transfers
                    .iter()
                    .map(|(a, b)| row([Ir::Str(*a), Ir::Str(*b)])),
            ),
        ));
    }
    if let Some(most) = t.max_fires {
        out.push(("maxFires", most.into()));
    }
    if t.urgent {
        out.push(("urgent", true.into()));
    }
    if t.priority != 0 {
        out.push(("priority", i64::from(t.priority).into()));
    }
    if t.batch {
        out.push(("batch", true.into()));
    }
    if t.provenance.truthy() {
        out.push(("provenance", t.provenance.clone()));
    }
    Ir::map(out)
}

pub fn names(items: impl IntoIterator<Item = Sym>) -> Ir {
    Ir::list(items)
}

pub fn crc<S: AsRef<str>>(lines: impl IntoIterator<Item = S>) -> String {
    let mut all = String::new();
    for (i, line) in lines.into_iter().enumerate() {
        if i > 0 {
            all.push('\n');
        }
        all.push_str(line.as_ref());
    }
    format!("{:08x}", crc32(all.as_bytes()))
}

pub fn order_of(m: &Marking) -> Ir {
    crc(m.iter().filter(|(_, v)| *v != 0.0).map(|(p, _)| p.as_str())).into()
}

pub fn sum_of(m: &Marking) -> Ir {
    let mut held: Vec<(Sym, f64)> = m.iter().filter(|(_, v)| *v != 0.0).collect();
    held.sort_by_key(|(p, _)| *p);
    crc(held.into_iter().map(|(p, v)| format!("{p}={}", number(v)))).into()
}

pub fn delta(before: &Marking, after: &Marking) -> Ir {
    let gone = before
        .iter()
        .filter(|(p, v)| *v != 0.0 && after.at(*p) == 0.0)
        .map(|(p, _)| (p, 0.0));
    Ir::map(
        after
            .iter()
            .filter(|(p, v)| before.at(*p) != *v)
            .chain(gone),
    )
}

pub struct Out(BufWriter<File>);

impl Out {
    pub fn new(path: &str) -> Self {
        Self(BufWriter::with_capacity(
            1 << 20,
            File::create(path).unwrap_or_else(|e| panic!("{path}: {e}")),
        ))
    }
    pub fn put(&mut self, kind: &str, key: &str, value: &Ir, rank: usize) {
        let key = json_str(key);
        let mut line = format!("{kind}\t{}\t{rank}\t", &key[1..key.len() - 1]);
        write(value, &mut line);
        line.push('\n');
        self.0
            .write_all(line.as_bytes())
            .expect("the disk takes it");
    }
    /// `(key, value)` sorted by key, each with its rank.
    pub fn sorted(&mut self, kind: &str, rows: impl IntoIterator<Item = (String, Ir)>) {
        let mut held: Vec<(usize, (String, Ir))> = rows.into_iter().enumerate().collect();
        held.sort_by(|a, b| a.1.0.cmp(&b.1.0));
        for (rank, (key, value)) in held {
            self.put(kind, &key, &value, rank);
        }
    }
}

thread_local!(static TOLD: RefCell<String> = const { RefCell::new(String::new()) });

/// Panics are answers here: their message and line go to the record.
pub fn quiet() {
    std::panic::set_hook(Box::new(|info| {
        let said = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let at = info.location().map_or(String::new(), |l| {
            format!("{}:{}", l.file().replace('\\', "/"), l.line())
        });
        TOLD.with(|told| *told.borrow_mut() = format!("{at} {said}"));
    }));
}

pub fn guarded<T>(work: impl FnOnce() -> T) -> Result<T, String> {
    TOLD.with(|told| told.borrow_mut().clear());
    catch_unwind(AssertUnwindSafe(work)).map_err(|_| {
        TOLD.with(|told| {
            let said = told.borrow().clone();
            if said.is_empty() {
                "stopped".into()
            } else {
                said
            }
        })
    })
}

/// The value, or how it failed.
pub fn answer(work: impl FnOnce() -> Ir) -> Ir {
    guarded(work).unwrap_or_else(|said| Ir::map([("raised", Ir::from(said))]))
}

pub struct Record {
    pub kind: String,
    pub key: String,
    pub value: Ir,
}

/// The records of a file Python wrote (questions: positions, deals, inputs), one at a time.
pub fn records(path: &str) -> impl Iterator<Item = Record> {
    let file = BufReader::with_capacity(
        1 << 20,
        File::open(path).unwrap_or_else(|e| panic!("{path}: {e}")),
    );
    file.lines().map(|line| {
        let line = line.expect("a line of text");
        let mut parts = line.split('\t');
        let mut next = || parts.next().expect("a record's column");
        let (kind, key, _, value) = (next().to_owned(), next(), next(), next());
        let key = Ir::parse(&format!("\"{key}\"")).expect("a key").py_str();
        Record {
            kind,
            key,
            value: Ir::parse(value).expect("a record's value"),
        }
    })
}

/// A count: a whole number as it is, any other by its bits (a JSON reader may miss its last digit).
pub fn exact(v: &Ir) -> f64 {
    match v {
        Ir::Str(s) => f64::from_bits(u64::from_str_radix(s, 16).expect("a float's bits")),
        other => other.num().expect("a count"),
    }
}

/// `[[place, count], ...]`, in order.
pub fn marking(v: &Ir) -> Marking {
    v.items()
        .iter()
        .map(|pair| {
            (
                pair.items()[0].sym().expect("a place"),
                exact(&pair.items()[1]),
            )
        })
        .collect()
}

/// (deck a, deck b) of a pair's file.
pub fn decks(path: &str) -> (Vec<Ir>, Vec<Ir>) {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let pair = Ir::parse(&text).expect("a pair of decks");
    (
        pair.get("a").items().to_vec(),
        pair.get("b").items().to_vec(),
    )
}
