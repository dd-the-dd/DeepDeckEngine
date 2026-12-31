//! Port of `petri_build_effects.py`: an ability's effects as arcs.
//!
//! Owns `effect_arcs` (the inputs and outputs of one ability, read from the v1 graph's edges and from the rule), the
//! keywords an ability grants, and the variants of an effect on a target player.

use crate::build::combat_moves::shielded;
use crate::build::core::{Builder, EachDestroyed, TARGET_POWER, creatures};
use crate::build::declared::unread_condition;
use crate::build::mass_returns::mass_return;
use crate::build::time_counters::in_set_aside;
use crate::build::tools::{
    Entry, as_numbered, effect_at, one, path_of, rule_at, text_of, text_or, tok,
};
use crate::cards::face_down::FACE_DOWN;
use crate::cards::game_pieces::GIVEN_UP;
use crate::cards::graph::other;
use crate::cards::readers::{
    Dig, Exiled, FLAG_KEYWORDS, Give, LEAVE_EVENTS, OWN_REMOVALS, X_DECISION, amassed, animation,
    army_counters, bends_earth, controller_of_self, copied_keywords, counter_unless,
    counters_put_before, dig, earthbent, effect_paths, exiled_to_play, flashback_grants, found_by,
    gives, graveyard_keyword, is_type, keyword_on_target, keywords, kicker, kicker_branch,
    looked_cards, modal_effects, node_at, number, optional_cost, own_counter, permanent_types,
    read_in_flicker, sacrifices_itself, sacrifices_linked, searched_for, searches, selection_mode,
    sends_itself, shrink, swap, target_controllers, target_decision, target_power_life,
    target_pump, token_key, unless_escaped, walk_effects,
};
use crate::cards::repeated_process::{processes, read_process};
use crate::expr::{Term, carried_const};
use crate::kinds::{ANIMATED, granted, is_combat_keyword, protection_choices, register_kind};
use crate::net::{APPROX_PREFIX, BIG_GUARD, Paid};
use crate::zones::{BATTLEFIELD_ZONES, engine_step};
use crate::{Arcs, Expr, Ir, Map, Set, Sym, Transition, constant, ir, least, lin, sym, tokens};

/// Effects on a targeted creature the net plays (`expand_targets`).
const TARGET_EFFECTS: [&str; 8] = [
    "destroyPermanent",
    "exilePermanent",
    "returnToOwnersHand",
    "dealDamage",
    "tapPermanent",
    "gainControlPermanent",
    "damageByPower",
    "installLoseAllAbilities",
];
/// Larger than any arc an X-conditional branch gates (`x_gate`).
const X_GATE: f64 = 1e6;
/// The life points of a rounded half that have an arc each (`half_life`): exact up to twice as much life.
const HALVED: i32 = 20;
/// The cards of half a library that have an arc each (`half_library`).
const HALVED_CARDS: i32 = 50;

/// `OPPOSITE`.
fn opposite(op: &str) -> Option<&'static str> {
    Some(match op {
        ">=" => "<",
        "<" => ">=",
        ">" => "<=",
        "<=" => ">",
        "==" => "!=",
        "!=" => "==",
        _ => return None,
    })
}
/// `ENGINE_STEPS.get(str(step), str(step))`.
fn step_named(step: &Ir) -> Sym {
    let step = text_of(step);
    engine_step(&step).map_or(step, Sym::from)
}
/// The conditionals above the effect at `path`, outermost first: (depth, the node).
fn above(definition: &Ir, path: Sym) -> Vec<(usize, Ir)> {
    let parts: Vec<&str> = path.as_str().split('.').collect();
    (1..parts.len())
        .map(|depth| {
            (
                depth,
                node_at(definition.get("rules"), parts[..depth].join(".").into()),
            )
        })
        .filter(|(_, node)| node.kind() == "conditional")
        .collect()
}
/// `parts[depth].split("[", 1)[0]`: the branch of the conditional at `depth` the path takes.
fn branch_at(path: Sym, depth: usize) -> &'static str {
    path.as_str()
        .split('.')
        .nth(depth)
        .and_then(|part| part.split('[').next())
        .unwrap_or_default()
}
/// `(player.get("object") or {"kind": "self"}).get("kind") == "self"`.
fn of_self(player: &Ir) -> bool {
    let object = player.get("object");
    !object.truthy() || object.kind() == "self"
}
fn mine(kind: &str) -> bool {
    matches!(kind, "controllerOf" | "you")
}
fn theirs(kind: &str) -> bool {
    matches!(kind, "opponentsOf" | "opponent")
}
/// `rules[index] if 0 <= index < len(rules) and isinstance(rules[index], Mapping) else {}`.
fn rule_of(rules: &Ir, index: i64) -> Ir {
    usize::try_from(index)
        .ok()
        .and_then(|i| rules.items().get(i))
        .filter(|r| r.is_map())
        .cloned()
        .unwrap_or_else(Ir::empty)
}
/// A resource of the v1 graph: `str(x).split(":", 2)[1:]`.
fn resource_of(node: &Ir) -> (Sym, &'static str) {
    let mut it = node.text().splitn(3, ':').skip(1);
    (
        it.next().unwrap_or_default().into(),
        it.next().unwrap_or_default(),
    )
}

/// (target id, filter) of a conditional over the effect at `path` that holds when the chosen target, as it last existed,
/// matched a filter ("if it was a ...", `departedObjectMatches`).
pub fn departed_condition(definition: &Ir, path: Sym) -> Option<(Sym, Ir)> {
    above(definition, path).into_iter().find_map(|(_, node)| {
        let condition = node.get("condition");
        let target = condition.get("object");
        (condition.kind() == "departedObjectMatches"
            && target.kind() == "chosenTarget"
            && target.get("id").truthy())
        .then(|| (text_of(target.get("id")), condition.get("where").clone()))
    })
}

/// The effect at `path` in a branch of a conditional comparing the X paid with a number ("if X is 5 or more"): an
/// expression of X, `X_GATE` or more where the branch is taken and 0 where it is not (X a whole number), to cap the
/// branch's arcs with; None outside such a branch.
pub fn x_gate(definition: &Ir, path: Sym) -> Option<Expr> {
    let x = sym!("bound:chosen:{X_DECISION}");
    let mut gate: Option<Expr> = None;
    for (depth, node) in above(definition, path) {
        let condition = node.get("condition");
        let (left, right, op) = (
            condition.get("left"),
            condition.get("right"),
            condition.get("operator").text(),
        );
        let branch = branch_at(path, depth);
        if condition.kind() != "compare"
            || left.kind() != "decisionResult"
            || left.get("decisionId").text() != X_DECISION
            || right.kind() != "integer"
            || !matches!(op, ">=" | ">" | "<=" | "<")
            || !matches!(branch, "then" | "else")
        {
            continue;
        }
        let n = number(right.get("value"));
        // the branch "X >= from", or "X <= most"
        let (mut from, mut most) = match op {
            ">=" => (Some(n), None),
            ">" => (Some(n + 1.0), None),
            "<=" => (None, Some(n)),
            _ => (None, Some(n - 1.0)),
        };
        if branch == "else" {
            (from, most) = (most.map(|m| m + 1.0), from.map(|l| l - 1.0));
        }
        let more = match (from, most) {
            (Some(from), _) => lin(-X_GATE * (from - 1.0), [(X_GATE, x, false)], 0.0),
            (_, Some(most)) => lin(X_GATE * (most + 1.0), [(-X_GATE, x, false)], 0.0),
            _ => continue,
        };
        gate = Some(gate.map_or(more, |gate| least(gate, more)));
    }
    gate
}

/// The effect at `path` in the branch taken when an offered discard was not made ("discard two cards unless you discard a
/// land": a `tryPayCost` of `discardCard`, then a conditional on `costWasPaid` false): the filter of the one card
/// discarded instead, in a 1-tuple (Null for any card); None outside such a branch.
pub fn unless_discard(definition: &Ir, path: Sym) -> Option<(Ir,)> {
    let parts: Vec<&str> = path.as_str().split('.').collect();
    for (depth, node) in above(definition, path) {
        let condition = node.get("condition");
        if condition.kind() != "costWasPaid"
            || (branch_at(path, depth) == "then")
                != matches!(condition.get("value"), Ir::Bool(false))
            || depth <= 1
        {
            continue; // (the branch of a paid cost)
        }
        let list = format!(
            "{}.{}",
            parts[..depth - 1].join("."),
            branch_at(path, depth - 1)
        );
        for effect in node_at(definition.get("rules"), list.into()).items() {
            let cost = effect.get("cost");
            if effect.kind() == "tryPayCost"
                && effect.get("id") == condition.get("decisionId")
                && cost.kind() == "discardCard"
            {
                return Some((cost.get("where").clone(),));
            }
        }
    }
    None
}

fn player_target(definition: &Ir, path: Sym) -> Option<Ir> {
    let keys = ["player".into(), "recipient".into()];
    // (the tokens of "target player creates")
    let created = || target_decision(definition, path, &["controller".into()]);
    let made = node_at(definition.get("rules"), path);
    target_decision(definition, path, &keys)
        .or_else(|| (made.kind() == "createTokens").then(created).flatten())
}

/// Is the effect at `path` aimed at a chosen target that may be either player (its candidates are players or any target,
/// not only opponents)?
pub fn targets_a_player(definition: &Ir, path: Sym) -> bool {
    let Some(decision) = player_target(definition, path) else {
        return false;
    };
    let candidates = decision.get("candidates");
    if candidates.get("where").kind() == "isOpponentOf" && candidates.kind() == "players" {
        return false; // "target opponent": players filtered to the opponents
    }
    std::iter::once(candidates)
        .chain(candidates.get("sets").items())
        .any(|part| matches!(part.kind(), "players" | "anyTarget"))
}

/// The delayed step triggers of the ability at `path` that capture what its effect of this kind binds: (the binding, the
/// triggers).
fn capturing(definition: &Ir, path: Sym, kind: &str) -> Option<(Sym, Vec<Ir>)> {
    let made = node_at(definition.get("rules"), path);
    let (_, length) = rule_at(&path)?;
    if made.kind() != kind || !made.get("bind").truthy() {
        return None;
    }
    let bind = text_of(made.get("bind"));
    let rule = node_at(definition.get("rules"), path.as_str()[..length].into());
    let found = rule
        .walk()
        .into_iter()
        .filter(|node| {
            node.kind() == "installDelayedStepTrigger"
                && node
                    .get("captureBindings")
                    .items()
                    .iter()
                    .any(|b| b.sym() == Some(bind))
        })
        .cloned()
        .collect();
    Some((bind, found))
}

/// (the step, whether they are sacrificed) at whose beginning the tokens the `createTokens` at `path` makes leave, by a
/// delayed trigger the same ability installs (it captures their binding, CR 603.7): moved to exile, or sacrificed by their
/// controller (mobilize, CR 702.181a); None otherwise.
pub fn delayed_token_leave(definition: &Ir, path: Sym) -> Option<(Sym, bool)> {
    let (bind, triggers) = capturing(definition, path, "createTokens")?;
    triggers.iter().find_map(|node| {
        let found = node.get("effects").walk().iter().find_map(|e| {
            let exiled = e.kind() == "moveCards"
                && e.get("to").kind() == "exile"
                && e.get("cards").get("binding").sym() == Some(bind);
            (exiled || sacrifices_bound(e, bind)).then_some(!exiled)
        });
        found.map(|sacrificed| (step_named(node.get("step")), sacrificed))
    })
}

/// "Sacrifice them": the effect takes every object of the binding, from its controller.
fn sacrifices_bound(effect: &Ir, bind: Sym) -> bool {
    effect.kind() == "sacrificePermanents"
        && effect.get("objects").kind() == "boundObjects"
        && effect.get("objects").get("binding").sym() == Some(bind)
        && effect.get("player").kind() == "controllerOf"
}

/// (the step, "exile" or "sacrifice") at whose beginning the card the `moveCards` at `path` puts onto the battlefield
/// leaves it again, by a delayed trigger the same ability installs (it captures their binding, CR 603.7: "exile it at the
/// beginning of the next end step"); None when it stays.
pub fn delayed_leave(definition: &Ir, path: Sym) -> Option<(Sym, Sym)> {
    let (bind, triggers) = capturing(definition, path, "moveCards")?;
    triggers.iter().find_map(|node| {
        node.get("effects").items().iter().find_map(|e| {
            let how = match e.kind() {
                "exilePermanent" => "exile",
                "sacrificePermanent" => "sacrifice",
                _ => return None,
            };
            (e.get("permanent").get("binding").sym() == Some(bind))
                .then(|| (step_named(node.get("step")), how.into()))
        })
    })
}

/// The effect at `path` is the leaving `delayed_leave` reads on the move it follows.
pub fn in_delayed_leave(definition: &Ir, path: Sym) -> bool {
    let node = node_at(definition.get("rules"), path);
    let head: Sym = path.as_str().split('.').next().unwrap_or_default().into();
    if node.kind() == "sacrificePermanents" {
        // the tokens the same ability makes (`delayed_token_leave`)
        return effect_paths(&node_at(definition.get("rules"), head), head)
            .iter()
            .any(|(at, effect)| {
                effect.kind() == "createTokens"
                    && effect.get("token").kind() != "copyOf" // (a copy has no kind of its own to leave)
                    && effect
                        .get("bind")
                        .sym()
                        .is_some_and(|bind| sacrifices_bound(&node, bind))
                    && delayed_token_leave(definition, *at).is_some()
            });
    }
    let bind = node.get("permanent").get("binding");
    !bind.is_null()
        && effect_paths(&node_at(definition.get("rules"), head), head)
            .iter()
            .any(|(at, effect)| {
                effect.kind() == "moveCards"
                    && effect.get("bind") == bind
                    && delayed_leave(definition, *at).is_some()
            })
}

