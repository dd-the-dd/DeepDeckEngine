//! Arc weights: `Lin`, `Unless`, `Least` of `petri_net.py`.
//!
//! An `Expr` is a pointer to a shared, never freed node: two equal weights are one node, so a move's arc
//! costs 16 bytes whatever its weight, and equality is the pointers'.

use crate::ir::Ir;
use crate::marking::Tokens;
use crate::pynum::{float_repr, pymax, pymin, str_repr};
use crate::sym::Sym;
use crate::{Map, Set};
use rustc_hash::{FxHashSet, FxHasher};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::{LazyLock, Mutex, PoisonError};

/// `(coef, place, harmful)`: a harmful term (a tax) is left out of the relaxed bound.
#[derive(Clone, Copy, Debug)]
pub struct Term {
    pub coef: f64,
    pub place: Sym,
    pub harmful: bool,
}

impl Term {
    fn bits(&self) -> (u64, Sym, bool) {
        (self.coef.to_bits(), self.place, self.harmful)
    }
}
impl PartialEq for Term {
    fn eq(&self, other: &Self) -> bool {
        self.bits() == other.bits()
    }
}
impl From<(f64, Sym, bool)> for Term {
    fn from((coef, place, harmful): (f64, Sym, bool)) -> Self {
        Self {
            coef,
            place,
            harmful,
        }
    }
}

/// `max(floor, constant + sum(coef * tokens))`.
#[derive(Debug)]
pub struct Lin {
    pub constant: f64,
    pub terms: Box<[Term]>,
    pub floor: f64,
}

#[derive(Debug)]
pub enum Node {
    Lin(Lin),
    /// `inner`, or 0 while `place` holds a token.
    Unless(Sym, Expr),
    /// The smaller of two weights.
    Least(Expr, Expr),
}

impl Hash for Node {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            Self::Lin(lin) => {
                state.write_u64(lin.constant.to_bits());
                state.write_u64(lin.floor.to_bits());
                lin.terms.iter().for_each(|t| t.bits().hash(state));
            }
            Self::Unless(place, inner) => (1u8, place, inner).hash(state),
            Self::Least(a, b) => (2u8, a, b).hash(state),
        }
    }
}
impl PartialEq for Node {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Lin(a), Self::Lin(b)) => {
                a.constant.to_bits() == b.constant.to_bits()
                    && a.floor.to_bits() == b.floor.to_bits()
                    && a.terms == b.terms
            }
            (Self::Unless(p, a), Self::Unless(q, b)) => p == q && a == b,
            (Self::Least(a, b), Self::Least(c, d)) => a == c && b == d,
            _ => false,
        }
    }
}
impl Eq for Node {}

