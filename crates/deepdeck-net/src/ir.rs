//! The Engine's IR as the card readers see it: Python's `Mapping[str, Any]` values.
//!
//! `get` never fails: a missing key, or a key asked of something that is no mapping, is `Ir::Null`. So
//! `(x.get("a") or {}).get("b")` is `x.get("a").get("b")`, and `for e in x.get("effects") or []` is
//! `for e in x.get("effects").items()`. Equality is Python's (`1 == 1.0 == True`, a mapping whatever its
//! order, a list never a tuple). `ident` is Python's `id(node)`: a clone shares it; keep the node while
//! its ident is held, as Python does.

use crate::expr::Expr;
use crate::pynum::{float_repr, json_str, str_repr};
use crate::sym::Sym;
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub enum Ir {
    #[default]
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(Sym),
    List(Arc<Vec<Ir>>),
    Tuple(Arc<Vec<Ir>>),
    Map(Arc<Vec<(Sym, Ir)>>),
    /// A weight kept in a provenance.
    Expr(Expr),
}

pub static NULL: Ir = Ir::Null;

impl Ir {
    /// A JSON document, its keys in the order they are written.
    pub fn parse(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    /// `{key: value, ...}`: a key given twice keeps its first place and its last value.
    pub fn map<K: Into<Sym>, V: Into<Ir>>(entries: impl IntoIterator<Item = (K, V)>) -> Self {
        let mut out: Vec<(Sym, Ir)> = Vec::new();
        for (key, value) in entries {
            put(&mut out, key.into(), value.into());
        }
        Self::Map(Arc::new(out))
    }

    pub fn empty() -> Self {
        Self::Map(Arc::default())
    }

    pub fn list<V: Into<Ir>>(items: impl IntoIterator<Item = V>) -> Self {
        Self::List(Arc::new(items.into_iter().map(Into::into).collect()))
    }

    pub fn tuple<V: Into<Ir>>(items: impl IntoIterator<Item = V>) -> Self {
        Self::Tuple(Arc::new(items.into_iter().map(Into::into).collect()))
    }

    /// `x.get(key)`; `Null` when it is not there, or `x` is no mapping.
    pub fn get(&self, key: &str) -> &Ir {
        self.find(key).unwrap_or(&NULL)
    }

    /// `x[key]` when `key in x` (a key may hold `None`).
    pub fn find(&self, key: &str) -> Option<&Ir> {
        self.entries()
            .iter()
            .find(|(k, _)| k.as_str() == key)
            .map(|(_, v)| v)
    }

    pub fn has(&self, key: &str) -> bool {
        self.find(key).is_some()
    }

    /// `{**x, key: value}`.
    pub fn with(&self, key: impl Into<Sym>, value: impl Into<Ir>) -> Self {
        let mut out = self.entries().to_vec();
        put(&mut out, key.into(), value.into());
        Self::Map(Arc::new(out))
    }

    /// `{**x, **other}`.
    pub fn merged(&self, other: &Ir) -> Self {
        let mut out = self.entries().to_vec();
        for (key, value) in other.entries() {
            put(&mut out, *key, value.clone());
        }
        Self::Map(Arc::new(out))
    }

    /// The mapping without these keys.
    pub fn without(&self, keys: &[&str]) -> Self {
        Self::Map(Arc::new(
            self.entries()
                .iter()
                .filter(|(k, _)| !keys.contains(&k.as_str()))
                .cloned()
                .collect(),
        ))
    }

    /// The entries of a mapping, in order; none for anything else.
    pub fn entries(&self) -> &[(Sym, Ir)] {
        if let Self::Map(entries) = self {
            entries
        } else {
            &[]
        }
    }

    /// The items of a list or a tuple; none for anything else (`x or []`).
    pub fn items(&self) -> &[Ir] {
        if let Self::List(items) | Self::Tuple(items) = self {
            items
        } else {
            &[]
        }
    }

    /// `isinstance(x, Mapping)`.
    pub fn is_map(&self) -> bool {
        matches!(self, Self::Map(_))
    }

    /// `isinstance(x, (list, tuple))`.
    pub fn is_list(&self) -> bool {
        matches!(self, Self::List(_) | Self::Tuple(_))
    }

    pub fn is_str(&self) -> bool {
        matches!(self, Self::Str(_))
    }

    /// `isinstance(x, (int, float))`: a bool is one, as in Python.
    pub fn is_number(&self) -> bool {
        matches!(self, Self::Bool(_) | Self::Int(_) | Self::Float(_))
    }

    /// `x is None`.
    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    /// `bool(x)`.
    pub fn truthy(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(b) => *b,
            Self::Int(n) => *n != 0,
            Self::Float(x) => *x != 0.0,
            Self::Str(s) => !s.is_empty(),
            Self::List(items) | Self::Tuple(items) => !items.is_empty(),
            Self::Map(entries) => !entries.is_empty(),
            Self::Expr(_) => true,
        }
    }

    /// `x or other`.
    pub fn or<'a>(&'a self, other: &'a Ir) -> &'a Ir {
        if self.truthy() { self } else { other }
    }