/// (the step, its controller's only) of a delayed trigger that stands on its own (CR 603.7: "draw a card at the beginning
/// of the next turn's upkeep"): it captures nothing and waits for no turn of its own; None otherwise.
pub fn later_step(node: &Ir) -> Option<(Sym, bool)> {
    if node.kind() != "installDelayedStepTrigger"
        || [
            "captureBindings",
            "captureReferences",
            "gameTurnOrdinal",
            "duringTurn",
        ]
        .iter()
        .any(|key| node.get(key).truthy())
    {
        return None;
    }
    let turn = node.get("turnOf").get("kind");
    (turn.is_null() || turn.text() == "controllerOf")
        .then(|| (step_named(node.get("step")), !turn.is_null()))
}

/// The mana cost of "pay {3}{U}{U}. If you don't, you lose the game" (the Pacts), a delayed trigger's only effect.
pub fn pay_or_lose(node: &Ir) -> Ir {
    let [effect] = node.get("effects").items() else {
        return Ir::Null;
    };
    let (cost, declined) = (effect.get("cost"), effect.get("declineEffects").items());
    if effect.kind() != "optionalPayCostPerformEffects"
        || effect.get("effects").truthy()
        || cost.kind() != "payMana"
        || declined.len() != 1
        || declined[0].kind() != "loseGame"
        || declined[0].get("player").kind() != "controllerOf"
    {
        return Ir::Null;
    }
    cost.get("manaCost").clone()
}

/// "You lose the game", whatever its player does (Glorious End), among a delayed trigger's effects.
pub fn loses_outright(node: &Ir) -> bool {
    node.get("effects")
        .items()
        .iter()
        .any(|e| e.kind() == "loseGame" && e.get("player").kind() == "controllerOf")
}

/// The effect at `path` is one of a delayed trigger the net plays at its step (`later_triggers`).
pub fn in_later_trigger(definition: &Ir, path: Sym) -> bool {
    let parts: Vec<&str> = path.as_str().split('.').collect();
    parts.len() > 2
        && later_step(&node_at(
            definition.get("rules"),
            parts[..2].join(".").into(),
        ))
        .is_some()
}

/// How many cards of a hand go into the library: a fixed count, as many as the hand holds.
pub fn put_back(quantity: &Ir) -> Option<f64> {
    match quantity.kind() {
        "integer" => Some(number(quantity.get("value"))),
        "minimum" => {
            let (fixed, rest): (Vec<&Ir>, Vec<&Ir>) = quantity
                .get("operands")
                .items()
                .iter()
                .partition(|o| o.kind() == "integer");
            let hand = |o: &&Ir| {
                o.get("objects").kind() == "cardsInZone"
                    && o.get("objects").get("zone").kind() == "hand"
            };
            (fixed.len() == 1 && rest.iter().all(hand)).then(|| number(fixed[0].get("value")))
        }
        _ => None,
    }
}

/// The effect at `path` lies inside a delayed trigger an ability installs (CR 603.7).
pub fn in_delayed_trigger(definition: &Ir, path: Sym) -> bool {
    // `rules\[\d+\](?:\.effects\[\d+\])+`: where each of its steps ends
    let Some((_, start)) = rule_at(&path) else {
        return false;
    };
    let mut ends: Vec<usize> = Vec::new();
    let mut at = start;
    while let Some(inner) = path.as_str()[at..].strip_prefix(".effects[") {
        let Some(end) = inner
            .find(']')
            .filter(|end| *end > 0 && inner[..*end].bytes().all(|b| b.is_ascii_digit()))
        else {
            break;
        };
        at += ".effects[]".len() + end;
        ends.push(at);
    }
    if ends.last() == Some(&path.len()) {
        ends.pop();
    }
    ends.iter().any(|end| {
        let node = node_at(definition.get("rules"), path.as_str()[..*end].into());
        // ("when that creature dies this turn, ...": not done as the ability resolves. The land of an earthbend, which
        // comes back, has its reading with it)
        matches!(
            node.kind(),
            "installDelayedStepTrigger" | "installCreatedTrigger"
        ) || node.kind() == "installDelayedZoneChangeTrigger"
            && !node
                .get("effects")
                .walk()
                .iter()
                .any(|e| e.kind() == "moveTriggeringCard")
    })
}

/// A trigger an effect creates that the net plays (`installs`): until end of turn, each time a permanent leaves the
/// battlefield or a spell is cast.
pub fn created_trigger_read(node: &Ir) -> bool {
    let event = node.get("event");
    node.kind() == "installCreatedTrigger"
        && !node.get("oneShot").truthy()
        && node.get("duration").kind() == "untilEndOfCurrentTurn"
        && (LEAVE_EVENTS.contains(&event.kind()) || event.kind() == "spellCast")
        && !event.get("object").get("kind").truthy()
        && !event.get("targets").truthy()
}

/// The effect at `path` is one of a created trigger the net plays, with moves of its own (`installed_triggers`).
pub fn in_created_trigger(definition: &Ir, path: Sym) -> bool {
    let parts: Vec<&str> = path.as_str().split('.').collect();
    (1..parts.len()).any(|depth| {
        created_trigger_read(&node_at(
            definition.get("rules"),
            parts[..depth].join(".").into(),
        ))
    })
}

/// "Tap it": a `tapPermanent` of the ability's own source.
pub fn taps_itself(rules: &Ir, edge: &Ir) -> bool {
    node_at(rules, path_of(edge)).get("permanent").kind() == "self"
}

/// An ability activated from the graveyard whose effect moves its own card from there.
pub fn returns_itself(rules: &Ir, index: i64) -> bool {
    let rule = rule_of(rules, index);
    let moved: Vec<&str> = rule
        .get("effects")
        .items()
        .iter()
        .filter(|e| e.kind() == "moveCards")
        .map(|e| e.get("cards").kind())
        .collect();
    rule.get("activationZone").text() == "graveyard" && moved == ["self"]
}

/// A weight of sums and `least`, each sum changed by `change`.
fn each_sum(weight: Expr, change: &dyn Fn(&crate::expr::Lin) -> Expr) -> Expr {
    match weight.node() {
        crate::expr::Node::Least(a, b) => least(each_sum(*a, change), each_sum(*b, change)),
        crate::expr::Node::Lin(sum) => change(sum),
        crate::expr::Node::Unless(..) => weight,
    }
}

/// A weight of sums and `least`, multiplied by a positive number.
pub fn times(weight: Expr, by: f64) -> Expr {
    each_sum(weight, &|sum| {
        lin(
            sum.constant * by,
            sum.terms.iter().map(|t| Term {
                coef: t.coef * by,
                ..*t
            }),
            sum.floor * by,
        )
    })
}

/// A weight read as a spell cast from the hand resolves: the spell itself is no longer in the hand.
pub fn off_the_hand(weight: Expr, hand: Sym) -> Expr {
    each_sum(weight, &|sum| {
        let held = sum
            .terms
            .iter()
            .filter(|t| t.place == hand)
            .fold(0.0, |held, t| held + t.coef);
        lin(sum.constant - held, sum.terms.iter().copied(), sum.floor)
    })
}

/// "Loses half their life, rounded up" (or down) as arcs of one loss, whole life points only: the k-th point is lost while
/// more than 2k life is left (2k + 1 when rounded down). Past `HALVED` points the rest is a plain half. Empty when the
/// quantity is not half the loser's life.
pub fn half_life(quantity: &Ir, owner: Sym, side: Sym) -> Vec<(Sym, Expr)> {
    let (life, by, round) = (
        quantity.get("left"),
        quantity.get("right"),
        quantity.get("round").text(),
    );
    if quantity.kind() != "divide"
        || !matches!(round, "up" | "down")
        || life.kind() != "lifeTotal"
        || !(life.get("player").kind() == "triggeringPlayer"
            || owner == side && controller_of_self(life.get("player")))
        || by.kind() != "integer"
        || by.get("value").num() != Some(2.0)
    {
        return vec![];
    }
    let first = if round == "up" { 0.0 } else { 1.0 };
    let above = |from: f64, share: f64| {
        let terms = [
            (share, sym!("startLife:{owner}"), false),
            (share, sym!("lifeGained:{owner}"), false),
            (-share, sym!("lifeLost:{owner}"), false),
        ];
        lin(-from * share, terms, 0.0)
    };
    let lost = sym!("lifeLost:{owner}");
    (0..HALVED)
        .map(|k| (lost, least(one(), above(first + 2.0 * f64::from(k), 1.0))))
        .chain([(lost, above(first + 2.0 * f64::from(HALVED), 0.5))])
        .collect()
}

/// "Half the number of cards in your library, rounded up" (or down) of the player who draws them, as arcs of whole cards: the
/// k-th is drawn while more than 2k cards are left. Exact for a library of `2 * HALVED_CARDS` cards; empty for another
/// quantity.
fn half_library(quantity: &Ir, owner: Sym, side: Sym) -> Vec<Expr> {
    let (cards, by) = (quantity.get("left"), quantity.get("right"));
    let round = quantity.get("round").text();
    let zone = cards.get("zone");
    if quantity.kind() != "divide"
        || !matches!(round, "up" | "down")
        || cards.kind() != "countCards"
        || cards.get("where").truthy()
        || zone.kind() != "library"
        || !controller_of_self(zone.get("player"))
        || owner != side
        || by.kind() != "integer"
        || by.get("value").num() != Some(2.0)
    {
        return vec![];
    }
    let first = if round == "up" { 0.0 } else { 1.0 };
    let library = sym!("lib:{owner}");
    (0..HALVED_CARDS)
        .map(|k| {
            let left = lin(-first - 2.0 * f64::from(k), [(1.0, library, false)], 0.0);
            least(one(), left)
        })
        .collect()
}

/// Where each `.then[n]` or `.else[n]` of a path begins, and whether it is a `then`.
fn branches(path: Sym) -> Vec<(usize, bool)> {
    let text = path.as_str();
    text.match_indices('.')
        .filter_map(|(at, _)| {
            let rest = &text[at + 1..];
            let (inner, then) = rest
                .strip_prefix("then[")
                .map(|r| (r, true))
                .or_else(|| rest.strip_prefix("else[").map(|r| (r, false)))?;
            let end = inner.find(']')?;
            (end > 0 && inner[..end].bytes().all(|b| b.is_ascii_digit())).then_some((at, then))
        })
        .collect()
}

/// What one reading of an ability shares between its edges (`effect_arcs_effects`).
struct Reading {
    side: Sym,
    name: Sym,
    index: i64,
    ability: Sym,
    other_side: Sym,
    edges: Vec<Ir>,
    draw_paths: Set<(Sym, Sym)>,
    card: Ir,
    rules: Ir,
    rule: Ir,
    copied_keywords: bool,
    amassed: Option<(f64, Ir)>,
    earth: Ir,
    dig: Option<Dig>,
    give: Option<Give>,
    exiled: Option<Exiled>,
    swapped: bool,
    /// Exiles cards of every graveyard and puts them onto the battlefield (`mass_returns`).
    returned: bool,
}

impl Builder {
    /// Inputs and outputs from the v1 edges of one ability; the moves that pick a card by name (a tutor, a fetch, a
    /// reanimation) are returned apart, to expand by card.
    pub fn effect_arcs(&mut self, side: Sym, name: Sym, index: i64) -> Entry {
        self.scope = Some((side, name));
        let told = self.reading;
        if told.is_some_and(|(_, rule)| rule < 0) {
            self.now_reading(side, name, index); // (a spell's cast reads the whole card)
        }
        let read = self.effect_arcs_effects(side, name, index);
        self.reading = told;
        self.scope = None;
        self.put_before = Map::default();
        read
    }

    /// A player's loss for "each opponent who controls no <permanent>" (a `filterPlayers` whose filter counts that
    /// player's matching permanents below 1): nothing while a creature of a matching kind of that player is on the
    /// battlefield. Constant amounts only; another filter is not read (the loss stays).
    pub fn unless_controls(&mut self, amount: Expr, owner: Sym, where_: &Ir) -> Expr {
        if !where_.truthy() {
            return amount;
        }
        let operand = if where_.kind() == "not" {
            where_.get("operand")
        } else {
            &Ir::Null
        };
        let (left, right) = (operand.get("left"), operand.get("right"));
        let read = operand.kind() == "compare"
            && operand.get("operator").text() == ">="
            && left.kind() == "countPermanents"
            && right.kind() == "integer"
            && number(right.get("value")) == 1.0;
        let Some(value) = amount.constant().filter(|_| read) else {
            self.said("playerFilter:unread");
            return amount;
        };
        let mut terms: Vec<(f64, Sym, bool)> = Vec::new();
        for ((q, kind), info) in self.sorted_kinds() {
            if q != owner {
                continue;
            }
            let printed = self.card_def(q, info.base.filter(|b| !b.is_empty()).unwrap_or(kind));
            let definition = if printed.truthy() {
                printed
            } else {
                self.definition_of(q, kind, &info)
            };
            let where_ = left.get("where");
            if !definition.is_null() && (!where_.truthy() || self.matches(&definition, where_)) {
                terms.extend(
                    BATTLEFIELD_ZONES.map(|zone| (-value, sym!("{zone}:{q}:{kind}"), false)),
                );
            }
        }
        if terms.is_empty() {
            amount
        } else {
            lin(value, terms, 0.0)
        }
    }

