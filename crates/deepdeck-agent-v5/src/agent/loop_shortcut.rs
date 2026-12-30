//! Port of `loop_shortcut.py`: answers to the Engine's loop-shortcut decisions, and what one cycle brings; with
//! `oracle_ai/decision_choices.py`'s fixed policy for them.
//!
//! `CastPile` is not ported: v5 never makes one (`loop_shortcut_response` is called with the meter alone).

use crate::agent::decision::{Decision, mapping, played, whole};
use deepdeck_net::pynum::{first_max, floor_div};
use deepdeck_net::{Ir, Map, Set, Sym};

pub const PROPOSE_LOOP_SHORTCUT: &str = "proposeLoopShortcut";
pub const LOOP_SHORTCUT_ITERATIONS: &str = "loopShortcutIterations";
pub const LOOP_SHORTCUT_ACCEPTED_ITERATIONS: &str = "loopShortcutAcceptedIterations";
pub const LOOP_SHORTCUT_BREAKPOINTS: &str = "loopShortcutBreakpoints";
/// How many more times an action the Engine has seen may be taken: asked when that action is chosen again.
pub const LOOP_ITERATIONS: &str = "loopIterations";
/// The `loopKind` of a shortcut that only passes, so the objects on the stack resolve.
pub const RESOLVING_LOOP: &str = "resolving";
/// The `loopKind` of a loop that starts and ends with an empty stack.
const EMPTY_STACK: &str = "emptyStack";
/// The iterations all ran, or the Engine stopped at one that achieved nothing more.
pub const EXHAUSTED_STOPS: [&str; 2] = ["completed", "noFurtherEffect"];

/// `loop_shortcut.py:44`: what a loop can win or lose the game with, at one priority with an empty stack.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub life: i64,
    pub library: i64,
    pub opponents: Vec<i64>,
}

/// `loop_shortcut.py:53`
#[derive(Clone, Debug, Default)]
pub struct Loop {
    pub window: Vec<Ir>,
    pub seen: Vec<Seen>,
    /// The offered loop: its actions, and what one cycle takes from me and from each opponent.
    pub body: Set<Sym>,
    pub cost: Option<Seen>,
}

pub fn look(decision: &Decision) -> Option<Seen> {
    let players: Vec<&Ir> = decision.game.players().collect();
    let at = players
        .iter()
        .position(|p| *p.get("id").py_str() == *decision.player_id)?;
    let mine = players[at];
    let int = |value: Option<&Ir>| value.map_or(Some(0), whole);
    let library = mine.get("library");
    Some(Seen {
        life: int(mine.find("life"))?,
        library: if library.is_list() {
            library.items().len() as i64
        } else if library.truthy() {
            whole(library)?
        } else {
            0
        },
        opponents: players
            .iter()
            .enumerate()
            .filter(|(i, p)| *i != at && !p.get("hasLost").truthy())
            .map(|(_, p)| int(p.find("life")))
            .collect::<Option<_>>()?,
    })
}

/// What went from one position to the other, for me and for each opponent.
pub fn taken(before: &Seen, after: &Seen) -> Option<Seen> {
    (before.opponents.len() == after.opponents.len()).then(|| Seen {
        life: before.life - after.life,
        library: before.library - after.library,
        opponents: before
            .opponents
            .iter()
            .zip(&after.opponents)
            .map(|(b, a)| b - a)
            .collect(),
    })
}

/// The cycles that take every opponent's life before mine or my library runs out.
pub fn to_win(now: &Seen, cost: Option<&Seen>) -> Option<i64> {
    let cost =
        cost.filter(|c| !now.opponents.is_empty() && c.opponents.len() == now.opponents.len())?;
    if *cost.opponents.iter().min()? <= 0 {
        return None;
    }
    let cycles = now
        .opponents
        .iter()
        .zip(&cost.opponents)
        .map(|(left, per)| -floor_div(-left, *per))
        .max()?;
    if cycles * cost.life >= now.life && now.life > 0 || cycles * cost.library > now.library {
        return None;
    }
    Some(cycles)
}

/// The cycles that leave me alive with a card to draw; None: they cost me nothing.
pub fn affordable(now: &Seen, cost: &Seen) -> Option<i64> {
    let life = (cost.life > 0).then(|| floor_div(now.life - 1, cost.life));
    let library = (cost.library > 0).then(|| floor_div(now.library - 1, cost.library));
    life.into_iter().chain(library).min().map(|n| n.max(0))
}

