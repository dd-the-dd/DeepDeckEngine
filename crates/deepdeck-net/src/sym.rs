//! Interned strings: the place, transition, kind and card names.
//!
//! A `Sym` is one pointer to a process-wide entry. Two equal strings are one entry, so equality and
//! hashing read the pointer and `(Sym, Expr)`, an arc, is 16 bytes. Entries are never freed (they are
//! shared by every net of the process): `interned` says how many there are and what they weigh.
//!
//! Order is the *text's* (Python's `str` order by code point is UTF-8 byte order). The hash is by
//! address, so the iteration order of a plain `HashMap<Sym, _>` means nothing: use `IndexMap`
//! wherever Python relies on the order of a dict. A `Sym` is looked up by `Sym` (no `Borrow<str>`:
//! the hash is the address's, not the text's).

use crate::zones::BATTLEFIELD_ZONES;
use rustc_hash::{FxHashMap, FxHasher};
use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::sync::{LazyLock, Mutex, PoisonError};

const SHARDS: usize = 64;

#[derive(Default)]
struct Shard {
    entries: FxHashMap<&'static str, &'static Entry>,
    bytes: usize,
}

static TABLE: LazyLock<Vec<Mutex<Shard>>> =
    LazyLock::new(|| (0..SHARDS).map(|_| Mutex::default()).collect());

/// One interned string, with what every pass of the builder asks of a place's name (`zone:side:rest`), read once.
struct Entry {
    text: &'static str,
    /// Where the zone ends, and where the side does.
    zone: u32,
    side: u32,
    colons: u32,
    /// Its zone is one of `BATTLEFIELD_ZONES`.
    battlefield: bool,
}

impl Entry {
    fn new(text: &'static str) -> Self {
        let mut at = text
            .bytes()
            .enumerate()
            .filter(|(_, b)| *b == b':')
            .map(|(i, _)| i);
        let zone = at.next().unwrap_or(text.len());
        let side = at.next().unwrap_or(text.len());
        let short = |n: usize| u32::try_from(n).expect("a name");
        Self {
            text,
            zone: short(zone),
            side: short(side),
            colons: short(text.bytes().filter(|b| *b == b':').count()),
            battlefield: BATTLEFIELD_ZONES.contains(&&text[..zone]),
        }
    }
}

/// An interned string (Python's `str` wherever a name is meant).
#[derive(Clone, Copy)]
pub struct Sym(&'static Entry);

impl Sym {
    pub fn new(text: &str) -> Self {
        let mut hasher = FxHasher::default();
        text.hash(&mut hasher);
        let at = (hasher.finish() >> 40) as usize % SHARDS;
        let mut shard = TABLE[at].lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = shard.entries.get(text) {
            return Self(found);
        }
        let owned: &'static str = Box::leak(text.to_owned().into_boxed_str());
        let entry: &'static Entry = Box::leak(Box::new(Entry::new(owned)));
        shard.entries.insert(owned, entry);
        shard.bytes += owned.len() + size_of::<(&str, &Entry)>() + size_of::<Entry>();
        Self(entry)
    }

    pub fn as_str(self) -> &'static str {
        self.0.text
    }

    /// `text.split(':', 2)`: the zone, the side and the rest of a place; "" for what is missing.
    pub fn parts(self) -> (&'static str, &'static str, &'static str) {
        let Entry {
            text, zone, side, ..
        } = *self.0;
        let (zone, side) = (zone as usize, side as usize);
        let after = |at: usize| text.get(at + 1..).unwrap_or_default();
        (
            &text[..zone],
            text.get(zone + 1..side).unwrap_or_default(),
            after(side),
        )
    }

    /// `text.count(':')`.
    pub fn colons(self) -> usize {
        self.0.colons as usize
    }

    /// Whether its zone is one of `BATTLEFIELD_ZONES`.
    pub fn on_battlefield(self) -> bool {
        self.0.battlefield
    }

    /// A number of its own, for a key whose order means nothing.
    pub fn id(self) -> usize {
        std::ptr::from_ref(self.0) as usize
    }
}

/// How many strings are interned, and about how many bytes they take.
pub fn interned() -> (usize, usize) {
    TABLE.iter().fold((0, 0), |(n, b), shard| {
        let shard = shard.lock().unwrap_or_else(PoisonError::into_inner);
        (n + shard.entries.len(), b + shard.bytes)
    })
}

impl PartialEq for Sym {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}
impl Eq for Sym {}
impl Hash for Sym {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_usize(self.id());
    }
}
impl PartialOrd for Sym {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Sym {
    fn cmp(&self, other: &Self) -> Ordering {
        if self == other {
            Ordering::Equal
        } else {
            self.as_str().cmp(other.as_str())
        }
    }
}
impl Deref for Sym {
    type Target = str;
    fn deref(&self) -> &str {
        self.0.text
    }
}
impl AsRef<str> for Sym {
    fn as_ref(&self) -> &str {
        self.0.text
    }
}
impl fmt::Display for Sym {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.0.text)
    }
}
impl fmt::Debug for Sym {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}
impl PartialEq<str> for Sym {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}
impl PartialEq<&str> for Sym {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}
impl From<&str> for Sym {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}
impl From<&String> for Sym {
    fn from(text: &String) -> Self {
        Self::new(text)
    }
}
impl From<String> for Sym {
    fn from(text: String) -> Self {
        Self::new(&text)
    }
}

/// `sym!("mana:{side}:{color}")`: a formatted name, interned (Python's f-string).
#[macro_export]
macro_rules! sym {
    ($text:literal) => { $crate::sym::Sym::from(format!($text)) };
    ($text:literal, $($rest:tt)+) => { $crate::sym::Sym::from(format!($text, $($rest)+)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_taken_apart_as_its_text() {
        for text in [
            "",
            ":",
            "bf",
            "bf:",
            "bf:me",
            "bf:me:",
            "bf:me:Bear",
            "atk:me:Æther: the Card:x",
            "gy::Bear",
            ":me:Bear",
        ] {
            let name = Sym::new(text);
            let mut cut = text.splitn(3, ':');
            let mut next = || cut.next().unwrap_or_default();
            assert_eq!(name.parts(), (next(), next(), next()), "{text}");
            assert_eq!(name.colons(), text.matches(':').count(), "{text}");
            let zone = text.split(':').next().unwrap_or_default();
            assert_eq!(
                name.on_battlefield(),
                BATTLEFIELD_ZONES.contains(&zone),
                "{text}"
            );
        }
    }
}