    /// +X/+Y until end of turn on each creature of a side (each permanent the filter accepts): each creature kind of that
    /// side gets it on its own `boostEot` and `toughEot`, weighted by its presence, as the creatures there now are the
    /// ones affected (CR 611.2c). A constant or a count ("+X/+X, where X is the number of creatures you control"), the
    /// count of that moment; else nothing (the side-wide pump stays). A negative toughness (-1/-1 on each nonwhite
    /// creature) may leave a kind with none: it dies then (`zero_toughness_dies`).
    pub fn team_pump(&mut self, side: Sym, name: Sym, path: Sym) -> Vec<(Sym, Expr)> {
        let effect = node_at(self.card_def(side, name).get("rules"), path);
        let target = effect.get("object");
        if !effect.get("duration").truthy() || target.kind() != "eachPermanent" {
            return vec![];
        }
        let mut amounts: Vec<Expr> = Vec::new();
        let mut unread = false;
        for value in [effect.get("power"), effect.get("toughness")] {
            if value.kind() == "integer" {
                amounts.push(carried_const(number(value.get("value"))));
                continue;
            }
            let weight = self.quantity(value, side);
            unread |= weight.as_lin().is_none_or(|sum| {
                sum.terms.is_empty() || sum.constant < 0.0 || sum.terms.iter().any(|t| t.coef < 0.0)
            });
            amounts.push(weight);
        }
        if unread {
            return vec![];
        }
        let shrinks = amounts[1]
            .constant()
            .is_some_and(|toughness| toughness < 0.0);
        let player = target.get("player").kind();
        let sides = if mine(player) {
            vec![side]
        } else if theirs(player) {
            vec![other(side)]
        } else {
            vec![side, other(side)]
        };
        let where_ = target.get("where");
        let mut arcs = Arcs::new();
        for ((q, kind), info) in self.sorted_kinds() {
            let definition = self.definition_of(q, kind, &info);
            if !sides.contains(&q)
                || where_.truthy() && !definition.is_null() && !self.matches(&definition, where_)
            {
                continue;
            }
            if target.get("excludeSource").truthy()
                && q == side
                && info.card == Some(name)
                && !info.token
            {
                // "each other creature": the source's kind keeps its toughness (another creature of the same card shares
                // the kind's places, so it keeps it too)
                continue;
            }
            let there = |coef: f64, floor: f64| {
                lin(
                    0.0,
                    BATTLEFIELD_ZONES.map(|zone| (coef, sym!("{zone}:{q}:{kind}"), false)),
                    floor,
                )
            };
            for (zone, weight) in ["boostEot", "toughEot"].into_iter().zip(&amounts) {
                let place = sym!("{zone}:{q}:{kind}");
                match weight.constant() {
                    // a count: the whole of it where a creature of the kind is
                    None => arcs.push((place, least(*weight, there(BIG_GUARD, 0.0)))),
                    // the amount once, if any creature of the kind is there (at most it, at least it when it is negative)
                    Some(amount) if amount > 0.0 => {
                        arcs.push((place, least(constant(amount), there(amount, 0.0))))
                    }
                    Some(amount) if amount != 0.0 => arcs.push((place, there(amount, amount))),
                    _ => {}
                }
            }
            if shrinks {
                self.shrunk.insert((q, kind));
            }
        }
        arcs
    }

    pub fn effect_arcs_effects(&mut self, side: Sym, name: Sym, index: i64) -> Entry {
        let (mut inputs, mut outputs, mut picks): Entry = Default::default();
        let ability = sym!("ability:{side}:{name}:{index}");
        let edges = self.edges.get(&ability).cloned().unwrap_or_default();
        let draw_paths = edges
            .iter()
            .filter(|e| {
                e.get("type").text() == "consumes" && e.get("from").text().ends_with(":library")
            })
            .map(|e| (text_of(e.get("from")), path_of(e)))
            .collect();
        let card = self.card_def(side, name);
        self.departed_arcs.insert(ability, vec![]); // this reading's, not an earlier one's
        self.event_arcs.insert(ability, vec![]);
        self.cost_arcs.insert(ability, Paid::default());
        let rules = card.get("rules").clone();
        let rule = rule_of(&rules, index);
        let r = Reading {
            side,
            name,
            index,
            ability,
            other_side: other(side),
            edges,
            draw_paths,
            copied_keywords: copied_keywords(&rule).is_some(),
            amassed: amassed(&rule),
            earth: earthbent(&rule),
            dig: dig(&rule),
            give: gives(&rule),
            exiled: exiled_to_play(&rule),
            swapped: swap(&rule).is_some(),
            returned: mass_return(rule.get("effects")).is_some(),
            card,
            rules,
            rule,
        };
        for edge in &r.edges {
            // an effect under "if X is N or more" (a conditional comparing the X paid with a number): its arcs count only
            // for the X that meet it, once X is bound (`chosen_variants`)
            let at = path_of(edge);
            let gate = x_gate(&r.card, at).or_else(|| self.branch_taken(&r.card, at, side));
            let (n_in, n_out, n_picks) = (inputs.len(), outputs.len(), picks.len());
            self.put_before = counters_put_before(r.card.get("rules"), at);
            self.edge_arcs(&r, edge, &mut inputs, &mut outputs, &mut picks);
            if let Some(gate) = gate {
                for (_, w) in inputs[n_in..].iter_mut().chain(&mut outputs[n_out..]) {
                    *w = least(*w, gate);
                }
            }
            if outputs.len() > n_out
                && let Some((target, where_)) = departed_condition(&r.card, at)
            {
                // "if it was a <filter>": done on the target variants whose card matches
                let done = outputs.split_off(n_out);
                self.departed_arcs[&ability].push((target, where_, done));
            } else if inputs.len() + outputs.len() + picks.len() > n_in + n_out + n_picks
                && r.amassed.is_none()
                && !processes(&r.card).iter().any(|(i, _)| *i == index)
            {
                // (an army is made if there is none, a process has a reading of its own)
                self.done_whatever(&r.card, at, side);
            }
            if at.starts_with(&format!("rules[{index}].costs["))
                && node_at(&r.rules, at).get("permanent").get("id").text() != GIVEN_UP
            {
                let paid = &mut self.cost_arcs[&ability];
                paid.inputs.extend_from_slice(&inputs[n_in..]);
                paid.outputs.extend_from_slice(&outputs[n_out..]);
            }
            if edge.get("eventController").truthy() {
                // on "that creature's controller": the player whose permanent the event names
                let (owner, _) = resource_of(edge.get(if edge.get("type").text() == "targets" {
                    "to"
                } else {
                    "from"
                }));
                self.event_arcs[&ability].extend(outputs[n_out..].iter().map(|arc| (owner, *arc)));
            }
        }
        if self.only_path.is_some() {
            return (inputs, outputs, picks);
        }
        picks.extend(self.grants(side, name, index));
        outputs.extend(self.library_seen(side, name, index));
        if processes(&r.card)
            .iter()
            .any(|(i, whole)| *i == index && read_process(whole).is_none())
        {
            self.said("repeatProcess"); // its effects are done once: a first pass, never more than the game does
        }
        if let Some((size, token)) = &r.amassed {
            match self.token_kinds.get(&(side, token_key(token))).copied() {
                None => self.said("amass:token"),
                Some(army) => outputs.push((
                    self.rule_place(sym!("amassReq:{side}:{army}"), side),
                    constant(*size),
                )),
            }
        }
        if !r.earth.is_null() {
            outputs.push((self.rule_place(sym!("earthReq:{side}"), side), one()));
            let size = self.rule_place(sym!("earthSize:{side}"), side);
            outputs.push((size, self.quantity(&r.earth, side)));
        }
        if r.returned {
            outputs.push(self.mass_return_asked(side, name, index));
        }
        if let Some(dig) = &r.dig {
            outputs.extend(self.dig_asked(dig, side, name, index));
        }
        let path_to = |id: usize| {
            effect_paths(&r.rules, "rules".into())
                .into_iter()
                .find(|(_, node)| node.ident() == id)
                .map(|(at, _)| at)
                .expect("an effect of the rule")
        };
        if let Some(give) = &r.give {
            let path = path_to(give.cast);
            if give.source == "search" {
                let branch = kicker_branch(&r.card, path);
                let free = branch.is_none_or(|branch| (branch == "then") == self.kicked);
                if branch.is_some_and(|branch| branch == "then") && kicker(&r.card).is_none() {
                    self.said("kicked:castAnyNumber"); // an additional cost no cast pays
                }
                if free {
                    self.gives.insert(
                        sym!("search:{side}:{name}:{index}"),
                        (side, name, give.clone()),
                    );
                }
                // (`give`: what the picks read of it)
                let told = if free {
                    ir!({"where": &give.where_, "zone": give.zone()})
                } else {
                    Ir::Null
                };
                let edge = ir!({
                    "from": sym!("resource:{side}:library"), "to": sym!("resource:{side}:{}", give.declined), "filter": &give.found,
                    "give": told, "provenance": ir!({"path": path})
                });
                picks.push((edge, "library".into(), give.declined));
            } else {
                let gate = self.branch_taken(&r.card, path, side);
                let request = self.rule_place(sym!("giveReq:{side}:{name}:{index}"), side);
                self.gives.insert(request, (side, name, give.clone()));
                outputs.push((request, gate.map_or(one(), |gate| least(one(), gate))));
            }
        }
        for (path, where_, every, mark) in flashback_grants(&r.card, index) {
            if !self.other_mode(&r.card, path) {
                let gate = self.branch_taken(&r.card, path, side);
                let request = self.rule_place(sym!("flashReq:{side}:{name}:{path}"), side);
                self.flash_requests
                    .insert(request, (side, where_, every, mark));
                outputs.push((request, gate.map_or(one(), |gate| least(one(), gate))));
            }
        }
        if let Some(exiled) = &r.exiled {
            let path = path_to(exiled.grant);
            if !self.other_mode(&r.card, path) {
                let gate = self.branch_taken(&r.card, path, side);
                let entire = exiled.count.is_null();
                let (what, when) = (
                    if entire { "hand" } else { "top" },
                    if exiled.lasts { "next" } else { "now" },
                );
                let request = if exiled.filtered() {
                    self.exile_filtered(side, name, index, exiled)
                } else {
                    self.rule_place(sym!("exileReq:{side}:{what}:{when}"), side)
                };
                let amount = if entire {
                    one()
                } else {
                    self.quantity(&exiled.count, side)
                };
                outputs.push((
                    request,
                    gate.map_or(amount, |gate| least(amount, times(gate, BIG_GUARD))),
                ));
            }
        }
        if self.searches_matter {
            for q in searches(&r.rule, side, r.other_side) {
                outputs.push((
                    self.net
                        .place_as(sym!("searched:{q}"), "counter", Some(q), "", false),
                    one(),
                ));
            }
        }
        outputs.extend(self.proliferate(side, name, index));
        outputs.extend(self.installs(side, name, index, true));
        outputs.extend(self.lasts(side, name, index));
        for (k, effect) in r.rule.get("effects").items().iter().enumerate() {
            if let Some((step, own)) = later_step(effect) {
                let path = sym!("rules[{index}].effects[{k}]");
                let place = self.rule_place(sym!("later:{side}:{name}:{path}"), side);
                self.later
                    .insert(place, (side, name, index, path, step, own));
                outputs.push((place, one()));
            }
        }
        outputs.extend(self.team_keywords(side, name, index));
        (inputs, outputs, picks)
    }

    /// `self.quantity(q, owner) if q is not None else const(1)`.
    fn asked(&mut self, quantity: &Ir, owner: Sym, side: Sym) -> Expr {
        if quantity.is_null() {
            one()
        } else if !half_library(quantity, owner, side).is_empty() {
            // (its rounding is in the arcs of the draw)
            lin(0.0, [(0.5, sym!("lib:{owner}"), false)], 0.0)
        } else if !half_life(quantity, owner, side).is_empty() {
            let left = [
                (0.5, sym!("startLife:{owner}"), false),
                (0.5, sym!("lifeGained:{owner}"), false),
                (-0.5, sym!("lifeLost:{owner}"), false),
            ];
            lin(0.0, left, 0.0)
        } else {
            self.quantity(quantity, owner)
        }
    }