/// `loop_shortcut.py:123`: what one cycle of the loop each player is repeating brings.
#[derive(Default)]
pub struct LoopMeter {
    pub loops: Map<Sym, Loop>,
}

impl LoopMeter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads a priority decision: the position, and the loop the Engine offers to shortcut.
    pub fn observe(&mut self, decision: &Decision) {
        if !decision.is("priority") {
            return;
        }
        let raw = &decision.game.raw;
        let offer = decision.first(PROPOSE_LOOP_SHORTCUT);
        let details = offer
            .as_ref()
            .map(|o| o.raw().get("decisions"))
            .filter(|d| d.is_map());
        if details.is_some_and(|d| d.find("loopKind").is_some_and(|k| *k != EMPTY_STACK)) {
            self.loops.shift_remove(&decision.player_id); // (what it brings still waits on the stack)
            return;
        }
        if raw.get("stack").truthy() {
            return;
        }
        let Some(seen) = look(decision) else { return };
        let window: Vec<Ir> = ["turnNumber", "step", "activePlayer"]
            .iter()
            .map(|k| raw.get(k).clone())
            .collect();
        let held = self
            .loops
            .entry(decision.player_id)
            .or_insert_with(|| Loop {
                window: window.clone(),
                ..Loop::default()
            });
        if held.window != window {
            *held = Loop {
                window,
                ..Loop::default()
            };
        }
        held.seen.push(seen.clone());
        let Some(details) = details else { return };
        let body: Set<Sym> = details
            .get("loopBody")
            .items()
            .iter()
            .map(|l| Sym::from(l.py_str()))
            .collect();
        if body != held.body {
            (held.body, held.cost) = (body, None);
        }
        let period = whole(details.get("loopPeriod"))
            .filter(|n| *n != 0)
            .unwrap_or(1) as usize;
        if held.seen.len() > period {
            held.cost = taken(&held.seen[held.seen.len() - 1 - period], &seen);
        }
    }

    /// The cycles that win, else those my life and library allow; None: no limit known.
    pub fn count(&self, decision: &Decision) -> Option<i64> {
        let (cost, now) = (
            self.loops.get(&decision.player_id)?.cost.as_ref()?,
            look(decision)?,
        );
        to_win(&now, Some(cost)).or_else(|| affordable(&now, cost))
    }

    /// The cycles that take every opponent's life before mine or my library runs out.
    pub fn lethal(&self, decision: &Decision) -> Option<i64> {
        to_win(
            &look(decision)?,
            self.loops.get(&decision.player_id)?.cost.as_ref(),
        )
    }

    /// The actions of the loop when one more cycle would lose me the game.
    pub fn too_long(&self, decision: &Decision) -> Set<Sym> {
        if decision.game.raw.get("stack").truthy() || self.count(decision) != Some(0) {
            return Set::default();
        }
        self.loops[&decision.player_id].body.clone()
    }

    /// The Engine replays cycles I do not see one by one: measure again from there.
    pub fn replayed(&mut self, decision: &Decision) {
        if let Some(held) = self.loops.get_mut(&decision.player_id) {
            held.seen.clear();
        }
    }
}

fn breakpoint_count(option: &Ir) -> i64 {
    let values = option.get("decisions").get(LOOP_SHORTCUT_BREAKPOINTS);
    if values.is_list() {
        values.items().len() as i64
    } else {
        -1
    }
}

/// Whether `player` already shortcut a loop to completion this turn.
pub fn loop_shortcut_exhausted(state: &Ir, player: &Ir) -> bool {
    let turn = state.get("turnNumber");
    for event in state
        .get("events")
        .items()
        .iter()
        .rev()
        .filter(|e| e.kind() == "loopShortcutCompleted")
    {
        let then = event.get("turnNumber");
        if !turn.is_null() && !then.is_null() && then != turn {
            return false;
        }
        let detail = mapping(event.get("detail"));
        if *detail.get("negotiation").get("loopKind") == RESOLVING_LOOP {
            continue; // it resolved a pile, no loop
        }
        let looper = detail
            .find("loopingPlayerId")
            .unwrap_or_else(|| event.get("playerId"));
        if looper == player && EXHAUSTED_STOPS.contains(&detail.get("stopReason").text()) {
            return true;
        }
    }
    false
}

