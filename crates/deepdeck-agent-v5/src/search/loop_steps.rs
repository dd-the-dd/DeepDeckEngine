//! Port of `loop_steps.py` (82 live lines).

use crate::search::step::Step;
use deepdeck_net::pynum::{floor_div, pymax};
use deepdeck_net::{Set, Sym};

pub const LOOP: &str = "loop:";
pub const LOOP_MOVES: &str = " || ";
pub const LOOP_STEPS: &str = " ++ ";
pub const LOOP_TIMES: &str = "*";
pub const LOOP_K_MAX: i64 = 1024;
pub const ENGINE_WINDOW_ACTIONS: i64 = 512;
pub const ENGINE_LOOP_REPEATS: i64 = 100;
pub const LOOP_WINDOW_RESERVE: i64 = 32;
pub const ENGINE_SHORTCUT_CYCLES: i64 = 1000;
pub const ENGINE_LOOP_PERIOD: i64 = 4;
pub const SHORTCUT_SHOWN: i64 = 2;
pub const LOOP_REPLAY_WEIGHT: f64 = 0.05;
pub const NOT_PROMPTS: [&str; 15] = [
    "trigger", "draw", "discard", "delve", "hit", "strike", "die", "lose", "claim", "attach",
    "pass", "resolve", "putBack", "look", "offer",
];

/// `loop_steps.py:63`
#[derive(Clone, Debug)]
pub struct LoopBudget {
    pub window: i64,
    pub repeats: i64,
    pub decisions: Option<i64>,
    pub shortcut: i64,
    pub replay_weight: f64,
    pub unoffered: Set<Sym>,
}

impl Default for LoopBudget {
    fn default() -> Self {
        Self {
            window: ENGINE_WINDOW_ACTIONS - LOOP_WINDOW_RESERVE,
            repeats: ENGINE_LOOP_REPEATS,
            decisions: None,
            shortcut: 0,
            replay_weight: LOOP_REPLAY_WEIGHT,
            unoffered: Set::default(),
        }
    }
}

impl LoopBudget {
    pub fn manual(&self, cost: i64, repeated: i64) -> i64 {
        let (cost, repeated) = (cost.max(1), repeated.max(1));
        let mut k = floor_div(self.repeats + 1, repeated).min(floor_div(self.window, cost));
        if let Some(decisions) = self.decisions {
            k = k.min(floor_div(decisions, cost));
        }
        k.max(0)
    }
    pub fn shortcuts(&self, period: i64) -> bool {
        self.shortcut > 0 && 0 < period && period <= ENGINE_LOOP_PERIOD
    }
    pub fn cap(&self, cost: i64, repeated: i64, period: i64) -> i64 {
        let manual = self.manual(cost, repeated);
        if !self.shortcuts(period) || manual < SHORTCUT_SHOWN {
            return manual;
        }
        let cost = cost.max(1);
        let mut replayed = self.shortcut;
        if let Some(decisions) = self.decisions {
            let left = (decisions - SHORTCUT_SHOWN * cost) as f64;
            replayed =
                replayed.min((left / (cost as f64 * pymax(self.replay_weight, 1e-9))) as i64);
        }
        manual.max(SHORTCUT_SHOWN + replayed.max(0))
    }
}

pub fn loop_id(body: &[Vec<Step>]) -> Sym {
    let step = |s: &Step| {
        if s.times == 1 {
            s.transition.to_string()
        } else {
            format!("{}{LOOP_TIMES}{}", s.transition, s.times)
        }
    };
    let moves: Vec<String> = body
        .iter()
        .map(|m| m.iter().map(step).collect::<Vec<_>>().join(LOOP_STEPS))
        .collect();
    Sym::from(format!("{LOOP}{}", moves.join(LOOP_MOVES)))
}

pub fn loop_body(step_id: Sym) -> Vec<Vec<Step>> {
    let read = |part: &str| match part.rsplit_once(LOOP_TIMES) {
        Some((head, tail)) if !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()) => {
            Step {
                transition: Sym::new(head),
                times: tail.parse().unwrap_or(1),
            }
        }
        _ => Step::new(Sym::new(part)),
    };
    step_id.as_str()[LOOP.len()..]
        .split(LOOP_MOVES)
        .map(|m| m.split(LOOP_STEPS).map(read).collect())
        .collect()
}

// Not used by v5, not ported: LoopBudget.__reduce__, LoopBudget.charge