    /// The arcs of one edge of an ability (the body of the loop of `_effect_arcs`).
    fn edge_arcs(
        &mut self,
        r: &Reading,
        edge: &Ir,
        inputs: &mut Arcs,
        outputs: &mut Arcs,
        picks: &mut Vec<(Ir, Sym, Sym)>,
    ) {
        let (side, name) = (r.side, r.name);
        let at = path_of(edge);
        let effect = edge.get("effect");
        if self.other_mode(&r.card, at) {
            return; // an effect of a mode this move does not choose
        }
        let done = node_at(&r.rules, at);
        if r.amassed.is_some()
            && (done.kind() == "createTokens" || done.is_map() && army_counters(&done))
        {
            return; // amass: one request (`amasses`)
        }
        if r.dig
            .as_ref()
            .is_some_and(|dig| dig.nodes.contains(&done.ident()))
        {
            return; // looked at, taken, the rest put away: one request (`dig_requests`)
        }
        if r.returned && !at.contains(".costs[") {
            return; // one request (`mass_returns`)
        }
        if r.swapped && !at.contains(".costs[") {
            return; // a permanent for a card of a graveyard: `swap_variants`
        }
        if r.give
            .as_ref()
            .is_some_and(|give| give.nodes.contains(&done.ident()))
        {
            return; // a card given to cast for free: one request (`given_casts`)
        }
        if r.exiled
            .as_ref()
            .is_some_and(|exiled| exiled.nodes.contains(&done.ident()))
        {
            return; // exiled, to be played from there: `play_exiled`
        }
        if edge.get("flip").truthy()
            && self
                .backs
                .get(&side)
                .is_some_and(|backs| backs.contains_key(&name))
        {
            return; // its other face enters (`_other_face`)
        }
        if !r.earth.is_null() && bends_earth(&done) {
            return; // earthbend: one request (`earthbends`)
        }
        let kind = edge.get("type").text();
        if kind == "protects" && edge.get("everything").truthy() {
            // protection from everything until my next turn: no damage reaches me, nothing targets me
            outputs.extend(
                self.protections(side)
                    .into_iter()
                    .map(|place| (place, constant(BIG_GUARD))),
            );
            return;
        }
        if optional_cost(&r.card).is_some_and(|option| at.starts_with(option.path.as_str())) {
            return; // a cost its caster may decline: the cast that pays it does (`kicker_sacrifices`)
        }
        if let Some(branch) =
            kicker_branch(&r.card, at).filter(|branch| (*branch == "then") != self.kicked)
        {
            // "if this spell was kicked": the cast with its kicker paid (`@kicked`, `casts`) does the `then` branch, the
            // other cast the `else` branch
            if branch == "then" && kicker(&r.card).is_none() {
                self.said(sym!("kicked:{}", effect.py_str())); // a kicker no cast pays
            }
            return;
        }
        if let Some(only) = self.only_path {
            if !at.starts_with(only.as_str()) {
                return; // another effect of the ability than the created trigger's
            }
        } else if in_delayed_trigger(&r.card, at) {
            // the exiled target's return at that step (`delayed_flickers`); done each time the created trigger fires
            // (`installed_triggers`); done at its step (`later_triggers`, `delayed_exile_moves`)
            if !read_in_flicker(&r.card, at)
                && !in_created_trigger(&r.card, at)
                && !in_later_trigger(&r.card, at)
                && !in_delayed_leave(&r.card, at)
            {
                // a delayed trigger's effect ("at the beginning of the next end step, sacrifice it"): not done as the
                // ability resolves, so the next main phase and combat do not see it
                self.said(sym!("delayed:{}", effect.py_str()));
            }
            return;
        }
        let (from, to) = (edge.get("from"), edge.get("to"));
        if kind == "produces" && from.sym() == Some(r.ability) {
            self.produced(r, edge, at, inputs, outputs, picks);
        } else if kind == "targets" && from.sym() == Some(r.ability) {
            self.edge_targets(r, edge, at, outputs, picks);
        } else if kind == "consumes" && to.sym() == Some(r.ability) {
            self.consumed(r, edge, at, &done, inputs, outputs);
        } else if kind == "moves"
            && edge.get("via").sym() == Some(r.ability)
            && !edge.get("eventCard").truthy()
        {
            // (the card a trigger's event names: moved by its trigger split per card (`card_trigger`), never by a pick
            // among the cards of the zone)
            self.moved(r, edge, at, inputs, outputs, picks);
        }
    }

    /// A `produces` edge.
    fn produced(
        &mut self,
        r: &Reading,
        edge: &Ir,
        at: Sym,
        inputs: &mut Arcs,
        outputs: &mut Arcs,
        picks: &mut Vec<(Ir, Sym, Sym)>,
    ) {
        let (side, name, index) = (r.side, r.name, r.index);
        let (owner, resource) = resource_of(edge.get("to"));
        let (q, effect) = (edge.get("quantity"), edge.get("effect").text());
        if resource == "hand" && q.kind() == "revealUntil" && q.get("count").num() == Some(1.0) {
            if !q.has("track") {
                // (the lands among them are the same cards) one, then more: `hunts_go_on`
                let hunt = self.rule_place(sym!("hunt:{owner}:{name}"), owner);
                self.hunts.insert(hunt, (owner, q.get("stop").clone()));
                outputs.extend([(sym!("drawReq:{owner}"), one()), (hunt, one())]);
            }
            return;
        }
        if resource == "hand" {
            let halves = half_library(q, owner, side);
            if !halves.is_empty() {
                let draws = sym!("drawReq:{owner}");
                outputs.extend(halves.into_iter().map(|one| (draws, one)));
                return;
            }
        }
        let amount = self.asked(q, owner, side);
        let made = node_at(&r.rules, at);
        match resource {
            "hand" => {
                let arc = (sym!("drawReq:{owner}"), amount);
                outputs.push(arc);
                self.note_player_arc(r.ability, side, name, edge, owner, arc);
            }
            "creatures" if effect == "modifyPowerToughness" => {
                if shrink(&r.card, at).is_some() {
                    picks.push((edge.clone(), "target".into(), resource.into())); // -X/-X on a target creature
                    return;
                }
                let team = self.team_pump(side, name, at);
                if !team.is_empty() {
                    outputs.extend(team); // each creature of a side: on each kind there
                    return;
                }
                // a pump: its power lands with my first unblocked hit (`self_pumps` puts a pump on the ability's own
                // creature on that creature)
                outputs.push((sym!("powerEot:{owner}"), amount));
                if target_pump(&r.card, at).is_some()
                    && target_controllers(&r.card, at)
                        .iter()
                        .any(|who| *who == "foe")
                {
                    picks.push((edge.clone(), "target".into(), resource.into())); // or on an opponent's creature
                }
            }
            // a target's new body: the kind it becomes (`_becomes`, `expand_targets`)
            "creatures"
                if effect == "setBasePowerToughness"
                    && made.get("object").kind() == "chosenTarget" => {}
            "creatures" => self.creature_made(r, edge, at, &made, amount, inputs, outputs),
            "counters" if let Some(own) = own_counter(&made) => {
                if !r.copied_keywords {
                    // (else those the target has, `_keyword_copies`) counters put on the ability's own permanent: its
                    // counters, not its controller's
                    outputs.push((
                        self.net
                            .place(sym!("pctr:{side}:{name}:{own}"), "counter", Some(side)),
                        amount,
                    ));
                }
            }
            // a flying counter on a target: the creature's, not its controller's (`counter_variants_of`)
            "counters" if keyword_on_target(&made).is_some() => {}
            "counters" => {
                let poison = edge.get("counter").text() == "poison";
                outputs.push((
                    sym!("{}:{owner}", if poison { "poison" } else { "counters" }),
                    amount,
                ));
            }
            // the life of the target's controller: each target's variant gives it
            "life" if target_power_life(&r.card) => {
                outputs.push((sym!("lifeGained:{owner}"), tok(TARGET_POWER)))
            }
            "life" => outputs.push((sym!("lifeGained:{owner}"), amount)),
            "win" => outputs.push((sym!("wins:{owner}"), one())),
            "landDrops" => outputs.push((sym!("landDrops:{owner}"), amount)),
            "artifacts" | "permanents" | "lands" => {
                let piece = text_or(edge.get("tokenName"));
                let known = self.is_piece(owner, piece);
                let count = if known { amount } else { one() };
                let mut entered = Arcs::new();
                if resource != "permanents" {
                    entered.push((sym!("{resource}:{owner}"), count));
                }
                entered.push((sym!("perms:{owner}"), count));
                if known {
                    entered.push((sym!("bf:{owner}:{piece}"), amount)); // its abilities can be used
                }
                // it enters (a Treasure fires "whenever an artifact enters"): its types, the predefined token's or the
                // inline one's, else the resource's
                let spec = made.get("token");
                let types: Vec<Sym> = if known {
                    permanent_types(&self.card_def(owner, piece))
                        .into_iter()
                        .collect()
                } else if spec.is_map() && spec.get("types").truthy() {
                    spec.get("types").items().iter().map(text_of).collect()
                } else {
                    match resource {
                        "artifacts" => vec!["Artifact".into()],
                        "lands" => vec!["Land".into()],
                        _ => vec![],
                    }
                };
                let token = if piece.is_empty() {
                    sym!("token:{name}:{index}")
                } else {
                    piece
                };
                entered.extend(self.tokens_enter(owner, token, count, &types));
                if spec.is_map() {
                    entered = self.times_tokens(owner, &entered);
                }
                for arc in &entered {
                    self.note_player_arc(r.ability, side, name, edge, owner, *arc);
                }
                outputs.extend(entered);
            }
            "mana" => {} // mana abilities are read with their colours; reducers are statics
            "stack" if let Some((where_, anew)) = self.copied_spells(&r.card, edge) => {
                // "copy target spell you control": a trigger place its copies take (`copy_stack_items`)
                let place = self.net.place_as(
                    sym!("trig:{side}:{name}:copy{index}"),
                    "event",
                    Some(side),
                    "copies a spell",
                    true,
                );
                self.stack_copies.insert(place, (side, name, where_, anew));
                outputs.push((place, one()));
            }
            "stack" if in_set_aside(&r.card, &at) => {} // the casts that fire it do both (`spells_set_aside`)
            _ => self.said(sym!("edge:produces:{resource}")),
        }
    }

    /// A `produces` edge of creatures: the source that becomes one, or tokens.
    #[allow(clippy::too_many_arguments)]
    fn creature_made(
        &mut self,
        r: &Reading,
        edge: &Ir,
        at: Sym,
        made: &Ir,
        amount: Expr,
        inputs: &mut Arcs,
        outputs: &mut Arcs,
    ) {
        let (side, name, index) = (r.side, r.name, r.index);
        let (owner, _) = resource_of(edge.get("to"));
        let power = edge.get("power");
        let power = if power.is_null() {
            constant(0.0)
        } else {
            self.quantity(power, owner)
        };
        let animated = sym!("{name}{ANIMATED}");
        if edge.get("untilEndOfTurn").truthy() {
            if animation(&r.card).is_some_and(|a| a.0 == index)
                && self.net.kinds.contains_key(&(side, animated))
            {
                // it becomes a creature: the untapped permanent moves to its creature kind
                inputs.push((sym!("bf:{side}:{name}"), one()));
                outputs.extend([
                    (sym!("bf:{side}:{animated}"), one()),
                    (sym!("creatures:{side}"), one()),
                ]);
            } else {
                outputs.push((sym!("powerEot:{owner}"), power));
            }
            return;
        }
        if at.starts_with("typeLine") {
            return; // the creature's own body: its cast adds it
        }
        let known = if made.is_map() {
            self.token_kinds
                .get(&(owner, token_key(made.get("token"))))
                .copied()
        } else {
            None
        };
        let token = known
            .filter(|token| self.net.kinds.contains_key(&(owner, *token)))
            .unwrap_or_else(|| {
                let value = power.constant().unwrap_or(0.0);
                register_kind(
                    &mut self.net,
                    owner,
                    sym!("token:{name}:{index}"),
                    value,
                    crate::pynum::pymax(1.0, value),
                    [],
                    Some(name),
                )
            });
        // a token with haste may attack at once: it enters ready
        let ready = self.net.kinds[&(owner, token)].keywords.has("haste");
        let zone = if made.get("attacking").truthy() {
            "atk"
        } else if ready {
            "bf"
        } else {
            "new"
        };
        let mut entered: Arcs = vec![
            (sym!("creatures:{owner}"), amount),
            (sym!("perms:{owner}"), amount),
            (sym!("{zone}:{owner}:{token}"), amount),
        ];
        let mut types: Set<Sym> = Set::from_iter([Sym::from("Creature")]); // set order
        types.extend(permanent_types(&self.card_def(owner, token)));
        types.extend(made.get("token").get("types").items().iter().map(text_of));
        if types.iter().any(|t| *t == "Artifact") {
            entered.push((sym!("artifacts:{owner}"), amount)); // an artifact creature token
        }
        let types: Vec<Sym> = types.into_iter().collect();
        entered.extend(self.tokens_enter(owner, token, amount, &types));
        if let Some((step, sacrificed)) = delayed_token_leave(&r.card, at) {
            // "exile them at the beginning of the next end step": the tokens owed (`delayed_exiles`)
            let place = self.rule_place(sym!("delayed:{owner}:{token}:{step}"), owner);
            self.delayed_exiles.insert((owner, token, step));
            if sacrificed {
                let how = "sacrifice".into();
                self.delayed_how.insert((owner, token, step), how);
            }
            entered.push((place, amount));
        }
        let entered = self.times_tokens(owner, &entered);
        for arc in &entered {
            self.note_player_arc(r.ability, side, name, edge, owner, *arc);
        }
        outputs.extend(entered);
    }