/// The fixed answer to a loop-shortcut decision: the action, and the number it says.
pub fn loop_shortcut_policy_action(decision: &Ir, state: &Ir) -> Option<(Ir, Option<i64>)> {
    let options: Vec<&Ir> = decision
        .get("options")
        .items()
        .iter()
        .filter(|o| o.is_map())
        .collect();
    let first = *options.first()?;
    if let Some(proposal) = options.iter().find(|o| o.kind() == PROPOSE_LOOP_SHORTCUT) {
        let player = proposal
            .find("playerId")
            .or_else(|| decision.find("playerId"))
            .map_or_else(String::new, |p| p.py_str());
        let details = proposal.get("decisions");
        if *details.get("loopKind") != RESOLVING_LOOP
            && (matches!(details.get("loopMakesProgress"), Ir::Bool(false))
                || loop_shortcut_exhausted(state, &player.into()))
        {
            return None;
        }
        return Some(((*proposal).clone(), None));
    }
    let choice = decision.get("choice");
    let asked = choice.get("decisionId").text();
    if choice.kind() == "numberSelection"
        && [LOOP_SHORTCUT_ITERATIONS, LOOP_SHORTCUT_ACCEPTED_ITERATIONS].contains(&asked)
    {
        let value = choice
            .find("maximum")
            .or_else(|| choice.find("minimum"))
            .map_or(Some(0), whole)?;
        return Some((first.clone(), Some(value)));
    }
    if choice.kind() == "optionSelection" && asked == LOOP_SHORTCUT_BREAKPOINTS {
        // keep every breakpoint: the Engine lists that subset first
        let best = first_max(options.iter().copied(), |o| breakpoint_count(o))?;
        return Some((
            if breakpoint_count(best) > breakpoint_count(first) {
                best
            } else {
                first
            }
            .clone(),
            None,
        ));
    }
    None
}

/// Leave to take the action again as often as the Engine allows. It was just chosen, 0 would turn it into a pass, and the
/// number binds nobody: each time is chosen anew, on the position there is then.
pub fn repeats_allowed(decision: &Decision) -> Option<Ir> {
    let choice = decision.choice();
    if choice.kind() != "numberSelection" || *choice.get("decisionId") != LOOP_ITERATIONS {
        return None;
    }
    Some(decision.choose_number(choice.find("maximum").and_then(whole)?))
}

/// "Use this same answer for the remaining iterations?": never. Each one is chosen anew, on what there is then (another room,
/// a response that was not there).
pub fn asked_each_time(decision: &Decision) -> Option<Ir> {
    let step = decision
        .actions()
        .into_iter()
        .find(|action| *action.decisions().get("loopChoicePolicy") == "step")?;
    Some(decision.choose(&step))
}

/// The fixed loop-shortcut answer for `decision`, or None. With a `meter`, the count asked for is the one the loop needs or
/// can afford.
pub fn loop_shortcut_response(decision: &Decision, meter: Option<&mut LoopMeter>) -> Option<Ir> {
    let choice = decision.choice();
    let counting = *choice.get("decisionId") == LOOP_SHORTCUT_ITERATIONS;
    let (action, mut number) = loop_shortcut_policy_action(&decision.raw(), &decision.game.raw)?;
    if let Some(said) = number.filter(|_| counting) {
        let low = choice
            .find("minimum")
            .map_or(1, |v| whole(v).expect("a bound is a number"));
        if let Some(meter) = meter {
            if let Some(cycles) = meter.count(decision).filter(|n| *n != 0) {
                number = Some(low.max(said.min(cycles)));
            }
            meter.replayed(decision);
        }
    } else if action.kind() == PROPOSE_LOOP_SHORTCUT
        && meter.is_some_and(|m| !m.too_long(decision).is_empty())
    {
        return None;
    }
    let out = played(Sym::from(
        action.find("id").map_or_else(String::new, |id| id.py_str()),
    ));
    Some(match number {
        Some(n) => out.with("numberValue", n),
        None => out,
    })
}

// Not used by v5, not ported: _per_cycle, _Pile, CastPile, card_of, _resolves
