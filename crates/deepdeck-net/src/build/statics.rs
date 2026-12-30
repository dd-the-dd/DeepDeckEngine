//! Port of `petri_build_statics.py`: static abilities and the guards they put on moves.
//!
//! Owns the four families of statics (permission, prohibition, cost, timing), anthems and count bonuses, conditional
//! statics and their gates, activation conditions, and the attack, block and targeting restrictions.

use crate::build::chosen_types::typed_bonus;
use crate::build::core::{Builder, STATIC_FLAGS, TOKEN_TIMES, card_of, parts_of, str_or};
use crate::build::granted_mana::gives_mana;
use crate::build::legends::tokens_not_legendary;
use crate::build::tapped_arrivals::enters_tapped_itself;
use crate::cards::cast_profile::{card_colors, land_color_of};
use crate::cards::graph::other;
use crate::cards::readers::{
    FLAG_KEYWORDS, PROTECTED, attacks_alone, blocks_only_flyers, casts_itself_from,
    controller_of_self, counter_tax, creature_count_guards, effect_paths, events_this_turn,
    gives_free_casts, is_type, keyword_abilities, land_color, number, own_counter_elsewhere,
    threshold_guards, uncounterable, weakens_attackers,
};
use crate::expr::{Term, carried_const};
use crate::kinds::{
    ATTACKS_ALONE, BLOCKS_ONLY_FLYERS, UNKNOWN_KINDS, UNTARGETABLE, color_word, derive_kind,
    granted, is_combat_keyword, is_model, lineage, power_of, protects,
};
use crate::net::{BIG_GUARD, Uncounterable, count};
use crate::shields::{AGAINST, AIMS};
use crate::zones::{
    BATTLEFIELD_ZONES, IDLE_ZONES, SORCERY_STEPS, STEPS, UNOFFERED_STEPS, engine_step, phase_place,
    sorcery_window,
};
use crate::{
    Expr, Family, Guard, Ir, Kind, Map, Op, Set, Sym, Transition, constant, ir, least, lin, sym,
    tokens,
};
use std::sync::Arc;

const PERMISSIONS: [&str; 6] = [
    "additionalLandPlay",
    "noMaximumHandSize",
    "playLandsFromGraveyard",
    "castingPermission",
    "modifyMaximumHandSize",
    "playCardsFromTopLibrary",
];
fn prohibition(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "prohibitCast" | "castLimitPerTurn" | "prohibitCastFromZones" => "cast",
        "prohibitEnterBattlefieldFromZones" | "prohibitUncastBattlefieldEntry" => "enter",
        "prohibitActivation" => "activate",
        "prohibitPlayerAction" => "action",
        "prohibitDraw" | "drawLimitPerTurn" | "replaceDraw" => "draw",
        "cantAttackSourceController" => "attack",
        "doesNotUntap" => "untap",
        "suppressTriggerCreation" => "trigger",
        _ => return None,
    })
}
/// What a permanent gives or forbids with a place of its own, taken back as it leaves (`anthems_leave`).
const LEAVING: [&str; 9] = [
    "extraLand:",
    "landDrops:",
    "noMaxHand:",
    "perm:",
    "keep:",
    "gyExile:",
    "entersTapped:",
    "untargetable:",
    "prohibit:attack:",
];
const LEAVING_TOO: &str = "prohibit:abilities:";
/// `COSTS`: whether the static is a reducer (else a tax).
fn cost_static(kind: &str) -> Option<bool> {
    match kind {
        "reduceCastingCost" | "reduceOwnGenericCastingCost" => Some(true),
        "increaseOwnCastingCost"
        | "minimumCastingMana"
        | "additionalCastingCost"
        | "attackTax"
        | "modifyActivationCost" => Some(false),
        _ => None,
    }
}
/// The statics put on the moves they close (`locks`).
pub const BANS: [&str; 8] = [
    "prohibitCast",
    "castLimitPerTurn",
    "prohibitCastFromZones",
    "prohibitActivation",
    "prohibitEnterBattlefieldFromZones",
    "prohibitUncastBattlefieldEntry",
    "castOnlyAtSorceryTiming",
    "minimumCastingMana",
];
/// `inPlay:side:card`: the copies of a card on the battlefield (`sources_in_play`).
pub const IN_PLAY: &str = "inPlay";
/// `ready:side:card`: the untapped ones.
pub const READY: &str = "ready";
const TIMING: [&str; 4] = [
    "grantFlashCasting",
    "castAsThoughFlash",
    "activateAsThoughInstant",
    "castOnlyAtSorceryTiming",
];
/// How many token multipliers count together for a player (`token_multiplier`): a third one's tokens are left out.
pub const TOKEN_COPIES: i64 = 2;
/// `CONTINUOUS`: not one of the four families, but read as a product: an anthem adds power while it stays.
const PUMP: &str = "modifyPowerToughness";
/// What a place of `lasting_statics` holds when attackers lose power until its player's next turn.
pub const WEAKENED: &str = "attackersWeakened";
/// The card types (CR 300.1, Tribal the old name of Kindred).
const CARD_TYPES: [&str; 10] = [
    "Artifact",
    "Battle",
    "Creature",
    "Enchantment",
    "Instant",
    "Kindred",
    "Land",
    "Planeswalker",
    "Sorcery",
    "Tribal",
];
/// What limits a cost change to some casts, or to some of its mana, and no cast here reads.
const COST_TERMS: [&str; 11] = [
    "condition",
    "targetWhere",
    "targetCandidates",
    "spellTarget",
    "firstEachTurn",
    "castOrdinal",
    "sourceZone",
    "sourceZoneOwner",
    "sourceZoneNot",
    "spellOwner",
    "coloredMana",
];
/// The quantities a condition may compare: what the net counts, and numbers.
const COUNTED: [&str; 16] = [
    "integer",
    "sumPowers",
    "countDistinctCardTypes",
    "countCards",
    "countPermanents",
    "countEventsThisTurn",
    "spellsCastThisTurn",
    "devotion",
    "boundValue",
    "countOpponentCounters",
    "countPlayerCounters",
    "lifeGainedThisTurn",
    "lifeLostThisTurn",
    "add",
    "subtract",
    "multiply",
];

/// Guards that hold while a condition does, and while it does not.
pub type Gates = (Vec<Guard>, Vec<Guard>);
/// (a constant, the coefficient of each amount): `Builder::linear`.
pub type Linear = (f64, Map<Sym, f64>);
type Presence = Vec<(Sym, Expr)>;

fn zero() -> Ir {
    ir!({"kind": "integer", "value": 0_i64})
}
/// `value.get("kind") == "integer"`: its number.
fn integer_in(value: &Ir) -> Option<f64> {
    (value.kind() == "integer").then(|| number(value.get("value")))
}
fn mine(kind: &str) -> bool {
    matches!(kind, "controllerOf" | "you")
}
fn theirs(kind: &str) -> bool {
    matches!(kind, "opponentsOf" | "opponent")
}
/// `const == {"kind": "cardTypeContains", "value": "Creature"}`.
fn of_creatures(where_: &Ir) -> bool {
    *where_ == ir!({"kind": "cardTypeContains", "value": "Creature"})
}
/// (`hand`, `gy`, `lib`) of a zone's kind.
fn short_zone(zone: &Ir) -> Option<&'static str> {
    match zone.kind() {
        "hand" => Some("hand"),
        "graveyard" => Some("gy"),
        "library" => Some("lib"),
        _ => None,
    }
}
fn plain(terms: impl IntoIterator<Item = Sym>, coef: f64) -> Vec<(f64, Sym, bool)> {
    terms.into_iter().map(|p| (coef, p, false)).collect()
}
fn minus(terms: &[Term]) -> impl Iterator<Item = Term> + '_ {
    terms.iter().map(|t| Term {
        coef: -t.coef,
        ..*t
    })
}

/// The kind of object whose activated abilities a `prohibitActivation` names (`abilities.sources`: "attachedPermanent"
/// for an Aura's enchanted creature), or None when it names none (a player's activations).
pub fn object_sources(modifier: &Ir) -> Option<Sym> {
    let kind = modifier.get("abilities").get("sources").get("kind");
    kind.truthy().then(|| kind.py_str().into())
}

/// The card types its type line names (before the dash: supertypes and subtypes left out).
pub fn card_types(definition: &Ir) -> Set<Sym> {
    let line = str_or(definition.get("typeLine"));
    // `re.split(r"\s[\u2014-]\s", line, maxsplit=1)[0]`
    let letters: Vec<char> = line.chars().collect();
    let dash = letters.windows(3).position(|w| {
        w[0].is_whitespace() && matches!(w[1], '\u{2014}' | '-') && w[2].is_whitespace()
    });
    let line: String = letters[..dash.unwrap_or(letters.len())].iter().collect();
    line.split_whitespace()
        .filter(|word| CARD_TYPES.contains(word))
        .map(|word| {
            if word == "Tribal" {
                "Kindred".into()
            } else {
                word.into()
            }
        })
        .collect()
}

/// `GRANTED.get(str(keyword), str(keyword))` of a grant.
fn keyword_of(modifier: &Ir) -> Sym {
    granted(&modifier.get("keyword").py_str()).into()
}

/// A static's grant of a combat keyword to its own permanent ("this creature has flying").
pub fn own_grant(modifier: &Ir) -> bool {
    modifier.kind() == "grantKeyword"
        && modifier.get("objects").kind() == "self"
        && is_combat_keyword(&keyword_of(modifier))
}

/// A modifier of every creature in play, of both players and with no other test.
pub fn every_creature(modifier: &Ir) -> bool {
    let objects = modifier.get("objects");
    objects.kind() == "permanents"
        && !objects.get("controller").truthy()
        && !objects.get("excludeSource").truthy()
        && of_creatures(objects.get("where"))
}

/// A `blockRestriction` on its own creature whose blockers are the creatures with power less than its power.
pub fn smaller_cant_block(modifier: &Ir) -> bool {
    modifier.kind() == "blockRestriction"
        && modifier.get("attackers").kind() == "self"
        && modifier
            .get("blockers")
            .get("where")
            .walk()
            .iter()
            .any(|node| {
                let (left, right) = (node.get("left"), node.get("right"));
                node.kind() == "compare"
                    && node.get("operator").text() == "<"
                    && left.kind() == "powerOf"
                    && left.get("object").kind() == "candidate"
                    && right.kind() == "powerOf"
                    && right.get("object").kind() == "self"
            })
}

/// The creatures a selector of a combat rule names: the source itself, or those of these players that pass the filter; of
/// them only those whose power stands so to an amount.
#[derive(Clone, Debug)]
pub struct Chosen {
    itself: bool,
    sides: Vec<Sym>,
    where_: Ir,
    power: Option<(Sym, Expr)>,
}
/// While `here` holds a token, the attackers can't attack (no blockers), or the blockers can't block them (CR 508.1c,
/// 509.1b).
#[derive(Clone, Debug)]
pub struct CombatRule {
    here: Sym,
    side: Sym,
    name: Sym,
    attackers: Chosen,
    blockers: Option<Chosen>,
}
/// A filter the net knows of each creature kind.
fn known_of_a_kind(where_: &Ir) -> bool {
    match where_.kind() {
        "and" | "or" => where_.get("operands").items().iter().all(known_of_a_kind),
        "not" => known_of_a_kind(where_.get("operand")),
        "hasKeyword" => is_combat_keyword(&where_.get("value").py_str()),
        "cardTypeContains" | "subtypeContains" => true,
        _ => false,
    }
}
/// (the filter without it, the operator, the amount) of a filter that compares the creature's power.
fn power_compared(where_: &Ir) -> Option<(Ir, Sym, Ir)> {
    let compares = |node: &Ir| {
        node.kind() == "compare"
            && node.get("left").kind() == "powerOf"
            && node.get("left").get("object").kind() == "candidate"
            && matches!(node.get("operator").text(), "<" | "<=" | ">" | ">=")
    };
    if where_.kind() != "and" {
        return None;
    }
    let (asked, rest): (Vec<&Ir>, Vec<&Ir>) = where_
        .get("operands")
        .items()
        .iter()
        .partition(|node| compares(*node));
    let [asked] = asked[..] else {
        return None;
    };
    let rest = Ir::list(rest.into_iter().cloned());
    Some((
        where_.with("operands", rest),
        asked.get("operator").text().into(),
        asked.get("right").clone(),
    ))
}

/// A grant to its controller's creatures with a +1/+1 counter on them.
pub fn counter_grant(modifier: &Ir) -> bool {
    let objects = modifier.get("objects");
    objects.kind() == "permanents"
        && objects.get("controller").kind() == "controllerOf"
        && objects
            .get("where")
            .walk()
            .iter()
            .any(|n| n.kind() == "hasCounter" && n.get("counter").text() == "+1/+1")
}

/// `an opponent has at least n poison counters` (a player quantifier over the opponents of the source's controller): n;
/// None for any other condition.
pub fn poison_condition(condition: &Ir) -> Option<f64> {
    if condition.kind() != "playerQuantifier"
        || condition.get("quantifier").text() != "some"
        || condition.get("players").kind() != "opponentsOf"
    {
        return None;
    }
    let inner = condition.get("condition");
    let (left, right) = (inner.get("left"), inner.get("right"));
    if inner.kind() != "compare"
        || left.kind() != "countPlayerCounters"
        || left.get("counter").text() != "poison"
    {
        return None;
    }
    let least = integer_in(right)?;
    match inner.get("operator").text() {
        ">=" => Some(least),
        ">" => Some(least + 1.0),
        _ => None,
    }
}

/// Guards for a condition comparing the cards in a zone of the source's controller with a number, holding and not
/// holding, on that player's zone count; None for another.
pub fn own_card_count_guards(condition: &Ir, side: Sym) -> Option<Gates> {
    let (left, right) = (condition.get("left"), condition.get("right"));
    let zone = left.get("zone");
    let player = zone.get("player");
    let short = short_zone(zone)?;
    if condition.kind() != "compare"
        || left.kind() != "countCards"
        || left.get("where").truthy()
        || !mine(player.kind())
        || player.kind() == "controllerOf" && player.get("object").kind() != "self"
    {
        return None;
    }
    threshold_guards(
        sym!("{short}:{side}"),
        condition.get("operator"),
        integer_in(right)?,
    )
}

/// `count` or `k * count` of permanents: (k, the count).
pub fn scaled_count(quantity: &Ir) -> Option<(f64, Ir)> {
    let kind = quantity.kind();
    if kind == "countPermanents" && !quantity.get("where").py_str().contains("attachedTo") {
        return Some((1.0, quantity.clone()));
    }
    if matches!(kind, "countOpponentCounters" | "countPlayerCounters")
        && quantity.get("counter").text() == "poison"
    {
        return Some((1.0, quantity.clone()));
    }
    if kind == "multiply" {
        let (left, right) = (quantity.get("left"), quantity.get("right"));
        for (factor, counted) in [(left, right), (right, left)] {
            if let (Some(factor), Some(inner)) = (integer_in(factor), scaled_count(counted)) {
                return Some((factor * inner.0, inner.1));
            }
        }
    }
    None
}

/// `scaled_count` of a quantity that may be written as a loss (`-count`, `0 - count`).
pub fn signed_count(quantity: &Ir) -> Option<(f64, Ir)> {
    let inner = match quantity.kind() {
        "negate" => quantity.get("operand"),
        "subtract" if is_zero(quantity.get("left")) => quantity.get("right"),
        _ => &Ir::Null,
    };
    if inner.is_null() {
        scaled_count(quantity)
    } else {
        signed_count(inner).map(|(k, counted)| (-k, counted))
    }
}

pub fn is_zero(quantity: &Ir) -> bool {
    integer_in(quantity) == Some(0.0)
}

/// a + sign * b; None when either is not read.
pub fn combined(a: Option<Linear>, b: Option<Linear>, sign: f64) -> Option<Linear> {
    let (a, b) = (a?, b?);
    let keys: Set<Sym> = a.1.keys().chain(b.1.keys()).copied().collect();
    let of = |held: &Map<Sym, f64>, k: &Sym| held.get(k).copied().unwrap_or(0.0);
    let amounts = keys
        .iter()
        .map(|k| (*k, of(&a.1, k) + sign * of(&b.1, k)))
        .filter(|(_, c)| *c != 0.0)
        .collect();
    Some((a.0 + sign * b.0, amounts))
}

/// The operands of a condition read as a conjunction (nested `and` flattened).
pub fn conjuncts(condition: &Ir) -> Vec<Ir> {
    if condition.kind() != "and" {
        return vec![condition.clone()];
    }
    condition
        .get("operands")
        .items()
        .iter()
        .filter(|o| o.is_map())
        .flat_map(conjuncts)
        .collect()
}

/// A condition asked of "an opponent" (`quantifiedPlayer`), said of that player.
fn of_player(condition: &Ir, players: &Ir) -> Ir {
    match condition {
        Ir::Map(_) if condition.kind() == "quantifiedPlayer" => players.clone(),
        Ir::Map(entries) => Ir::map(entries.iter().map(|(k, v)| (*k, of_player(v, players)))),
        Ir::List(items) => Ir::list(items.iter().map(|v| of_player(v, players))),
        _ => condition.clone(),
    }
}

/// "As long as this artifact is untapped".
pub fn while_untapped(condition: &Ir) -> bool {
    let inner = if condition.kind() == "not" {
        condition.get("operand")
    } else {
        &Ir::Null
    };
    let object = inner.get("object");
    inner.kind() == "isTapped" && (!object.truthy() || object.kind() == "self")
}

/// The generic mana a static adds to a cost; None when it asks for something else, or for a number that depends.
pub fn mana_asked(modifier: &Ir) -> Option<f64> {
    let raw = modifier.get("amount");
    if !raw.is_null() {
        return integer_in(raw);
    }
    let held = modifier.get("cost");
    let cost = str_or(if held.is_map() { held } else { modifier }.get("manaCost"));
    let digits = cost.strip_prefix('{')?.strip_suffix('}')?;
    crate::cards::card_fields::is_digits(digits).then(|| digits.parse().unwrap_or(0.0))
}

/// "As long as you have N or fewer cards in hand": N (no limit without a condition); None for another one.
pub fn hand_at_most(condition: &Ir) -> Option<f64> {
    if !condition.truthy() {
        return Some(BIG_GUARD);
    }
    let left = condition.get("left");
    let zone = left.get("zone");
    if condition.kind() != "compare"
        || condition.get("operator").text() != "<="
        || left.kind() != "countCards"
        || left.get("where").truthy()
        || zone.kind() != "hand"
        || zone.get("player").kind() != "controllerOf"
    {
        return None;
    }
    integer_in(condition.get("right"))
}