#[derive(Clone, Copy)]
pub struct Expr(&'static Node);

const SHARDS: usize = 64;
static NODES: LazyLock<Vec<Mutex<FxHashSet<&'static Node>>>> =
    LazyLock::new(|| (0..SHARDS).map(|_| Mutex::default()).collect());

fn interned(node: Node) -> Expr {
    let mut hasher = FxHasher::default();
    node.hash(&mut hasher);
    let mut held = NODES[(hasher.finish() >> 40) as usize % SHARDS]
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(found) = held.get(&node) {
        return Expr(found);
    }
    let kept: &'static Node = Box::leak(Box::new(node));
    held.insert(kept);
    Expr(kept)
}

/// How many weights are kept.
pub fn kept() -> usize {
    NODES
        .iter()
        .map(|s| s.lock().unwrap_or_else(PoisonError::into_inner).len())
        .sum()
}

/// `Lin(constant, terms, floor)`.
pub fn lin<T: Into<Term>>(constant: f64, terms: impl IntoIterator<Item = T>, floor: f64) -> Expr {
    interned(Node::Lin(Lin {
        constant,
        terms: terms.into_iter().map(Into::into).collect(),
        floor,
    }))
}
/// `Unless(place, inner)`.
pub fn unless(place: Sym, inner: Expr) -> Expr {
    interned(Node::Unless(place, inner))
}
/// `Least(a, b)`.
pub fn least(a: Expr, b: Expr) -> Expr {
    interned(Node::Least(a, b))
}
/// `const(value)`.
pub fn constant(value: f64) -> Expr {
    lin(value, [] as [Term; 0], 0.0)
}
/// `tokens(place, coef)`.
pub fn tokens(place: Sym, coef: f64) -> Expr {
    lin(0.0, [(coef, place, false)], 0.0)
}
/// A constant that may be negative (`carried_const`).
pub fn carried_const(value: f64) -> Expr {
    lin(value, [] as [Term; 0], -1e9)
}
/// A bonus place's value, a malus included (`carried`).
pub fn carried(place: Sym) -> Expr {
    lin(0.0, [(1.0, place, false)], -1e9)
}

impl Expr {
    pub fn node(self) -> &'static Node {
        self.0
    }
    /// A number of its own, for a key whose order means nothing.
    pub fn id(self) -> usize {
        std::ptr::from_ref(self.0) as usize
    }
    pub fn as_lin(self) -> Option<&'static Lin> {
        if let Node::Lin(lin) = self.0 {
            Some(lin)
        } else {
            None
        }
    }
    /// `isinstance(w, Least)`.
    pub fn is_least(self) -> bool {
        matches!(self.0, Node::Least(..))
    }

    pub fn value<M: Tokens + ?Sized>(self, marking: &M) -> f64 {
        match self.0 {
            Node::Lin(lin) => {
                let mut total = lin.constant;
                for t in &lin.terms {
                    total += t.coef * marking.tokens(t.place);
                }
                pymax(lin.floor, total)
            }
            Node::Unless(place, inner) => {
                if marking.tokens(*place) > 0.0 {
                    0.0
                } else {
                    inner.value(marking)
                }
            }
            Node::Least(a, b) => pymin(a.value(marking), b.value(marking)),
        }
    }

    /// The optimistic value where each place lies between `lo` and `hi`.
    pub fn bound<H: Tokens + ?Sized, L: Tokens + ?Sized>(self, hi: &H, lo: &L, upper: bool) -> f64 {
        match self.0 {
            Node::Lin(lin) => {
                let mut total = lin.constant;
                for t in lin.terms.iter().filter(|t| !t.harmful) {
                    total += t.coef
                        * if (t.coef > 0.0) == upper {
                            hi.tokens(t.place)
                        } else {
                            lo.tokens(t.place)
                        };
                }
                pymax(lin.floor, total)
            }
            Node::Unless(place, inner) => {
                let held = if upper {
                    lo.tokens(*place)
                } else {
                    hi.tokens(*place)
                };
                if held > 0.0 {
                    0.0
                } else {
                    inner.bound(hi, lo, upper)
                }
            }
            Node::Least(a, b) => pymin(a.bound(hi, lo, upper), b.bound(hi, lo, upper)),
        }
    }

    /// The places whose growth moves the weight the optimistic way (up when `upper`).
    pub fn helpful(self, upper: bool) -> Set<Sym> {
        match self.0 {
            Node::Lin(lin) => lin
                .terms
                .iter()
                .filter(|t| !t.harmful && (t.coef > 0.0) == upper)
                .map(|t| t.place)
                .collect(),
            Node::Unless(_, inner) => inner.helpful(upper),
            Node::Least(a, b) => {
                let mut out = a.helpful(upper);
                out.extend(b.helpful(upper));
                out
            }
        }
    }

    /// `w.places()`: no tax and no `Unless` place (`reads` has them).
    pub fn places(self) -> Set<Sym> {
        let mut out = self.helpful(true);
        out.extend(self.helpful(false));
        out
    }

    /// `expr_reads`: every place the weight reads.
    pub fn reads(self) -> Set<Sym> {
        match self.0 {
            Node::Lin(lin) => lin.terms.iter().map(|t| t.place).collect(),
            Node::Unless(place, inner) => {
                let mut out = Set::from_iter([*place]);
                out.extend(inner.reads());
                out
            }
            Node::Least(a, b) => {
                let mut out = a.reads();
                out.extend(b.reads());
                out
            }
        }
    }

    /// The value of a weight that is a `Lin` with no term; None for any other.
    pub fn constant(self) -> Option<f64> {
        self.as_lin()
            .filter(|l| l.terms.is_empty())
            .map(|l| pymax(l.floor, l.constant))
    }

    /// `(w.constant() or 0.0) > 0`.
    pub fn needs(self) -> bool {
        self.constant().is_some_and(|v| v > 0.0)
    }

    /// `repr(w)` of the Python dataclass.
    pub fn repr(self) -> String {
        match self.0 {
            Node::Lin(l) => {
                let terms: Vec<String> = l
                    .terms
                    .iter()
                    .map(|t| {
                        format!(
                            "({}, {}, {})",
                            float_repr(t.coef),
                            str_repr(&t.place),
                            if t.harmful { "True" } else { "False" }
                        )
                    })
                    .collect();
                let comma = if terms.len() == 1 { "," } else { "" };
                format!(
                    "Lin(const={}, terms=({}{comma}), floor={})",
                    float_repr(l.constant),
                    terms.join(", "),
                    float_repr(l.floor)
                )
            }
            Node::Unless(place, inner) => {
                format!("Unless(place={}, inner={})", str_repr(place), inner.repr())
            }
            Node::Least(a, b) => format!("Least(a={}, b={})", a.repr(), b.repr()),
        }
    }

    /// `to_dict`.
    pub fn to_ir(self) -> Ir {
        match self.0 {
            Node::Lin(l) if l.terms.is_empty() => Ir::Float(l.constant),
            Node::Lin(l) => Ir::map([
                ("const", Ir::Float(l.constant)),
                ("floor", Ir::Float(l.floor)),
                (
                    "terms",
                    Ir::list(l.terms.iter().map(|t| {
                        let term =
                            Ir::map([("coef", Ir::Float(t.coef)), ("place", Ir::Str(t.place))]);
                        if t.harmful {
                            term.with("tax", true)
                        } else {
                            term
                        }
                    })),
                ),
            ]),
            Node::Unless(place, inner) => {
                Ir::map([("unless", Ir::Str(*place)), ("then", inner.to_ir())])
            }
            Node::Least(a, b) => Ir::map([("min", Ir::list([a.to_ir(), b.to_ir()]))]),
        }
    }

    /// `_bind_expr`: the placeholder places of `stats` replaced by their expressions (each a `Lin`).
    pub fn bound_to(self, stats: &Map<Sym, Expr>) -> Expr {
        match self.0 {
            Node::Lin(l) => {
                if !l.terms.iter().any(|t| stats.contains_key(&t.place)) {
                    return self;
                }
                let mut total = l.constant;
                let mut terms = Vec::new();
                for t in &l.terms {
                    match stats.get(&t.place).and_then(|e| e.as_lin()) {
                        Some(read) => {
                            total += t.coef * read.constant;
                            terms.extend(read.terms.iter().map(|r| Term {
                                coef: t.coef * r.coef,
                                ..*r
                            }));
                        }
                        None => terms.push(*t),
                    }
                }
                lin(total, terms, l.floor)
            }
            Node::Least(a, b) => least(a.bound_to(stats), b.bound_to(stats)),
            Node::Unless(place, inner) => unless(*place, inner.bound_to(stats)),
        }
    }
}

impl PartialEq for Expr {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}
impl Eq for Expr {}
impl Hash for Expr {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_usize(self.id());
    }
}
impl fmt::Debug for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.repr())
    }
}