    pub fn sym(&self) -> Option<Sym> {
        if let Self::Str(s) = self {
            Some(*s)
        } else {
            None
        }
    }

    /// The text of a str, "" for anything else.
    pub fn text(&self) -> &'static str {
        if let Self::Str(s) = self {
            s.as_str()
        } else {
            ""
        }
    }

    /// `x.get("kind")` as text.
    pub fn kind(&self) -> &'static str {
        self.get("kind").text()
    }

    /// `float(x)` of a number (or of a text that reads as one); None otherwise.
    pub fn num(&self) -> Option<f64> {
        match self {
            Self::Bool(b) => Some(f64::from(u8::from(*b))),
            Self::Int(n) => Some(*n as f64),
            Self::Float(x) => Some(*x),
            Self::Str(s) => s.trim().parse().ok(),
            _ => None,
        }
    }

    pub fn expr(&self) -> Option<Expr> {
        if let Self::Expr(e) = self {
            Some(*e)
        } else {
            None
        }
    }

    /// `id(x)`: 0 for a value that is no container.
    pub fn ident(&self) -> usize {
        match self {
            Self::List(items) | Self::Tuple(items) => Arc::as_ptr(items) as usize,
            Self::Map(entries) => Arc::as_ptr(entries) as usize,
            _ => 0,
        }
    }

    /// `str(x)`.
    pub fn py_str(&self) -> String {
        if let Self::Str(s) = self {
            s.to_string()
        } else {
            self.repr()
        }
    }

    /// `repr(x)`.
    pub fn repr(&self) -> String {
        let mut out = String::new();
        self.write_repr(&mut out);
        out
    }

    fn write_repr(&self, out: &mut String) {
        let row = |items: &[Ir], open: char, close: &str, out: &mut String| {
            out.push(open);
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                item.write_repr(out);
            }
            out.push_str(close);
        };
        match self {
            Self::Null => out.push_str("None"),
            Self::Bool(b) => out.push_str(if *b { "True" } else { "False" }),
            Self::Int(n) => out.push_str(&n.to_string()),
            Self::Float(x) => out.push_str(&float_repr(*x)),
            Self::Str(s) => out.push_str(&str_repr(s)),
            Self::List(items) => row(items, '[', "]", out),
            Self::Tuple(items) => row(items, '(', if items.len() == 1 { ",)" } else { ")" }, out),
            Self::Map(entries) => {
                out.push('{');
                for (i, (key, value)) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(&str_repr(key));
                    out.push_str(": ");
                    value.write_repr(out);
                }
                out.push('}');
            }
            Self::Expr(e) => out.push_str(&e.repr()),
        }
    }

    /// `json.dumps(x, sort_keys=sorted)`.
    pub fn json(&self, sorted: bool) -> String {
        let mut out = String::new();
        self.write_json(sorted, &mut out);
        out
    }

    fn write_json(&self, sorted: bool, out: &mut String) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Self::Int(n) => out.push_str(&n.to_string()),
            Self::Float(x) if x.is_infinite() => {
                out.push_str(if *x > 0.0 { "Infinity" } else { "-Infinity" })
            }
            Self::Float(x) if x.is_nan() => out.push_str("NaN"),
            Self::Float(x) => out.push_str(&float_repr(*x)),
            Self::Str(s) => out.push_str(&json_str(s)),
            Self::List(items) | Self::Tuple(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    item.write_json(sorted, out);
                }
                out.push(']');
            }
            Self::Map(entries) => {
                let mut held: Vec<&(Sym, Ir)> = entries.iter().collect();
                if sorted {
                    held.sort_by_key(|(key, _)| *key);
                }
                out.push('{');
                for (i, (key, value)) in held.into_iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(&json_str(key));
                    out.push_str(": ");
                    value.write_json(sorted, out);
                }
                out.push('}');
            }
            Self::Expr(e) => out.push_str(&json_str(&e.repr())),
        }
    }

    /// Every mapping below this value and itself, a parent before its children, in document order
    /// (`cast_profile._walk`).
    pub fn walk(&self) -> Vec<&Ir> {
        let mut out = Vec::new();
        self.walk_into(&mut out);
        out
    }

    fn walk_into<'a>(&'a self, out: &mut Vec<&'a Ir>) {
        match self {
            Self::Map(entries) => {
                out.push(self);
                entries.iter().for_each(|(_, value)| value.walk_into(out));
            }
            Self::List(items) | Self::Tuple(items) => {
                items.iter().for_each(|item| item.walk_into(out))
            }
            _ => {}
        }
    }
}

fn put(out: &mut Vec<(Sym, Ir)>, key: Sym, value: Ir) {
    match out.iter_mut().find(|(k, _)| *k == key) {
        Some((_, held)) => *held = value,
        None => out.push((key, value)),
    }
}