/// Whether a card may target: a spell or ability of its says so, or it is an Aura. Unknown reads as yes.
pub fn may_target(definition: Option<&Ir>) -> bool {
    definition.is_none_or(|definition| {
        let rules = definition.get("rules").repr();
        rules.contains("hosenTarget")
            || rules.contains("'chooseTargets'")
            || str_or(definition.get("typeLine")).contains("Aura")
    })
}

pub fn is_permanent(definition: &Ir) -> bool {
    !["Instant", "Sorcery"]
        .iter()
        .any(|a| is_type(definition, (*a).into()))
}

impl Builder {
    /// The sides an "opponents" / "you" / anyone selector reaches.
    fn sides_of(side: Sym, kind: &str) -> Vec<Sym> {
        if mine(kind) {
            vec![side]
        } else if theirs(kind) {
            vec![other(side)]
        } else {
            vec![side, other(side)]
        }
    }
    pub fn family(&mut self, key: impl Into<Sym>) {
        count(&mut self.net.families, key);
    }
    /// A place that is not conserved.
    fn loose_place(&mut self, id: Sym, kind: &str, side: Option<Sym>) -> Sym {
        self.net.place_as(id, kind, side, "", false)
    }

    /// `t`, a move that gains `side` control of a creature of `owner`'s `kind`, with what the creature's own conditional
    /// statics give it read for its new controller (CR 611.3a, 613). The kind's lasting bonus carried over (`boost`,
    /// `tough`: the live value, read for its old controller) loses a static's bonus where its condition held for the
    /// old controller and gains it where it holds for the new one: one variant per outcome of each condition for each
    /// of them. A condition the net does not read leaves the carried bonus as it is.
    pub fn new_controller_statics(
        &mut self,
        t: &Transition,
        side: Sym,
        owner: Sym,
        kind: Sym,
        info: &Kind,
    ) -> Vec<Transition> {
        let definition = self
            .defined(owner, card_of(info, kind))
            .cloned()
            .unwrap_or_default();
        let mut statics: Vec<(Gates, Gates, f64, f64)> = Vec::new();
        for rule in definition.get("rules").items() {
            if rule.kind() != "staticAbility" || !rule.get("condition").truthy() {
                continue;
            }
            let (mut power, mut toughness) = (0.0, 0.0);
            for modifier in rule.get("modifiers").items() {
                if modifier.kind() == PUMP && modifier.get("objects").kind() == "self" {
                    power += integer_in(modifier.get("power")).unwrap_or(0.0);
                    toughness += integer_in(modifier.get("toughness")).unwrap_or(0.0);
                }
            }
            if power == 0.0 && toughness == 0.0 {
                continue;
            }
            let before = self.controller_condition(rule.get("condition"), owner);
            let after = self.controller_condition(rule.get("condition"), side);
            let (Some(before), Some(after)) = (before, after) else {
                self.said("stolen:conditionNotRead");
                continue;
            };
            statics.push((before, after, power, toughness));
        }
        let front = format!("bf:{side}:");
        let stolen = t
            .outputs
            .iter()
            .find_map(|(p, _)| p.as_str().strip_prefix(&front));
        let Some(stolen) = stolen.filter(|_| !statics.is_empty() && statics.len() <= 2) else {
            return vec![t.clone()];
        };
        const WAYS: [(bool, bool); 4] =
            [(true, true), (true, false), (false, true), (false, false)];
        let mut outcomes: Vec<Vec<(bool, bool)>> = vec![vec![]];
        for _ in &statics {
            outcomes = outcomes
                .iter()
                .flat_map(|o| WAYS.map(|way| o.iter().copied().chain([way]).collect()))
                .collect();
        }
        let places = [sym!("boost:{side}:{stolen}"), sym!("tough:{side}:{stolen}")];
        outcomes
            .into_iter()
            .map(|outcome| {
                let mut guards: Vec<Guard> = Vec::new();
                let mut shifted = [0.0, 0.0];
                for ((before, after, p, tough), (held, holds)) in statics.iter().zip(&outcome) {
                    guards.extend(if *held { &before.0 } else { &before.1 });
                    guards.extend(if *holds { &after.0 } else { &after.1 });
                    let sign = f64::from(*holds) - f64::from(*held);
                    shifted[0] += p * sign;
                    shifted[1] += tough * sign;
                }
                let outputs = t
                    .outputs
                    .iter()
                    .map(
                        |(p, w)| match (places.iter().position(|q| q == p), w.as_lin()) {
                            (Some(at), Some(sum)) => (
                                *p,
                                lin(sum.constant + shifted[at], sum.terms.iter().copied(), -1e9),
                            ),
                            _ => (*p, *w),
                        },
                    )
                    .collect();
                let tag: String = outcome
                    .iter()
                    .map(|(held, holds)| format!("{}{}", i32::from(*held), i32::from(*holds)))
                    .collect();
                let mut read: Vec<Sym> = guards.iter().map(|g| g.place).collect();
                read.sort();
                read.dedup();
                let mut out = Transition {
                    id: sym!("{}#rule{tag}", t.id),
                    guards: t.guards.iter().copied().chain(guards).collect(),
                    outputs,
                    ..t.clone()
                };
                out.tell("newController", tag);
                out.tell("readAfter", Ir::list(read));
                out
            })
            .collect()
    }

    /// A gain of control's conditions read for the creature's controllers (`new_controller_statics`) hold as the move
    /// resolves (CR 608.2h), once its costs are paid: a guard on a count the move itself changes reads that count after
    /// the change. Run once the held moves are split.
    pub fn conditions_read_after_costs(&mut self) {
        for id in self.net.transitions.ids() {
            let Some(t) = self.net.transitions.listed(id) else {
                continue;
            };
            let places: Set<Sym> = t
                .told("readAfter")
                .items()
                .iter()
                .filter_map(Ir::sym)
                .collect();
            if places.is_empty() {
                continue;
            }
            let mut change: Map<Sym, f64> = Map::default();
            for (sign, arcs) in [(-1.0, &t.inputs), (1.0, &t.outputs)] {
                for (place, weight) in arcs.iter().filter(|(p, _)| places.contains(p)) {
                    if let Some(value) = weight.constant() {
                        *change.entry(*place).or_insert(0.0) += sign * value;
                    }
                }
            }
            let guards = t
                .guards
                .iter()
                .map(|g| match (change.get(&g.place), g.rhs.as_lin()) {
                    (Some(moved), Some(rhs)) if *moved != 0.0 => g.renamed(
                        g.place,
                        lin(rhs.constant - moved, rhs.terms.iter().copied(), -BIG_GUARD),
                    ),
                    _ => *g,
                })
                .collect();
            self.at(id).guards = guards;
        }
    }

    /// A static's condition read for `player` as its source's controller: the guards that hold while it does and while
    /// it does not; None for a condition the net does not read.
    pub fn controller_condition(&mut self, condition: &Ir, player: Sym) -> Option<Gates> {
        if let Some((holds, fails)) = self.life_gate(player, condition) {
            return Some((vec![holds], vec![fails]));
        }
        creature_count_guards(condition, player)
            .or_else(|| own_card_count_guards(condition, player))
    }

    /// An effect's own condition, read as it resolves: the guards that hold while it does and while it does not (events
    /// counted this turn, cards in a zone, creatures or life, permanents a filter accepts, the counters on the source);
    /// None for a condition the net does not read.
    pub fn condition_read(
        &mut self,
        condition: &Ir,
        side: Sym,
        name: Sym,
        index: i64,
    ) -> Option<Gates> {
        if !condition.is_map() {
            return None;
        }
        if condition.kind() == "not" && condition.get("operand").is_map() {
            return self
                .condition_read(condition.get("operand"), side, name, index)
                .map(|(holds, fails)| (fails, holds));
        }
        let controls;
        let condition = if condition.kind() == "controlsPermanent" {
            controls = ir!({
                "kind": "compare", "operator": ">=", "right": ir!({"kind": "integer", "value": 1_i64}),
                "left": ir!({"kind": "countPermanents", "player": condition.get("player"), "where": condition.get("where")})
            });
            &controls
        } else {
            condition
        };
        let at_least = Ir::from(">=");
        if let Some((place, least)) = events_this_turn(condition, side) {
            if !self.net.has(place) {
                self.loose_place(place, "counter", None);
            }
            return threshold_guards(place, &at_least, least);
        }
        if let Some(found) = self.controller_condition(condition, side) {
            return Some(found);
        }
        let (where_, left, right) = (
            condition.get("where"),
            condition.get("left"),
            condition.get("right"),
        );
        if condition.kind() == "objectMatchesFilter"
            && condition.get("object").kind() == "self"
            && *where_ == ir!({"kind": "attackedThisTurn"})
        {
            // "only if this creature attacked this turn" (boast): counted by card (`own_attacks_counted`)
            let place = self.loose_place(
                sym!("attackedThisTurn:{side}:{name}"),
                "counter",
                Some(side),
            );
            return threshold_guards(place, &at_least, 1.0);
        }
        if condition.kind() == "compare"
            && left.kind() == "countCounters"
            && right.kind() == "integer"
            && left.get("object").kind() == "self"
            && !own_counter_elsewhere(left.get("counter").text())
        {
            // as many of its own counters ("no ice counters on it")
            let place = self.net.place(
                sym!("pctr:{side}:{name}:{}", left.get("counter").py_str()),
                "counter",
                Some(side),
            );
            let least = number(right.get("value"));
            let operator = condition.get("operator").text();
            if matches!(operator, "==" | "<=") && least == 0.0 {
                return Some((
                    vec![Guard::le(place, constant(0.0))],
                    vec![Guard::ge(place, constant(1.0))],
                ));
            }
            if operator == ">=" {
                return threshold_guards(place, &at_least, least);
            }
        }
        if condition.kind() == "objectMatchesFilter"
            && condition.get("object").kind() == "self"
            && where_.kind() == "hasCounter"
            && !own_counter_elsewhere(where_.get("counter").text())
        {
            let place = self.net.place(
                sym!("pctr:{side}:{name}:{}", where_.get("counter").py_str()),
                "counter",
                Some(side),
            );
            return threshold_guards(place, &at_least, where_.find("minimum").map_or(1.0, number));
        }
        let gate = self.count_gate(side, name, index, condition);
        let Some((gate, rhs)) = gate.and_then(|gate| gate.rhs.as_lin().map(|rhs| (gate, rhs)))
        else {
            return self.compared(condition, side);
        };
        let fails = Guard::le(
            gate.place,
            lin(rhs.constant - 1.0, rhs.terms.iter().copied(), -BIG_GUARD),
        );
        Some((vec![gate], vec![fails]))
    }

    /// Two counts compared (`counted`): the guard that holds while they do, and the one while they do not.
    pub fn compared(&mut self, condition: &Ir, side: Sym) -> Option<Gates> {
        let op = condition.get("operator").text();
        if condition.kind() != "compare" || !matches!(op, ">=" | ">" | "<=" | "<") {
            return None;
        }
        let (left, right) = (
            self.counted(condition.get("left"), side),
            self.counted(condition.get("right"), side),
        );
        let (left, right) = (left?.as_lin()?, right?.as_lin()?);
        // `more` is at least `less` (+ 1)
        let (more, less) = if matches!(op, ">=" | ">") {
            (left, right)
        } else {
            (right, left)
        };
        let least = if matches!(op, ">" | "<") { 1.0 } else { 0.0 };
        let terms: Vec<Term> = more
            .terms
            .iter()
            .copied()
            .chain(minus(&less.terms))
            .collect();
        let lead = terms.iter().position(|t| t.coef.abs() == 1.0)?;
        let (sign, place) = (terms[lead].coef, terms[lead].place);
        // sign * place + rest >= bound
        let rest: Vec<Term> = terms
            .iter()
            .enumerate()
            .filter(|(k, _)| *k != lead)
            .map(|(_, t)| Term {
                coef: -t.coef * sign,
                ..*t
            })
            .collect();
        let bound = (less.constant + least - more.constant) * sign;
        let (holds, fails) = if sign > 0.0 {
            (Op::Ge, Op::Le)
        } else {
            (Op::Le, Op::Ge)
        };
        Some((
            vec![Guard::new(
                place,
                holds,
                lin(bound, rest.iter().copied(), -BIG_GUARD),
                Family::Structural,
            )],
            vec![Guard::new(
                place,
                fails,
                lin(bound - sign, rest.iter().copied(), -BIG_GUARD),
                Family::Structural,
            )],
        ))
    }

    /// A count the net keeps exactly (a `Lin`), or a number; None for any other quantity.
    pub fn counted(&mut self, quantity: &Ir, side: Sym) -> Option<Expr> {
        let own_counters = quantity.kind() == "countCounters"
            && quantity.get("object").kind() == "self"
            && quantity.get("counter").truthy()
            && !own_counter_elsewhere(quantity.get("counter").text());
        if !own_counters && !COUNTED.contains(&quantity.kind()) {
            return None;
        }
        let unread = self.net.unclassified.clone();
        let (parts, listed) = (self.unread_parts.len(), self.net.unread.clone());
        let read = self.quantity(quantity, side);
        if self.net.unclassified != unread {
            self.net.unclassified = unread;
            self.net.unread = listed;
            self.unread_parts.truncate(parts); // (the caller says it, if nothing else reads it)
            return None;
        }
        (read.as_lin().is_some() && !read.places().iter().any(|p| p.starts_with("bound:")))
            .then_some(read)
    }

    /// Hexproof and shroud (CR 702.11b, 702.18a): a move that targets another player's creature of a kind with either
    /// keyword (printed or granted to the kind) is not made, nor one that targets its own player's with shroud; one on a
    /// creature a static grants it to waits until the static's source leaves (`untargetable:` empty). Run once the targets
    /// and fights are expanded.
    pub fn untargetable_targets(&mut self) {
        let mut targeting: Map<(Sym, Sym), bool> = Map::default();
        let mut gone: Set<Sym> = Set::default();
        for t in self.net.transitions.all() {
            let (side, card) = (
                crate::build::tools::who(t.side),
                crate::build::tools::who(t.card),
            );
            if !*targeting.entry((side, card)).or_insert_with(|| {
                may_target(self.definitions.get(&side).and_then(|d| d.get(&card)))
            }) {
                continue; // it chooses as it resolves, and targets nothing (CR 115.10a)
            }
            let mut aimed: Vec<(Sym, Sym)> = Vec::new();
            let (mut target, fight) = (t.told("target"), t.told("fight"));
            // the places that hold the target: read or taken, or (an Aura cast on a creature in any zone, `present`)
            // guarded present
            let mut holding: Vec<Sym> = t
                .inputs
                .iter()
                .chain(&t.reads)
                .map(|(p, _)| *p)
                .chain(t.guards.iter().filter(|g| g.op == Op::Ge).map(|g| g.place))
                .collect();
            if target.is_null() && t.is("cast") && !t.told("returns").truthy() {
                // an Aura spell targets the creature it will enchant (CR 303.4a, 115.1b)
                target = t.told("enchants");
            }
            if fight.is_list() && fight.items().len() == 2 {
                aimed.push((other(side), fight.items()[1].py_str().into()));
            } else if let Some(target) = target.sym() {
                let there = holding
                    .iter()
                    .map(|p| parts_of(*p))
                    .find(|(zone, _, kind)| BATTLEFIELD_ZONES.contains(zone) && target == *kind)
                    .map(|(_, owner, _)| Sym::from(owner));
                // (a move that reads no place of its target tells whose it is)
                let told = || t.told("targetSide").sym();
                aimed.extend(there.or_else(told).map(|owner| (owner, target)));
                if self.protected_target(&t, side, target, &holding) {
                    gone.insert(t.id);
                    continue;
                }
            } else if t.told(AIMS).truthy()
                && let Some(kind) = t.told("kind").sym()
            {
                if self.protected_target(&t, side, kind, &holding) {
                    gone.insert(t.id);
                    continue;
                }
                aimed.extend(
                    holding
                        .iter()
                        .map(|p| parts_of(*p))
                        .find(|(zone, _, held)| BATTLEFIELD_ZONES.contains(zone) && kind == *held)
                        .map(|(_, owner, _)| (Sym::from(owner), kind)),
                );
            }
            let held = t.told("countersSide");
            if !t.told("countersTarget").is_null() && !held.is_null() {
                aimed.push((held.py_str().into(), t.told("counters").py_str().into())); // counters on a target
            }
            for (q, kind) in aimed {
                let Some(info) = self.net.kinds.get(&(q, kind)).cloned() else {
                    continue;
                };
                let mut definition = self.definition_of(q, kind, &info);
                if !definition.truthy() {
                    definition = info
                        .card
                        .and_then(|card| self.defined(other(q), card))
                        .cloned()
                        .unwrap_or_default();
                }
                let printed = keyword_abilities(&definition);
                // (hexproof does not stop its own player)
                if UNTARGETABLE
                    .iter()
                    .filter(|k| q != side || **k == "shroud")
                    .any(|k| info.keywords.has(k) || printed.iter().any(|a| a.kind() == *k))
                {
                    gone.insert(t.id);
                    break;
                }
                let waits: Vec<Guard> = self
                    .untargetable
                    .iter()
                    .filter(|(owner, _, where_, left_out, shroud)| {
                        // (`info["card"] != left_out`)
                        *owner == q
                            && (q != side || *shroud)
                            && info.card != *left_out
                            && (!where_.truthy()
                                || self.kind_accepts(Some(&definition), &info, where_))
                    })
                    .map(|(_, place, _, _, _)| {
                        Guard::le(*place, constant(0.0)).family(Family::Prohibition)
                    })
                    .collect();
                if !waits.is_empty() {
                    self.at(t.id).guards.extend(waits);
                }
            }
        }
        self.net.transitions.retain(|id| !gone.contains(&id));
    }

    /// `untargetable_targets`, for the equip ability: an Equipment is not attached to a creature with shroud where the
    /// ability asked for it (a trigger that names the creature targets nothing: `equipReq:side:name>kind`). Run after
    /// `equipment_moves`.
    pub fn shrouded_equips(&mut self) {
        let mut gone: Set<Sym> = Set::default();
        for t in self.net.transitions.all() {
            let asked = |(p, _): &(Sym, Expr)| p.starts_with("equipReq:") && !p.contains('>');
            let Some(kind) = t.told("attach").sym().filter(|_| t.is("attach")) else {
                continue;
            };
            let q = crate::build::tools::who(t.side);
            let Some(info) = self.net.kinds.get(&(q, kind)) else {
                continue; // (it stays where it is)
            };
            let printed = keyword_abilities(&self.definition_of(q, kind, info));
            if t.inputs.iter().any(asked)
                && (info.keywords.has("shroud") || printed.iter().any(|a| a.kind() == "shroud"))
            {
                gone.insert(t.id);
            }
        }
        self.net.transitions.retain(|id| !gone.contains(&id));
    }