    /// Whether another edge of the same effect targets a player's things (`res:<player>:`).
    fn also_targets(r: &Reading, at: Sym, player: Sym) -> bool {
        let front = format!("res:{player}:");
        r.edges.iter().any(|e| {
            e.get("type").text() == "targets"
                && path_of(e) == at
                && e.get("to").text().starts_with(&front)
        })
    }

    /// A `targets` edge.
    fn edge_targets(
        &mut self,
        r: &Reading,
        edge: &Ir,
        at: Sym,
        outputs: &mut Arcs,
        picks: &mut Vec<(Ir, Sym, Sym)>,
    ) {
        let (side, name, index) = (r.side, r.name, r.index);
        let (owner, resource) = resource_of(edge.get("to"));
        let (q, told) = (edge.get("quantity"), edge.get("effect"));
        let effect = told.text();
        let mut amount = self.asked(q, owner, side);
        let where_ = edge.get("playerWhere");
        let target = |picks: &mut Vec<(Ir, Sym, Sym)>| {
            picks.push((edge.clone(), "target".into(), resource.into()))
        };
        if resource == "life" && told.is_null() && !where_.truthy() {
            let halves = half_life(q, owner, side);
            if !halves.is_empty() {
                outputs.extend(halves);
                return;
            }
        }
        if resource == "life" && (told.is_null() || effect == "dealDamage") {
            // damage to a player is life lost; "any target" also has a creature edge, whose variants drop this arc
            // (`expand_targets`)
            if effect == "dealDamage" {
                amount = shielded(&mut self.net, amount, owner, side, false);
            }
            let arc = (
                sym!("lifeLost:{owner}"),
                self.unless_controls(amount, owner, where_),
            );
            outputs.push(arc);
            self.face.insert(
                (r.ability, text_of(edge.get("provenance").get("path"))),
                arc,
            );
            self.note_player_arc(r.ability, side, name, edge, owner, arc);
            return;
        }
        if resource == "creatures" && effect == "dealDamageEach" {
            // damage to each creature of a filter: an amount pending on the side, which `sweeps` spreads over the kinds
            // the filter accepts once all are registered
            let place = self.rule_place(sym!("swept:{owner}:{name}:{index}"), owner);
            self.sweep_filters.insert(place, edge.get("filter").clone());
            outputs.push((place, amount));
            return;
        }
        if matches!(resource, "creatures" | "permanents")
            && effect == "destroyPermanent"
            && let Some(each) = self.each_destroyed(side, name, at)
        {
            // "destroy each permanent a filter accepts": no target; `destroy_each` moves them once every kind is
            // registered (one placeholder per effect, whatever its edges)
            let place = self.rule_place(
                sym!(
                    "eachDestroy:{side}:{name}:{index}:{}",
                    self.each_destroys.len()
                ),
                side,
            );
            if !outputs
                .iter()
                .any(|(p, _)| self.each_destroys.get(p) == Some(&each))
            {
                self.each_destroys.insert(place, each);
                outputs.push((place, one()));
            }
            return;
        }
        if effect == "tapPermanent" && taps_itself(&r.rules, edge) {
            return; // its own source, no target (`activated`)
        }
        let objects = matches!(resource, "creatures" | "permanents" | "artifacts");
        if resource == "lands"
            && matches!(effect, "destroyPermanent" | "exilePermanent")
            && target_decision(&r.card, at, &["permanent".into()]).is_some_and(|d| d.truthy())
        {
            // "destroy target nonbasic land": one edge per player, one set of variants
            if owner != side || !Self::also_targets(r, at, r.other_side) {
                target(picks);
            }
        } else if objects
            && owner != side
            && TARGET_EFFECTS.contains(&effect)
            && !self.own_choice(side, name, index)
        {
            target(picks);
        } else if objects && OWN_REMOVALS.contains(&effect) {
            // a removal of its controller's own creature: the opponent's edge of the same effect has its variants on my
            // creatures too (`expand_targets`); alone, it is "target creature you control"
            if !Self::also_targets(r, at, r.other_side) {
                target(picks);
            }
        } else if resource == "hand" && r.draw_paths.contains(&(sym!("res:{owner}:library"), at)) {
            let arc = (sym!("drawReq:{owner}"), amount);
            outputs.push(arc);
            self.note_player_arc(r.ability, side, name, edge, owner, arc);
        } else if resource == "hand"
            && effect == "discardCards"
            && discards_at_random(&node_at(&r.rules, at))
        {
            // each player's place, as below
            for q in self.net.players.clone() {
                self.rule_place(sym!("randomDiscard:{q}"), q);
            }
            let arc = (sym!("randomDiscard:{owner}"), amount);
            outputs.push(arc);
            self.note_player_arc(r.ability, side, name, edge, owner, arc);
        } else if resource == "hand" && effect == "discardCards" {
            // a target player discards as the effect resolves, after its draws ("draw three, then discard two"): a
            // request on that player, which `discard_requests` resolves card by card; "unless they discard a land" has a
            // request of its own
            let unless = unless_discard(&r.card, at);
            // each player's place: the variant aimed at the other player mirrors the arc (`player_variants`)
            for q in self.net.players.clone() {
                match &unless {
                    None => {
                        self.rule_place(sym!("discardReq:{q}"), q);
                    }
                    Some((where_,)) => {
                        let here = self.rule_place(sym!("discardUnless:{name}@{at}:{q}"), q);
                        self.discard_unless
                            .insert(here, (q, amount, where_.clone()));
                    }
                }
            }
            let place = if unless.is_none() {
                sym!("discardReq:{owner}")
            } else {
                sym!("discardUnless:{name}@{at}:{owner}")
            };
            let arc = (place, amount);
            outputs.push(arc);
            self.note_player_arc(r.ability, side, name, edge, owner, arc);
        } else if resource == "lands" && effect == "returnToOwnersHand" && owner == side {
            picks.push((edge.clone(), "ownLand".into(), resource.into())); // a land of mine back to my hand
        } else if resource == "counters" {
            let poison = edge.get("counter").text() == "poison";
            outputs.push((
                sym!("{}:{owner}", if poison { "poison" } else { "counters" }),
                amount,
            ));
        } else if counter_unless(&r.rule).is_none() {
            // (else: paid by the move that targets it, `targeting_paid`)
            self.said(sym!("edge:targets:{resource}"));
        }
    }

    /// A `consumes` edge.
    fn consumed(
        &mut self,
        r: &Reading,
        edge: &Ir,
        at: Sym,
        done: &Ir,
        inputs: &mut Arcs,
        outputs: &mut Arcs,
    ) {
        let (side, name, index) = (r.side, r.name, r.index);
        let (owner, resource) = resource_of(edge.get("from"));
        let q = edge.get("quantity");
        let amount = self.asked(q, owner, side);
        let where_ = edge.get("playerWhere");
        if matches!(resource, "life" | "counters") && at.contains(".costs[") {
            return; // a life or counter cost (loyalty, "remove three counters"): the rule's costs pay it, with its amount
        }
        match resource {
            "life" => {
                let halves = if where_.truthy() {
                    vec![]
                } else {
                    half_life(q, owner, side)
                };
                if !halves.is_empty() {
                    outputs.extend(halves);
                    return;
                }
                let arc = (
                    sym!("lifeLost:{owner}"),
                    self.unless_controls(amount, owner, where_),
                );
                outputs.push(arc);
                self.note_player_arc(r.ability, side, name, edge, owner, arc);
            }
            "library" | "mana" => {} // draws are the draw transitions; mana costs come from the rule
            "counters"
                if done.truthy()
                    && let Some(taken_off) = own_counter(done) =>
            {
                // "remove an ice counter from this": from its own counters
                let place = self.net.place(
                    sym!("pctr:{side}:{name}:{taken_off}"),
                    "counter",
                    Some(side),
                );
                self.spent_counters.insert(place);
                let count = match done.get("count") {
                    Ir::Int(n) => constant(*n as f64),
                    _ => amount,
                };
                inputs.push((place, count));
            }
            "counters" => inputs.push((sym!("counters:{owner}"), amount)),
            "creatures" | "permanents"
                if r.rule.kind() == "triggeredAbility" && sacrifices_itself(done) =>
            {
                // it sacrifices itself, wherever it is on the battlefield: `sacrifices_asked`
                let place = self.rule_place(sym!("sacReq:{side}:{name}"), side);
                if !outputs.iter().any(|(p, _)| *p == place) {
                    outputs.push((place, one()));
                }
                if unless_escaped(r.rules.items(), at) {
                    self.unless_escaped.insert((side, name, index));
                }
            }
            // the creature it was on, asked as the Aura leaves (`auras_leave`)
            _ if done.get("permanent").kind() == "linkedObject" && sacrifices_linked(&r.card) => {}
            "creatures" | "permanents" if !edge.get("selfLoss").truthy() => {
                inputs.push((
                    sym!(
                        "{}:{owner}",
                        if resource == "creatures" {
                            "creatures"
                        } else {
                            "perms"
                        }
                    ),
                    one(),
                ));
            }
            _ => self.said(sym!("edge:consumes:{resource}")),
        }
    }

    /// The cards of a player's deck the net names as cards: no piece, no other face.
    pub fn whole_cards(&self, owner: Sym) -> Vec<Sym> {
        let mut names: Vec<Sym> = self
            .definitions
            .get(&owner)
            .into_iter()
            .flat_map(|cards| cards.keys().copied())
            .collect();
        names.sort();
        names.retain(|held| {
            !self.is_piece(owner, *held)
                && !self
                    .faces
                    .get(&owner)
                    .is_some_and(|faces| faces.contains_key(held))
        });
        names
    }

    /// The top cards of `side`'s library put onto the battlefield face down: they leave the library as milled cards do, no
    /// name known, and no more of them than it holds (`arrivals_from_no_library`).
    fn put_face_down(
        &mut self,
        side: Sym,
        done: &Ir,
        quantity: &Ir,
        inputs: &mut Arcs,
        outputs: &mut Arcs,
    ) {
        let kind = Sym::from(FACE_DOWN);
        let given = done.get("to").get("faceDownAbilities");
        if self.card_def(side, kind).get("rules").items() != given.items() {
            self.said("faceDown:abilities"); // one cloaked, one manifested: the same name, not the same abilities
        }
        self.said("faceDown:turnedUp"); // its controller may turn it face up: no move does
        let library = sym!("lib:{side}");
        let there = least(self.asked(quantity, side, side), tok(library));
        inputs.push((library, there));
        for count in ["libOut", "creatures", "perms"] {
            outputs.push((sym!("{count}:{side}"), there));
        }
        outputs.push((sym!("new:{side}:{kind}"), there));
        outputs.extend(self.tokens_enter(side, kind, there, &["Creature".into()]));
    }

