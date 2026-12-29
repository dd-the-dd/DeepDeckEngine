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

use rustc_hash::{FxHashMap, FxHasher};
use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::sync::{LazyLock, Mutex, PoisonError};

const SHARDS: usize = 64;

#[derive(Default)]
struct Shard {
    entries: FxHashMap<&'static str, &'static &'static str>,
    bytes: usize,
}

static TABLE: LazyLock<Vec<Mutex<Shard>>> =
    LazyLock::new(|| (0..SHARDS).map(|_| Mutex::default()).collect());

/// An interned string (Python's `str` wherever a name is meant).
#[derive(Clone, Copy)]
pub struct Sym(&'static &'static str);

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
        let entry: &'static &'static str = Box::leak(Box::new(owned));
        shard.entries.insert(owned, entry);
        shard.bytes += owned.len() + 3 * size_of::<&str>();
        Self(entry)
    }

    pub fn as_str(self) -> &'static str {
        self.0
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
        self.0
    }
}
impl AsRef<str> for Sym {
    fn as_ref(&self) -> &str {
        self.0
    }
}
impl fmt::Display for Sym {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.0)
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