    /// Protection (CR 702.16b): no spell or ability whose source has the quality targets the creature, whoever controls
    /// it: the move is not made (true). A quality that only names spells leaves the abilities alone.
    pub fn protected_target(
        &mut self,
        t: &Transition,
        side: Sym,
        target: Sym,
        holding: &[Sym],
    ) -> bool {
        let held = holding
            .iter()
            .map(|p| parts_of(*p))
            .find(|(zone, _, kind)| BATTLEFIELD_ZONES.contains(zone) && target == *kind);
        let Some(q) = held.map(|(_, owner, _)| Sym::from(owner)) else {
            return false;
        };
        let Some(info) = self
            .net
            .kinds
            .get(&(q, target))
            .filter(|info| !info.blank)
            .cloned()
        else {
            return false;
        };
        let Some(source) = self
            .defined(side, crate::build::tools::who(t.card))
            .cloned()
        else {
            return false;
        };
        let printed = if info.token {
            vec![]
        } else {
            keyword_abilities(&self.definition_of(q, target, &info))
        };
        let spell = t.is("cast") && (!is_permanent(&source) || t.provenance.has("enchants"));
        let colors = card_colors(&source);
        if protects(&info.keywords, colors.iter().map(|c| c.as_str()))
            || printed
                .iter()
                .filter(|a| a.kind() == "protection")
                .flat_map(|a| a.get("from").items())
                .any(|quality| self.has_quality(&source, quality, spell))
        {
            return true;
        }
        if is_model(&info) {
            // a model kind: the move is not made for the creatures protected from one of these (`shields`)
            self.at(t.id)
                .tell(AGAINST, crate::shields::letters(&colors));
        }
        false
    }

    /// Whether a source has the quality a creature is protected from: a colour, a card type, a filter on it.
    pub fn has_quality(&self, source: &Ir, quality: &Ir, spell: bool) -> bool {
        if let Some(word) = quality.sym() {
            let color = color_word(&word.to_lowercase());
            return word == "everything"
                || color
                    .is_some_and(|c| card_colors(source).iter().any(|held| held.starts_with(c)))
                || is_type(source, word);
        }
        match quality.kind() {
            _ if !quality.is_map() => false,
            "chosenColor" => false,
            "sourceInDomain" => {
                spell
                    && quality.get("domain").text() == "spell"
                    && self.matches(source, quality.get("where"))
            }
            _ => self.matches(source, quality),
        }
    }

    /// A creature that has a combat keyword while an opponent has at least n poison counters (`poison_condition`), or
    /// while another condition of its static holds (`static_gate`, `gated_grants`): its kind with the keyword, moved to
    /// and back as the condition changes (urgent, as a static applies, CR 611.3a): on the battlefield, and as an
    /// unblocked attacker (`atk`, `struck`, `done`). A blocked attacker or a blocker keeps its kind (its pair).
    pub fn poison_grants(&mut self) {
        let mut grants: Vec<(Sym, Sym, Vec<Sym>, (Guard, Guard))> = Vec::new();
        for side in self.net.players.clone() {
            for (name, definition) in self.sorted_definitions(side) {
                for rule in definition
                    .get("rules")
                    .items()
                    .iter()
                    .filter(|r| r.kind() == "staticAbility")
                {
                    let keywords: Vec<Sym> = rule
                        .get("modifiers")
                        .items()
                        .iter()
                        .filter(|m| {
                            m.kind() == "grantKeyword"
                                && m.get("objects").kind() == "self"
                                && is_combat_keyword(m.get("keyword").text())
                        })
                        .filter_map(|m| m.get("keyword").sym())
                        .collect();
                    let Some(least) =
                        poison_condition(rule.get("condition")).filter(|_| !keywords.is_empty())
                    else {
                        continue;
                    };
                    self.net
                        .poison_keywords
                        .insert((side, name), (least, keywords.clone()));
                    let poison = sym!("poison:{}", other(side));
                    let gate = (
                        Guard::ge(poison, constant(least)),
                        Guard::le(poison, constant(least - 1.0)),
                    );
                    grants.push((side, name, keywords, gate));
                }
            }
        }
        let gated = grants.len();
        grants.extend(self.gated_grants.iter().cloned());
        for (at, (side, name, given, (holds, fails))) in grants.into_iter().enumerate() {
            for ((q, kind), info) in self.sorted_kinds() {
                // a gated grant reaches the kinds derived from the card too (an Aura's keyword: the lattice joins both
                // ways, `derive_kind`)
                if q != side
                    || info.card != Some(name)
                    || !info.parents.is_empty() && at < gated
                    || given.iter().all(|k| info.keywords.has(k))
                {
                    continue;
                }
                let derived =
                    derive_kind(&mut self.net, q, kind, &given, info.power, info.toughness);
                if derived == kind {
                    continue;
                }
                for zone in IDLE_ZONES.into_iter().chain(["atk", "struck", "done"]) {
                    for held in [kind, derived] {
                        let role = if IDLE_ZONES.contains(&zone) {
                            "card"
                        } else {
                            "combat"
                        };
                        self.net.place(sym!("{zone}:{q}:{held}"), role, Some(q));
                    }
                    for (id, src, dst, guard) in [
                        (sym!("gains:{q}:{kind}@{zone}"), kind, derived, holds),
                        (sym!("loses:{q}:{derived}@{zone}"), derived, kind, fails),
                    ] {
                        self.net.add(Transition {
                            urgent: true,
                            inputs: vec![(sym!("{zone}:{q}:{src}"), constant(1.0))],
                            guards: vec![guard],
                            outputs: vec![(sym!("{zone}:{q}:{dst}"), constant(1.0))],
                            provenance: ir!({"card": name, "path": "condition"}),
                            ..Transition::new(
                                id,
                                "static",
                                Some(q),
                                Some(name),
                                sym!("{src} becomes {dst}"),
                            )
                        });
                    }
                }
            }
        }
    }

    /// The card types among the cards in a player's graveyard: per card type, `gyHas:player:type` is 1 while a card of
    /// that type is in the graveyard by name (`gy:player:card`), and `gyTypes:player` counts those types; urgent moves
    /// keep both as the graveyard changes. Cards the net does not name there add no type: the count may be short, never
    /// long. `any` for the player: the cards in every graveyard together (`gyTypes:any`).
    pub fn graveyard_types(&mut self) {
        let mut counts: Vec<Sym> = self.graveyard_type_counts.iter().copied().collect();
        counts.sort();
        let one = || constant(1.0);
        for q in counts {
            let mut by_type: Map<Sym, Vec<Sym>> = Map::default();
            for owner in if q == "any" {
                self.net.players.clone()
            } else {
                vec![q]
            } {
                for (name, definition) in self.sorted_definitions(owner) {
                    let token = self
                        .net
                        .kinds
                        .get(&(owner, name))
                        .is_some_and(|info| info.token);
                    if token || definition.get("isToken").truthy() || self.is_piece(owner, name) {
                        continue; // a token never stays in a graveyard (CR 111.7)
                    }
                    for card_type in card_types(&definition) {
                        let place = self
                            .net
                            .place(sym!("gy:{owner}:{name}"), "card", Some(owner));
                        by_type.entry(card_type).or_default().push(place);
                    }
                }
            }
            let held = self.loose_place(sym!("gyTypes:{q}"), "rule", Some(q));
            by_type.sort_keys();
            for (card_type, places) in by_type {
                let has = self.loose_place(sym!("gyHas:{q}:{card_type}"), "rule", Some(q));
                let (first, rest) = (places[0], plain(places[1..].iter().copied(), -1.0));
                let told = ir!({"cardType": card_type});
                self.net.add(Transition {
                    urgent: true,
                    provenance: told.clone(),
                    outputs: vec![(has, one()), (held, one())],
                    guards: vec![
                        Guard::le(has, constant(0.0)),
                        Guard::ge(first, lin(1.0, rest.iter().copied(), -BIG_GUARD)),
                    ],
                    ..Transition::new(
                        sym!("gyType:{q}:{card_type}:gains"),
                        "static",
                        Some(q),
                        None,
                        sym!("a {card_type} card is in the graveyard"),
                    )
                });
                self.net.add(Transition {
                    urgent: true,
                    provenance: told,
                    inputs: vec![(has, one()), (held, one())],
                    guards: vec![Guard::le(first, lin(0.0, rest, -BIG_GUARD))],
                    ..Transition::new(
                        sym!("gyType:{q}:{card_type}:loses"),
                        "static",
                        Some(q),
                        None,
                        sym!("no {card_type} card is in the graveyard"),
                    )
                });
            }
        }
        let mut thresholds: Vec<(Sym, i64)> = self.type_thresholds.iter().copied().collect();
        thresholds.sort();
        for (q, least) in thresholds {
            let enough = sym!("gyTypesFrom:{q}:{least}");
            let types = sym!("gyTypes:{q}");
            for gains in [true, false] {
                let change = if gains { "gains" } else { "loses" };
                let guards = if gains {
                    vec![
                        Guard::le(enough, constant(0.0)),
                        Guard::ge(types, constant(least as f64)),
                    ]
                } else {
                    vec![
                        Guard::ge(enough, one()),
                        Guard::le(types, constant((least - 1) as f64)),
                    ]
                };
                let arcs = vec![(enough, one())];
                let (inputs, outputs) = if gains {
                    (vec![], arcs)
                } else {
                    (arcs, vec![])
                };
                self.net.add(Transition {
                    urgent: true,
                    guards,
                    inputs,
                    outputs,
                    ..Transition::new(
                        sym!("{enough}:{change}"),
                        "static",
                        None,
                        None,
                        sym!("{least} card types in a graveyard: {change}"),
                    )
                });
            }
        }
    }

    /// The place that is 1 while there are N or more card types in a graveyard, for a condition that asks it.
    pub fn types_from(&mut self, side: Sym, condition: &Ir) -> Option<Sym> {
        if condition.kind() != "compare"
            || condition.get("operator").text() != ">="
            || condition.get("right").kind() != "integer"
        {
            return None;
        }
        let held = self.graveyard_types_of(condition.get("left"), side)?;
        let q = crate::build::tools::part(held, 1);
        let least = number(condition.get("right").get("value")) as i64;
        self.type_thresholds.insert((q, least));
        Some(self.loose_place(
            sym!("gyTypesFrom:{q}:{least}"),
            "rule",
            (q != "any").then_some(q),
        ))
    }

    /// A power and a toughness the card counts from the game (CR 604.3): its printed body is the constant part, the rest
    /// its bonus.
    pub fn own_body(&mut self, side: Sym, name: Sym, modifier: &Ir) -> bool {
        let Some((power, toughness)) = self
            .net
            .kinds
            .get(&(side, name))
            .map(|info| (info.power, info.toughness))
        else {
            return false;
        };
        let mut rest = Ir::empty();
        for (key, printed) in [("power", power), ("toughness", toughness)] {
            let quantity = modifier.get(key);
            let Some((fixed, _)) = self.linear(quantity, side).filter(|form| form.0 == printed)
            else {
                return false;
            };
            let fixed = ir!({"kind": "integer", "value": fixed});
            rest = rest.with(
                key,
                ir!({"kind": "subtract", "left": quantity, "right": fixed}),
            );
        }
        self.linear_bonus(side, name, &rest)
    }

    /// Add to what an Aura gives the creature it enchants (`attached`: {"power", "toughness", "keywords", "counted"}).
    pub fn give_attached(&mut self, side: Sym, name: Sym, change: impl FnOnce(&Ir) -> Ir) {
        let held = self.attached.entry(sym!("{side}:{name}")).or_insert_with(
            || ir!({"power": 0.0, "toughness": 0.0, "keywords": Ir::list(Vec::<Ir>::new())}),
        );
        *held = change(held);
    }
    fn attached_keyword(held: &Ir, keyword: Sym) -> Ir {
        let known = held.get("keywords").items();
        if known.iter().any(|k| *k == Ir::Str(keyword)) {
            return held.clone();
        }
        held.with(
            "keywords",
            Ir::list(known.iter().cloned().chain([Ir::Str(keyword)])),
        )
    }

    /// "Whenever an opponent casts a spell, counter it unless that player pays {1}" (`counter_tax`): each spell of that player
    /// costs {1} more for each such permanent. A cast that leaves it unpaid only loses the card, and is left out as under
    /// Chalice (`counter_locks`). A spell that can't be countered owes nothing (CR 701.6a).
    fn counter_taxes(&mut self) {
        for side in self.net.players.clone() {
            for (name, definition) in self.sorted_definitions(side) {
                for rule in definition.get("rules").items() {
                    let Some(more) = counter_tax(rule) else {
                        continue;
                    };
                    self.family("counter:unlessPaid");
                    let event = rule.get("event");
                    let mut casters = vec![other(side)];
                    if event.get("anyPlayer").truthy() {
                        casters.push(side);
                    }
                    let here = sym!("{IN_PLAY}:{side}:{name}");
                    for q in casters {
                        for (card, spell) in self.sorted_definitions(q) {
                            if is_type(&spell, "Land".into())
                                || uncounterable(&spell)
                                || event.get("where").truthy()
                                    && !self.matches(&spell, event.get("where"))
                            {
                                continue;
                            }
                            let itself = ir!({"kind": "nameEquals", "value": card});
                            let held = self.reducers.entry(q).or_default();
                            held.push((itself, (more, here, true)));
                        }
                    }
                }
            }
        }
    }

    /// Sort every static modifier; permissions and prohibitions become places the source's entering fills; reducers and
    /// taxes become arc terms; timing adds a flash cast.
    pub fn classify_statics(&mut self) {
        self.bans.clear();
        self.given_types.clear();
        self.land_mana.clear();
        self.mana_multipliers.clear();
        self.enchanted_costs.clear();
        self.enchanted_sizes.clear();
        self.tapped_themselves.clear();
        self.land_set.clear();
        self.taxed_per_cast.clear();
        self.holds.clear();
        self.reducers.clear();
        self.flash.clear();
        self.lasting.clear();
        self.prohibited.clear();
        self.named_effects.clear();
        self.named_moves.clear();
        self.attached_prohibitions.clear();
        self.attack_filters.clear();
        self.attack_taxes.clear();
        self.permissions.clear();
        self.attached.clear();
        self.life_gain_plus.clear();
        self.anthem_others.clear();
        self.attach_arcs.clear();
        self.activation_conditions.clear();
        self.count_filters.clear();
        self.count_bonuses_of.clear();
        self.gy_exile.clear();
        self.yard_ways.clear();
        self.gated_grants.clear();
        self.counter_plus.clear();
        self.combat_rules.clear();
        self.mana_keepers.clear();
        self.net.uncounterable.clear();
        for (at, (side, name, rule)) in self.statics.clone().into_iter().enumerate() {
            let index = self.rule_index(side, name, &rule);
            self.now_reading(side, name, index);
            if tokens_not_legendary(&rule) {
                self.family("legendary:notAsToken"); // (`copy_kind`)
                continue;
            }
            let gate = self.static_gate(side, rule.get("condition"));
            // what the source gives while it is there (Python fills the card's own list without a condition)
            let mut presence = Presence::new();
            let mut own_size = Presence::new(); // what each copy has of its own, not once per copy
            if let Some(gate) = gate {
                let own: Vec<Sym> = rule
                    .get("modifiers")
                    .items()
                    .iter()
                    .filter(|m| own_grant(m))
                    .map(keyword_of)
                    .collect();
                if !own.is_empty() {
                    self.gated_grants.push((side, name, own, gate));
                }
            }
            let here = if gate.is_some() {
                sym!("on:{side}:{name}:{at}")
            } else {
                sym!(
                    "{}:{side}:{name}",
                    if while_untapped(rule.get("condition")) {
                        READY
                    } else {
                        IN_PLAY
                    }
                )
            };
            for modifier in rule.get("modifiers").items().iter().filter(|m| m.is_map()) {
                if !self.named_static(side, name, modifier) {
                    // (else on the sources with a chosen name only)
                    self.classify_static(
                        at,
                        side,
                        name,
                        &rule,
                        modifier,
                        gate.is_some(),
                        here,
                        &mut presence,
                        &mut own_size,
                    );
                }
            }
            let condition = rule.get("condition");
            if condition.truthy()
                && gate.is_none()
                && poison_condition(condition).is_none()
                && hand_at_most(condition).is_none()
                && (!presence.is_empty() || !while_untapped(condition))
            {
                // (`here` reads the untapped ones)
                self.said(sym!("staticCondition:{}", condition.get("kind").py_str()));
            }
            if let Some(gate) = gate {
                self.gated_static(
                    side,
                    name,
                    sym!("{at}"),
                    gate,
                    presence,
                    sym!("{IN_PLAY}:{side}:{name}"),
                );
                self.own_size(side, name, at, gate, own_size);
            } else {
                self.present(side, name, presence);
            }
        }
        self.lasting_statics();
        self.counter_taxes();
        self.reading = None;
    }

    /// What an effect lets a player do, or forbids, for a time ("you may cast spells this turn as though they had flash",
    /// `installTemporaryStaticModifiers`, CR 611.2a): one place per modifier, `lasting:side:kind:until:card:path`, filled by
    /// the move that has the effect (`lasts`) and emptied in the cleanup step or as the player's next turn begins
    /// (`add_control_net`). It holds what the same modifier on a permanent holds. A modifier or a duration with no reading
    /// here is said.
    fn lasting_statics(&mut self) {
        for side in self.net.players.clone() {
            for (name, definition) in self.sorted_definitions(side) {
                self.now_reading(side, name, -1);
                for (path, effect) in effect_paths(definition.get("rules"), "rules".into()) {
                    if path.contains("splitFaces") {
                        continue; // (a face has a definition of its own)
                    }
                    if effect.kind() == "installGraveyardDestinationReplacement" {
                        self.graveyard_replaced(side, name, path, &effect);
                    }
                    if let Some(less) = weakens_attackers(&effect) {
                        let place = sym!("lasting:{side}:{WEAKENED}:next:{name}:{path}");
                        self.loose_place(place, "rule", Some(side));
                        let held = self.net.weakened.entry(other(side)).or_default();
                        held.push((place, less));
                        let filled = self.lasting.entry((side, name)).or_default();
                        filled.push((path, place));
                        self.family(sym!("lasting:{WEAKENED}"));
                        continue;
                    }
                    // (an emblem lasts as long as the game, CR 114)
                    let emblem = effect.kind() == "createEmblem";
                    if !emblem && effect.kind() != "installTemporaryStaticModifiers" {
                        continue;
                    }
                    let duration = effect.get("duration");
                    let until = match duration.kind() {
                        "untilEndOfCurrentTurn" => "turn",
                        "untilNextTurn" if controller_of_self(duration.get("player")) => "next",
                        "restOfGame" => "game",
                        _ if emblem => "game",
                        _ => "",
                    };
                    for (m, modifier) in effect.get("modifiers").items().iter().enumerate() {
                        let kind = modifier.kind();
                        let whose = modifier.get("player").or(modifier.get("players"));
                        let targets = match whose.kind() {
                            "controllerOf" => vec![side],
                            "opponentsOf" => vec![other(side)],
                            "eachPlayer" => vec![side, other(side)],
                            _ => vec![],
                        };
                        let place = if until == "game" {
                            sym!("noMaxHand:{side}")
                        } else {
                            sym!("lasting:{side}:{kind}:{until}:{name}:{path}.{m}")
                        };
                        let read = match until {
                            "game" => kind == "noMaximumHandSize" && targets == [side],
                            "turn" | "next" => {
                                self.reads_lasting(side, kind, modifier, &targets, place)
                            }
                            _ => false,
                        };
                        if !read {
                            self.said(sym!("lasting:{kind}"));
                            continue;
                        }
                        if until != "game" {
                            self.loose_place(place, "rule", Some(side));
                        }
                        let filled = self.lasting.entry((side, name)).or_default();
                        filled.push((path, place));
                        self.family(sym!("lasting:{kind}"));
                    }
                }
            }
        }
    }