    /// A `moves` edge.
    fn moved(
        &mut self,
        r: &Reading,
        edge: &Ir,
        at: Sym,
        inputs: &mut Arcs,
        outputs: &mut Arcs,
        picks: &mut Vec<(Ir, Sym, Sym)>,
    ) {
        let (side, name, index) = (r.side, r.name, r.index);
        let (owner, source) = resource_of(edge.get("from"));
        let (owner_to, target) = resource_of(edge.get("to"));
        let q = edge.get("quantity");
        let done = node_at(&r.rules, at);
        if edge.get("faceDown").truthy() {
            self.put_face_down(owner, &done, q, inputs, outputs);
            return;
        }
        let all = q.kind() == "all";
        let same = owner == owner_to;
        if done.kind() == "playLandsFromGraveyard" {
            return; // a permission, no land put onto the battlefield (`land_play`)
        }
        if source == "exile" && read_in_flicker(&r.card, at) {
            return; // the exiled target comes back: read on each of its variants (`expand_targets`)
        }
        if source == "library" && looked_cards(r.rules.items(), at) {
            return; // surveil, scry: its player chooses among the cards looked at (`library_seen`)
        }
        if source == "hand" && target == "lands" && all && same {
            self.lands_enter(owner, inputs, outputs);
            return;
        }
        if source == "hand"
            && target == "graveyard"
            && same
            && !at.contains(".costs[")
            && discards_at_random(&done)
        {
            // a draw, not a choice, among the cards held once the effect has given its own (`random_discards`)
            let request = self.rule_place(sym!("randomDiscard:{owner}"), owner);
            outputs.push((request, self.asked(q, owner, side)));
            return;
        }
        let whole_hand = source == "hand"
            && target == "graveyard"
            && all
            && (at.contains(".costs[") || done.kind() == "discardHand");
        let every = whole_hand
            || all
                && (source == "graveyard" && target == "exile"
                    || matches!(source, "hand" | "graveyard") && target == "library");
        // (a whole graveyard exiled: `graveyards_exiled` takes every card of it)
        let amount = if every {
            one()
        } else {
            self.asked(q, owner, side)
        };
        if source == "graveyard" && target == "hand" && returns_itself(&r.rules, index) {
            // "return this card from your graveyard to your hand": the card itself
            inputs.extend([
                (sym!("gy:{side}:{name}"), one()),
                (sym!("gy:{side}"), one()),
            ]);
            outputs.extend([
                (sym!("hand:{side}:{name}"), one()),
                (sym!("hand:{side}"), one()),
            ]);
            return;
        }
        if source == "graveyard"
            && matches!(target, "exile" | "library" | "hand")
            && done.get("cards").kind() == "self"
            && sends_itself(std::slice::from_ref(&r.rule)).is_some_and(|to| to == *target)
        {
            return; // the spell sends itself there instead of going to the graveyard (`cast`)
        }
        let onto = matches!(target, "lands" | "creatures" | "permanents" | "artifacts");
        // (the top card of a library, revealed, is nobody's search)
        let revealed = done.kind() == "moveCards" && done.get("cards").kind() == "boundObjects";
        if source == "library" && (target == "hand" || onto) && !revealed {
            let finder = found_by(&r.rules, at);
            if finder.is_some() || same && owner != side {
                // "its controller may search their library" (Ghost Quarter), "each player searches": the other player's
                // search, or that of the target's controller (`searches_of_the_target`)
                if same {
                    let owed = self.rule_place(sym!("owed:{owner}:pick:{name}:{index}"), owner);
                    if !outputs.iter().any(|(p, _)| *p == owed) {
                        outputs.push((owed, one()));
                    }
                    self.owed_picks
                        .insert(owed, (edge.clone(), source.into(), target.into(), name));
                    if finder.is_some() {
                        self.finders.insert(owed, owner);
                    }
                }
                return;
            }
        }
        let chooser = edge.get("chooser");
        if !chooser.is_null()
            && chooser.sym() != Some(side)
            && same
            && chooser.sym() == Some(owner)
            && source == "graveyard"
            && matches!(target, "creatures" | "permanents")
        {
            // the other player's own pick ("each player returns a creature card from their graveyard"): theirs to make as
            // the move resolves (`owed_pick_moves`)
            let owed = self.rule_place(sym!("owed:{owner}:pick:{name}:{index}"), owner);
            outputs.push((owed, one()));
            self.owed_picks
                .insert(owed, (edge.clone(), source.into(), target.into(), name));
            return;
        }
        let pick = |picks: &mut Vec<(Ir, Sym, Sym)>, edge: Ir| {
            picks.push((edge, source.into(), target.into()))
        };
        if source == "library"
            && target == "graveyard"
            && same
            && amount == one()
            && searched_for(&r.rules, at)
        {
            pick(picks, edge.clone()); // a card looked for and put there (Entomb), by name
        } else if source == "library" && target == "graveyard" {
            // mill: cards removed from the library, a counter that only grows
            let taken = least(amount, tok(sym!("lib:{owner}")));
            let arcs = ["lib", "libOut", "gy"].map(|zone| (sym!("{zone}:{owner}"), taken));
            inputs.push(arcs[0]);
            outputs.extend(&arcs[1..]);
            for arc in arcs {
                self.note_player_arc(r.ability, side, name, edge, owner, arc);
            }
        } else if source == "sideboard" && target == "hand" && same {
            if self
                .wished
                .get(&owner)
                .is_some_and(|wished| !wished.is_empty())
            {
                pick(picks, edge.clone()); // a wish; with nothing to take, the spell does the rest
            }
        } else if source == "graveyard" && onto && returns_itself(&r.rules, index) {
            pick(
                picks,
                ir!({..edge, "filter": ir!({"kind": "self", "name": name})}),
            ); // the card itself (unearth)
        } else if matches!(source, "library" | "graveyard" | "hand")
            && (target == "hand" || onto)
            && same
        {
            if edge.get("endOf").truthy() {
                self.said("pick:graveyardOrder"); // the top one: here, any the filter keeps
            }
            pick(picks, edge.clone());
        } else if source == "graveyard" && matches!(target, "creatures" | "permanents") && !same {
            pick(picks, edge.clone()); // another player's card, onto my battlefield
        } else if source == "library" && target == "library" {
            if owner == side {
                pick(picks, edge.clone()); // a card found and put on top (which one the other player takes is theirs)
            }
        } else if matches!(source, "hand" | "graveyard") && target == "library" && same && all {
            // a whole hand or graveyard shuffled into the library: every card, by name
            let whole = if source == "hand" { "hand" } else { "gy" };
            let held = tok(sym!("{whole}:{owner}"));
            outputs.push((sym!("lib:{owner}"), held));
            inputs.push((sym!("{whole}:{owner}"), held));
            for held in self.whole_cards(owner) {
                let from = self
                    .net
                    .place(sym!("{whole}:{owner}:{held}"), "card", Some(owner));
                outputs.push((
                    self.net
                        .place(sym!("lib:{owner}:{held}"), "card", Some(owner)),
                    tok(from),
                ));
                inputs.push((from, tok(from)));
            }
        } else if source == "hand"
            && target == "library"
            && same
            && let Some(back) = put_back(q)
        {
            // "put two cards from your hand on top of your library": asked as the effect resolves, after its draws, card
            // by card (`put_back_requests`)
            let where_ = if edge.get("position").text() == "bottom" {
                "bottom"
            } else {
                "top"
            };
            outputs.push((
                self.rule_place(sym!("putBackReq:{owner}:{where_}"), owner),
                constant(back),
            ));
        } else if source == "graveyard" && target == "library" && same {
            pick(picks, edge.clone()); // a card of the graveyard put into the library
        } else if source == "hand" && target == "graveyard" {
            // the card cycled, or that discards itself (channel): the ability's cost (`costs`); a target player's discard:
            // their request (`discard_requests`)
            if edge.get("keyword").text() == "cycling"
                || at.contains(".costs[") && done.get("card").kind() == "self"
                || r.edges.iter().any(|e| {
                    e.get("type").text() == "targets"
                        && e.get("effect").text() == "discardCards"
                        && path_of(e) == at
                })
            {
                return;
            }
            // a discard: as many as the hand holds, up to the count (none from an empty hand); as a cost (an ability's
            // `costs`, an optional payment's `cost`, a spell's additional cost), the whole count, or it cannot be paid
            // (CR 601.2h)
            let hand = sym!("hand:{owner}");
            let paid = at.contains(".costs[")
                || at.ends_with(".cost")
                || at.contains(".cost.")
                || at.contains(".additionalCosts[");
            if whole_hand {
                // "discard your hand" as the cost of a permanent's ability (Lion's Eye Diamond): every card there, by
                // name; an empty hand pays it too
                let front = format!("hand:{owner}:");
                let moved: Vec<Sym> = inputs
                    .iter()
                    .map(|(p, _)| *p)
                    .filter(|p| p.starts_with(&front))
                    .collect(); // (`lands_enter`)
                let terms = std::iter::once((1.0, hand, false))
                    .chain(moved.iter().map(|p| (-1.0, *p, false)));
                let rest = lin(0.0, terms, 0.0);
                inputs.push((hand, tok(hand))); // (what the arcs before it left)
                outputs.extend(["gy", "discarded"].map(|zone| (sym!("{zone}:{owner}"), rest)));
                for held in self.whole_cards(owner) {
                    let place = sym!("hand:{owner}:{held}");
                    if !moved.contains(&place) {
                        inputs.push((place, tok(place)));
                        outputs.push((sym!("gy:{owner}:{held}"), tok(place)));
                    }
                }
                return;
            }
            let discard = if paid {
                amount
            } else {
                least(amount, tok(hand))
            };
            inputs.push((hand, discard));
            outputs.extend(["gy", "discarded"].map(|zone| (sym!("{zone}:{owner}"), discard)));
            // (as an ability resolves, what is paid is chosen then: "you may discard a card. If you do, ...")
            if (!paid || at.ends_with(".cost")) && amount == one() && !done.get("where").truthy() {
                picks.push((edge.clone(), "discard".into(), owner)); // which card: `_named_discards`
            }
        } else if source == "graveyard"
            && target == "exile"
            && !all
            && done.get("cards").kind() == "chosenTargets"
        {
            // "exile target card from a graveyard": one card of either, by name
            if number(q.get("value")) > 1.0 {
                self.said("pick:graveyard->exile:onlyOne"); // "up to two target cards": here, one
            }
            pick(picks, edge.clone());
        } else if target == "exile" {
            let zone = match source {
                "graveyard" => "gy",
                "hand" => "hand",
                "library" => "lib",
                _ => return,
            };
            let place = sym!("{zone}:{owner}");
            inputs.push((place, least(amount, tok(place))));
            outputs.push((sym!("exile:{owner}"), amount));
            if zone == "lib" {
                outputs.push((sym!("libOut:{owner}"), amount));
            }
        } else if target != "stack"
            || !flashback_grants(&r.card, r.index)
                .iter()
                .any(|(at, ..)| *at == path_of(edge))
        {
            self.said(sym!("edge:moves:{source}->{target}"));
        }
    }

    /// A `copyStackItem` of a chosen target spell its controller controls: (the spell filter, whether the copy may choose
    /// new targets), or None (a copy of something else: a resolving ability, the opponent's spell, one copy per other
    /// target, `forEachOtherTarget`).
    pub fn copied_spells(&self, definition: &Ir, edge: &Ir) -> Option<(Ir, bool)> {
        let at = path_of(edge);
        let effect = node_at(definition.get("rules"), at);
        if edge.get("effect").text() != "copyStackItem"
            || !effect.is_map()
            || effect.get("forEachOtherTarget").truthy()
            || effect.get("times").truthy()
        {
            return None;
        }
        let decision = target_decision(definition, at, &["object".into()])?;
        let candidates = decision.get("candidates");
        let controller = candidates.get("controller");
        if candidates.kind() != "spells"
            || controller.is_map() && !(mine(controller.kind()) && of_self(controller))
        {
            return None;
        }
        Some((
            candidates.get("where").clone(),
            effect.get("mayChooseNewTargets").truthy(),
        ))
    }

    /// A rule's effects as the move being built does them: those of each mode it chooses (`only_mode`) in place of their
    /// conditional, none of the modes it does not choose. Built for no mode in particular, a modal conditional stays
    /// whole.
    pub fn chosen_effects(&self, rule: &Ir) -> Vec<Ir> {
        let mut out: Vec<Ir> = Vec::new();
        for effect in rule.get("effects").items().iter().filter(|e| e.is_map()) {
            let alone = ir!([ir!({"effects": ir!([effect])})]);
            match (
                selection_mode(&alone, "rules[0].effects[0]".into()),
                &self.only_mode,
            ) {
                (Some(selection), Some(only)) if selection.0 == only.0 => {
                    if only.1.contains(&selection.1) {
                        out.extend(
                            effect
                                .get("then")
                                .items()
                                .iter()
                                .filter(|e| e.is_map())
                                .cloned(),
                        );
                    }
                }
                _ => out.push(effect.clone()),
            }
        }
        out
    }

    /// `rules[index]` of a card's definition, `{}` when there is none.
    fn rule_named(&self, side: Sym, name: Sym, index: i64) -> Ir {
        rule_of(self.card_def(side, name).get("rules"), index)
    }

    /// Proliferate (CR 701.27): a request `prolif:side`, which `proliferates` turns into one more of each kind of counter
    /// its controller chooses.
    pub fn proliferate(&mut self, side: Sym, name: Sym, index: i64) -> Vec<(Sym, Expr)> {
        let effects = self.chosen_effects(&self.rule_named(side, name, index));
        let count = effects
            .iter()
            .flat_map(walk_effects)
            .filter(|e| e.kind() == "proliferate")
            .count();
        if count == 0 {
            vec![]
        } else {
            vec![(
                self.net.place(sym!("prolif:{side}"), "event", Some(side)),
                constant(count as f64),
            )]
        }
    }

    /// "Creatures you control gain flying until end of turn if a creature card in your graveyard has flying. The same is
    /// true for ...": per keyword, a flag on the team until cleanup (`team:side:keyword`, `read_flags`; hexproof keeps the
    /// other player's targets off, `untargetable_targets`), set while such a card is in the graveyard. A creature that
    /// arrives later in the turn has it too (an over-approximation, CR 611.2c). A keyword no flag reads is left out, and
    /// an opponent's fills `approxKeywords`.
    pub fn team_keywords(&mut self, side: Sym, name: Sym, index: i64) -> Vec<(Sym, Expr)> {
        let mut out = Arcs::new();
        for effect in self.rule_named(side, name, index).get("effects").items() {
            let Some((keyword, held)) = graveyard_keyword(effect) else {
                continue;
            };
            let cards: Vec<(f64, Sym, bool)> = self
                .sorted_definitions(side)
                .iter()
                .filter(|(card, definition)| {
                    self.net.has(sym!("gy:{side}:{card}"))
                        && is_type(definition, "Creature".into())
                        && keywords(definition).contains(&held)
                })
                .map(|(card, _)| (1.0, sym!("gy:{side}:{card}"), false))
                .collect();
            if cards.is_empty() {
                continue;
            }
            let mut place = sym!("team:{side}:{keyword}");
            if !FLAG_KEYWORDS.contains(&keyword.as_str()) && keyword != "hexproof" {
                if side == "me" {
                    continue;
                }
                place = sym!("{APPROX_PREFIX}Keywords");
            } else if !self.net.has(place) {
                if keyword == "hexproof" {
                    self.untargetable
                        .push((side, place, creatures(), None, false));
                } else {
                    self.keyword_flags
                        .push((place, keyword, side, creatures(), None, None));
                }
            }
            self.net.place_as(
                place,
                "rule",
                place.starts_with("team:").then_some(side),
                "",
                false,
            );
            out.push((place, least(one(), lin(0.0, cards, 0.0))));
        }
        out
    }

