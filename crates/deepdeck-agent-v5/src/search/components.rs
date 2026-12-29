//! Port of `components.py`: the one component v5 builds by name.
//!
//! The search, the policy and the arbiter of the registry belong to the proof search (not ported); `race-v1` and
//! `first-to-win-v1` are the readers of earlier Playbooks.

use crate::search::seat::Seat;
use crate::search::win_share::WinShare;
use std::rc::Rc;

/// `components.py:250`: `EVALUATORS["win-share-v1"]`. `clock`: `time.perf_counter`.
pub fn win_share_v1(search: Rc<Seat>, clock: Rc<dyn Fn() -> f64>) -> WinShare {
    WinShare::new(search, None, clock)
}