    /// "If a card would be put into your graveyard from anywhere this turn, exile that card instead" (CR 614.1a): the cards
    /// there already stay (`stays:side:card`), and one that comes goes on to exile (`graveyard_stays`). Another
    /// replacement of the kind is said.
    fn graveyard_replaced(&mut self, side: Sym, name: Sym, path: Sym, effect: &Ir) {
        if effect.get("objects").truthy() {
            return; // (of the permanents damaged: no whole graveyard)
        }
        let replacement = effect.get("replacement");
        let where_ = replacement.get("where");
        let every_card =
            !where_.truthy() || where_.kind() == "not" && where_.get("operand").kind() == "isToken";
        if effect.get("duration").kind() != "untilEndOfCurrentTurn"
            || replacement.get("to").kind() != "exile"
            || replacement.get("from").kind() != "anyZone"
            || replacement.get("object").truthy()
            || !every_card
        {
            self.said("lasting:replaceGraveyardDestination");
            return;
        }
        for q in Self::sides_of(side, replacement.get("graveyardOwners").kind()) {
            let place = self.loose_place(sym!("gyExileEot:{q}"), "rule", Some(q));
            for (card, _) in self.sorted_definitions(q) {
                if !self.is_piece(q, card) {
                    self.loose_place(sym!("stays:{q}:{card}"), "rule", Some(q));
                }
            }
            let filled = self.lasting.entry((side, name)).or_default();
            filled.push((path, place));
        }
        self.family("lasting:replaceGraveyardDestination");
    }

    /// "Spells you control can't be countered", while `place` holds a token. False for another object than spells.
    fn uncountered(&mut self, side: Sym, modifier: &Ir, place: Sym) -> bool {
        let objects = modifier.get("objects");
        if objects.kind() != "spells" {
            return false;
        }
        for q in Self::sides_of(side, objects.get("controller").kind()) {
            self.net.uncounterable.push(Uncounterable {
                side: q,
                card: None,
                where_: objects.get("where").clone(),
                place: Some(place),
            });
        }
        true
    }

    /// Have the moves read `place` for this modifier; false when none would.
    fn reads_lasting(
        &mut self,
        side: Sym,
        kind: &str,
        modifier: &Ir,
        targets: &[Sym],
        place: Sym,
    ) -> bool {
        let where_ = modifier.get("where");
        match kind {
            "grantFlashCasting" if targets == [side] && !modifier.get("firstEachTurn").truthy() => {
                let given = self.flash.entry(side).or_default();
                given.push((where_.clone(), place));
            }
            "reduceCastingCost" if targets == [side] => {
                let less = self.quantity(modifier.get("amount"), side).constant();
                let Some(less) = less.filter(|less| *less != 0.0) else {
                    return false;
                };
                let held = self.reducers.entry(side).or_default();
                held.push((where_.clone(), (-less, place, false)));
            }
            "retainUnspentMana" if targets == [side] && modifier.get("symbols").truthy() => {
                // "until end of turn, you don't lose unspent red mana as steps and phases end" (CR 106.4, 500.5)
                for symbol in modifier.get("symbols").items() {
                    let held = self
                        .mana_keepers
                        .entry(sym!("{side}:{}", symbol.py_str()))
                        .or_default();
                    held.push(place);
                }
            }
            "cantBeCountered" => return self.uncountered(side, modifier, place),
            "prohibitCast" if !targets.is_empty() && !where_.repr().contains("chosenCardName") => {
                self.bans.push((kind.into(), place, side, modifier.clone()));
            }
            // "you may play lands", "cast spells from your graveyard" (`land_play`, `cast`)
            "playLandsFromGraveyard" if targets == [side] => {
                let ways = self.yard_ways.entry(side).or_default();
                ways.push((kind.into(), Ir::Null, place));
            }
            "castingPermission"
                if targets == [side]
                    && modifier.get("sourceZone").text() == "graveyard"
                    && ![
                        "object",
                        "usingKeyword",
                        "withoutPayingManaCost",
                        "additionalCost",
                        "onceEachTurn",
                        "asThoughFlash",
                    ]
                    .iter()
                    .any(|k| modifier.get(k).truthy()) =>
            {
                let ways = self.yard_ways.entry(side).or_default();
                ways.push((kind.into(), where_.clone(), place));
            }
            "prohibitPlayerAction" if modifier.get("action").text() == "gainLife" => {
                for q in targets {
                    let held = self.prohibited.entry(sym!("gainLife:{q}")).or_default();
                    held.push(place);
                }
                return !targets.is_empty();
            }
            _ => return false,
        }
        true
    }

    /// What the ability lets happen, or forbids, for a time (`lasting_statics`): one per time it resolves.
    pub fn lasts(&mut self, side: Sym, name: Sym, index: i64) -> Vec<(Sym, Expr)> {
        let held = self.lasting.get(&(side, name)).cloned().unwrap_or_default();
        if held.is_empty() {
            return vec![];
        }
        let definition = self.card_def(side, name);
        let own = format!("rules[{index}]");
        let mut out = vec![];
        for (path, place) in held {
            if !path.starts_with(&own) || self.other_mode(&definition, path) {
                continue;
            }
            let gate = self.branch_taken(&definition, path, side);
            if gate.is_none() {
                self.done_whatever(&definition, path, side);
            }
            let once = constant(1.0);
            out.push((place, gate.map_or(once, |gate| least(once, gate))));
        }
        out
    }

    /// `self.net.cards[f"{side}:{name}"]["presence"] += arcs`.
    fn present(&mut self, side: Sym, name: Sym, arcs: Presence) {
        if !arcs.is_empty() {
            self.net
                .cards_mut()
                .get_mut(&sym!("{side}:{name}"))
                .expect("a listed card")
                .presence
                .extend(arcs);
        }
    }

    /// One modifier of `classify_statics`.
    #[allow(clippy::too_many_arguments)]
    fn classify_static(
        &mut self,
        at: usize,
        side: Sym,
        name: Sym,
        rule: &Ir,
        modifier: &Ir,
        gate: bool,
        here: Sym,
        presence: &mut Presence,
        own_size: &mut Presence,
    ) {
        let kind = modifier.kind();
        let foe = other(side);
        let player = modifier
            .get("player")
            .or(modifier.get("players"))
            .get("kind");
        let named = player.truthy();
        let targets = if theirs(player.text()) {
            vec![foe]
        } else if player.text() == "eachPlayer" {
            vec![side, foe]
        } else {
            vec![side]
        };
        let (objects, where_) = (modifier.get("objects"), modifier.get("where"));
        let conditional = rule.get("condition").truthy();
        let one = constant(1.0);
        let keyword = modifier.get("keyword").py_str();
        let (power, toughness) = (modifier.get("power"), modifier.get("toughness"));
        // `(modifier.get(key) or {"kind": "integer"}).get("kind") == "integer"`
        let fixed = |value: &Ir| !value.truthy() || value.kind() == "integer";
        let on_self = objects.kind() == "self";
        if PERMISSIONS.contains(&kind) {
            self.family(sym!("permission:{kind}"));
            match kind {
                "additionalLandPlay" => {
                    let amount = self.quantity(modifier.get("count"), side);
                    presence.extend([
                        (sym!("extraLand:{side}"), amount),
                        (sym!("landDrops:{side}"), amount),
                    ]);
                }
                "noMaximumHandSize" => presence.push((sym!("noMaxHand:{side}"), one)),
                "playLandsFromGraveyard" => {
                    let place = self.loose_place(
                        sym!("perm:{side}:landsFromGraveyard"),
                        "permission",
                        Some(side),
                    );
                    self.permissions
                        .insert(sym!("landsFromGraveyard:{side}"), place);
                    presence.push((place, one));
                }
                // (cast from the graveyard: `own_graveyard_gates`; from exile: `casts_from_exile`)
                _ if ["graveyard", "exile"]
                    .iter()
                    .any(|zone| casts_itself_from(modifier, zone)) => {}
                // (free casts: `free_casts`)
                _ if !gives_free_casts(modifier) || conditional => {
                    self.said(sym!("permission:{kind}:noArc"))
                }
                _ => {}
            }
        } else if kind == "retainUnspentMana" {
            // "you don't lose unspent green mana as steps and phases end" (`mana_kept`)
            for s in targets {
                for symbol in modifier.get("symbols").items() {
                    let place = self.loose_place(
                        sym!("keep:{s}:{}", symbol.py_str()),
                        "permission",
                        Some(s),
                    );
                    presence.push((place, one));
                }
            }
        } else if kind == "prohibitActivation"
            && let Some(sources) = object_sources(modifier)
        {
            // "its activated abilities can't be activated": the abilities of an object, not every activation of a
            // player. An Aura's enchanted creature: a guard on that creature's own activations
            // (`attached_activation_prohibitions`); another object is not read
            if sources == "attachedPermanent" {
                self.family(sym!("prohibition:{kind}:attached"));
                self.attached_prohibitions.push((side, name));
            } else {
                self.said(sym!("prohibition:{kind}:{sources}"));
            }
        } else if kind == "untapLimitPerUntapStep" {
            self.family(sym!("prohibition:{kind}"));
            let index = self.rule_index(side, name, rule);
            self.holds
                .push((kind.into(), here, side, name, index, modifier.clone()));
        } else if BANS.contains(&kind) {
            self.family(sym!("prohibition:{kind}"));
            self.bans.push((kind.into(), here, side, modifier.clone()));
            if kind == "castLimitPerTurn" {
                for q in self.net.players.clone() {
                    self.count_casts(q, "turn".into(), where_); // (its count is there before the casts are built)
                }
            }
        } else if let Some(scope) = prohibition(kind) {
            self.family(sym!("prohibition:{kind}"));
            let gains =
                kind == "prohibitPlayerAction" && modifier.get("action").text() == "gainLife";
            let scope = if gains { "gainLife" } else { scope }; // "players can't gain life" (`life_gain_prohibited`)
            if matches!(scope, "draw" | "untap" | "action") {
                if scope == "draw" || kind == "doesNotUntap" && objects.kind() == "permanents" {
                    let index = self.rule_index(side, name, rule);
                    self.holds
                        .push((kind.into(), here, side, name, index, modifier.clone()));
                    if kind == "drawLimitPerTurn" {
                        self.counted_draws.extend(self.net.players.iter().copied());
                    }
                } else if kind != "doesNotUntap" || !on_self || conditional {
                    let action = modifier.get("action");
                    self.said(sym!(
                        "prohibition:{}",
                        if action.truthy() {
                            action.py_str()
                        } else {
                            kind.into()
                        }
                    )); // no move reads it
                }
                return;
            }
            let caused = modifier.get("causedBy");
            // a trigger suppression with no player named stops every player's triggers
            for s in if named {
                targets
            } else if scope == "trigger" {
                vec![side, foe]
            } else {
                vec![foe]
            } {
                let place =
                    self.loose_place(sym!("prohibit:{scope}:{s}:{name}"), "prohibition", Some(s));
                self.prohibited
                    .entry(sym!("{scope}:{s}"))
                    .or_default()
                    .push(place);
                presence.push((place, one));
                if scope == "trigger" && caused.kind() == "enterBattlefield" {
                    self.enter_suppressions.push((
                        place,
                        s,
                        side,
                        name,
                        caused.get("object").get("where").clone(),
                    ));
                }
                if scope == "attack" {
                    self.attack_filters
                        .insert(place, objects.get("where").clone());
                }
            }
        } else if kind == "loseAllAbilities" && every_creature(modifier) {
            // "creatures lose all abilities": their enter triggers stay silent (`quiet_places`, `enters_signal`), and their
            // activated abilities, for mana too, are no more there than under "activated abilities of creatures can't be
            // activated"; their keywords, their other triggers and their statics are not read as lost
            self.family("prohibition:abilities");
            self.said("lost:keywordsTriggersAndStatics");
            let sources = objects.get("where").clone();
            let gone = ir!({"kind": "activatedAbilities", "sourceWhere": sources});
            let ban = ir!({"kind": "prohibitActivation", "abilities": gone});
            self.bans
                .push(("prohibitActivation".into(), here, side, ban));
            let place = self.loose_place(
                sym!("prohibit:abilities:{side}:{name}"),
                "prohibition",
                Some(side),
            );
            self.abilities_lost.insert(place);
            presence.push((place, one));
            self.enter_suppressions
                .extend([side, foe].map(|s| (place, s, side, name, objects.get("where").clone())));
        } else if kind == "attackTax" {
            // each creature attacking the source's controller costs its controller this much (CR 508.1h): a generic cost
            // on its attack, not on any spell
            self.family(sym!("cost:{kind}"));
            let raw = modifier.get("amount");
            let k = if raw.is_null() {
                None
            } else {
                self.quantity(raw, side).constant()
            };
            self.attack_taxes
                .entry(foe)
                .or_default()
                .push((k.filter(|k| *k != 0.0).unwrap_or(1.0), here));
        } else if !conditional && self.of_the_enchanted(side, name, modifier) {
            // read on the creature it enchants (`enchanted_costs_less`, `enchanted_sizes_kept`)
        } else if matches!(kind, "modifyActivationCost" | "increaseOwnCastingCost") {
            self.said(sym!("cost:{kind}")); // on an ability, or per target: not on every cast
        } else if let Some(limit) = COST_TERMS
            .iter()
            .find(|k| cost_static(kind).is_some() && modifier.get(k).truthy())
        {
            self.said(sym!("cost:{kind}:{limit}")); // not on every cast
        } else if let Some(reducer) = cost_static(kind) {
            self.family(sym!("cost:{kind}"));
            if reducer {
                let raw = modifier.get("amount");
                let per = if raw.is_null() {
                    one
                } else {
                    self.quantity(raw, side)
                };
                let own = kind == "reduceOwnGenericCastingCost";
                let itself = ir!({"kind": "self", "name": name});
                let where_ = if where_.truthy() {
                    where_.clone()
                } else if own {
                    itself
                } else {
                    Ir::Null
                };
                let held = self.reducers.entry(side).or_default();
                if own && per.constant().is_none() {
                    // affinity-like: the reduction counts what the side has
                    for t in per.as_lin().map_or(&[][..], |sum| &sum.terms) {
                        held.push((where_.clone(), (-t.coef, t.place, false)));
                    }
                } else {
                    let k = per.constant().filter(|k| *k != 0.0).unwrap_or(1.0);
                    held.push((where_, (-k, here, false)));
                }
            } else {
                let Some(more) = mana_asked(modifier) else {
                    return self.said(sym!("cost:{kind}"));
                };
                let event = modifier.get("perEvent");
                if event.truthy()
                    && (event.kind() != "countEventsThisTurn"
                        || event.get("event").text() != "spellCast"
                        || event.get("player").kind() != "castingPlayer")
                {
                    return self.said(sym!("cost:{kind}:perEvent"));
                }
                for s in if named { targets } else { vec![foe, side] } {
                    if event.truthy() {
                        // {1} more for each other spell that player has cast this turn
                        let asked = self.loose_place(
                            sym!("perCast:{s}:{side}:{name}:{at}"),
                            "rule",
                            Some(side),
                        );
                        let cast = self.count_casts(s, "turn".into(), event.get("where"));
                        self.taxed_per_cast.insert(asked, (cast, here));
                        self.reducers
                            .entry(s)
                            .or_default()
                            .push((where_.clone(), (more, asked, true)));
                        continue;
                    }
                    let during = modifier.get("duringCasterTurn");
                    let mut asked = here;
                    if !during.is_null() {
                        // on the caster's turn only, or on every other one
                        asked = sym!("on:{side}:{name}:{at}:{s}");
                        let gate = self.turn_gate(if during.truthy() { s } else { other(s) });
                        self.gated_static(side, name, sym!("{at}:{s}"), gate, vec![], here);
                    }
                    self.reducers
                        .entry(s)
                        .or_default()
                        .push((where_.clone(), (more, asked, true)));
                }
            }
        } else if TIMING.contains(&kind) {
            self.family(sym!("timing:{kind}"));
            if matches!(kind, "grantFlashCasting" | "castAsThoughFlash") {
                let place =
                    self.loose_place(sym!("perm:{side}:flash:{name}"), "permission", Some(side));
                self.flash
                    .entry(side)
                    .or_default()
                    .push((where_.clone(), place));
                presence.push((place, one));
            }
        } else if smaller_cant_block(modifier) {
            // "creatures with power less than this creature's can't block it": a guard on each block of it
            // (`power_block_restrictions`)
            self.family("block:smallerPower");
            self.smaller_cant_block.insert((side, name));
        } else if blocks_only_flyers(modifier)
            && matches!(
                modifier.get("blockers").kind(),
                "self" | "attachedPermanent"
            )
        {
            // "can block only creatures with flying": a keyword of the kind (`keywords`), or of the creature an Aura
            // enchants
            self.family("block:onlyFlyers");
            if modifier.get("blockers").kind() == "attachedPermanent" {
                self.give_attached(side, name, |held| {
                    Self::attached_keyword(held, BLOCKS_ONLY_FLYERS.into())
                });
            }
        } else if let Some(rule) = self.combat_rule(side, name, modifier, here) {
            self.family(sym!("combat:{kind}"));
            self.combat_rules.push(rule);
        } else if kind == "grantKeyword" && counter_grant(modifier) && is_combat_keyword(&keyword) {
            // "each creature you control with a +1/+1 counter on it has ...": read in combat, from its kind's counters
            // (`ctr`) while the source is there
            self.family("grant:withCounter");
            self.net
                .counter_grants
                .entry(side)
                .or_default()
                .push((keyword.into(), name));
        } else if kind == "grantKeyword"
            && UNTARGETABLE.contains(&keyword.as_str())
            && matches!(objects.kind(), "permanents" | "union")
        {
            // "other creatures you control have hexproof": a target move on one of them waits until the source leaves
            // (`untargetable_targets`)
            self.family("grant:untargetable");
            let place = self.loose_place(
                sym!("untargetable:{side}:{name}:{at}"),
                "prohibition",
                Some(side),
            );
            presence.push((place, one));
            let selectors = if objects.kind() == "union" {
                objects.get("selectors").items()
            } else {
                std::slice::from_ref(objects)
            };
            for selector in selectors.iter().filter(|s| s.kind() == "permanents") {
                let left_out = selector.get("excludeSource").truthy().then_some(name);
                for q in Self::sides_of(side, selector.get("controller").kind()) {
                    self.untargetable.push((
                        q,
                        place,
                        selector.get("where").clone(),
                        left_out,
                        keyword == "shroud",
                    ));
                }
            }
        } else if kind == "permanentsEnterTapped" && objects.kind() == "permanents" {
            // creatures (a filter's permanents) enter tapped while the source is there
            self.family("enters:tapped");
            for q in Self::sides_of(side, objects.get("controller").kind()) {
                let place = self.loose_place(sym!("entersTapped:{q}:{name}:{at}"), "rule", Some(q));
                presence.push((place, one));
                self.enter_tapped
                    .push((place, q, objects.get("where").clone()));
            }
        } else if kind == "grantKeyword"
            && FLAG_KEYWORDS.contains(&keyword.as_str())
            && objects.kind() == "permanents"
            && mine(objects.get("controller").kind())
        {
            // "other Cats you control have lifelink": a flag on their kinds (`read_flags`)
            self.family("grant:flag");
            let place = self.loose_place(
                sym!("staticKw:{side}:{name}:{at}:{keyword}"),
                "rule",
                Some(side),
            );
            presence.push((place, one));
            let left_out = objects.get("excludeSource").truthy().then_some(name);
            self.keyword_flags.push((
                place,
                keyword.into(),
                side,
                objects.get("where").clone(),
                None,
                left_out,
            ));
        } else if objects.kind() == "attachedPermanent" && matches!(kind, PUMP | "grantKeyword") {
            // an Aura's bonus goes to the creature it enchants (`attach_variants`), not to all
            self.family(sym!("attached:{kind}"));
            self.give_attached(side, name, Ir::clone);
            if kind == PUMP {
                if self.count_bonus(side, name, modifier, "attached".into()) {
                    self.give_attached(side, name, |held| held.with("counted", true));
                } else if [power, toughness]
                    .iter()
                    .any(|n| n.repr().contains("'attachedTo'"))
                {
                    self.said("count:attachments"); // (`of_the_enchanted` reads it without a condition)
                }
                for (key, value) in [("power", power), ("toughness", toughness)] {
                    if let Some(more) = integer_in(value) {
                        self.give_attached(side, name, |held| {
                            held.with(key, held.get(key).num().unwrap_or(0.0) + more)
                        });
                    }
                }
            } else if is_combat_keyword(&keyword_of(modifier)) {
                self.give_attached(side, name, |held| {
                    Self::attached_keyword(held, keyword_of(modifier))
                });
            } else if UNTARGETABLE.contains(&keyword.as_str()) {
                // hexproof or shroud from an Equipment or an Aura: no kind holds it, the creature may still be targeted
                self.said(sym!("attached:{keyword}"));
            }
        } else if gate && own_grant(modifier) {
            // "this has flying as long as ...": its kind moves to the kind with the keyword while the condition holds
            self.family("grant:selfConditional");
        } else if gate
            && kind == PUMP
            && on_self
            && fixed(power)
            && fixed(toughness)
            && self.net.kinds.contains_key(&(side, name))
        {
            // "this gets +N/+N as long as ...": a lasting bonus of its own kind while the condition holds
            // (`gated_static`); a kind derived from it reads it (`power_of`)
            self.family("pump:selfConditional");
            for (zone, value) in [("boost", power), ("tough", toughness)] {
                let amount = number(value.get("value"));
                if amount != 0.0 {
                    own_size.push((sym!("{zone}:{side}:{name}"), carried_const(amount)));
                }
            }
        } else if kind == "increaseDrawReplacementCount"
            && let Some(most) = hand_at_most(rule.get("condition"))
        {
            let amount = modifier.get("amount");
            self.more_drawn.push((
                side,
                name,
                if amount.truthy() { number(amount) } else { 1.0 },
                most,
            ));
        } else if kind == "replaceDamage" && self.damage_shield(side, name, modifier, presence) {
            self.family("replaceDamage:prevent");
        } else if kind == "replaceEventQuantity" && self.counter_plus(side, modifier, presence) {
            self.family("replace:counterPlacement");
        } else if kind == "replaceEventQuantity"
            && self.token_multiplier(side, name, modifier, presence)
        {
            self.family("replace:tokenCreation");
        } else if kind == "replaceGraveyardDestination" && modifier.get("to").kind() == "exile" {
            // a card that would go to these graveyards goes to exile instead, while the source stays (CR 614.1a): an
            // urgent move from the graveyard to exile
            for q in Self::sides_of(side, modifier.get("graveyardOwners").kind()) {
                let place = self.loose_place(sym!("gyExile:{q}"), "rule", Some(q));
                presence.push((place, one));
                self.gy_exile.insert(q);
            }
        } else if kind == PUMP
            && self
                .defined(side, name)
                .is_some_and(|definition| typed_bonus(definition).is_some())
        {
            self.family("pump:chosenType"); // (`typed_counters`)
        } else if kind == PUMP && on_self && self.count_bonus(side, name, modifier, "self".into()) {
            self.family("count:self");
        } else if kind == PUMP && on_self && !(fixed(power) && fixed(toughness)) {
            // a bonus of its own that depends on the game ("gets -X/-X, where X is your life total")
            if !conditional && self.linear_bonus(side, name, modifier) {
                self.family("linear:self");
            } else {
                self.said(sym!("modifier:{kind}:self")); // its size stays the printed one
            }
        } else if kind == PUMP {
            if let Some(amount) = integer_in(power).filter(|_| !on_self) {
                match self.filtered_anthem(side, name, modifier) {
                    Some(arcs) => presence.extend(arcs),
                    None => presence.push((sym!("anthem:{side}"), constant(amount))),
                }
            } else if !on_self {
                self.said(sym!("modifier:{kind}:amount")); // "+1/+1 for each ...", of a count nothing keeps
            }
        } else if kind == "setPower"
            && on_self
            && self.count_bonus(side, name, &ir!({"power": power}), "self".into())
        {
            // a power counted from the board (a characteristic-defining ability, CR 604.3): its printed "*" is 0, and
            // the count is its bonus
            self.family("count:setPower");
        } else if kind == "setBasePowerToughness"
            && on_self
            && !conditional
            && self.own_body(side, name, modifier)
        {
            self.family("count:setBasePowerToughness");
        } else if land_color(rule, modifier).is_some() {
            self.family("landType:given"); // `given_land_types`
        } else if kind == "replaceLifeGain" && self.life_gain_plus(side, name, modifier) {
            self.family("replace:lifeGain");
        } else if kind == "cantBeCountered"
            && !conditional
            && modifier.get("object").kind() == "self"
        {
            self.family("cantBeCountered:self");
            self.net.uncounterable.push(Uncounterable {
                side,
                card: Some(name),
                where_: Ir::Null,
                place: None,
            });
        } else if kind == "cantBeCountered"
            && !conditional
            && self.uncountered(side, modifier, here)
        {
            self.family("cantBeCountered");
        } else if kind == "prohibitManaPayment" && modifier.get("object").kind() == "self" {
            self.family("cost:noMana"); // (`manaless_casts`)
        } else if gives_mana(rule, modifier, side, gate) {
            self.family("mana:granted"); // (`granted_mana`)
        } else if kind == "grantWard" {
            self.family("ward:granted"); // (`targeting_paid`)
        } else if kind == "replaceLandManaType"
            && modifier.get("mana").get("symbol").truthy()
            && matches!(modifier.get("quantity").text(), "one" | "unchanged")
            && modifier.get("tapper").text() == "anyPlayer"
            && modifier.get("objects").kind() == "permanents"
            && !modifier.get("objects").get("controller").truthy()
        {
            self.family("mana:landReplaced");
            self.land_mana.push((here, modifier.clone()));
        } else if !conditional && self.multiplies_mana(side, name, modifier, here) {
            self.family("mana:multiplied");
        } else if !conditional && enters_tapped_itself(modifier) {
            self.family("enters:tappedItself");
            self.tapped_themselves.push((side, name));
        } else if !conditional && attacks_alone(modifier) {
            // a keyword of the kind (`keywords`), or of the creature an Aura enchants
            self.family("attack:alone");
            if modifier.get("object").kind() == "attachedPermanent" {
                self.give_attached(side, name, |held| {
                    Self::attached_keyword(held, ATTACKS_ALONE.into())
                });
            }
        } else if kind == "setLandSubtype"
            && !conditional
            && objects.kind() == "permanents"
            && !objects.get("controller").truthy()
            && land_color_of(modifier.get("subtype").text()).is_some()
        {
            self.family("landType:set");
            let index = self.rule_index(side, name, rule);
            self.land_set
                .push((here, side, name, index, modifier.clone()));
            // the enter triggers of those lands stay silent (`quiet_places`), not what notices them (`enters_signal`)
            let land = ir!({"kind": "cardTypeContains", "value": "Land"});
            let taken =
                ir!({"kind": "and", "operands": Ir::list([land, objects.get("where").clone()])});
            self.enter_suppressions
                .extend([side, foe].map(|s| (here, s, side, name, taken.clone())));
        } else {
            if kind == "addCardType" && objects.kind() == "permanents" && !conditional {
                // (what bans the abilities of that type reads it: `lock`; the rest does not)
                self.given_types.push((here, side, modifier.clone()));
            }
            self.said(sym!("modifier:{kind}"));
        }
    }