    /// Every land card of a hand enters at once (Manabond): each name as many times as the hand holds it, with the
    /// "whenever a land enters" triggers in play, and those of a land that enters with them (Field of the Dead sees each
    /// of them, itself included). Their own other enter triggers and the cards of the hand the net cannot name are left
    /// out.
    pub fn lands_enter(
        &mut self,
        side: Sym,
        inputs: &mut Vec<(Sym, Expr)>,
        outputs: &mut Vec<(Sym, Expr)>,
    ) {
        let lands: Vec<(Sym, Ir)> = self
            .whole_cards(side)
            .into_iter()
            .map(|n| (n, self.card_def(side, n)))
            .filter(|(n, d)| is_type(d, "Land".into()) && self.net.has(sym!("hand:{side}:{n}")))
            .collect();
        for (name, definition) in &lands {
            let hand = sym!("hand:{side}:{name}");
            let held = tok(hand);
            inputs.extend([(hand, held), (sym!("hand:{side}"), held)]);
            for (place, weight) in self.enter_arcs(side, *name, definition, false) {
                if let Some(each) = weight.constant() {
                    outputs.push((place, tokens(hand, each)));
                } else if let Some(sum) = weight.as_lin() {
                    // as many as the hand holds while its listener is there
                    let there = lin(
                        sum.constant * 1e6,
                        sum.terms.iter().map(|t| Term {
                            coef: t.coef * 1e6,
                            ..*t
                        }),
                        0.0,
                    );
                    outputs.push((place, least(held, there)));
                }
            }
        }
        let every = lin(
            0.0,
            lands
                .iter()
                .map(|(n, _)| (1.0, sym!("hand:{side}:{n}"), false)),
            0.0,
        );
        for (place, owner, card, _) in self.enter_listeners.get(&side).into_iter().flatten() {
            if *owner == side && lands.iter().any(|(n, _)| n == card) {
                outputs.push((
                    *place,
                    least(every, tokens(sym!("hand:{side}:{card}"), 1e6)),
                ));
            }
        }
    }

    /// The requests of a dig (`dig_requests`): the cards still looked at, and what each choice takes.
    pub fn dig_asked(&mut self, dig: &Dig, side: Sym, name: Sym, index: i64) -> Vec<(Sym, Expr)> {
        let key = sym!("{side}:{name}:{index}");
        self.digs.insert(key, dig.clone());
        let left = self.rule_place(sym!("digLeft:{key}"), side);
        let mut out: Arcs = vec![(
            left,
            least(self.quantity(&dig.look, side), tok(sym!("lib:{side}"))),
        )];
        for (j, take) in dig.takes.iter().enumerate() {
            let place = self.rule_place(sym!("digReq:{key}:{j}"), side);
            out.push((place, constant(take.most as f64)));
            if let Some((more, condition)) = &take.more {
                match self.when(condition, side, true) {
                    None => self.said("dig:condition"),
                    Some(met) => out.extend((0..*more).map(|_| (place, met))),
                }
            }
        }
        out
    }

    /// 1 while a condition on counts holds (or does not, `holds` false) as the move is made, else 0; None for one the net
    /// does not read.
    pub fn when(&mut self, condition: &Ir, side: Sym, holds: bool) -> Option<Expr> {
        let kind = condition.kind();
        if kind == "not" {
            return self.when(condition.get("operand"), side, !holds);
        }
        if matches!(kind, "and" | "or") {
            let tests: Vec<Option<Expr>> = condition
                .get("operands")
                .items()
                .iter()
                .map(|c| self.when(c, side, holds))
                .collect();
            if tests.len() > 1 && (kind == "and") != holds {
                return None; // (one of them is enough: no weight says it)
            }
            return tests
                .into_iter()
                .try_fold(one(), |met, test| test.map(|test| least(met, test)));
        }
        let where_ = condition.get("where");
        if kind == "objectMatchesFilter"
            && condition.get("object").kind() == "self"
            && where_.kind() == "hasCounter"
            && where_.get("maximum").is_null()
        {
            // "if it has four or more quest counters on it": as many of that counter on the source, or none is read
            let counted = ir!({
                "kind": "compare", "operator": ">=",
                "left": ir!({"kind": "countCounters", "object": ir!({"kind": "self"}), "counter": where_.get("counter").clone()}),
                "right": ir!({"kind": "integer", "value": where_.find("minimum").map_or(1.0, number) as i64})
            });
            return self.when(&counted, side, holds);
        }
        let told = condition.get("operator").text();
        let against = opposite(told).filter(|_| kind == "compare")?;
        let op = if holds { told } else { against };
        let (left, right) = (
            self.counted(condition.get("left"), side),
            self.counted(condition.get("right"), side),
        );
        let (left, right) = (left?.as_lin()?, right?.as_lin()?);
        if left.terms.is_empty() && right.terms.is_empty() || op == "!=" {
            return None;
        }
        // 1 while `a` is at least `b` + `more`
        let at_least = |a: &crate::expr::Lin, b: &crate::expr::Lin, more: f64| {
            let terms = a.terms.iter().copied().chain(b.terms.iter().map(|t| Term {
                coef: -t.coef,
                ..*t
            }));
            least(one(), lin(a.constant - b.constant - more + 1.0, terms, 0.0))
        };
        Some(match op {
            "==" => least(at_least(left, right, 0.0), at_least(right, left, 0.0)),
            ">=" => at_least(left, right, 0.0),
            ">" => at_least(left, right, 1.0),
            "<" => at_least(right, left, 1.0),
            _ => at_least(right, left, 0.0),
        })
    }

    /// The effect at `path` is done here: the conditions above it that no pass reads (`unread_condition`) are said, as the
    /// net does it whether they hold or not.
    pub fn done_whatever(&mut self, card: &Ir, path: Sym, side: Sym) {
        for (start, then) in branches(path) {
            let node = node_at(card.get("rules"), path.as_str()[..start].into());
            if !matches!(node.kind(), "conditional" | "conditionalEffect") {
                continue;
            }
            let Some(kind) = unread_condition(node.get("condition")) else {
                continue;
            };
            if self.when(node.get("condition"), side, then).is_none() {
                self.said(sym!("condition:{kind}"));
            }
        }
    }

    /// A weight that holds nothing back (`BIG_GUARD`) while the effect at `path` is on the branch its conditions on counts
    /// choose ("then if your library has no card, you win the game"); None when no such condition stands above it.
    pub fn branch_taken(&mut self, card: &Ir, path: Sym, side: Sym) -> Option<Expr> {
        let rules = card.get("rules");
        // (a condition may count the counters the ability has just put, CR 608.2c)
        self.put_before = counters_put_before(rules, path);
        let mut gate: Option<Expr> = None;
        for (start, then) in branches(path) {
            let node = node_at(rules, path.as_str()[..start].into());
            if !matches!(node.kind(), "conditional" | "conditionalEffect") {
                continue;
            }
            let Some(mut met) = self.when(node.get("condition"), side, then) else {
                continue;
            };
            let head = path.as_str().split('.').next().unwrap_or_default();
            if node_at(rules, head.into()).kind() == "spellAbility" {
                met = off_the_hand(met, sym!("hand:{side}"));
            }
            gate = Some(gate.map_or(met, |gate| least(gate, met)));
        }
        gate.map(|gate| times(gate, BIG_GUARD))
    }

    /// An ability that looks at the top cards of its controller's library and puts them back in the order its controller
    /// chooses (`lookAtTopCards` then a `chooseOrder` over the cards it looked at): that many cards on top are seen and
    /// ordered (`libSeen`), no more than the library holds. The proof search then chooses the next draws (CR 401.2: the
    /// order is known).
    pub fn library_seen(&mut self, side: Sym, name: Sym, index: i64) -> Vec<(Sym, Expr)> {
        let card = self.card_def(side, name);
        let rules = card.get("rules");
        let rule = rule_of(rules, index);
        let effects = self.chosen_effects(&rule);
        let mut out = Arcs::new();
        let before = usize::try_from(index).unwrap_or(0).min(rules.items().len());
        let mut drawn = rule.kind() == "spellAbility"
            && rules.items()[..before].iter().any(|r| {
                r.kind() == "spellAbility"
                    && walk_effects(r.get("effects"))
                        .iter()
                        .any(|e| e.kind() == "drawCards")
            });
        let looks = |effect: &Ir| {
            effect.kind() == "lookAtTopCards"
                && effect.get("count").kind() == "integer"
                && mine(effect.get("zone").get("player").kind())
        };
        for effect in &effects {
            drawn |= effect.kind() == "drawCards";
            let bind = text_or(effect.get("bind"));
            let which = ["surveil", "scry"]
                .into_iter()
                .find(|w| bind.ends_with(&format!("{w}LookedCards")));
            if let Some(which) = which.filter(|_| looks(effect)) {
                // surveil, scry: how many cards its player looks at, then chooses for (`look_requests`)
                let place = self.rule_place(
                    sym!(
                        "lookReq:{side}:{which}:{}",
                        if drawn { "then" } else { "first" }
                    ),
                    side,
                );
                out.push((place, constant(number(effect.get("count").get("value")))));
            }
        }
        for look in &effects {
            let ordered = effects.iter().any(|e| {
                e.kind() == "chooseOrder" && e.get("objects").get("binding") == look.get("bind")
            });
            if !looks(look) || !ordered || look.get("zone").kind() != "library" {
                continue;
            }
            let count = constant(number(look.get("count").get("value")));
            let seen = sym!("libSeen:{side}");
            let room = lin(
                0.0,
                [(1.0, sym!("lib:{side}"), false), (-1.0, seen, false)],
                0.0,
            );
            out.push((seen, least(count, room)));
            let shuffles = effects.iter().any(|e| {
                e.kind() == "optionalEffects"
                    && walk_effects(e.get("effects"))
                        .iter()
                        .any(|x| x.kind() == "shuffleZone")
            });
            let how = if shuffles { "orderOrShuffle" } else { "order" };
            out.push((
                self.rule_place(sym!("lookReq:{side}:{how}:first"), side),
                count,
            ));
        }
        out
    }

    pub fn note_player_arc(
        &mut self,
        ability: Sym,
        side: Sym,
        name: Sym,
        edge: &Ir,
        owner: Sym,
        arc: (Sym, Expr),
    ) {
        let path = path_of(edge);
        let definition = self.card_def(side, name);
        if targets_a_player(&definition, path) {
            // the effects aimed at one chosen player (its life loss, its draws) move together
            let decision = player_target(&definition, path).unwrap_or_default();
            let id = decision.find("id").map_or(path, text_of);
            let key = sym!(
                "{}#{id}",
                path.as_str().split('.').next().unwrap_or_default()
            );
            self.player_arcs
                .entry(ability)
                .or_default()
                .entry(key)
                .or_default()
                .entry(owner)
                .or_default()
                .push(arc);
        }
    }

