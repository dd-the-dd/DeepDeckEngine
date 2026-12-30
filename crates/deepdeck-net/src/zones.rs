//! `petri_zones.py`: steps of the turn, zones of a permanent, place names.

use crate::expr::Expr;
use crate::ir::Ir;
use crate::sym;
use crate::sym::Sym;

pub const STEPS: [&str; 13] = [
    "untap",
    "upkeep",
    "draw",
    "main1",
    "beginCombat",
    "declareAttackers",
    "declareBlockers",
    "firstStrikeDamage",
    "combatDamage",
    "endCombat",
    "main2",
    "end",
    "cleanup",
];
pub fn is_priority_step(step: &str) -> bool {
    STEPS.contains(&step) && !matches!(step, "untap" | "cleanup")
}
/// `PRIORITY_STEPS`, in the order of the turn.
pub fn priority_steps() -> impl Iterator<Item = &'static str> {
    STEPS.into_iter().filter(|s| is_priority_step(s))
}
pub const SORCERY_STEPS: [&str; 2] = ["main1", "main2"];
pub const COLORS: &str = "WUBRGC";
/// The five colours, without colourless.
pub const WUBRG: &str = "WUBRG";

/// The Engine's step names to the control net's (`ENGINE_STEPS.get`).
pub fn engine_step(name: &str) -> Option<&'static str> {
    Some(match name {
        "untap" => "untap",
        "upkeep" => "upkeep",
        "draw" => "draw",
        "precombatMain" | "main1" => "main1",
        "beginCombat" | "beginningOfCombat" => "beginCombat",
        "declareAttackers" => "declareAttackers",
        "declareBlockers" => "declareBlockers",
        "combatDamage" => "combatDamage",
        "firstStrikeDamage" | "combatDamageFirstStrike" => "firstStrikeDamage",
        "endCombat" | "endOfCombat" => "endCombat",
        "postcombatMain" | "main2" => "main2",
        "end" | "endStep" | "endOfTurn" => "end",
        "cleanup" => "cleanup",
        _ => return None,
    })
}
/// Steps an Engine window may name but where the Engine gives no priority.
pub const UNOFFERED_STEPS: [&str; 1] = ["endOfCombat"];
/// The kinds of a player's own moves, made only with priority.
pub const PRIORITY_MOVES: [&str; 6] = ["cast", "land", "activate", "mana", "attack", "block"];

pub fn phase_place(player: &str, step: &str) -> Sym {
    sym!("phase:{player}:{step}")
}
pub fn sorcery_window(player: &str) -> Sym {
    sym!("window:sorcery:{player}")
}
pub fn instant_window(player: &str) -> Sym {
    sym!("window:instant:{player}")
}

pub const BATTLEFIELD_ZONES: [&str; 5] = ["bf", "tapped", "new", "atk", "blocking"];
pub const IN_PLAY_ZONES: [&str; 7] = ["bf", "tapped", "new", "atk", "blocking", "struck", "done"];
pub const IDLE_ZONES: [&str; 3] = ["bf", "tapped", "new"];
pub const COMBAT_ZONES: [&str; 4] = ["atk", "blocking", "struck", "done"];
pub const RETURNING: &str = "~returning:";
pub const SACRIFICE_ZONES: [&str; 5] = ["bf", "tapped", "new", "atk", "done"];
pub const BONUS_ZONES: [&str; 4] = ["boost", "tough", "boostEot", "toughEot"];
pub const COMBAT_SCRATCH: [&str; 17] = [
    "owedA",
    "owedB",
    "owedH",
    "help",
    "helped",
    "helpTough",
    "firstB",
    "fallen",
    "gone",
    "carried",
    "marked",
    "assigned",
    "takeLethal",
    "takeRest",
    "split",
    "pool",
    "blockedKind",
];
pub const KNOWN_DEPTH: usize = 3;
pub const KNOWN_DEPTH_CAP: usize = 8;

/// `_other`.
pub fn other(side: &str) -> &'static str {
    if side == "me" { "opponent" } else { "me" }
}

/// `_mirrored_place`: a place seen from the other player's side.
pub fn mirrored_place(place: &str) -> Sym {
    let parts: Vec<&str> = place
        .split(':')
        .map(|part| {
            if matches!(part, "me" | "opponent") {
                other(part)
            } else {
                part
            }
        })
        .collect();
    parts.join(":").into()
}

/// A target pick: the `moves` edge, how, what.
pub type Pick = (Ir, Sym, Sym);

/// `_mirrored_arcs`.
#[allow(clippy::type_complexity)]
pub fn mirrored_arcs(
    entry: &(Vec<(Sym, Expr)>, Vec<(Sym, Expr)>, Vec<Pick>),
) -> (Vec<(Sym, Expr)>, Vec<(Sym, Expr)>, Vec<Pick>) {
    let turned = |arcs: &[(Sym, Expr)]| arcs.iter().map(|(p, w)| (mirrored_place(p), *w)).collect();
    let end = |edge: &Ir, key: &str| mirrored_place(&edge.get(key).py_str());
    (
        turned(&entry.0),
        turned(&entry.1),
        entry
            .2
            .iter()
            .map(|(edge, how, what)| {
                (
                    edge.with("from", end(edge, "from"))
                        .with("to", end(edge, "to")),
                    *how,
                    *what,
                )
            })
            .collect(),
    )
}

/// The blockers of a pair place with their side, `pair:<side>:<attacker>:<side>:<blockers>`: the attacker's kind may have
/// a `:` of its own (`<kind>+protection:R`).
pub fn pair_blockers(pair: &'static str) -> &'static str {
    let Some((_, rest)) = pair
        .split_once(':')
        .and_then(|(_, rest)| rest.split_once(':'))
    else {
        return "";
    };
    [":me:", ":opponent:"]
        .iter()
        .filter_map(|side| rest.find(side))
        .min()
        .map_or("", |at| &rest[at + 1..])
}

/// `place.partition(":")[0]`.
pub fn zone_of(place: &str) -> &str {
    place.split_once(':').map_or(place, |(zone, _)| zone)
}