    /// A static's own condition on a player's life ("as long as you have at least N life", CR 611.3a: it applies only
    /// while that holds), as the guards that hold while it does and while it does not. None without a condition, or one
    /// the net does not read (the static then always applies).
    pub fn life_gate(&mut self, side: Sym, condition: &Ir) -> Option<(Guard, Guard)> {
        let (left, op) = (condition.get("left"), condition.get("operator").text());
        if condition.kind() != "compare" || !matches!(op, ">=" | ">" | "<=" | "<") {
            return None;
        }
        let bound = integer_in(condition.get("right"))?;
        let start = left.kind() == "subtract" && left.get("right").kind() == "startingLifeTotal";
        let life = if start { left.get("left") } else { left };
        if life.kind() != "lifeTotal"
            || start && left.get("right").get("player") != life.get("player")
        {
            return None;
        }
        let q = match life.get("player").kind() {
            "controllerOf" => side,
            "opponentsOf" => other(side),
            _ => return None,
        };
        // life = startLife + lifeGained - lifeLost: the condition is a bound on what was gained
        let mut terms = vec![
            (-1.0, sym!("startLife:{q}"), false),
            (1.0, sym!("lifeLost:{q}"), false),
        ];
        if start {
            terms.push((
                1.0,
                self.loose_place(sym!("startTotal:{q}"), "rule", Some(q)),
                false,
            ));
        }
        let n = bound
            + match op {
                ">" => 1.0,
                "<" => -1.0,
                _ => 0.0,
            };
        let gained = sym!("lifeGained:{q}");
        let rhs = |n: f64| lin(n, terms.iter().copied(), -1e9);
        Some(if matches!(op, ">=" | ">") {
            (Guard::ge(gained, rhs(n)), Guard::le(gained, rhs(n - 1.0)))
        } else {
            (Guard::le(gained, rhs(n)), Guard::ge(gained, rhs(n + 1.0)))
        })
    }

    /// A static's own condition the net reads (CR 611.3a), as the guards that hold while it does and while it does not: a
    /// player's life (`life_gate`), whose turn it is, the cards in a hand or a graveyard, the life a player lost this turn
    /// (`lifeLost` less `lostAtTurn`), the card types among the cards in a player's graveyard (delirium: `gyTypes`), how
    /// many permanents a player has that a filter accepts (`tally_guard`). "An opponent" is the other player. None
    /// otherwise (the static is then reported, `classify_statics`).
    pub fn static_gate(&mut self, side: Sym, condition: &Ir) -> Option<(Guard, Guard)> {
        match condition.kind() {
            "not" => {
                return self
                    .static_gate(side, condition.get("operand"))
                    .map(|(holds, fails)| (fails, holds));
            }
            "playerQuantifier" if condition.get("players").kind() == "opponentsOf" => {
                return self.static_gate(
                    side,
                    &of_player(condition.get("condition"), condition.get("players")),
                );
            }
            "duringControllerTurn" => return Some(self.turn_gate(side)),
            "notYourTurn" => {
                let (holds, fails) = self.turn_gate(side);
                return Some((fails, holds));
            }
            _ => {}
        }
        let life = self.life_gate(side, condition);
        if life.is_some() || condition.kind() != "compare" {
            return life;
        }
        let (left, op) = (condition.get("left"), condition.get("operator").text());
        let n = integer_in(condition.get("right"))? + if op == ">" { 1.0 } else { 0.0 };
        let zone = left.get("zone");
        let player = left.get("player").or(zone.get("player")).kind();
        let q = if mine(player) {
            side
        } else if theirs(player) {
            other(side)
        } else {
            return None;
        };
        let where_ = left.get("where");
        let bounds = match op {
            ">=" | ">" => Some((Op::Ge, n, Op::Le, n - 1.0)),
            "<=" => Some((Op::Le, n, Op::Ge, n + 1.0)),
            "<" => Some((Op::Le, n - 1.0, Op::Ge, n)),
            _ => None,
        };
        if let Some((op, least, not, most)) = bounds {
            let zone_kind = zone.kind();
            if left.kind() == "countCards"
                && matches!(zone_kind, "hand" | "graveyard")
                && (zone_kind == "graveyard" || !where_.truthy())
            {
                let asked =
                    |place: Sym, op: Op, rhs: Expr| Guard::new(place, op, rhs, Family::Structural);
                if !where_.truthy() {
                    let total = sym!(
                        "{}:{q}",
                        if zone_kind == "graveyard" {
                            "gy"
                        } else {
                            "hand"
                        }
                    );
                    return Some((
                        asked(total, op, constant(least)),
                        asked(total, not, constant(most)),
                    ));
                }
                let mut cards: Vec<(Sym, Ir)> = self
                    .definitions
                    .get(&q)
                    .into_iter()
                    .flatten()
                    .map(|(n, d)| (*n, d.clone()))
                    .collect();
                cards.sort_by_key(|(name, _)| *name);
                let mut named: Vec<Sym> = Vec::new();
                for (name, d) in cards {
                    if !self.pieces.get(&q).is_some_and(|held| held.contains(&name))
                        && !d.get("isToken").truthy()
                        && self.matches(&d, where_)
                    {
                        named.push(self.net.place(sym!("gy:{q}:{name}"), "card", Some(q)));
                    }
                }
                if named.is_empty() {
                    named.push(self.loose_place(sym!("none:{q}"), "rule", Some(q)));
                }
                let rest = plain(named[1..].iter().copied(), -1.0);
                return Some((
                    asked(named[0], op, lin(least, rest.iter().copied(), -1e9)),
                    asked(named[0], not, lin(most, rest, -1e9)),
                ));
            }
            if left.kind() == "countPermanents" && !left.get("excludeSource").truthy() {
                let holds = self.tally_guard(q, where_, op, least, None);
                return Some((holds, self.tally_guard(q, where_, not, most, None)));
            }
        }
        if !matches!(op, ">=" | ">") {
            return None;
        }
        if left.kind() == "lifeLostThisTurn"
            || left.kind() == "countEventsThisTurn"
                && left.get("event").text() == "lifeLost"
                && left.get("measure").text() == "amount"
                && !where_.truthy()
        {
            let since = [(1.0, sym!("lostAtTurn:{q}"), false)];
            let lost = sym!("lifeLost:{q}");
            return Some((
                Guard::ge(lost, lin(n, since, -1e9)),
                Guard::le(lost, lin(n - 1.0, since, -1e9)),
            ));
        }
        if left.kind() == "lifeGainedThisTurn" {
            let since = [(
                1.0,
                self.loose_place(sym!("gainedAtTurn:{q}"), "rule", Some(q)),
                false,
            )];
            let gained = sym!("lifeGained:{q}");
            return Some((
                Guard::ge(gained, lin(n, since, -1e9)),
                Guard::le(gained, lin(n - 1.0, since, -1e9)),
            ));
        }
        if left.kind() == "countDistinctCardTypes"
            && left.get("zone").kind() == "graveyard"
            && !where_.truthy()
        {
            self.graveyard_type_counts.insert(q);
            let held = self.loose_place(sym!("gyTypes:{q}"), "rule", Some(q));
            return Some((
                Guard::ge(held, constant(n)),
                Guard::le(held, constant(n - 1.0)),
            ));
        }
        None
    }

    pub fn rule_index(&self, side: Sym, name: Sym, rule: &Ir) -> i64 {
        self.definitions[&side][&name]
            .get("rules")
            .items()
            .iter()
            .position(|r| r == rule)
            .map_or(-1, |n| n as i64)
    }

    /// The guards that hold during `side`'s turn, and outside it.
    pub fn turn_gate(&mut self, side: Sym) -> (Guard, Guard) {
        let steps = STEPS.map(|step| {
            self.net
                .place(phase_place(&side, step), "phase", Some(side))
        });
        let rest = plain(steps[1..].iter().copied(), -1.0);
        (
            Guard::ge(steps[0], lin(1.0, rest.iter().copied(), -1e9)),
            Guard::le(steps[0], lin(0.0, rest, -1e9)),
        )
    }

    /// What a static with a condition (`static_gate`) adds (`arcs`) comes and goes with it: an urgent move adds the arcs
    /// for a copy in play (`here`) while the condition holds (`on:` counts those), and another takes them back once it
    /// fails or the copy has left. Arcs that read the marking stay with the presence (always on).
    pub fn gated_static(
        &mut self,
        side: Sym,
        name: Sym,
        at: Sym,
        gate: (Guard, Guard),
        arcs: Vec<(Sym, Expr)>,
        here: Sym,
    ) {
        if arcs.iter().any(|(_, weight)| weight.constant().is_none()) {
            self.said("staticCondition:weightNotConstant");
            return self.present(side, name, arcs);
        }
        let on = self.loose_place(sym!("on:{side}:{name}:{at}"), "rule", Some(side));
        let (holds, fails) = gate;
        self.net
            .cards_mut()
            .get_mut(&sym!("{side}:{name}"))
            .expect("a listed card")
            .gated
            .push((on, holds, arcs.clone()));
        let with: Vec<(Sym, Expr)> = std::iter::once((on, constant(1.0))).chain(arcs).collect();
        let copies = |n: f64| lin(n, [(1.0, here, false)], -1e9);
        for (what, label, guards) in [
            (
                "holds",
                "'s condition holds",
                vec![holds, Guard::le(on, copies(-1.0))],
            ),
            ("fails", "'s condition no longer holds", vec![fails]),
            (
                "left",
                " is no longer there",
                vec![holds, Guard::ge(on, copies(1.0))],
            ),
        ] {
            let (inputs, outputs) = if what == "holds" {
                (vec![], with.clone())
            } else {
                (with.clone(), vec![])
            };
            self.net.add(Transition {
                urgent: true,
                guards,
                inputs,
                outputs,
                provenance: ir!({"card": name, "path": "staticAbility.condition"}),
                ..Transition::new(
                    sym!("{on}:{what}"),
                    "static",
                    Some(side),
                    Some(name),
                    sym!("{name}{label}"),
                )
            });
        }
    }