    /// An effect on a target player (damage to any target, "target player loses life", "target player draws") reaches the
    /// one player chosen (CR 115.1): the move hits the opponent, and a variant hits its controller instead. The walker
    /// gives the opponent's arc, and both players' when it reads the target as either: the variant keeps one of them. The
    /// effects aimed at one chosen player move together (one variant, not one per effect); two players chosen apart ("target
    /// player creates", "target player draws" of two modes) are told by their decision (`aims`), and `targetPlayer` when they
    /// are the same.
    ///
    /// An arc equal to a noted one is taken for it; once a number is chosen, one arc for each noted: another effect may do
    /// as much with that number alone.
    pub fn player_variants(&mut self, t: &Transition, side: Sym, name: Sym) -> Vec<Transition> {
        let mut out = vec![t.clone()];
        let prefix = format!("ability:{side}:{name}");
        let foe = other(side);
        for (ability, groups) in &self.player_arcs {
            if ability
                .as_str()
                .rsplit_once(':')
                .is_none_or(|(front, _)| front != prefix)
            {
                continue;
            }
            for (chosen, group) in groups {
                let chosen = chosen.split_once('#').map_or("", |(_, id)| id);
                let of = |who: Sym| group.get(&who).map_or(&[][..], Vec::as_slice);
                let (foes, owns) = (of(foe), of(side));
                if foes.is_empty() {
                    continue;
                }
                let mut variants: Vec<Transition> = Vec::new();
                for base in out {
                    let written = |arcs: &[(Sym, Expr)]| -> Arcs {
                        arcs.iter().map(|arc| as_numbered(&base, *arc)).collect()
                    };
                    let (foes, owns) = (&written(foes)[..], &written(owns)[..]);
                    let split = |arcs: &Arcs, noted: &[(Sym, Expr)]| -> (Arcs, Arcs) {
                        let mut left = noted.to_vec();
                        arcs.iter().copied().partition(|arc| {
                            let at = left.iter().position(|one| one == arc);
                            if let Some(at) = at.filter(|_| base.renumbered()) {
                                left.swap_remove(at);
                            }
                            at.is_some()
                        })
                    };
                    let there = split(&base.outputs, foes).0;
                    let copies = written(&self.copy_arcs);
                    if there.iter().all(|f| copies.contains(f)) {
                        // a variant aimed at a creature dropped the player's arc, not its storm copies'
                        variants.push(base);
                        continue;
                    }
                    let without = |arcs: &Arcs, gone: &[(Sym, Expr)]| split(arcs, gone).1;
                    // (what is taken, a mill's cards: an arc that gives is not one of a target that leaves)
                    let taken = |noted: &[(Sym, Expr)]| -> Arcs {
                        let gives = |arc: &&(Sym, Expr)| base.outputs.contains(*arc);
                        noted.iter().filter(|arc| !gives(arc)).copied().collect()
                    };
                    let mut aimed = without(&base.outputs, foes);
                    for foe in &there {
                        // the same effect on its controller: the walker's own arc, else the foe's mirrored
                        let (zone, at, kind) = foe.0.parts();
                        let named = at == other(side).as_str() && !kind.is_empty();
                        let place = if named {
                            sym!("{zone}:{side}:{kind}")
                        } else {
                            let front = foe.0.as_str().rsplit_once(':');
                            sym!(
                                "{}:{side}",
                                front.map_or(foe.0.as_str(), |(front, _)| front)
                            )
                        };
                        // (what the other player's own cards see of it is not mirrored on mine)
                        let mirrored = !named || !foe.0.starts_with("trig:") && self.net.has(place);
                        if mirrored
                            && !base
                                .outputs
                                .iter()
                                .any(|arc| arc.0 == place && owns.contains(arc))
                        {
                            aimed.push((place, foe.1));
                        }
                    }
                    let before = base.told("aims").entries();
                    let aims = |who: &str| {
                        let all = base.told("aims").with(chosen, who);
                        let same = before.iter().all(|(_, other)| *other == *who);
                        let said = if same { Ir::from(who) } else { Ir::Null };
                        base.provenance.with("aims", all).with("targetPlayer", said)
                    };
                    // (one name for each when several players are chosen)
                    let own = |of: Sym, one: &str, more: &str| {
                        if before.is_empty() {
                            sym!("{of}{one}")
                        } else {
                            sym!("{of}{more}{chosen}")
                        }
                    };
                    // a mill also takes the cards from the library of the player it is aimed at; a keyword granted to a
                    // team (its transfers) and the resets go with each variant
                    let made =
                        |id: Sym, label: Sym, inputs: Arcs, outputs: Arcs, who: &str| Transition {
                            inputs,
                            outputs,
                            reads: base.reads.clone(),
                            guards: base.guards.clone(),
                            generic: base.generic,
                            resets: base.resets.clone(),
                            transfers: base.transfers.clone(),
                            max_fires: base.max_fires,
                            paid: base.paid.clone(),
                            provenance: aims(who),
                            ..Transition::new(id, base.kind.as_str(), base.side, base.card, label)
                        };
                    variants.push(made(
                        base.id,
                        base.label,
                        without(&base.inputs, &taken(owns)),
                        without(&base.outputs, owns),
                        "opponent",
                    ));
                    variants.push(made(
                        own(base.id, "^self", "^self="),
                        own(
                            base.label,
                            ", aimed at its controller",
                            ", its controller for ",
                        ),
                        without(&base.inputs, &taken(foes)),
                        aimed,
                        "me",
                    ));
                }
                out = variants;
            }
        }
        out
    }

    /// `[r for r in rules if isinstance(r, Mapping)][index]`, or None.
    fn mapped_rule(&self, side: Sym, name: Sym, index: i64) -> Option<Ir> {
        let index = usize::try_from(index).ok()?;
        self.card_def(side, name)
            .get("rules")
            .items()
            .iter()
            .filter(|r| r.is_map())
            .nth(index)
            .cloned()
    }

    /// The ability's objects are chosen among its controller's own permanents (an IR `choosePermanents` whose candidates
    /// the source's controller controls): no removal.
    pub fn own_choice(&self, side: Sym, name: Sym, index: i64) -> bool {
        self.mapped_rule(side, name, index).is_some_and(|rule| {
            rule.get("effects").items().iter().any(|effect| {
                let controller = effect.get("candidates").get("controller");
                effect.kind().starts_with("choose")
                    && mine(controller.kind())
                    && of_self(controller)
            })
        })
    }

    /// Keywords an ability grants until end of turn, read from the rule's effects (the v1 graph keeps no edge for them): to
    /// a chosen creature or to the source itself. A grant in the branch of a chosen mode counts when the move being built
    /// chooses that mode (`only_mode`), with the pumps of its branch.
    pub fn grants(&mut self, side: Sym, name: Sym, index: i64) -> Vec<(Ir, Sym, Sym)> {
        let Some(rule) = self.mapped_rule(side, name, index) else {
            return vec![];
        };
        let card = self.card_def(side, name);
        if animation(&card).is_some_and(|a| a.0 == index)
            && self
                .net
                .kinds
                .contains_key(&(side, sym!("{name}{ANIMATED}")))
        {
            return vec![]; // the keywords it gives itself as it becomes a creature are its kind's
        }
        let effects = modal_effects(rule.get("effects"));
        let every: Vec<Ir> = effects.iter().map(|(e, _)| e.clone()).collect();
        let this_turn = |e: &Ir| e.get("duration").kind() == "untilEndOfCurrentTurn";
        let mut out: Vec<(Ir, Sym, Sym)> = Vec::new();
        for (effect, selection) in &effects {
            if !matches!(effect.kind(), "grantKeyword" | "grantAbility") {
                continue;
            }
            if let Some((decision, mode)) = selection
                && !self
                    .only_mode
                    .as_ref()
                    .is_some_and(|only| only.0 == *decision && only.1.contains(mode))
            {
                continue; // a mode this move does not choose (or a modal ability the net does not split)
            }
            let target = text_of(effect.get("object").get("kind"));
            let reached = matches!(target.as_str(), "chosenTarget" | "self" | "eachPermanent");
            let mut choices: Vec<Sym> = Vec::new();
            let keyword: Sym = if effect.kind() == "grantAbility" {
                let ability = effect.get("ability");
                if ability.kind() != "keywordAbility" {
                    continue; // an activated or mana ability: `granted_abilities`, `sagas`
                }
                let inner = ability.get("ability");
                if inner.kind() == "enchant"
                    && inner.get("linkedToSource").truthy()
                    && target == "self"
                {
                    continue; // the creature it puts onto the battlefield, which it is attached to
                }
                // protection from a colour, or from the colour chosen as it resolves: one keyword per colour that may be
                // chosen (`expand_picks` makes one variant each)
                choices = protection_choices(inner, &every).unwrap_or_default();
                if choices.is_empty() || !this_turn(effect) || !reached {
                    self.said(sym!("grant:{}:{target}", inner.get("kind").py_str()));
                    continue;
                }
                choices[0]
            } else {
                granted(&effect.get("keyword").py_str()).into()
            };
            if !this_turn(effect)
                || !reached
                || !is_combat_keyword(&keyword)
                    && !matches!(keyword.as_str(), "cantBlock" | "indestructible")
                || target == "eachPermanent" && keyword == "cantBlock"
            {
                self.said(sym!("grant:{keyword}:{target}"));
                continue;
            }
            let same: Vec<&Ir> = effects
                .iter()
                .filter(|(e, mode)| {
                    (mode.is_none() || mode == selection)
                        && e.kind() == "modifyPowerToughness"
                        && target == "chosenTarget"
                        && e.get("object").get("id") == effect.get("object").get("id")
                        && this_turn(e)
                })
                .map(|(e, _)| e)
                .collect();
            let mut given =
                ir!({..effect, "from": sym!("ability:{side}:{name}:{index}"), "source": name});
            if let [pump] = same[..] {
                // +X/+Y on the same chosen creature
                let (power, toughness) = (pump.get("power"), pump.get("toughness"));
                if power.kind() == "integer"
                    && toughness.kind() == "integer"
                    && number(toughness.get("value")) >= 0.0
                {
                    let pump = Ir::tuple([
                        Ir::from(number(power.get("value"))),
                        Ir::from(number(toughness.get("value"))),
                    ]);
                    given = given.with("pump", pump);
                }
            }
            if choices.len() > 1 {
                given = given.with("choices", Ir::list(choices));
            }
            out.push((given, "grant".into(), keyword));
        }
        out
    }

    /// The effect at `path` belongs to a mode other than those the move being built chooses (`only_mode`: the decision and
    /// the modes), under its `selectionContains` condition.
    pub fn other_mode(&self, definition: &Ir, path: Sym) -> bool {
        let Some((decision, modes)) = &self.only_mode else {
            return false;
        };
        let Some((_, _, effect)) = effect_at(&path) else {
            return false;
        };
        let node = node_at(definition.get("rules"), effect.into());
        let condition = node.get("condition");
        condition.kind() == "selectionContains"
            && condition.get("selection").get("decisionId").sym() == Some(*decision)
            && !modes.contains(&text_of(condition.get("value")))
    }

    /// A `destroyPermanent` of each permanent a filter accepts (`eachPermanent`): the sides it reaches (both, unless a
    /// player or controller is named), its filter, and the mode of a one-mode spell it belongs to (its
    /// `selectionContains` condition), else None; and any other condition it is behind, whether it must hold (`then`) or
    /// not (`else`), with its rule's index.
    pub fn each_destroyed(&self, side: Sym, name: Sym, path: Sym) -> Option<EachDestroyed> {
        let card = self.card_def(side, name);
        let rules = card.get("rules");
        let effect = node_at(rules, path);
        let target = effect.get("permanent");
        if target.kind() != "eachPermanent" {
            return None;
        }
        let player = target.get("player").or(target.get("controller")).kind();
        let sides = if mine(player) {
            vec![side]
        } else if theirs(player) {
            vec![other(side)]
        } else {
            vec![side, other(side)]
        };
        // `(rules\[(\d+)\]\.effects\[\d+\])\.(then|else)\[\d+\]$`
        let head = effect_at(&path)
            .and_then(|(rule, _, parent)| {
                let rest = &path.as_str()[parent.len()..];
                let (holds, rest) = match rest.strip_prefix(".then[") {
                    Some(rest) => (true, rest),
                    None => (false, rest.strip_prefix(".else[")?),
                };
                rest.strip_suffix(']')
                    .filter(|n| crate::cards::card_fields::is_digits(n))?;
                Some((
                    node_at(rules, parent.into()).get("condition").clone(),
                    holds,
                    rule,
                ))
            })
            .filter(|(condition, ..)| condition.truthy());
        let where_ = target.get("where").clone();
        Some(match head {
            Some((condition, true, _)) if condition.kind() == "selectionContains" => {
                (sides, where_, Some(text_of(condition.get("value"))), None)
            }
            behind => (sides, where_, None, behind),
        })
    }

    /// Every created trigger the net reads is known (`installed`) before any cast is built: a "whenever you cast a
    /// creature spell this turn" fires on the casts built before the one that creates it (`cast_signal`).
    pub fn watch_created_triggers(&mut self) {
        for side in self.net.players.clone() {
            for (name, definition) in self.cards_of(side) {
                for index in 0..definition.get("rules").items().len() {
                    self.installs(side, name, index as i64, false);
                }
            }
        }
    }

    /// The triggers an ability creates until end of turn ("whenever a creature dies this turn, ...",
    /// `installCreatedTrigger`, CR 603.7): each one it resolves sets a listener place `installed:` (cleared at cleanup,
    /// `add_control_net`), whose events fire the created trigger once per listener (`installed_signals`, a spell cast:
    /// `cast_signal`; `installed_triggers`). Another lifetime or a trigger that fires once is not built (and is `report`ed
    /// as unclassified).
    pub fn installs(&mut self, side: Sym, name: Sym, index: i64, report: bool) -> Vec<(Sym, Expr)> {
        let card = self.card_def(side, name);
        let Some(rule) = usize::try_from(index)
            .ok()
            .and_then(|i| card.get("rules").items().get(i))
        else {
            return vec![];
        };
        let mut out = Arcs::new();
        let created = effect_paths(rule, sym!("rules[{index}]"))
            .into_iter()
            .filter(|(_, node)| node.kind() == "installCreatedTrigger");
        for (n, (path, node)) in created.enumerate() {
            let event = node.get("event");
            if !created_trigger_read(&node) {
                if report {
                    self.said(sym!("installCreatedTrigger:{}", event.get("kind").py_str()));
                }
                continue;
            }
            let listener = sym!("installed:{side}:{name}:{index}:{n}");
            if !self.installed.contains_key(&listener) {
                self.net.place_as(
                    listener,
                    "rule",
                    Some(side),
                    "a created trigger until end of turn",
                    false,
                );
                let label = match event.kind() {
                    "permanentDied" => "dies",
                    "spellCast" => "casts a spell",
                    _ => "leaves the battlefield",
                };
                let pending = self.net.place_as(
                    sym!("trig:{side}:{name}:{index}:installed{n}"),
                    "event",
                    Some(side),
                    label,
                    true,
                );
                self.installed.insert(listener, ir!({
                    "side": side, "card": name, "index": index, "path": path, "pending": pending, "event": event, "effects": &node
                }));
            }
            out.push((listener, one()));
        }
        out
    }
}

/// Are the cards an effect has its player discard taken at random?
fn discards_at_random(effect: &Ir) -> bool {
    effect.kind() == "discardCards" && effect.get("selectionProvenance").kind() == "random"
}
