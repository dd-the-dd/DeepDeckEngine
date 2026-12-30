//! The Petri net of a deck pair, ported from DeepDeckLearner's `effect_graph` (commit `72f6521a`).
//!
//! The crate reads the Engine's compiled card rules and builds an executable net; it has no I/O, clock,
//! thread or environment inside: the caller gives the decks and a `stop::Breath`, and keeps the time.
//!
//! # Parity with the Python
//!
//! The Python net is the reference until the comparison (docs in the worktree's plan) says they agree.
//! The rules every ported file keeps:
//!
//! 1. **Floats.** The same operations in the same order. No sum is rearranged, `fold`ed in another order
//!    or fused. Python's `sum` starts at `0`; `max(a, b)`/`min(a, b)` return the first on a tie:
//!    `pynum::pymax`/`pymin`, never `f64::max`. `max(items, key=...)` keeps the first of the largest:
//!    `pynum::first_max` (`Iterator::max_by` keeps the last).
//! 2. **Order.** A `dict`, a `Counter` and a `defaultdict` are a `Map` (insertion order), a `set` whose
//!    order can be seen is a `Set`. Writing a known key keeps its place; deleting is `shift_remove`, never
//!    `swap_remove`. Sorting names sorts their text (`Sym`'s `Ord`). `list.sort` and `sorted` are stable:
//!    `sort_by`, not `sort_unstable_by`, unless the key is whole.
//! 3. **A Python set of strings has no fixed order** (its hashes are salted per process). Where Python
//!    goes through one without sorting, any order is right: insertion order is taken here, and the place
//!    is noted in the port (`// set order`), for the comparison to know.
//! 4. **Numbers.** Python ints that may be large or negative are `i64`; `//` and `%` are
//!    `pynum::floor_div`/`modulo`; `round` is `round_int`/`round_to` (half to even, exact); a float in a
//!    name is `float_repr`, `:g` is `fmt_g`. An int and a float weight (`1`, `1.0`) are one here, where
//!    `repr` tells them apart in Python: Python may keep two moves `merge_duplicates` makes one here.
//! 5. **Chance.** `pyrandom::Random` gives `random.Random`'s numbers for the same seed.
//! 6. **Sharing.** Python's `replace(t, ...)` shares the lists it does not name until `net.add` copies
//!    them, and a `Transition` held in two tables is one object. Here a table holds ids, and
//!    `Moves::get_mut` changes the listed move. A guard whose right side is filled at the end of the build
//!    holds a ticket (`net::Guard::late`). A `definitions` entry is an `Ir`: `ident` is its `id`.
//! 7. **Exceptions.** `NetTooLarge` and `OutOfTime` are `stop::raise`, caught by `stop::catching`.
//!
//! # Memory
//!
//! Names (`Sym`) and weights (`Expr`) are pointers to shared entries that are never freed; two nets of the
//! same cards share them. `sym::interned` and `expr::kept` say what they take.

#[allow(unused, clippy::all)]
// while files are still to port: the last coder removes these two lines
pub mod build;
#[allow(unused, clippy::all)]
pub mod cards;
pub mod expr;
pub mod holdings;
pub mod ir;
pub mod kernel;
pub mod kinds;
pub mod marking;
pub mod moves;
pub mod net;
pub mod prune;
pub mod pynum;
pub mod pyrandom;
pub mod relax;
pub mod shields;
pub mod stop;
pub mod sym;
pub mod zones;

pub use expr::{Expr, constant, least, lin, tokens, unless};
pub use ir::Ir;
pub use kernel::Live;
pub use kinds::Kind;
pub use marking::{Marking, MarkingKey, marking_key};
pub use net::{Arcs, Family, Guard, Op, PetriNet, Transition};
pub use sym::Sym;

/// Python's `dict`: insertion order.
pub type Map<K, V> = indexmap::IndexMap<K, V, rustc_hash::FxBuildHasher>;
/// Python's `set`, in insertion order.
pub type Set<T> = indexmap::IndexSet<T, rustc_hash::FxBuildHasher>;