    /// "This gets +N/+N as long as ...": the bonus is on the kind, once however many copies there are, and goes as the
    /// condition fails (`own:` says it is there).
    fn own_size(&mut self, side: Sym, name: Sym, at: usize, gate: (Guard, Guard), arcs: Presence) {
        if arcs.is_empty() {
            return;
        }
        let on = self.loose_place(sym!("own:{side}:{name}:{at}"), "rule", Some(side));
        let (holds, fails) = gate;
        self.net
            .cards_mut()
            .get_mut(&sym!("{side}:{name}"))
            .expect("a listed card")
            .own_size
            .push((on, holds, arcs.clone()));
        let with: Presence = std::iter::once((on, constant(1.0))).chain(arcs).collect();
        for (what, label, guards) in [
            (
                "holds",
                "'s condition holds",
                vec![holds, Guard::le(on, constant(0.0))],
            ),
            ("fails", "'s condition no longer holds", vec![fails]),
        ] {
            let (inputs, outputs) = if what == "holds" {
                (vec![], with.clone())
            } else {
                (with.clone(), vec![])
            };
            self.net.add(Transition {
                urgent: true,
                guards,
                inputs,
                outputs,
                provenance: ir!({"card": name, "path": "staticAbility.condition"}),
                ..Transition::new(
                    sym!("{on}:{what}"),
                    "static",
                    Some(side),
                    Some(name),
                    sym!("{name}{label}"),
                )
            });
        }
    }

    /// The places that say player `side` has protection from everything, one per side damage comes from, each a shield
    /// every damage arc to that player reads (`shielded`).
    pub fn protections(&mut self, side: Sym) -> Vec<Sym> {
        self.net
            .players
            .clone()
            .into_iter()
            .map(|source| {
                let place = self.loose_place(
                    sym!("prevent:{side}:{source}:{PROTECTED}"),
                    "rule",
                    Some(side),
                );
                let shields = self.net.shields.entry((side, source)).or_default();
                if !shields.contains(&(place, false)) {
                    shields.push((place, false));
                }
                place
            })
            .collect()
    }

    /// Protection from everything lasts until the player's next turn begins, and meanwhile the player is no legal target
    /// (CR 702.16b): a spell or an ability that chooses a target player does not choose them.
    pub fn player_protection(&mut self) {
        for q in self.net.players.clone() {
            let place = sym!("prevent:{q}:{q}:{PROTECTED}");
            if !self.net.has(place) {
                continue;
            }
            let both = self.protections(q);
            let untap = phase_place(&q, "untap");
            for t in self.net.transitions.all() {
                if t.is("pass") && t.outputs.iter().any(|(p, _)| *p == untap) {
                    self.at(t.id).resets.extend(both.iter().copied());
                } else if t.side.is_some()
                    && (t.is("cast") || t.is("activate"))
                    && self.aims_at(&t) == Some(q)
                {
                    self.at(t.id).guards.push(Guard::le(place, constant(0.0)));
                }
            }
        }
    }

    /// The player a move's spell or ability must target ("target player", "target opponent"), or None.
    pub fn aims_at(&self, t: &Transition) -> Option<Sym> {
        let definition = self.card_of_move(t);
        let index = t.told("ability");
        let side = t.side?;
        let aims = definition
            .get("rules")
            .items()
            .iter()
            .enumerate()
            .filter(|(i, rule)| {
                rule.is_map()
                    && if t.is("activate") {
                        *index == Ir::from(*i)
                    } else {
                        rule.kind() == "spellAbility"
                    }
            })
            .flat_map(|(_, rule)| rule.get("declaration").get("decisions").items())
            .any(|choice| {
                choice.kind() == "chooseTargets"
                    && !choice.get("condition").truthy()
                    && choice.get("minimum").truthy()
                    && choice.get("candidates").kind() == "players"
            });
        aims.then(|| {
            if t.id.contains("^self") {
                side
            } else {
                other(side)
            }
        })
    }

    /// "If a source an opponent controls would deal damage to you, prevent N of that damage" (`replaceDamage` with a
    /// `prevent` replacement of a constant amount, to players): a place its source's presence fills with N per protected
    /// player, which every damage arc from the sources it names to that player subtracts (`shielded`). False when unread.
    pub fn damage_shield(
        &mut self,
        side: Sym,
        name: Sym,
        modifier: &Ir,
        presence: &mut Vec<(Sym, Expr)>,
    ) -> bool {
        let (event, replacement) = (modifier.get("event"), modifier.get("replacement"));
        let recipients = event.get("recipients").items();
        let Some(amount) = integer_in(replacement.get("amount")) else {
            return false;
        };
        if replacement.kind() != "prevent"
            || !matches!(event.get("damage").text(), "any" | "combat")
            || recipients.is_empty()
        {
            return false;
        }
        let mut protected: Vec<Sym> = Vec::new();
        for recipient in recipients {
            protected.push(match recipient.get("player").kind() {
                "controllerOf" if recipient.kind() == "player" => side,
                "opponentsOf" if recipient.kind() == "player" => other(side),
                _ => return false,
            });
        }
        let source = event.get("source");
        let controller = source.get("controller").get("kind");
        let foes = controller.text() == "opponentsOf";
        if source.truthy() && (source.kind() != "objects" || !controller.is_null() && !foes) {
            return false;
        }
        for q in protected {
            for s in if foes {
                vec![other(q)]
            } else {
                vec![q, other(q)]
            } {
                let place = self.loose_place(sym!("prevent:{q}:{s}:{name}"), "rule", Some(q));
                self.net
                    .shields
                    .entry((q, s))
                    .or_default()
                    .push((place, event.get("damage").text() == "combat"));
                presence.push((place, constant(amount)));
            }
        }
        true
    }

    /// "If one or more counters would be put on a creature you control, that many plus N are put on it instead": while its
    /// source is there, `ctrPlus:<player>` holds N (`counter_variants`). False when unread (on players, or another
    /// quantity).
    pub fn counter_plus(
        &mut self,
        side: Sym,
        modifier: &Ir,
        presence: &mut Vec<(Sym, Expr)>,
    ) -> bool {
        let (event, quantity) = (modifier.get("event"), modifier.get("quantity"));
        let q = match event.get("player").kind() {
            "controllerOf" => side,
            "opponentsOf" => other(side),
            _ => return false,
        };
        let Some(extra) = integer_in(quantity.get("right")) else {
            return false;
        };
        if event.kind() != "counterPlacement"
            || event.get("recipientKind").text() != "permanent"
            || quantity.kind() != "add"
            || quantity.get("left").kind() != "eventQuantity"
        {
            return false;
        }
        presence.push((
            self.loose_place(sym!("ctrPlus:{q}"), "rule", Some(q)),
            constant(extra),
        ));
        self.counter_plus.insert(q, extra);
        true
    }

    /// "If an effect would create one or more tokens under your control, it creates twice that many instead": while its
    /// source is there, `tokenTimes:<player>` counts it, and every token the net makes for that player comes that many
    /// times (`times_tokens`). At most `TOKEN_COPIES` copies count together. False when unread.
    pub fn token_multiplier(
        &mut self,
        side: Sym,
        name: Sym,
        modifier: &Ir,
        presence: &mut Vec<(Sym, Expr)>,
    ) -> bool {
        let (event, quantity) = (modifier.get("event"), modifier.get("quantity"));
        let sides = [quantity.get("left"), quantity.get("right")];
        let factor = sides.iter().find_map(|s| integer_in(s)).unwrap_or(0.0) as i64;
        let q = match event.get("player").kind() {
            "controllerOf" => side,
            "opponentsOf" => other(side),
            _ => return false,
        };
        if event.kind() != "tokenCreation"
            || event.get("where").truthy()
            || quantity.kind() != "multiply"
            || !sides.iter().any(|s| s.kind() == "eventQuantity")
            || !matches!(factor, 2 | 3)
        {
            return false;
        }
        let held = self
            .counts
            .get(&side)
            .and_then(|c| c.get(&name))
            .copied()
            .unwrap_or(0);
        let copies = held.clamp(1, TOKEN_COPIES);
        let known = self.token_times.get(&q).copied();
        if known.is_some_and(|known| known.0 != factor) {
            return false; // two different factors at once
        }
        self.token_times.insert(
            q,
            (
                factor,
                TOKEN_COPIES.min(copies + known.map_or(0, |known| known.1)),
            ),
        );
        presence.push((
            self.loose_place(sym!("{TOKEN_TIMES}{q}"), "rule", Some(q)),
            constant(1.0),
        ));
        true
    }

    /// The counter bonuses a placement on these sides' permanents may get (`counter_plus`): one case per number of
    /// replacement copies in play (0 to 2) on each side that has one, as (id suffix, extra counters per side, guards on
    /// `ctrPlus`).
    pub fn plus_cases(&self, sides: &[Sym]) -> Vec<(Sym, Map<Sym, f64>, Vec<Guard>)> {
        let mut cases: Vec<(Sym, Map<Sym, f64>, Vec<Guard>)> =
            vec![("".into(), Map::default(), vec![])];
        for q in sides {
            let Some(step) = self
                .counter_plus
                .get(q)
                .copied()
                .filter(|step| *step != 0.0)
            else {
                continue;
            };
            let place = sym!("ctrPlus:{q}");
            cases = cases
                .iter()
                .flat_map(|(suffix, extra, guards)| {
                    (0..3).map(move |k| {
                        let more = step * f64::from(k);
                        let mut extra = extra.clone();
                        extra.insert(*q, more);
                        let mut guards = guards.clone();
                        guards.extend([
                            Guard::ge(place, constant(more)),
                            Guard::le(place, constant(more)),
                        ]);
                        (
                            if k == 0 {
                                *suffix
                            } else {
                                sym!("{suffix}+ctr{q}{k}")
                            },
                            extra,
                            guards,
                        )
                    })
                })
                .collect();
        }
        cases
    }

    /// The `counted:` place of a filter, a new one when no other bonus counts the same.
    fn counted_place(&mut self, sides: Vec<Sym>, where_: Ir) -> Sym {
        let known = self
            .count_filters
            .iter()
            .find(|(_, (held, f))| *held == sides && *f == where_)
            .map(|(place, _)| *place);
        let place = known.unwrap_or_else(|| {
            self.loose_place(sym!("counted:{}", self.count_filters.len()), "rule", None)
        });
        self.count_filters.insert(place, (sides, where_));
        place
    }

    /// +X/+X for each permanent a filter accepts ("for each enchantment you control", `k * count`), on itself or on the
    /// creature it enchants (`target`: "self" or "attached"): kept for `count_bonuses`. The count reads every player's
    /// permanents (`allPlayers`) or its controller's. The affected creature left out of the count is not told apart.
    pub fn count_bonus(&mut self, side: Sym, name: Sym, modifier: &Ir, target: Sym) -> bool {
        let own = target == "self";
        let read = |key: &str| {
            if own {
                signed_count(modifier.get(key))
            } else {
                scaled_count(modifier.get(key))
            }
        };
        let (mut power, mut toughness) = (read("power"), read("toughness"));
        let none = |key: &str| own && (!modifier.get(key).truthy() || is_zero(modifier.get(key)));
        // "+X/+0": the same count, none of it here
        if power.is_none() && none("power") {
            power = toughness.as_ref().map(|other| (0.0, other.1.clone()));
        }
        if toughness.is_none() && none("toughness") {
            toughness = power.as_ref().map(|other| (0.0, other.1.clone()));
        }
        let (Some((per_power, counted)), Some((per_toughness, same))) = (power, toughness) else {
            return false;
        };
        if counted != same {
            return false;
        }
        if own && per_toughness < 0.0 {
            self.own_shrinks.insert((side, name));
        }
        let player = counted.get("player");
        if matches!(
            counted.kind(),
            "countOpponentCounters" | "countPlayerCounters"
        ) {
            // a player's poison counters: the count reads their place
            let whose = if mine(player.kind()) {
                side
            } else {
                other(side)
            };
            let poisoned = if counted.kind() == "countOpponentCounters" {
                other(whose)
            } else {
                whose
            };
            let place =
                self.loose_place(sym!("counted:{}", self.count_filters.len()), "rule", None);
            self.count_filters
                .insert(place, (vec![], ir!({"poison": poisoned})));
            self.count_bonuses_of
                .push((place, target, side, name, per_power, per_toughness));
            return true;
        }
        let sides = if counted.get("allPlayers").truthy() {
            self.net.players.clone()
        } else if !player.truthy()
            || player.kind() == "controllerOf" && player.get("object").kind() == "self"
        {
            vec![side]
        } else {
            return false;
        };
        let place = self.counted_place(sides, counted.get("where").clone());
        self.count_bonuses_of
            .push((place, target, side, name, per_power, per_toughness));
        true
    }

    /// The amounts of a linear form as the places they are the sum of.
    fn unit_terms(form: &Linear, scale: impl Fn(f64) -> f64) -> Vec<(f64, Sym)> {
        let mut amounts: Vec<(Sym, f64)> = form.1.iter().map(|(k, c)| (*k, *c)).collect();
        amounts.sort_by(|a, b| a.0.cmp(&b.0));
        amounts
            .into_iter()
            .flat_map(|(amount, c)| {
                let c = scale(c);
                Self::amount_terms(amount)
                    .into_iter()
                    .map(move |(unit, place)| (c * unit, place))
            })
            .collect()
    }
    fn terms_ir(terms: &[(f64, Sym)]) -> Ir {
        Ir::list(
            terms
                .iter()
                .map(|(unit, place)| Ir::tuple([Ir::from(*unit), Ir::from(*place)])),
        )
    }

    /// A creature's own +X/+Y where X and Y are multiples of amounts the net tracks (`linear`: a life total, the cards in
    /// a zone): kept for `count_bonuses`. False, and nothing kept, when one of them is not read, has a constant beside
    /// the amounts, or mixes amounts added and taken off (the net keeps the amount followed as tokens, never below 0).
    pub fn linear_bonus(&mut self, side: Sym, name: Sym, modifier: &Ir) -> bool {
        if let Some(stepped) = self.stepped(side, name, modifier) {
            return stepped;
        }
        let mut found: Vec<(f64, Vec<(f64, Sym)>)> = Vec::new();
        for key in ["power", "toughness"] {
            let zero = zero();
            let Some(form) = self
                .linear(modifier.get(key).or(&zero), side)
                .filter(|form| form.0 == 0.0)
            else {
                return false;
            };
            let (gains, loses) = (
                form.1.values().any(|c| *c > 0.0),
                form.1.values().any(|c| *c <= 0.0),
            );
            if gains && loses {
                return false;
            }
            let sign = if form.1.values().any(|c| *c < 0.0) {
                -1.0
            } else {
                1.0
            };
            found.push((sign, Self::unit_terms(&form, f64::abs)));
        }
        let (toughness, power) = (found.remove(1), found.remove(0));
        let bonuses = if power.1 == toughness.1 {
            vec![(power.1, power.0, toughness.0)]
        } else {
            vec![(power.1, power.0, 0.0), (toughness.1, 0.0, toughness.0)]
        };
        for (terms, per_power, per_toughness) in bonuses.into_iter().filter(|b| !b.0.is_empty()) {
            let place = self.amount_place(ir!({"amount": Self::terms_ir(&terms)}));
            self.count_bonuses_of.push((
                place,
                "self".into(),
                side,
                name,
                per_power,
                per_toughness,
            ));
            if per_toughness < 0.0 {
                self.own_shrinks.insert((side, name));
            }
        }
        true
    }
    /// The `counted:` place of an amount (whatever the sides of the filter that has it).
    fn amount_place(&mut self, where_: Ir) -> Sym {
        let known = self
            .count_filters
            .iter()
            .find(|(_, (_, f))| *f == where_)
            .map(|(place, _)| *place);
        let place = known.unwrap_or_else(|| {
            self.loose_place(sym!("counted:{}", self.count_filters.len()), "rule", None)
        });
        self.count_filters.insert(place, (vec![], where_));
        place
    }

    /// +X/+0 (or +0/+X) where X is k for each N of an amount (`k * (amount / N)`, rounded down): kept for
    /// `count_bonuses`, whose count is the whole groups of N. None for a bonus of another form.
    pub fn stepped(&mut self, side: Sym, name: Sym, modifier: &Ir) -> Option<bool> {
        let mut parsed: Vec<Option<(f64, Vec<(f64, Sym)>, f64)>> = Vec::new();
        for key in ["power", "toughness"] {
            let zero = zero();
            let mut quantity = modifier.get(key).or(&zero);
            let mut factor = 1.0;
            if quantity.kind() == "multiply" {
                let sides = [quantity.get("left"), quantity.get("right")];
                if let Some(at) = sides.iter().position(|s| s.kind() == "integer") {
                    factor = number(sides[at].get("value"));
                    quantity = sides[1 - at];
                }
            }
            if quantity.kind() == "divide"
                && quantity.get("round").text() == "down"
                && let Some(per) = integer_in(quantity.get("right"))
            {
                let form = self.linear(quantity.get("left"), side);
                if per >= 1.0
                    && let Some(form) =
                        form.filter(|f| f.0 == 0.0 && f.1.values().all(|c| *c > 0.0))
                {
                    parsed.push(Some((factor, Self::unit_terms(&form, |c| c), per)));
                    continue;
                }
            }
            parsed.push(None);
            if !is_zero(quantity) {
                return None;
            }
        }
        let read = parsed.iter().flatten().next()?.clone();
        if parsed
            .iter()
            .flatten()
            .any(|p| p.1 != read.1 || p.2 != read.2)
        {
            return None;
        }
        let place = self.amount_place(ir!({"amount": Self::terms_ir(&read.1), "per": read.2}));
        let of = |at: usize| parsed[at].as_ref().map_or(0.0, |p| p.0);
        self.count_bonuses_of
            .push((place, "self".into(), side, name, of(0), of(1)));
        Some(true)
    }