impl PartialEq for Ir {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Null, Self::Null) => true,
            (Self::Str(a), Self::Str(b)) => a == b,
            (Self::List(a), Self::List(b)) | (Self::Tuple(a), Self::Tuple(b)) => {
                Arc::ptr_eq(a, b) || a == b
            }
            (Self::Map(a), Self::Map(b)) => {
                Arc::ptr_eq(a, b)
                    || a.len() == b.len()
                        && a.iter().all(|(k, v)| {
                            b.iter().find(|(j, _)| j == k).is_some_and(|(_, w)| v == w)
                        })
            }
            (Self::Expr(a), Self::Expr(b)) => a == b,
            _ if self.is_number() && other.is_number() => self.num() == other.num(),
            _ => false,
        }
    }
}
impl Eq for Ir {}
impl Hash for Ir {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            Self::Null => state.write_u8(0),
            Self::Bool(_) | Self::Int(_) | Self::Float(_) => {
                state.write_u64((self.num().unwrap_or_default() + 0.0).to_bits());
            }
            Self::Str(s) => s.hash(state),
            Self::List(items) | Self::Tuple(items) => items.hash(state),
            Self::Map(entries) => state.write_usize(entries.len()),
            Self::Expr(e) => e.hash(state),
        }
    }
}
impl PartialEq<str> for Ir {
    fn eq(&self, other: &str) -> bool {
        matches!(self, Self::Str(s) if s.as_str() == other)
    }
}
impl PartialEq<&str> for Ir {
    fn eq(&self, other: &&str) -> bool {
        *self == **other
    }
}

impl From<Sym> for Ir {
    fn from(s: Sym) -> Self {
        Self::Str(s)
    }
}
impl From<&str> for Ir {
    fn from(s: &str) -> Self {
        Self::Str(s.into())
    }
}
impl From<String> for Ir {
    fn from(s: String) -> Self {
        Self::Str(s.into())
    }
}
impl From<bool> for Ir {
    fn from(b: bool) -> Self {
        Self::Bool(b)
    }
}
impl From<i64> for Ir {
    fn from(n: i64) -> Self {
        Self::Int(n)
    }
}
impl From<usize> for Ir {
    fn from(n: usize) -> Self {
        Self::Int(n as i64)
    }
}
impl From<f64> for Ir {
    fn from(x: f64) -> Self {
        Self::Float(x)
    }
}
impl From<Expr> for Ir {
    fn from(e: Expr) -> Self {
        Self::Expr(e)
    }
}
impl From<&Ir> for Ir {
    fn from(x: &Ir) -> Self {
        x.clone()
    }
}
impl<T: Into<Ir>> From<Vec<T>> for Ir {
    fn from(items: Vec<T>) -> Self {
        Self::list(items)
    }
}
impl<T: Into<Ir>> From<Option<T>> for Ir {
    fn from(x: Option<T>) -> Self {
        x.map_or(Self::Null, Into::into)
    }
}

/// `ir!({"kind": "integer", "value": 1.0})`: a mapping; `ir!({..base, "key": value})` is `{**base, "key": value}`.
#[macro_export]
macro_rules! ir {
    ({}) => { $crate::ir::Ir::empty() };
    ({ .. $base:expr $(, $key:literal : $value:expr)* $(,)? }) => {
        $crate::ir::Ir::clone(&$base)$(.with($key, $value))*
    };
    ({ $($key:literal : $value:expr),+ $(,)? }) => {
        $crate::ir::Ir::empty()$(.with($key, $value))+
    };
    ([ $($value:expr),* $(,)? ]) => {
        $crate::ir::Ir::List(std::sync::Arc::new(vec![$($crate::ir::Ir::from($value)),*]))
    };
}

struct IrVisitor;

impl<'de> Visitor<'de> for IrVisitor {
    type Value = Ir;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_unit<E>(self) -> Result<Ir, E> {
        Ok(Ir::Null)
    }
    fn visit_none<E>(self) -> Result<Ir, E> {
        Ok(Ir::Null)
    }
    fn visit_bool<E>(self, b: bool) -> Result<Ir, E> {
        Ok(Ir::Bool(b))
    }
    fn visit_i64<E>(self, n: i64) -> Result<Ir, E> {
        Ok(Ir::Int(n))
    }
    fn visit_u64<E>(self, n: u64) -> Result<Ir, E> {
        Ok(i64::try_from(n).map_or(Ir::Float(n as f64), Ir::Int))
    }
    fn visit_f64<E>(self, x: f64) -> Result<Ir, E> {
        Ok(Ir::Float(x))
    }
    fn visit_str<E>(self, s: &str) -> Result<Ir, E> {
        Ok(Ir::from(s))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Ir, A::Error> {
        let mut out = Vec::new();
        while let Some(item) = seq.next_element()? {
            out.push(item);
        }
        Ok(Ir::List(Arc::new(out)))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Ir, A::Error> {
        let mut out = Vec::new();
        while let Some((key, value)) = map.next_entry::<String, Ir>()? {
            put(&mut out, key.into(), value);
        }
        Ok(Ir::Map(Arc::new(out)))
    }
}

impl<'de> Deserialize<'de> for Ir {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(IrVisitor)
    }
}