    /// An IR quantity as a constant plus multiples of amounts, each `<amount>:<player>` (`life`, or `hand`, `gy`, `lib`
    /// for the cards there); None when it is not of that form.
    pub fn linear(&mut self, quantity: &Ir, side: Sym) -> Option<Linear> {
        if !quantity.is_map() {
            return None;
        }
        let kind = quantity.kind();
        let nothing = || (0.0, Map::default());
        let amount = |name: Sym| Some((0.0, Map::from_iter([(name, 1.0)])));
        match kind {
            "integer" => return Some((number(quantity.get("value")), Map::default())),
            "negate" => {
                return combined(
                    Some(nothing()),
                    self.linear(quantity.get("operand"), side),
                    -1.0,
                );
            }
            "add" | "subtract" => {
                let (left, right) = (
                    self.linear(quantity.get("left"), side),
                    self.linear(quantity.get("right"), side),
                );
                return combined(left, right, if kind == "add" { 1.0 } else { -1.0 });
            }
            "multiply" => {
                let (left, right) = (
                    self.linear(quantity.get("left"), side),
                    self.linear(quantity.get("right"), side),
                );
                let (left, right) = (left?, right?);
                if !left.1.is_empty() && !right.1.is_empty() {
                    return None;
                }
                let (factor, form) = if left.1.is_empty() {
                    (left.0, right)
                } else {
                    (right.0, left)
                };
                return combined(Some(nothing()), Some(form), factor);
            }
            _ => {}
        }
        let zone = quantity.get("zone");
        let player = quantity.get("player").or(zone.get("player"));
        let own = matches!(player.kind(), "you" | "abilityController")
            || player.kind() == "controllerOf" && player.get("object").kind() == "self";
        if let Some(types) = self.graveyard_types_of(quantity, side) {
            return amount(types);
        }
        if kind == "lifeTotal" && (own || theirs(player.kind())) {
            return amount(sym!("life:{}", if own { side } else { other(side) }));
        }
        let short = short_zone(zone)?;
        if kind == "countCards"
            && own
            && !quantity.get("where").truthy()
            && !quantity.get("allPlayers").truthy()
        {
            return amount(sym!("{short}:{side}"));
        }
        None
    }

    /// The places an amount of `linear` is the sum of.
    pub fn amount_terms(amount: Sym) -> Vec<(f64, Sym)> {
        match amount.as_str().split_once(':') {
            Some(("life", player)) => {
                vec![
                    (1.0, sym!("startLife:{player}")),
                    (1.0, sym!("lifeGained:{player}")),
                    (-1.0, sym!("lifeLost:{player}")),
                ]
            }
            _ => vec![(1.0, amount)],
        }
    }

    /// The bonus a count static gives follows its count: `counted:i` holds the count the bonuses were brought to, and an
    /// urgent move brings them one step up or down while it differs from the permanents the filter accepts on the
    /// battlefield. A creature's own count static adds to its kind's `boost` and `tough` (kept while none is out, so one
    /// that enters has it); an Aura's adds per Aura on the kinds it enchants (`enchants`), and its cast gives the count
    /// at once (`attach_variants`).
    pub fn count_bonuses(&mut self) {
        let mut filters: Vec<(Sym, (Vec<Sym>, Ir))> = self
            .count_filters
            .iter()
            .map(|(p, f)| (*p, f.clone()))
            .collect();
        filters.sort_by(|a, b| a.0.cmp(&b.0));
        for (place, (sides, where_)) in filters {
            let mut terms: Vec<(f64, Sym, bool)> = Vec::new();
            if where_.entries().len() == 1 && where_.has("poison") {
                terms.push((1.0, sym!("poison:{}", where_.get("poison").py_str()), false));
            }
            let mut per = 1.0;
            if where_.has("amount") {
                // (`linear_bonus`)
                terms.extend(where_.get("amount").items().iter().filter_map(|pair| {
                    Some((
                        pair.items().first()?.num()?,
                        pair.items().get(1)?.sym()?,
                        false,
                    ))
                }));
                per = where_
                    .get("per")
                    .num()
                    .filter(|per| *per != 0.0)
                    .unwrap_or(1.0); // the whole groups of `per` (`stepped`)
            }
            for q in sides {
                terms.extend(self.permanent_terms(q, &where_, None));
            }
            self.net
                .counted
                .insert(place, lin(0.0, terms.iter().copied(), 0.0));
            if per > 1.0 {
                self.net.counted_per.insert(place, per);
            }
            let bonuses: Vec<_> = self
                .count_bonuses_of
                .iter()
                .filter(|b| b.0 == place)
                .copied()
                .collect();
            let mut unit: Vec<(Sym, Expr)> = Vec::new();
            for (_, target, side, name, power, toughness) in &bonuses {
                let (side, name) = (*side, *name);
                if *target == "self" {
                    for ((q, kind), info) in self.sorted_kinds() {
                        if q == side && card_of(&info, kind) == name && info.parents.is_empty() {
                            for (zone, amount) in [("boost", *power), ("tough", *toughness)] {
                                let bonus = sym!("{zone}:{q}:{kind}");
                                unit.push((bonus, carried_const(amount)));
                                self.net.count_unborn.push((
                                    place,
                                    sym!("{q}:{kind}"),
                                    bonus,
                                    amount,
                                ));
                            }
                        }
                    }
                    continue;
                }
                for enchants in self.net.places_from(&format!("enchants:{side}:{name}:")) {
                    // `enchants.split(":", 4)[3:]`
                    let mut rest = enchants.as_str().splitn(5, ':').skip(3);
                    let (q, kind) = (
                        rest.next().unwrap_or_default(),
                        rest.next().unwrap_or_default(),
                    );
                    for (zone, amount) in [("boost", *power), ("tough", *toughness)] {
                        unit.push((
                            sym!("{zone}:{q}:{kind}"),
                            lin(0.0, [(amount, enchants, false)], -1e9),
                        ));
                    }
                }
            }
            if unit.is_empty() || terms.is_empty() {
                continue;
            }
            let down: Vec<(Sym, Expr)> = unit
                .iter()
                .map(|(p, w)| {
                    let sum = w.as_lin().expect("a sum");
                    (*p, lin(-sum.constant, minus(&sum.terms), -1e9))
                })
                .collect();
            let card = bonuses[0].3;
            let grouped = per > 1.0;
            if grouped {
                // c is the whole groups when c * per <= amount < (c + 1) * per; the amounts are whole
                terms.iter_mut().for_each(|t| t.0 /= per);
            }
            let up = Guard::le(
                place,
                lin(
                    -1.0 + if grouped { 1e-6 } else { 0.0 },
                    terms.iter().copied(),
                    -1e9,
                ),
            );
            let down_from = lin(if per == 1.0 { 1.0 } else { 1.0 / per - 1e-6 }, terms, 0.0);
            self.net.add(Transition {
                urgent: true,
                guards: vec![up],
                outputs: std::iter::once((place, constant(1.0)))
                    .chain(unit)
                    .collect(),
                ..Transition::new(
                    sym!("{place}:up"),
                    "count",
                    None,
                    Some(card),
                    sym!("{card}'s count goes up"),
                )
            });
            self.net.add(Transition {
                urgent: true,
                guards: vec![Guard::ge(place, down_from)],
                inputs: vec![(place, constant(1.0))],
                outputs: down,
                ..Transition::new(
                    sym!("{place}:down"),
                    "count",
                    None,
                    Some(card),
                    sym!("{card}'s count goes down"),
                )
            });
        }
    }

    /// +X/+Y to the creatures of its controller that a filter accepts ("other Vampires you control get +1/+1"): the
    /// lasting bonus of each creature kind of that side the filter accepts, the source's own kind left out for "other"
    /// (CR 613.4c). None (the side-wide anthem) when the modifier has no filter or reaches another player's creatures.
    pub fn filtered_anthem(
        &mut self,
        side: Sym,
        name: Sym,
        modifier: &Ir,
    ) -> Option<Vec<(Sym, Expr)>> {
        let objects = modifier.get("objects");
        let (where_, another) = (objects.get("where"), objects.get("excludeSource").truthy());
        let controller = objects.get("controller");
        if objects.kind() != "permanents"
            || !(where_.truthy() || another)
            || controller.kind() != "controllerOf"
            || controller.get("object").kind() != "self"
        {
            return None;
        }
        let (power, toughness) = (
            integer_in(modifier.get("power"))?,
            integer_in(modifier.get("toughness"))?,
        );
        // "creatures you control get +X/+Y": every creature of the side, an unlisted card or token included, whatever its
        // card
        let every = !another && of_creatures(where_);
        let mut accepted: Map<Sym, Kind> = Map::default();
        for ((q, kind), info) in self.sorted_kinds() {
            let definition = self.definition_of(q, kind, &info);
            let unknown = UNKNOWN_KINDS.contains(&kind.as_str());
            if q == side && every && unknown {
                accepted.insert(kind, info);
                continue;
            }
            if q != side
                || unknown
                || definition.is_null()
                || another && info.card == Some(name)
                || where_.truthy() && !self.kind_accepts(Some(&definition), &info, where_)
            {
                continue;
            }
            accepted.insert(kind, info);
        }
        let mut arcs: Vec<(Sym, Expr)> = Vec::new();
        for (kind, kept) in &accepted {
            if lineage(*kind, kept)[1..]
                .iter()
                .any(|parent| accepted.contains_key(parent))
            {
                continue; // a derived kind reads its parents' lasting bonus (`power_of`): not twice
            }
            for (zone, amount) in [("boost", power), ("tough", toughness)] {
                if amount != 0.0 {
                    arcs.push((sym!("{zone}:{side}:{kind}"), carried_const(amount)));
                }
            }
        }
        if another
            && let (Some(info), Some(own)) =
                (self.net.kinds.get(&(side, name)), self.defined(side, name))
            && (!where_.truthy() || self.kind_accepts(Some(own), info, where_))
        {
            // "other ... you control": each copy gives the others; one entering gets it from a copy already there (read
            // before it enters), and `anthems_leave` takes it back
            let zones = BATTLEFIELD_ZONES
                .map(|zone| sym!("{zone}:{side}:{name}"))
                .to_vec();
            for (zone, amount) in [("boost", power), ("tough", toughness)] {
                if amount > 0.0 {
                    let there = lin(0.0, plain(zones.iter().copied(), amount), 0.0);
                    arcs.push((sym!("{zone}:{side}:{name}"), least(constant(amount), there)));
                }
            }
            self.anthem_others
                .push((side, name, power, toughness, zones));
        }
        Some(arcs)
    }

    /// An ability's `activationCondition` (CR 602.5b) guards every activation of it, a mana ability's too. The condition is
    /// read as the conjunction of its `and` operands; each one the net can read becomes a guard, any other is counted
    /// unread and left open: a count of permanents a filter accepts, a timing window (the phase token in one of the steps
    /// it admits), `sorceryTiming` (the controller's sorcery window), what `condition_read` reads. Run once every kind is
    /// registered.
    pub fn activation_gates(&mut self) {
        for (side, name, index, condition) in self.activation_conditions.clone() {
            self.now_reading(side, name, index);
            let mut guards: Vec<Guard> = Vec::new();
            for part in conjuncts(&condition) {
                let read = match self.activation_gate(side, name, index, &part) {
                    Some(guard) => Some(vec![guard]),
                    None => self
                        .condition_read(&part, side, name, index)
                        .map(|(holds, _)| holds),
                };
                match read {
                    Some(read) => guards.extend(read),
                    None => self.said(sym!("activationCondition:{}", part.get("kind").py_str())),
                }
            }
            if guards.is_empty() {
                continue;
            }
            // the untargeted moves too: the activations with a target are held on the stack from them (`held_targets`)
            let asked = |t: &Transition| {
                (t.is("activate") || t.is("mana"))
                    && t.of(&side)
                    && t.told("card").sym() == Some(name)
                    && *t.told("ability") == Ir::Int(index)
            };
            let listed: Vec<Sym> = self
                .net
                .transitions
                .all()
                .into_iter()
                .filter(|t| asked(t))
                .map(|t| t.id)
                .collect();
            let bases: Vec<Sym> = self
                .target_bases
                .iter()
                .filter(|(_, base)| asked(base))
                .map(|(made, _)| *made)
                .collect();
            // (Python holds one object in both tables, and one for the moves made of the same base)
            for id in listed {
                self.guard_base(id, None, &guards);
            }
            for made in bases {
                self.guard_base(self.target_bases[&made].id, Some(made), &guards);
            }
        }
        self.reading = None;
    }

    /// These guards on the move listed under `id`, or, when `made` has a base of its own, on that one.
    fn guard_base(&mut self, id: Sym, made: Option<Sym>, guards: &[Guard]) {
        let own = made.and_then(|made| self.own_bases.get(&made).copied());
        if own.is_none() && self.net.transitions.contains(id) {
            self.at(id).guards.extend(guards.iter().copied());
        }
        for (made, base) in &mut self.target_bases {
            if base.id == id && self.own_bases.get(made).copied() == own {
                Arc::make_mut(base).guards.extend(guards.iter().copied());
            }
        }
    }

    /// The place no token ever comes to: a move that waits for it is never offered.
    fn never(&mut self, side: Sym, name: Sym, index: i64) -> Guard {
        Guard::ge(
            self.net
                .place(sym!("never:{side}:{name}:{index}"), "rule", Some(side)),
            constant(1.0),
        )
    }

    /// The guard of one conjunct of an `activationCondition`, or None when the net cannot read it.
    pub fn activation_gate(
        &mut self,
        side: Sym,
        name: Sym,
        index: i64,
        condition: &Ir,
    ) -> Option<Guard> {
        if condition.kind() == "sorceryTiming" {
            self.family("activationCondition:sorceryTiming");
            return Some(Guard::ge(sorcery_window(&side), constant(1.0)));
        }
        if let Some(window) = self.timing_window(side, condition) {
            self.family("activationCondition:window");
            let mut phases: Vec<Sym> = window
                .iter()
                .map(|(p, step)| phase_place(p, step))
                .filter(|place| self.net.has(*place))
                .collect();
            phases.sort();
            if phases.is_empty() {
                return Some(self.never(side, name, index));
            }
            // one phase token runs through the turns: it lies in one of the admitted steps
            return Some(Guard::ge(
                phases[0],
                lin(1.0, plain(phases[1..].iter().copied(), -1.0), 0.0),
            ));
        }
        self.count_gate(side, name, index, condition)
    }

    /// The (active player, step) pairs a timing condition admits, as the Engine reads it (`duringSteps` names its steps;
    /// the end of combat step is not one it offers), or None when the condition is not only about the turn and the step.
    pub fn timing_window(&mut self, side: Sym, condition: &Ir) -> Option<Set<(Sym, Sym)>> {
        let turn = |p: Sym, steps: &[&str]| {
            steps
                .iter()
                .map(|step| (p, Sym::from(*step)))
                .collect::<Vec<_>>()
        };
        match condition.kind() {
            "duringControllerTurn" => {
                let who = condition.get("player").get("kind");
                (who.is_null() || matches!(who.text(), "controller" | "controllerOf" | "you"))
                    .then(|| turn(side, &STEPS).into_iter().collect())
            }
            "notYourTurn" => Some(turn(other(side), &STEPS).into_iter().collect()),
            "duringControllerMainPhase" => Some(turn(side, &SORCERY_STEPS).into_iter().collect()),
            "duringSteps" => {
                let mut steps: Set<&str> = Set::default();
                for named in condition.get("steps").items().iter().map(Ir::py_str) {
                    if UNOFFERED_STEPS.contains(&named.as_str()) {
                        continue;
                    }
                    match engine_step(&named) {
                        Some(step) => {
                            steps.insert(step);
                        }
                        None => self.said(sym!("activationCondition:duringSteps:{named}")),
                    }
                }
                let steps: Vec<&str> = steps.into_iter().collect();
                Some(
                    self.net
                        .players
                        .iter()
                        .flat_map(|p| turn(*p, &steps))
                        .collect(),
                )
            }
            "not" => {
                let window = self.timing_window(side, condition.get("operand"))?;
                Some(
                    self.net
                        .players
                        .iter()
                        .flat_map(|p| turn(*p, &STEPS))
                        .filter(|at| !window.contains(at))
                        .collect(),
                )
            }
            kind @ ("and" | "or") => {
                let mut held: Option<Set<(Sym, Sym)>> = None;
                for operand in condition.get("operands").items() {
                    let window = self.timing_window(side, operand)?;
                    held = Some(match held {
                        None => window,
                        Some(held) if kind == "and" => {
                            held.into_iter().filter(|at| window.contains(at)).collect()
                        }
                        Some(held) => held.into_iter().chain(window).collect(),
                    });
                }
                held
            }
            _ => None,
        }
    }

    /// "Activate only if you control N permanents a filter accepts".
    pub fn count_gate(
        &mut self,
        side: Sym,
        name: Sym,
        index: i64,
        condition: &Ir,
    ) -> Option<Guard> {
        let (left, op) = (condition.get("left"), condition.get("operator").text());
        if condition.kind() != "compare"
            || left.kind() != "countPermanents"
            || !matches!(op, ">=" | ">")
        {
            return None;
        }
        let need = integer_in(condition.get("right"))? + if op == ">" { 1.0 } else { 0.0 };
        let q = if theirs(left.get("player").kind()) {
            other(side)
        } else {
            side
        };
        let where_ = left.get("where");
        let mut found: Vec<Sym> = Vec::new();
        for place in self.sorted_places() {
            let (zone, owner, kind) = parts_of(place);
            if !BATTLEFIELD_ZONES.contains(&zone) || q != *owner || kind.is_empty() {
                continue;
            }
            let kind = Sym::from(kind);
            let info = self.net.kinds.get(&(q, kind));
            let card = info.map_or(kind, |info| card_of(info, kind));
            let Some(definition) = self.defined(q, card) else {
                continue;
            };
            if left.get("excludeSource").truthy() && card == name && q == side {
                continue;
            }
            if match info {
                Some(info) => self.kind_accepts(Some(definition), info, where_),
                None => where_.is_null() || self.matches(definition, where_),
            } {
                found.push(place);
            }
        }
        self.family("activationCondition:count");
        Some(match found.split_first() {
            Some((first, rest)) => {
                Guard::ge(*first, lin(need, plain(rest.iter().copied(), -1.0), 0.0))
            }
            None => self.never(side, name, index),
        })
    }

    /// An Aura's "enchanted creature's activated abilities can't be activated" (CR 602.5): each activation (mana
    /// abilities included) whose source is a creature kind the Aura may enchant waits while the Aura is on more creatures
    /// of the kind than the zone the ability is activated from holds besides one: `enchants:side:Aura:q:kind <= <source
    /// zone> - 1`. Run once every activation and `enchants:` place is built.
    pub fn attached_activation_prohibitions(&mut self) {
        if self.attached_prohibitions.is_empty() {
            return;
        }
        for t in self.net.transitions.all() {
            let (true, Some(q), Some(card)) = (t.is("activate") || t.is("mana"), t.side, t.card)
            else {
                continue;
            };
            if t.id.starts_with("equip:") {
                continue;
            }
            let kind = [t.told("grantedTo"), t.told("sourceKind")]
                .into_iter()
                .find(|v| v.truthy())
                .map_or(card, |v| v.py_str().into());
            let places: Vec<Sym> = self
                .attached_prohibitions
                .iter()
                .map(|(side, aura)| sym!("enchants:{side}:{aura}:{q}:{kind}"))
                .filter(|p| self.net.has(*p))
                .collect();
            if places.is_empty() {
                continue;
            }
            let own = BATTLEFIELD_ZONES.map(|zone| sym!("{zone}:{q}:{kind}"));
            let source = t
                .inputs
                .iter()
                .chain(&t.reads)
                .find(|(p, w)| own.contains(p) && w.constant().unwrap_or(0.0) > 0.0);
            let rhs = lin(
                -1.0,
                plain(source.map_or(own.to_vec(), |(p, _)| vec![*p]), 1.0),
                0.0,
            );
            self.at(t.id).guards.extend(
                places
                    .into_iter()
                    .map(|p| Guard::le(p, rhs).family(Family::Prohibition)),
            );
        }
    }

    /// A creature that creatures with less power can't block (`smaller_cant_block`): each block of it by a kind is guarded
    /// on that kind's power reaching the attacker's, as the blockers' end-of-turn bonus:
    /// `boostEot:blocker >= power(attacker) - (power(blocker) less it)`.
    pub fn power_block_restrictions(&mut self) {
        if self.smaller_cant_block.is_empty() {
            return;
        }
        for t in self.net.transitions.all() {
            if !t.is("block") || !t.id.starts_with("block:") {
                continue;
            }
            let (p, a) = (
                crate::build::tools::part(t.id, 1),
                crate::build::tools::part(t.id, 2),
            );
            let Some(info) = self.net.kinds.get(&(p, a)) else {
                continue;
            };
            if !info
                .card
                .is_some_and(|card| self.smaller_cant_block.contains(&(p, card)))
            {
                continue;
            }
            let q = crate::build::tools::who(t.side);
            let attacker = crate::kinds::attack_power(&self.net, p, a, info)
                .as_lin()
                .expect("a sum");
            let mut guards: Vec<Guard> = Vec::new();
            for (place, _) in &t.inputs {
                let (zone, owner, b) = parts_of(*place);
                let b = Sym::from(b);
                if zone != "bf" || q != *owner {
                    continue;
                }
                let Some(held) = self.net.kinds.get(&(q, b)) else {
                    continue;
                };
                let blocker = power_of(q, b, held).as_lin().expect("a sum");
                let own = sym!("boostEot:{q}:{b}");
                let terms = attacker
                    .terms
                    .iter()
                    .copied()
                    .chain(minus(&blocker.terms).filter(|t| t.place != own));
                guards.push(Guard::ge(
                    own,
                    lin(attacker.constant - blocker.constant, terms, -1e9),
                ));
            }
            self.at(t.id).guards.extend(guards);
        }
    }

    /// "Creatures with power greater than the number of cards in your hand can't attack", "creatures with flying can't
    /// block creatures you control", "this can't be blocked by creatures with power 2 or less" (`CombatRule`); None for
    /// another modifier, or one that asks what the net does not know of a kind.
    fn combat_rule(
        &mut self,
        side: Sym,
        name: Sym,
        modifier: &Ir,
        here: Sym,
    ) -> Option<CombatRule> {
        let objects = modifier.get("objects");
        let (attackers, blockers) = match modifier.kind() {
            "blockRestriction" => (
                self.chosen(modifier.get("attackers"), side)?,
                Some(self.chosen(modifier.get("blockers"), side)?),
            ),
            "grantKeyword" if objects.kind() == "permanents" => {
                match modifier.get("keyword").text() {
                    "cantAttack" => (self.chosen(objects, side)?, None),
                    "cantBlock" => {
                        let any = Chosen {
                            itself: false,
                            sides: vec![side, other(side)],
                            where_: Ir::Null,
                            power: None,
                        };
                        (any, Some(self.chosen(objects, side)?))
                    }
                    _ => return None,
                }
            }
            _ => return None,
        };
        if attackers.power.is_some() && blockers.as_ref().is_some_and(|b| b.power.is_some()) {
            return None;
        }
        Some(CombatRule {
            here,
            side,
            name,
            attackers,
            blockers,
        })
    }
    fn chosen(&mut self, selector: &Ir, side: Sym) -> Option<Chosen> {
        if selector.kind() == "self" {
            return Some(Chosen {
                itself: true,
                sides: vec![side],
                where_: Ir::Null,
                power: None,
            });
        }
        if selector.kind() != "permanents" || selector.get("excludeSource").truthy() {
            return None;
        }
        let (where_, power) = match power_compared(selector.get("where")) {
            Some((rest, operator, amount)) => {
                let amount = self.counted(&amount, side)?;
                (rest, Some((operator, amount)))
            }
            None => (selector.get("where").clone(), None),
        };
        known_of_a_kind(&where_).then(|| Chosen {
            itself: false,
            sides: Self::sides_of(side, selector.get("controller").kind()),
            where_,
            power,
        })
    }
    /// None when the rule does not name the creatures of this kind; else what is at least 1 when their power leaves them
    /// out of it (no such amount: it always names them).
    fn named_by(
        &self,
        rule: &CombatRule,
        chosen: &Chosen,
        q: Sym,
        kind: Sym,
    ) -> Option<Option<Expr>> {
        let info = self.net.kinds.get(&(q, kind))?;
        if !chosen.sides.contains(&q) {
            return None;
        }
        if chosen.itself {
            return (card_of(info, kind) == rule.name && q == rule.side && !info.blank)
                .then_some(None);
        }
        if !self.block_partner(q, kind, &chosen.where_) {
            return None;
        }
        let Some((operator, amount)) = &chosen.power else {
            return Some(None);
        };
        let power = power_of(q, kind, info);
        let (more, less) = if operator.starts_with('>') {
            (*amount, power)
        } else {
            (power, *amount)
        };
        let (more, less) = (more.as_lin().expect("a sum"), less.as_lin().expect("a sum"));
        let strict = if operator.ends_with('=') { 0.0 } else { 1.0 };
        let terms = more.terms.iter().copied().chain(minus(&less.terms));
        Some(Some(lin(
            more.constant - less.constant + strict,
            terms,
            0.0,
        )))
    }
    /// The guard of a move a rule forbids while this player attacks: none of its sources, or a power that leaves the
    /// creature out (`left_out >= 1`). That sum is written around the hand it counts, else around a place on both sides:
    /// with the source on the left, the sum was taken for a count of permanents where the states of a creature given
    /// protection are written, and the bonuses of all of them were its own.
    fn forbidden(here: Sym, left_out: Option<Expr>, attacker: Sym) -> Guard {
        let Some(sum) = left_out.as_ref().and_then(|left_out| left_out.as_lin()) else {
            return Guard::le(here, constant(0.0)).family(Family::Prohibition);
        };
        let hand = |t: &Term| t.coef == 1.0 && t.place.starts_with("hand:");
        let lead = sum.terms.iter().find(|t| hand(t)).map(|t| t.place);
        let (lead, same) = match lead {
            Some(hand) => (hand, None),
            None => {
                let any = sym!("attacks:{attacker}");
                let same = Term {
                    coef: 1.0,
                    place: any,
                    harmful: false,
                };
                (any, Some(same))
            }
        };
        let others = minus(&sum.terms)
            .filter(|t| same.is_some() || t.place != lead)
            .chain(same);
        let there = lin(-BIG_GUARD, [(2.0 * BIG_GUARD, here, false)], -BIG_GUARD);
        let within = lin(1.0 - sum.constant, others, -BIG_GUARD);
        Guard::ge(lead, least(there, within)).family(Family::Prohibition)
    }
    /// The attacks and the blocks these rules forbid (`combat_rule`). Run once the control net has them.
    pub fn combat_restrictions(&mut self) {
        let rules = std::mem::take(&mut self.combat_rules);
        for t in if rules.is_empty() {
            vec![]
        } else {
            self.net.transitions.all()
        } {
            let mut guards: Vec<Guard> = vec![];
            if let (true, Some(side)) = (t.is("attack"), t.side) {
                let kind: Sym = parts_of(t.id).2.into();
                for rule in rules.iter().filter(|rule| rule.blockers.is_none()) {
                    if let Some(out) = self.named_by(rule, &rule.attackers, side, kind) {
                        guards.push(Self::forbidden(rule.here, out, side));
                    }
                }
            } else if t.is("block") {
                let creatures = |zones: &[&str]| -> Vec<(Sym, Sym)> {
                    t.inputs
                        .iter()
                        .chain(&t.reads)
                        .map(|(p, _)| parts_of(*p))
                        .filter(|(zone, _, _)| zones.contains(zone))
                        .map(|(_, q, kind)| (q.into(), kind.into()))
                        .collect()
                };
                let attacker = creatures(&["atk", "blockedKind"]).into_iter().next();
                let Some((p, a)) = attacker else {
                    continue;
                };
                for rule in &rules {
                    let Some(blockers) = &rule.blockers else {
                        continue;
                    };
                    let Some(out) = self.named_by(rule, &rule.attackers, p, a) else {
                        continue;
                    };
                    for (q, b) in creatures(&["bf"]) {
                        if let Some(less) = self.named_by(rule, blockers, q, b) {
                            guards.push(Self::forbidden(rule.here, out.or(less), p));
                        }
                    }
                }
            }
            if !guards.is_empty() {
                self.at(t.id).guards.extend(guards);
            }
        }
        self.combat_rules = rules;
    }

    /// What keeps a creature from attacking, or makes it cost (CR 508.1c, 508.1h): a "can't attack" static blocks each
    /// attack whose creature its filter accepts while its source stays (`prohibit:attack:` > 0); an attack tax is a
    /// generic cost on each attack, per copy of its source on the battlefield. Run once the control net has the attacks.
    pub fn attack_restrictions(&mut self) {
        for t in self.net.transitions.all() {
            let (true, Some(side)) = (t.is("attack"), t.side) else {
                continue;
            };
            let kind: Sym = parts_of(t.id).2.into();
            let Some(info) = self.net.kinds.get(&(side, kind)) else {
                continue;
            };
            let names = [
                info.base.filter(|b| !b.is_empty()).unwrap_or(kind),
                card_of(info, kind),
            ];
            let definition = [side, other(side)]
                .into_iter()
                .flat_map(|q| names.map(|name| (q, name)))
                .find_map(|(q, name)| self.defined(q, name));
            let waits: Vec<Guard> = self
                .prohibited
                .get(&sym!("attack:{side}"))
                .into_iter()
                .flatten()
                .filter(|place| {
                    let where_ = self.attack_filters.get(*place).unwrap_or(&Ir::Null);
                    !where_.truthy() || self.kind_accepts(definition, info, where_)
                })
                .map(|place| Guard::le(*place, constant(0.0)).family(Family::Prohibition))
                .collect();
            let terms: Vec<(f64, Sym, bool)> = self
                .attack_taxes
                .get(&side)
                .into_iter()
                .flatten()
                .map(|(k, source)| (*k, *source, false))
                .collect();
            let listed = self.at(t.id);
            listed.guards.extend(waits);
            if !terms.is_empty() {
                listed.generic = Some((side, lin(0.0, terms, 0.0)));
            }
        }
    }

    /// "If <player> would gain life, they gain that much plus N instead" (a `replaceLifeGain` whose quantity adds an
    /// integer to the event's): recorded for `life_gain_bonuses`.
    pub fn life_gain_plus(&mut self, side: Sym, name: Sym, modifier: &Ir) -> bool {
        let quantity = modifier.get("quantity");
        let Some(more) = integer_in(quantity.get("right")) else {
            return false;
        };
        if quantity.kind() != "add" || quantity.get("left").kind() != "eventQuantity" {
            return false;
        }
        let who = modifier.get("event").get("player").get("kind");
        if who.truthy() && !mine(who.text()) && !theirs(who.text()) {
            return false;
        }
        self.life_gain_plus.extend(
            Self::sides_of(side, who.text())
                .into_iter()
                .map(|q| (q, side, name, more)),
        );
        true
    }

    /// Each life gain of a player grows by N per copy of a "that much plus N" card on the battlefield (CR 614.1a): a move
    /// that gains life (a constant or a count that may be 0, only when it is not) gains that much more. Run before
    /// `player_signals`, which reads the gain.
    pub fn life_gain_bonuses(&mut self) {
        for (q, side, name, plus) in self.life_gain_plus.clone() {
            let copies = lin(
                0.0,
                plain(
                    ["bf", "tapped"].map(|zone| sym!("{zone}:{side}:{name}")),
                    plus,
                ),
                0.0,
            );
            let place = sym!("lifeGained:{q}");
            for id in self.net.transitions.ids() {
                let gained = self.net.transitions.listed(id).and_then(|t| {
                    t.outputs
                        .iter()
                        .find(|(p, w)| *p == place && w.constant() != Some(0.0))
                        .map(|(_, w)| *w)
                });
                let Some(w) = gained else { continue };
                if w.constant().is_some() {
                    self.at(id).outputs.push((place, copies));
                } else if let Some(sum) = w.as_lin() {
                    // the bonus only when the gain is not 0
                    let some = lin(
                        sum.constant * 1e6,
                        sum.terms.iter().map(|t| Term {
                            coef: t.coef * 1e6,
                            ..*t
                        }),
                        0.0,
                    );
                    self.at(id).outputs.push((place, least(copies, some)));
                }
            }
        }
    }

    /// A permanent whose static gives other creatures a lasting +X/+Y (`presence` on their kinds' `boost` and `tough`)
    /// takes it back as it leaves the battlefield (CR 611.3a); the +X/+Y its other copies got from it, only when one of
    /// them stays (read before it leaves). A counter replacement's "plus N" (`ctrPlus`) and a token multiplier
    /// (`tokenTimes`) go with their source the same way.
    pub fn anthems_leave(&mut self) {
        let others: Map<(Sym, Sym), (f64, f64, Vec<Sym>)> = self
            .anthem_others
            .iter()
            .map(|(side, card, power, toughness, zones)| {
                ((*side, *card), (*power, *toughness, zones.clone()))
            })
            .collect();
        let given = |place: Sym| {
            place.starts_with("ctrPlus:")
                || place.starts_with(TOKEN_TIMES)
                || place.starts_with(LEAVING_TOO)
                || STATIC_FLAGS
                    .iter()
                    .chain(&LEAVING)
                    .any(|prefix| place.starts_with(prefix))
        };
        for t in self.net.transitions.all() {
            for (side, kind, _) in self.leaving(&t) {
                let card = self
                    .net
                    .kinds
                    .get(&(side, kind))
                    .map_or(kind, |info| card_of(info, kind));
                let own = others.get(&(side, card));
                let bonus = [sym!("boost:{side}:{card}"), sym!("tough:{side}:{card}")];
                let presence = self
                    .net
                    .cards
                    .get(&sym!("{side}:{card}"))
                    .map_or(vec![], |held| held.presence.clone());
                let listed = self.at(t.id);
                for (place, weight) in presence {
                    let amount = weight.constant().filter(|amount| *amount != 0.0);
                    if given(place) && amount.is_some() {
                        listed
                            .inputs
                            .push((place, least(weight, tokens(place, 1.0))));
                        continue;
                    }
                    if !matches!(parts_of(place).0, "boost" | "tough" | "anthem")
                        || own.is_some() && bonus.contains(&place)
                    {
                        continue;
                    }
                    if let Some(amount) = amount {
                        listed.outputs.push((place, carried_const(-amount)));
                    }
                }
                let Some((power, toughness, zones)) = own else {
                    continue;
                };
                for (place, amount) in bonus.into_iter().zip([*power, *toughness]) {
                    if amount > 0.0 {
                        // -X when a copy stays: max(-X, X - X * copies there before it leaves)
                        listed.outputs.push((
                            place,
                            lin(amount, plain(zones.iter().copied(), -amount), -amount),
                        ));
                    }
                }
            }
        }
    }

    /// A static's prohibition holds while its source is on the battlefield (CR 611.3a): a trigger suppression and
    /// "players can't gain life" (`prohibit:trigger:`, `prohibit:gainLife:`) lose the source's token on every move that
    /// takes it off the battlefield (`leaving`), whatever took it away.
    pub fn suppressions_leave(&mut self) {
        let mut sources: Map<(Sym, Sym), Vec<Sym>> = Map::default();
        for (scope, places) in &self.prohibited {
            if !matches!(parts_of(*scope).0, "trigger" | "gainLife") {
                continue;
            }
            for place in places {
                let card = place.as_str().splitn(4, ':').nth(3).unwrap_or_default();
                for side in &self.net.players {
                    let held = self.net.cards.get(&sym!("{side}:{card}"));
                    if held.is_some_and(|held| held.presence.iter().any(|(p, _)| p == place)) {
                        sources
                            .entry((*side, card.into()))
                            .or_default()
                            .push(*place);
                    }
                }
            }
        }
        if sources.is_empty() {
            return;
        }
        for t in self.net.transitions.all() {
            for (side, kind, _) in self.leaving(&t) {
                let card = self
                    .net
                    .kinds
                    .get(&(side, kind))
                    .map_or(kind, |info| card_of(info, kind));
                for place in sources.get(&(side, card)).into_iter().flatten() {
                    let listed = self.at(t.id);
                    if !listed.outputs.iter().any(|(p, _)| p == place) {
                        listed
                            .outputs
                            .push((*place, lin(0.0, [(-1.0, *place, false)], -1.0)));
                    }
                }
            }
        }
    }

    /// "Players can't gain life" (CR 119.7): while it is there, no move gains its player life (lifelink, gain effects) nor
    /// signals that they did.
    pub fn life_gain_prohibited(&mut self) {
        for side in self.net.players.clone() {
            let places = self
                .prohibited
                .get(&sym!("gainLife:{side}"))
                .cloned()
                .unwrap_or_default();
            if places.is_empty() {
                continue;
            }
            let gate = lin(BIG_GUARD, plain(places, -BIG_GUARD), 0.0); // 0 once one is there
            let gained = sym!("lifeGained:{side}");
            let signalled: Set<Sym> = self
                .listeners
                .get(&gained)
                .into_iter()
                .flatten()
                .map(|(place, _, _)| *place)
                .collect();
            for t in self.net.transitions.all() {
                if !t.outputs.iter().any(|(p, _)| *p == gained) {
                    continue;
                }
                let told = |p: Sym| {
                    p == gained
                        || signalled
                            .contains(&Sym::from(p.as_str().split('@').next().unwrap_or_default()))
                };
                self.at(t.id).outputs = t
                    .outputs
                    .iter()
                    .map(|(p, w)| (*p, if told(*p) { least(*w, gate) } else { *w }))
                    .collect();
            }
        }
    }
}
