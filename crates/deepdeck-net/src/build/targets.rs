//! Port of `petri_build_targets.py`: the expansion of a move by the card it picks and by the creature kind it
//! targets, keyword grants and pumps until end of turn, and a creature's pump on itself.

use super::abilities::optional;
use super::combat_moves::defender_of;
use super::core::Builder;
use super::effects::delayed_leave;
use super::locks::PUT_TAPPED;
use super::stack::own_place;
use super::tools::{
    as_numbered, effect_at, holds, less, node, one, part, parts, path_of, rule_at, tag, terms_of,
    text_of, text_or, tok, type_line, variant, who,
};
use crate::cards::cast_profile::walk;
use crate::cards::face_down::{FACE_DOWN, gone_to};
use crate::cards::graph::other;
use crate::cards::readers::{
    self, Swap, X_DECISION, castable_from_exile, counted_value, counters_put_before, effect_paths,
    flicker, is_type, mana_value, mentions_x, node_at, number, off_battlefield, permanent_types,
    shrink, target_controllers, target_decision, target_pump, walk_effects,
};
use crate::kinds::{
    PROTECTION, RESTRICTIONS, SELF_PUMP_COPIES, UNKNOWN_KINDS, derive_kind, has_keyword,
    in_play_places, owner_of, power_of, present, protected_colors, pumped_kind, register_kind,
    toughness_left, toughness_of,
};
use crate::net::{BIG_GUARD, arc_difference, renamed_arcs, summed};
use crate::zones::{BATTLEFIELD_ZONES, IDLE_ZONES, engine_step, zone_of};
use crate::{
    Arcs, Expr, Guard, Ir, Kind, Map, Op, Set, Sym, Transition, constant, expr::carried,
    expr::carried_const, ir, least, lin, sym,
};
use std::sync::Arc;

/// What a move picks: the edge, where from (or "target", "grant", "discard"), what it goes to.
pub type Picks = [(Ir, Sym, Sym)];
/// `TARGET_POWER`: the amount of a life gain equal to the target's power, until `expand_targets` knows it.
const TARGET_POWER: &str = "bound:target:power";
/// The most cards a spell that moves X chosen cards is read moving, and the most casts read for it (`_x_picks`).
const MAX_X_PICKS: usize = 6;
const MAX_X_VARIANTS: usize = 128;
const OPTIONAL_EFFECTS: [&str; 2] = ["optionalPayCostPerformEffects", "optionalAction"];
const OWN_REMOVALS: [&str; 4] = [
    "destroyPermanent",
    "exilePermanent",
    "returnToOwnersHand",
    "modifyPowerToughness",
];
/// The effects an "up to N targets" move may take two creatures with (`_target_pairs`).
const PAIRED_EFFECTS: [&str; 4] = [
    "destroyPermanent",
    "exilePermanent",
    "returnToOwnersHand",
    "tapPermanent",
];
/// The places a creature a move names may be in: out of combat, attacking unblocked, blocking.
const AIMED_ZONES: [&str; 5] = ["bf", "tapped", "new", "atk", "blocking"];

/// One creature an "up to N targets" move may take: the kind, the suffix, what it takes, what it gives, the
/// card it returns.
type Single = (Sym, String, Arcs, Arcs, Option<Sym>);

/// `_conditional_at`: is the effect at `path` done only on a condition or a choice?
pub fn conditional_at(definition: &Ir, path: Sym) -> bool {
    let ends = path.match_indices('.').map(|(i, _)| i).chain([path.len()]);
    ends.into_iter().any(|end| {
        let node = node(definition, &path[..end]);
        // (each cast does one branch of a kicked condition, always: `_kicker_branch`)
        node.is_map()
            && node.get("condition").kind() != "wasKicked"
            && (node.get("condition").truthy()
                || matches!(
                    node.kind(),
                    "conditional" | "conditionalEffect" | "optionalEffects"
                )
                || OPTIONAL_EFFECTS.contains(&node.kind()))
    })
}

fn combat_state(kind: &str) -> Option<Sym> {
    match kind {
        "isAttacking" => Some("atk".into()),
        "isBlocking" => Some("blocking".into()),
        _ => None,
    }
}

/// `_combat_zones`: the places a target must be in when its filter asks for an attacking or blocking creature.
pub fn combat_zones(where_: &Ir) -> Option<Set<Sym>> {
    if let Some(zone) = combat_state(where_.kind()) {
        return Some(Set::from_iter([zone]));
    }
    let operands: Vec<&Ir> = where_
        .get("operands")
        .items()
        .iter()
        .filter(|o| o.is_map())
        .collect();
    let mut found = operands.iter().map(|o| combat_zones(o));
    match where_.kind() {
        "or" if !operands.is_empty() => {
            let parts: Option<Vec<Set<Sym>>> = found.collect();
            parts.map(|parts| parts.into_iter().flatten().collect())
        }
        "and" => found
            .flatten()
            .reduce(|a, b| a.into_iter().filter(|z| b.contains(z)).collect()),
        _ => None,
    }
}

/// `_without_combat`: a filter with its combat state atoms read as true.
pub fn without_combat(where_: &Ir) -> Ir {
    if combat_state(where_.kind()).is_some() {
        return ir!({"kind": "any"});
    }
    if matches!(where_.kind(), "and" | "or") {
        return where_.with(
            "operands",
            Ir::list(where_.get("operands").items().iter().map(without_combat)),
        );
    }
    where_.clone()
}

/// What a creature becomes with "loses all abilities": colours, power, toughness (None: its own).
pub type Becomes = (Option<Sym>, Option<f64>, Option<f64>);

/// `_becomes`: read on the effects beside the `installLoseAllAbilities` at `path`, on the same target.
pub fn becomes(definition: &Ir, path: Sym) -> Option<Becomes> {
    let effect = node(definition, &path);
    let siblings = path
        .rsplit_once('[')
        .map_or(Ir::Null, |(head, _)| node(definition, head));
    let until = |e: &Ir| e.get("duration").kind() == "untilEndOfCurrentTurn";
    if !effect.is_map() || !matches!(siblings, Ir::List(_)) || !until(&effect) {
        return None;
    }
    let mut out: Becomes = (None, None, None);
    for beside in siblings.items() {
        if !beside.is_map()
            || beside.ident() == effect.ident()
            || beside.get("object") != effect.get("object")
        {
            continue;
        }
        if !until(beside) {
            return None;
        }
        match beside.kind() {
            "setColors" if matches!(beside.get("colors"), Ir::List(_)) => {
                let given: Vec<String> = beside
                    .get("colors")
                    .items()
                    .iter()
                    .map(Ir::py_str)
                    .collect();
                let letters: String = crate::zones::WUBRG
                    .chars()
                    .filter(|c| given.contains(&c.to_string()))
                    .collect();
                out.0 = Some(letters.into());
            }
            "setBasePowerToughness" => {
                let values = [beside.get("power"), beside.get("toughness")];
                if values.iter().any(|v| v.kind() != "integer") {
                    return None;
                }
                (out.1, out.2) = (
                    Some(number(values[0].get("value"))),
                    Some(number(values[1].get("value"))),
                );
            }
            "modifySubtypeSet" | "setCardTypes" | "addCardType" => {}
            _ => return None, // another change on the same creature: not read with this one
        }
    }
    Some(out)
}

/// `_target_id`: the id of the chosen target the effect at `path` is done to.
pub fn target_id(definition: &Ir, path: Sym) -> Option<Sym> {
    let node = node(definition, &path);
    ["permanent", "object", "recipient"]
        .iter()
        .map(|key| node.get(key))
        .find(|o| o.kind() == "chosenTarget")
        .map(|o| text_of(o.get("id")))
}

/// `_tested_target`: the filters the chosen `target` must meet for the effect at `path` to be done.
pub fn tested_target(definition: &Ir, path: Sym, target: &Ir) -> Vec<Ir> {
    let mut out = vec![];
    for (end, _) in path.match_indices('.') {
        let node = node(definition, &path[..end]);
        let condition = node.get("condition");
        let aimed = condition.get("object");
        if condition.kind() != "objectMatchesFilter"
            || aimed.kind() != "chosenTarget"
            || (!target.is_null() && text_of(aimed.get("id")) != text_of(target))
            || !condition.get("where").truthy()
            || condition
                .get("where")
                .repr()
                .contains("colorsOfManaSpentToCastSource")
        {
            continue;
        }
        let branch = path[end + 1..].split(['.', '[']).next().unwrap_or_default();
        if branch == "then" {
            out.push(condition.get("where").clone());
        } else if branch == "else" {
            out.push(ir!({"kind": "not", "operand": condition.get("where")}));
        }
    }
    out
}

/// What a creature's keyword or pump is read from in another zone or kind.
fn eot_places(q: Sym, from: Sym, to: Sym) -> Map<Sym, Sym> {
    ["boostEot", "toughEot"]
        .iter()
        .map(|zone| (sym!("{zone}:{q}:{from}"), sym!("{zone}:{q}:{to}")))
        .collect()
}
/// The source's places as one kind, read as another.
fn here_places(q: Sym, from: Sym, to: Sym) -> Map<Sym, Sym> {
    BATTLEFIELD_ZONES
        .iter()
        .chain(&["boostEot", "toughEot"])
        .map(|zone| (sym!("{zone}:{q}:{from}"), sym!("{zone}:{q}:{to}")))
        .collect()
}
/// The first arc on `place` of this constant weight.
fn wide_arc(arcs: &Arcs, place: Sym, amount: f64) -> Option<(Sym, Expr)> {
    arcs.iter()
        .find(|(p, w)| *p == place && w.constant() == Some(amount))
        .copied()
}
/// An edge's or a grant's pump: `(power, toughness)`.
fn pump_of(effect: &Ir) -> Option<(f64, f64)> {
    let held = effect.get("pump").items();
    (held.len() == 2).then(|| (number(&held[0]), number(&held[1])))
}
/// Past the protections written out one kind each (`Builder::written`; never without that limit).
fn too_protected(written: Option<usize>, info: &Kind, keyword: Sym) -> bool {
    written.is_some_and(|most| {
        keyword.starts_with(PROTECTION)
            && protected_colors(info.keywords.iter().chain([keyword])).len() > most
    })
}
/// `combinations_with_replacement(range(n), x)`, in its order.
fn multisets(n: usize, x: usize, mut each: impl FnMut(&[usize]) -> bool) {
    if n == 0 {
        return;
    }
    let mut held = vec![0; x];
    loop {
        if !each(&held) {
            return;
        }
        let Some(at) = held.iter().rposition(|i| *i != n - 1) else {
            return;
        };
        let next = held[at] + 1;
        held[at..].fill(next);
    }
}

/// A filter with the number chosen for X in place of the choice ("mana value X or less").
fn with_x(where_: &Ir, x: &Ir) -> Ir {
    match where_ {
        Ir::Map(_)
            if where_.kind() == "decisionResult"
                && where_.get("decisionId").text() == X_DECISION =>
        {
            ir!({"kind": "integer", "value": x})
        }
        Ir::Map(_) => Ir::map(where_.entries().iter().map(|(k, v)| (*k, with_x(v, x)))),
        Ir::List(_) => Ir::list(where_.items().iter().map(|v| with_x(v, x))),
        _ => where_.clone(),
    }
}

/// `condition` asks for a mode, and it is one of those `t` chose.
fn mode_chosen(t: &Transition, condition: &Ir) -> bool {
    let modes = t.told("mode");
    condition.kind() == "selectionContains"
        && !modes.is_null()
        && modes
            .text()
            .split('+')
            .any(|m| m.split('*').next() == Some(condition.get("value").text()))
}

impl Builder {
    /// `expand_picks`: one transition per card of the side's list that matches the filter; then `expand_targets`.
    pub fn expand_picks(&mut self, base: &Transition, picks: &Picks) -> Vec<Transition> {
        let of = |what: &str| -> Vec<(Ir, Sym, Sym)> {
            picks.iter().filter(|p| p.1 == *what).cloned().collect()
        };
        let (targets, grants) = (of("target"), of("grant"));
        let plain: Vec<_> = picks
            .iter()
            .filter(|p| !matches!(p.1.as_str(), "target" | "grant" | "ownLand" | "discard"))
            .cloned()
            .collect();
        let mut out = self.expand_alternatives(base, &plain);
        if picks.iter().any(|p| p.1 == "ownLand") {
            out = out.iter().flat_map(|t| self.own_land_returns(t)).collect();
        }
        let mut owners: Vec<Sym> = of("discard").iter().map(|p| p.2).collect();
        owners.sort();
        owners.dedup();
        for owner in owners {
            out = out
                .iter()
                .flat_map(|t| self.named_discards(t, owner))
                .collect();
        }
        // a pump that comes with a keyword lands on my creature through the grant (`expand_grant`), from the
        // untargeted base: the target variants leave both to it
        let grants = &grants[..grants.len().min(2)];
        self.grant_pump = grants
            .iter()
            .any(|(effect, _, _)| effect.get("pump").truthy());
        self.bare_pumps = Set::default();
        if !targets.is_empty() && base.told("fused").truthy() {
            // a fused split spell: each half's target chosen as its own (CR 702.102c); each later half's is a
            // choice of its own right after (`_fused_half`)
            let mut halves: Map<Sym, Ir> = Map::default();
            for (edge, _, _) in &targets {
                let path = path_of(edge);
                let head = rule_at(&path).map_or("", |(_, length)| &path.as_str()[..length]);
                halves.entry(head.into()).or_insert_with(|| edge.clone());
            }
            let halves: Vec<Ir> = halves.into_values().collect();
            out = out
                .iter()
                .flat_map(|t| self.expand_targets(t, &halves[0]))
                .collect();
            for (index, edge) in halves.iter().enumerate().skip(1) {
                out = self.fused_half(base, &out, edge, index as i64);
            }
        } else if !targets.is_empty() {
            let edges = self.modal_target_edges(
                base,
                &targets.iter().map(|p| p.0.clone()).collect::<Vec<_>>(),
            );
            // each mode's variants; the base once. A creature two modes may target gets a variant per mode: the
            // later mode's carries its name
            let mut by_id: Map<Sym, Transition> = Map::default();
            for (e, edge) in edges.iter().enumerate() {
                let mode = self.edge_mode(base, edge);
                for t in &out {
                    for mut made in self.expand_targets(t, edge) {
                        if by_id.get(&made.id).is_some_and(|known| {
                            made.outputs.iter().any(|arc| !known.outputs.contains(arc))
                        }) {
                            let was = made.id;
                            made.id = mode
                                .map_or_else(|| sym!("{was}#e{e}"), |mode| sym!("{was}#{mode}"));
                            self.same_base(made.id, was);
                        }
                        by_id.entry(made.id).or_insert(made);
                    }
                }
            }
            out = by_id.into_values().collect();
            if edges.len() == 1 {
                let more = self.instead_targets(base, &targets, &out);
                out.extend(more);
            }
        }
        for (n, (effect, _, keyword)) in grants.iter().enumerate() {
            if effect.get("choices").truthy() {
                // one keyword chosen as it resolves (a colour): a variant per choice, the moves every choice shares
                // (the base kept) once. On its own source, again on each kind the choices made, until no new kind
                let mut chosen: Map<Sym, Transition> = Map::default();
                loop {
                    let known = self.net.kinds.len();
                    for t in &out {
                        for choice in effect.get("choices").items() {
                            for made in self.expand_grant(t, effect, text_of(choice)) {
                                chosen.entry(made.id).or_insert(made);
                            }
                        }
                    }
                    if self.net.kinds.len() == known || effect.get("object").kind() != "self" {
                        break;
                    }
                }
                out = chosen.into_values().collect();
                continue;
            }
            // the keywords this same target gains before this one: one creature gets them all
            let object = effect.get("object");
            let before: Vec<Sym> = grants[..n]
                .iter()
                .filter(|(e, _, _)| object.kind() == "chosenTarget" && e.get("object") == object)
                .map(|(_, _, keyword)| *keyword)
                .collect();
            let mut all: Vec<Transition> = Vec::new();
            for t in &out {
                if let Some(at) = self.granted_at(t).filter(|_| !before.is_empty()) {
                    all.push(self.grant_beside(t, at, *keyword));
                    continue;
                }
                // (else it had the first ones already, or none is the target)
                let made = self.expand_grant(t, effect, *keyword);
                all.extend(made.into_iter().filter(|made| {
                    let to = (
                        made.side.unwrap_or(Sym::new("")),
                        text_of(made.told("kind")),
                    );
                    made.id == t.id
                        || self.net.kinds.get(&to).is_none_or(|info| {
                            before.iter().all(|k| has_keyword(&info.keywords, k))
                        })
                }));
            }
            out = all;
        }
        let bare = std::mem::take(&mut self.bare_pumps);
        self.grant_pump = false;
        if out.iter().any(|t| !bare.contains(&t.id)) {
            out.retain(|t| !bare.contains(&t.id));
        }
        out
    }

    /// `_exile_link`: an exile linked to its source, a `held:` token for the card.
    pub fn exile_link(
        &mut self,
        base: &Transition,
        edge: &Ir,
        effect: Sym,
        q: Sym,
        card: Sym,
    ) -> Arcs {
        if effect != "exilePermanent" {
            return vec![];
        }
        let node = node(&self.card_of_move(base), &path_of(edge));
        let until = node.get("until").kind() == "sourceLeavesBattlefield";
        if !node.is_map() || (!node.get("linkToSource").truthy() && !until) {
            return vec![];
        }
        if self.returns_hidden(card) {
            return vec![];
        }
        let side = who(base.side);
        let place = self.rule_place(sym!("held:{side}:{}:{q}:{card}", who(base.card)), side);
        if until {
            self.until_links.insert(place);
        }
        vec![(place, one())]
    }

    /// `_named_discards`: a discard of one card, one variant per card of the owner's list; the unnamed move stays
    /// for an empty hand, or one holding a card the net does not name.
    pub fn named_discards(&mut self, base: &Transition, owner: Sym) -> Vec<Transition> {
        let names: Vec<Sym> = self
            .sorted_definitions(owner)
            .into_iter()
            .map(|(name, _)| name)
            .filter(|name| self.returned(owner, *name).is_none())
            .collect();
        if names.is_empty() {
            return vec![base.clone()];
        }
        let named = lin(
            1.0,
            names
                .iter()
                .map(|card| (1.0, sym!("hand:{owner}:{card}"), false)),
            0.0,
        );
        // every variant is marked (`discardNamed`): `own_discards_named` leaves them as they are
        let mut marked = base.clone();
        marked.tell("discardNamed", owner);
        let mut unnamed = marked.clone();
        unnamed.guards.push(Guard::ge(sym!("hand:{owner}"), named));
        let mut none = marked.clone();
        none.id = sym!("{}~discard:none", base.id);
        none.guards
            .push(Guard::le(sym!("hand:{owner}"), constant(0.0)));
        let mut out = vec![unnamed, none];
        for card in names {
            let mut t = marked.clone();
            t.id = sym!("{}~discard:{card}", base.id);
            t.inputs.push((sym!("hand:{owner}:{card}"), one()));
            t.outputs.push((sym!("gy:{owner}:{card}"), one()));
            t.tell("discards", card);
            out.push(t);
        }
        out
    }

    /// `_own_land_returns`: a land its controller returns to hand, one variant per land card, ready or tapped.
    pub fn own_land_returns(&mut self, base: &Transition) -> Vec<Transition> {
        let (side, card) = (who(base.side), who(base.card));
        let mut out = vec![];
        for (name, definition) in self.sorted_definitions(side) {
            if !is_type(&definition, "Land".into()) {
                continue;
            }
            let back = [
                (sym!("hand:{side}:{name}"), one()),
                (sym!("hand:{side}"), one()),
            ];
            let mut returns = base.clone();
            returns.tell("returns", name);
            if name == card {
                // itself, as it enters: its entering arcs give way to the hand
                let entering = base.outputs.iter().map(|(p, _)| *p).find(|p| {
                    let (zone, _, held) = parts(*p);
                    p.matches(':').count() >= 2
                        && name == *held
                        && BATTLEFIELD_ZONES.contains(&zone)
                });
                if let Some(entering) = entering {
                    let gone = [entering, sym!("lands:{side}"), sym!("perms:{side}")];
                    let mut t = returns.clone();
                    t.id = sym!("{}^itself", base.id);
                    t.outputs.retain(|(p, _)| !gone.contains(p));
                    t.outputs.extend(back);
                    out.push(t);
                }
            }
            for zone in ["bf", "tapped"] {
                let mut t = returns.clone();
                t.id = sym!("{}^{name}{}", base.id, tag(zone));
                t.inputs.extend([
                    (sym!("{zone}:{side}:{name}"), one()),
                    (sym!("lands:{side}"), one()),
                    (sym!("perms:{side}"), one()),
                ]);
                t.outputs.extend(back);
                out.push(t);
            }
        }
        if out.is_empty() {
            vec![base.clone()]
        } else {
            out
        }
    }

    /// `_either_damage`: "deals 2 damage to target creature; 6 instead if ...": the amount as it resolves.
    pub fn either_damage(&mut self, side: Sym, name: Sym, path: Sym) -> Option<Expr> {
        let above = match path.rsplit_once('.') {
            Some((head, tail))
                if (tail.starts_with("then[") || tail.starts_with("else["))
                    && tail.ends_with(']') =>
            {
                head
            }
            _ => path.as_str(),
        };
        let above = node(&self.card_def(side, name), above);
        if !matches!(above.kind(), "conditional" | "conditionalEffect") {
            return None;
        }
        let ([one], [two]) = (above.get("then").items(), above.get("else").items()) else {
            return None;
        };
        if one.kind() != "dealDamage"
            || one.with("amount", Ir::Null) != two.with("amount", Ir::Null)
            || [one, two]
                .iter()
                .any(|e| e.get("amount").kind() != "integer")
        {
            return None;
        }
        let enough = self.types_from(side, above.get("condition"))?;
        let [then, otherwise] = [one, two].map(|e| number(e.get("amount").get("value")));
        Some(lin(otherwise, [(then - otherwise, enough, false)], 0.0))
    }

    /// `_instead_targets`: the targets only a later ability of the spell reaches, each under its condition.
    pub fn instead_targets(
        &mut self,
        base: &Transition,
        targets: &Picks,
        made: &[Transition],
    ) -> Vec<Transition> {
        let source = self.card_of_move(base);
        let (side, card) = (who(base.side), who(base.card));
        let first = &targets[0].0;
        let mut out = vec![];
        let mut seen: Set<Sym> = made.iter().map(|t| t.id).collect();
        for (edge, _, _) in &targets[1..] {
            let path = path_of(edge);
            let Some((rule, _, head)) = effect_at(&path) else {
                continue;
            };
            let effect = node(&source, head);
            if edge.get("effect") != first.get("effect")
                || !matches!(effect.kind(), "conditional" | "conditionalEffect")
                || effect.get("condition").kind() == "selectionContains"
                || target_id(&source, path) != target_id(&source, path_of(first))
            {
                continue;
            }
            if self.either_damage(side, card, path).is_some() {
                continue; // one amount or the other to the same target: read with the first
            }
            let Some((read, _)) = self.condition_read(effect.get("condition"), side, card, rule)
            else {
                self.said("target:condition");
                continue;
            };
            for mut made in self.expand_targets(base, edge) {
                if seen.insert(made.id) {
                    made.guards.extend(read.iter().copied());
                    out.push(made);
                }
            }
        }
        out
    }

    /// `_edge_mode`: the mode (a `selectionContains` value) whose conditional holds the effect of `edge`.
    pub fn edge_mode(&mut self, base: &Transition, edge: &Ir) -> Option<Sym> {
        let path = path_of(edge);
        let effect = node(&self.card_of_move(base), effect_at(&path)?.2);
        let condition = effect.get("condition");
        (condition.kind() == "selectionContains")
            .then(|| condition.find("value").map(text_of))
            .flatten()
    }

    /// `_modal_target_edges`: the first target edge; or, for a spell whose caster chooses one mode with a target
    /// in each mode's effect, the first edge of each mode (CR 700.2).
    pub fn modal_target_edges(&mut self, base: &Transition, edges: &[Ir]) -> Vec<Ir> {
        let source = self.card_of_move(base);
        let mut modes: Map<Sym, Ir> = Map::default();
        for edge in edges {
            let path = path_of(edge);
            let (effect, rule) = effect_at(&path)
                .map_or((Ir::Null, Ir::Null), |(_, rule, effect)| {
                    (node(&source, effect), node(&source, rule))
                });
            let condition = effect.get("condition");
            let chosen = condition.get("selection").get("decisionId");
            let choose = rule
                .get("declaration")
                .get("decisions")
                .items()
                .iter()
                .find(|d| d.is_map() && d.get("id") == chosen && d.kind() == "chooseModes");
            if effect.kind() != "conditional"
                || condition.kind() != "selectionContains"
                || !choose.is_some_and(|d| number(d.get("maximum").get("value")) == 1.0)
            {
                return edges.first().cloned().into_iter().collect();
            }
            modes
                .entry(text_of(condition.get("value")))
                .or_insert_with(|| edge.clone());
        }
        modes.into_values().collect()
    }

    /// `expand_grant`: a keyword until end of turn, one variant per creature kind that may get it.
    pub fn expand_grant(
        &mut self,
        base: &Transition,
        effect: &Ir,
        keyword: Sym,
    ) -> Vec<Transition> {
        let target = effect.get("object");
        if target.kind() == "chosenTarget"
            && target.get("id").truthy()
            && *base.told("targetId") == *text_of(target.get("id")).as_str()
        {
            return self.grant_on_target(base, keyword);
        }
        let side = base
            .side
            .unwrap_or_else(|| part(text_of(effect.get("from")), 1));
        if keyword == "indestructible" {
            return self.grant_indestructible(base, side, effect);
        }
        if target.kind() == "eachPermanent" {
            return vec![self.grant_each(base, side, effect, keyword)];
        }
        let own = target.kind() == "self";
        if let Some(granted) = base
            .told("granted")
            .sym()
            .filter(|g| own && base.outputs.iter().any(|(p, _)| p == g))
        {
            return vec![self.grant_again(base, granted, keyword)];
        }
        let foe = defender_of(&self.net, side);
        let source = effect.get("source").sym();
        let mut out = if own { vec![] } else { vec![base.clone()] };
        let pump = pump_of(effect);
        let granting = |id: Sym, label: Sym, kind: Sym| {
            let mut t = variant(base, id, label);
            crate::shields::grant(&mut t, keyword);
            t.tell("kind", kind);
            if target.kind() == "chosenTarget" {
                t.tell(crate::shields::AIMS, true);
            }
            t
        };
        for ((q, kind), info) in self.sorted_kinds() {
            if UNKNOWN_KINDS.contains(&kind.as_str()) || has_keyword(&info.keywords, &keyword) {
                continue; // (it has it already: a protection merged with others included)
            }
            if q == side
                && own
                && keyword != "cantBlock"
                && Some(info.base.unwrap_or(kind)) == source
            {
                // the source itself, ready, tapped or just arrived: it keeps its place
                if !info.blank {
                    out.extend(self.grant_self(base, q, kind, &info, keyword, pump));
                }
                continue;
            }
            let mut moved = base.outputs.clone();
            let mut derived = kind;
            let (input, output);
            if keyword == "cantBlock" {
                if q != foe {
                    continue;
                }
                (input, output) = (sym!("bf:{q}:{kind}"), sym!("tapped:{q}:{kind}"));
            } else if q != side || own {
                continue;
            } else if keyword == "haste" {
                (input, output) = (sym!("new:{q}:{kind}"), sym!("bf:{q}:{kind}"));
            } else if info.blank || too_protected(self.written, &info, keyword) {
                continue; // one that lost its abilities this turn gains no kind of its own (`_blank_kind`)
            } else {
                derived = self.keyword_derived(q, kind, &info, keyword);
                // its lasting bonuses are read from its parent kinds (`lineage`), not copied
                if let Some(pump) = pump {
                    // the same chosen creature gets the pump: on its kind, in place of the side-wide power
                    moved = less(&moved, wide_arc(&moved, sym!("powerEot:{side}"), pump.0));
                    let derived_info = self.net.kinds[&(q, derived)].clone();
                    if self.several(q, derived, &derived_info)
                        && !derived_info.pumped
                        && pump != (0.0, 0.0)
                    {
                        // on that creature alone (CR 613.1): its pumped kind, the body raised until cleanup
                        derived = pumped_kind(&mut self.net, q, derived, pump);
                    } else {
                        moved.push((sym!("boostEot:{q}:{derived}"), carried_const(pump.0)));
                        moved.push((sym!("toughEot:{q}:{derived}"), carried_const(pump.1)));
                    }
                }
                (input, output) = (sym!("bf:{q}:{kind}"), sym!("bf:{q}:{derived}"));
            }
            let label = sym!("{}: {kind} gets {keyword}", base.label);
            let mut t = granting(sym!("{}+{keyword}@{kind}", base.id), label, kind);
            t.inputs.push((input, one()));
            t.outputs = moved.iter().copied().chain([(output, one())]).collect();
            out.push(t);
            if keyword != "cantBlock" && keyword != "haste" {
                // the creature of mine it goes on may be tapped, just arrived, or attacking and not blocked yet
                for zone in ["tapped", "new", "atk"] {
                    let mut t = granting(sym!("{}+{keyword}@{kind}@{zone}", base.id), label, kind);
                    t.inputs.push((sym!("{zone}:{q}:{kind}"), one()));
                    t.outputs = moved
                        .iter()
                        .copied()
                        .chain([(sym!("{zone}:{q}:{derived}"), one())])
                        .collect();
                    out.push(t);
                }
            }
        }
        if own {
            // a kind of the source that has the keyword already: the ability may still be activated, its costs
            // paid, with nothing to move; its pump lands on that kind
            for ((q, kind), info) in self.sorted_kinds() {
                let source_kind = info.base.unwrap_or(kind);
                if q != side
                    || UNKNOWN_KINDS.contains(&kind.as_str())
                    || !has_keyword(&info.keywords, &keyword)
                    || info.blank
                    || Some(source_kind) != source
                {
                    continue;
                }
                // the source is this kind now: its presence, its tap and its pump read this kind
                let here = here_places(q, source_kind, kind);
                let mut t = granting(
                    sym!("{}+{keyword}@{kind}", base.id),
                    sym!("{}: {kind} has {keyword} already", base.label),
                    kind,
                );
                (t.inputs, t.outputs) = (
                    renamed_arcs(&base.inputs, &here),
                    renamed_arcs(&base.outputs, &here),
                );
                t.reads = renamed_arcs(&base.reads, &here);
                let ready = sym!("bf:{q}:{kind}");
                if !t.reads.iter().any(|(p, _)| *p == ready) {
                    t.reads.push((ready, one()));
                }
                t.tell("again", true);
                out.push(t);
            }
        }
        if out.is_empty() {
            vec![base.clone()]
        } else {
            out
        }
    }

    /// `_grant_self`: a keyword the source gives itself until end of turn, from wherever it is out of combat.
    pub fn grant_self(
        &mut self,
        unmoved: &Transition,
        q: Sym,
        kind: Sym,
        info: &Kind,
        keyword: Sym,
        pump: Option<(f64, f64)>,
    ) -> Vec<Transition> {
        let source_kind = info.base.unwrap_or(kind);
        if too_protected(self.written, info, keyword) {
            return vec![];
        }
        let here = if source_kind == kind {
            Map::default()
        } else {
            here_places(q, source_kind, kind)
        };
        let mut out = vec![];
        for zone in IDLE_ZONES {
            let place = sym!("{zone}:{q}:{kind}");
            let mut t = variant(
                unmoved,
                sym!("{}+{keyword}@{kind}{}", unmoved.id, tag(zone)),
                sym!("{}: {kind} gets {keyword}", unmoved.label),
            );
            if !here.is_empty() {
                // its presence is read where it is (the base kind's, `untapped_source`)
                let mut present = here.clone();
                present.insert(sym!("bf:{q}:{source_kind}"), place);
                (t.inputs, t.outputs) = (
                    renamed_arcs(&t.inputs, &here),
                    renamed_arcs(&t.outputs, &here),
                );
                t.reads = renamed_arcs(&t.reads, &present);
            }
            let ending = if keyword == "haste" {
                if zone == "new" {
                    sym!("bf:{q}:{kind}")
                } else {
                    place
                }
            } else {
                let derived = self.keyword_derived(q, kind, info, keyword);
                t.outputs = renamed_arcs(&t.outputs, &eot_places(q, kind, derived));
                if let Some(pump) = pump {
                    // the ability's pump lands on it, toughness included, in place of the side-wide power
                    t.outputs = less(
                        &t.outputs,
                        wide_arc(&t.outputs, sym!("powerEot:{q}"), pump.0),
                    );
                    t.outputs
                        .push((sym!("boostEot:{q}:{derived}"), carried_const(pump.0)));
                    t.outputs
                        .push((sym!("toughEot:{q}:{derived}"), carried_const(pump.1)));
                }
                sym!("{zone}:{q}:{derived}")
            };
            t.inputs.push((place, one()));
            t.outputs.push((ending, one()));
            crate::shields::grant(&mut t, keyword);
            t.tell("kind", kind);
            t.tell("granted", ending);
            out.push(t);
        }
        out
    }

    /// `_grant_indestructible`: a flag on the creature's kind (`indestEot:side:kind`), with no kind of its own.
    pub fn grant_indestructible(
        &mut self,
        base: &Transition,
        side: Sym,
        effect: &Ir,
    ) -> Vec<Transition> {
        let target = effect.get("object");
        let (mut where_, mut but, mut only) = (target.get("where").clone(), None, Ir::Null);
        if target.kind() == "self" {
            only = effect.get("source").clone();
        } else if target.kind() == "chosenTarget" {
            let from = text_of(effect.get("from"));
            let (name, index) = parts(from).2.rsplit_once(':').expect("an ability's id");
            let card = self.card_def(side, name.into());
            let rule = &card.get("rules").items()[index.parse::<usize>().expect("a rule's number")];
            let decision = rule
                .get("declaration")
                .get("decisions")
                .items()
                .iter()
                .find(|d| d.is_map() && d.get("id") == target.get("id"));
            let candidates = decision.map_or(Ir::Null, |d| d.get("candidates").clone());
            where_ = candidates.get("where").clone();
            but = candidates
                .get("excludeSource")
                .truthy()
                .then(|| Sym::new(name));
        }
        let mut flags = vec![];
        for ((q, kind), info) in self.sorted_kinds() {
            if q != side
                || UNKNOWN_KINDS.contains(&kind.as_str())
                || (!only.is_null() && info.card != only.sym())
                || info.card == but
            {
                continue;
            }
            let definition = self.definition_of(q, kind, &info);
            if where_.truthy()
                && !definition.is_null()
                && !self.kind_accepts(Some(&definition), &info, &where_)
            {
                continue;
            }
            flags.push((
                kind,
                self.net.place_as(
                    sym!("indestEot:{side}:{kind}"),
                    "rule",
                    Some(side),
                    "",
                    false,
                ),
            ));
        }
        let mut given = base.clone();
        given.tell("grant", "indestructible");
        if target.kind() != "chosenTarget" {
            given
                .outputs
                .extend(flags.iter().map(|(_, place)| (*place, one())));
            return vec![given];
        }
        let mut out = vec![];
        for (kind, place) in flags {
            let mut t = given.clone();
            t.id = sym!("{}+indestructible@{kind}", base.id);
            t.label = sym!("{}: {kind} is indestructible", base.label);
            t.guards.push(self.count_guard(side, kind, Op::Ge, 1.0));
            t.outputs.push((place, one()));
            t.tell("kind", kind);
            out.push(t);
        }
        if out.is_empty() {
            vec![base.clone()]
        } else {
            out
        }
    }

    /// `_grant_again`: a second keyword the same ability gives its source, on the creature the first one moved.
    pub fn grant_again(&mut self, base: &Transition, granted: Sym, keyword: Sym) -> Transition {
        let (zone, q, kind) = parts(granted);
        let (q, kind) = (Sym::new(q), Sym::new(kind));
        let info = self.net.kinds.get(&(q, kind)).cloned().unwrap_or_default();
        let mut ending = granted;
        let mut moved = base.outputs.clone();
        if keyword == "haste" {
            if zone == "new" {
                ending = sym!("bf:{q}:{kind}");
            }
        } else if !has_keyword(&info.keywords, &keyword) {
            let derived = self.keyword_derived(q, kind, &info, keyword);
            ending = sym!("{zone}:{q}:{derived}");
            moved = renamed_arcs(&moved, &eot_places(q, kind, derived));
        }
        let mut t = variant(
            base,
            sym!("{}+{keyword}", base.id),
            sym!("{}: it gets {keyword}", base.label),
        );
        t.outputs = renamed_arcs(&moved, &Map::from_iter([(granted, ending)]));
        crate::shields::grant(&mut t, keyword);
        t.tell("kind", parts(ending).2);
        t.tell("granted", ending);
        t
    }

    /// `_grant_each`: a keyword until end of turn for each creature a filter accepts (CR 611.2c).
    pub fn grant_each(
        &mut self,
        base: &Transition,
        side: Sym,
        effect: &Ir,
        keyword: Sym,
    ) -> Transition {
        let target = effect.get("object");
        let mut player = target.get("player").kind();
        if player == "chosenTarget" {
            // "creatures target player controls": the player the keyword serves
            player = if RESTRICTIONS.contains(&keyword.as_str()) {
                "opponent"
            } else {
                "you"
            };
        }
        let foe = other(side);
        let sides = match player {
            "controllerOf" | "you" => vec![side],
            "opponentsOf" | "opponent" => vec![foe],
            _ => vec![side, foe],
        };
        let mut t = base.clone();
        let mut moves: Map<Sym, Sym> = Map::default();
        for ((q, kind), info) in self.sorted_kinds() {
            if !sides.contains(&q)
                || UNKNOWN_KINDS.contains(&kind.as_str())
                || has_keyword(&info.keywords, &keyword)
            {
                continue;
            }
            let definition = self.definition_of(q, kind, &info);
            if target.get("where").truthy()
                && !definition.is_null()
                && !self.kind_accepts(Some(&definition), &info, target.get("where"))
            {
                continue;
            }
            if keyword == "haste" {
                t.transfers
                    .push((sym!("new:{q}:{kind}"), sym!("bf:{q}:{kind}")));
                continue;
            }
            if info.blank {
                continue; // it keeps its blank kind (`_blank_kind`)
            }
            let derived = self.keyword_derived(q, kind, &info, keyword);
            for zone in IDLE_ZONES
                .iter()
                .chain(&["dmg", "dmgEach", "boostEot", "toughEot"])
            {
                moves.insert(sym!("{zone}:{q}:{kind}"), sym!("{zone}:{q}:{derived}"));
            }
        }
        // outputs are added after the transfers: the pump lands where its creatures went
        for (place, _) in &mut t.outputs {
            if let Some(to) = moves
                .get(place)
                .filter(|_| place.starts_with("boostEot:") || place.starts_with("toughEot:"))
            {
                *place = *to;
            }
        }
        t.transfers.extend(moves);
        crate::shields::grant(&mut t, keyword);
        t
    }

    /// Where the target is that this move gave a keyword (`expand_grant`), in the kind made for it.
    pub fn granted_at(&self, t: &Transition) -> Option<Sym> {
        if !t.told(crate::shields::AIMS).truthy() {
            return None;
        }
        let from = text_of(t.told("kind"));
        t.outputs.iter().map(|(p, _)| *p).find(|p| {
            let (zone, q, kind) = parts(*p);
            BATTLEFIELD_ZONES.contains(&zone)
                && kind != from.as_str()
                && t.inputs
                    .iter()
                    .any(|(held, _)| parts(*held) == (zone, q, from.as_str()))
        })
    }

    /// One more keyword for the creature that got one from this move (`expand_grant`), the same target.
    fn grant_beside(&mut self, base: &Transition, at: Sym, keyword: Sym) -> Transition {
        let (zone, q, kind) = parts(at);
        let (q, kind) = (Sym::new(q), Sym::new(kind));
        let info = self.net.kinds[&(q, kind)].clone();
        if has_keyword(&info.keywords, &keyword) {
            return base.clone();
        }
        if matches!(keyword.as_str(), "haste" | "cantBlock" | "indestructible") {
            self.said(sym!("grant:{keyword}BesideAnother"));
            return base.clone();
        }
        let derived = self.keyword_derived(q, kind, &info, keyword);
        let there = sym!("{zone}:{q}:{derived}");
        let mut t = variant(
            base,
            sym!("{}+{keyword}", base.id),
            sym!("{}: it gets {keyword}", base.label),
        );
        t.outputs = renamed_arcs(&t.outputs, &Map::from_iter([(at, there)]));
        crate::shields::grant(&mut t, keyword);
        t
    }

    /// `_grant_on_target`: a keyword granted to the creature the move already targets (`_follow_target`).
    pub fn grant_on_target(&mut self, base: &Transition, keyword: Sym) -> Vec<Transition> {
        let same = || vec![base.clone()];
        let [q, kind] = base.told("targetKind").items() else {
            return same();
        };
        let (q, kind) = (text_of(q), text_of(kind));
        let Some(info) = self.net.kinds.get(&(q, kind)).cloned() else {
            return same();
        };
        if has_keyword(&info.keywords, &keyword)
            || (info.blank && keyword != "haste" && keyword != "cantBlock")
        {
            return same(); // it has it already; one that lost its abilities keeps its kind (`_blank_kind`)
        }
        // where the creature is (not its pump or bookkeeping places)
        let mine = |place: &Sym| {
            holds(*place, q, kind) && BATTLEFIELD_ZONES.contains(&zone_of(place.as_str()))
        };
        let made = base.outputs.iter().map(|(p, _)| *p).find(mine);
        let held = base
            .reads
            .iter()
            .chain(&base.inputs)
            .map(|(p, _)| *p)
            .find(mine);
        let zone = made.or(held).map_or("bf", |place| parts(place).0);
        let target = text_of(base.told("target"));
        let pumped_alone = base.told("pumpedKind").sym() == Some(kind);
        let destination = if keyword == "haste" {
            if zone != "new" {
                return same(); // ready already: haste lifts summoning sickness only
            }
            sym!("bf:{q}:{kind}")
        } else if keyword == "cantBlock" {
            if !IDLE_ZONES.contains(&zone) {
                return same();
            }
            sym!("tapped:{q}:{kind}") // out of the blocks, as tapped
        } else {
            // a creature the same move pumped alone (`_pump_variants`) is in its pumped kind: the keyword kind of
            // the kind it came from, pumped alike
            let origin = if pumped_alone && info.pumped && self.net.kinds.contains_key(&(q, target))
            {
                target
            } else {
                kind
            };
            let first = self.net.kinds[&(q, origin)].clone();
            let mut derived = self.keyword_derived(q, origin, &first, keyword);
            if origin != kind {
                derived = pumped_kind(
                    &mut self.net,
                    q,
                    derived,
                    (info.power - first.power, info.toughness - first.toughness),
                );
            }
            sym!("{zone}:{q}:{derived}")
        };
        let mut t = variant(
            base,
            sym!("{}+{keyword}", base.id),
            sym!("{}: it gets {keyword}", base.label),
        );
        if let Some(made) = made {
            t.outputs = renamed_arcs(&t.outputs, &Map::from_iter([(made, destination)]));
        } else {
            t.inputs.push((sym!("{zone}:{q}:{kind}"), one()));
            t.outputs.push((destination, one()));
        }
        crate::shields::grant(&mut t, keyword);
        t.tell("kind", if pumped_alone { target } else { kind });
        vec![t]
    }

    /// `_pump_variants`: +X/+Y until end of turn on one target creature of `q`'s `kind`, one variant per place it
    /// may be in; `ident` is its id before and after the place, `kept` the base move's other outputs.
    #[allow(clippy::too_many_arguments)]
    pub fn pump_variants(
        &mut self,
        base: &Transition,
        q: Sym,
        kind: Sym,
        info: &Kind,
        pump: (f64, f64),
        kept: &Arcs,
        ident: (Sym, Sym),
        provenance: &Ir,
    ) -> Vec<Transition> {
        let bonus = [
            (sym!("boostEot:{q}:{kind}"), carried_const(pump.0)),
            (sym!("toughEot:{q}:{kind}"), carried_const(pump.1)),
        ];
        let several = self.several(q, kind, info);
        let movable = several && pump != (0.0, 0.0) && !info.pumped && !info.animated;
        let mut out = vec![];
        for zone in AIMED_ZONES {
            let place = sym!("{zone}:{q}:{kind}");
            if !self.net.has(place) {
                continue;
            }
            let label = format!("{} -> {kind}", base.label);
            let name = format!("{}{}{}", ident.0, tag(zone), ident.1);
            let make = |id: String, label: String| Transition {
                outputs: kept.clone(),
                provenance: provenance.clone(),
                ..variant(base, id.into(), label.into())
            };
            if movable && zone != "blocking" {
                let into = pumped_kind(&mut self.net, q, kind, pump);
                let mut t = make(name, format!("{label} (that one pumped)"));
                t.inputs.push((place, one()));
                t.outputs.push((sym!("{zone}:{q}:{into}"), one()));
                t.tell("pumpedKind", into);
                out.push(t);
                continue;
            }
            let mut t = make(name.clone(), label.clone());
            t.reads.push((place, one()));
            t.outputs.extend(bonus);
            if several {
                t.guards.push(self.count_guard(q, kind, Op::Le, 1.0));
            }
            out.push(t);
            if several && !base.of("me") && base.side == Some(q) {
                let mut t = make(
                    format!("{name}:kind"),
                    format!("{label} (each of the kind)"),
                );
                t.reads.push((place, one()));
                t.outputs.extend(bonus);
                t.guards.push(self.count_guard(q, kind, Op::Ge, 2.0));
                out.push(t);
            }
        }
        out
    }

    /// `_fused_half`: a later half of a fused split spell whose target is chosen as its own.
    pub fn fused_half(
        &mut self,
        base: &Transition,
        casts: &[Transition],
        edge: &Ir,
        index: i64,
    ) -> Vec<Transition> {
        let (side, card) = (who(base.side), who(base.card));
        let (ability, path) = (text_of(edge.get("from")), path_of(edge));
        let face = self.face.get(&(ability, path)).copied();
        let label = sym!("{card}: half {}'s target", index + 1);
        let place = self.net.place_as(
            sym!("trig:{side}:{card}:fuse{index}"),
            "event",
            Some(side),
            &label,
            true,
        );
        self.fuse_choices.insert(place);
        let out: Vec<Transition> = casts
            .iter()
            .map(|t| {
                let mut t = t.clone();
                t.outputs = less(&t.outputs, face.map(|arc| as_numbered(&t, arc)));
                t.outputs.push((place, one()));
                t
            })
            .collect();
        let choice = Transition {
            inputs: vec![(place, one())],
            outputs: face.into_iter().collect(),
            provenance: ir!({"card": base.card, "path": path, "fused": base.told("fused"), "fuseHalf": index}),
            ..Transition::new(
                sym!("trigger:{side}:{card}:fuse{index}"),
                "trigger",
                Some(side),
                base.card,
                label,
            )
        };
        let mut variants = self.expand_targets(&choice, edge);
        if !variants.iter().any(|t| t.id == choice.id) {
            // a target it must have: none left, the half does nothing (no stuck choice)
            let mut aimed: Vec<Sym> = variants
                .iter()
                .flat_map(|t| {
                    arc_difference(&t.inputs, &choice.inputs)
                        .into_iter()
                        .chain(t.reads.clone())
                })
                .map(|(p, _)| p)
                .filter(|p| BATTLEFIELD_ZONES.contains(&zone_of(p)))
                .collect();
            aimed.sort();
            aimed.dedup();
            variants.push(Transition {
                id: sym!("{}~none", choice.id),
                outputs: vec![],
                guards: aimed
                    .into_iter()
                    .map(|p| Guard::le(p, constant(0.0)))
                    .collect(),
                ..choice
            });
        }
        for t in variants {
            // a choice the cast made: not held on the stack apart (`held_targets`)
            self.target_bases.shift_remove(&t.id);
            if !self.net.transitions.contains(t.id) {
                self.net.add(t);
            }
        }
        out
    }

    /// `expand_targets`: the base move (no creature targeted), plus one variant per creature kind of the target
    /// side that the IR's target filter accepts.
    pub fn expand_targets(&mut self, base: &Transition, edge: &Ir) -> Vec<Transition> {
        if base.told("untargeted").truthy() {
            return vec![base.clone()]; // the other effects of a trigger that has no target
        }
        if !self.fresh_bases.is_empty()
            && self
                .fresh_bases
                .iter()
                .any(|id| self.net.transitions.contains(*id))
        {
            self.settle_bases();
        }
        // (the X of the move, in what its target must be)
        let x = base.told("x");
        let numbered;
        let edge = if !x.is_null() && mentions_x(edge.get("filter")) {
            numbered = edge.with("filter", with_x(edge.get("filter"), x));
            &numbered
        } else {
            edge
        };
        let to = text_of(edge.get("to"));
        let resource = parts(to).2;
        let effect = text_of(edge.get("effect"));
        let ability = text_of(edge.get("from"));
        let side = base.side.unwrap_or_else(|| part(ability, 1));
        let card = who(base.card);
        let path = path_of(edge);
        let face = self
            .face
            .get(&(ability, text_of(edge.get("provenance").get("path"))))
            .map(|arc| as_numbered(base, *arc));
        let mut damage: Option<f64> = None;
        let mut variable: Option<Expr> = None;
        if effect == "dealDamage" {
            let amount = if edge.get("quantity").is_null() {
                one()
            } else {
                self.scope = Some((side, card));
                self.put_before = counters_put_before(self.card_def(side, card).get("rules"), path);
                let amount = self.quantity(edge.get("quantity"), side);
                self.scope = None;
                self.put_before = Map::default();
                amount
            };
            damage = amount.constant();
            if let Some(either) = self.either_damage(side, card, path) {
                (damage, variable) = (None, Some(either));
            } else if damage.is_none() && amount.as_lin().is_some() {
                variable = Some(amount); // counted as it resolves: lethal or marked, by guards
            } else if damage.is_none() {
                self.said("target:damageNotConstant");
                return vec![base.clone()];
            }
        }
        let mut base = base.clone();
        let by_power = |arc: &(Sym, Expr)| arc.1.places().iter().any(|p| *p == TARGET_POWER);
        // "its controller gains life equal to its power": per target below, none without one
        let power_life = base.outputs.iter().any(by_power);
        base.outputs.retain(|arc| !by_power(arc));
        let base = base;
        let same = || vec![base.clone()];
        // whose creatures the target may be (CR 115.1: any the candidates accept); a removal aimed at its
        // controller's own creature is a variant too
        let source = self.card_def(side, card);
        let controllers = target_controllers(&source, path);
        let (foes, owns) = (
            controllers.contains(&Sym::new("foe")),
            controllers.contains(&Sym::new("own")),
        );
        let decision = target_decision(
            &source,
            path,
            &["permanent".into(), "object".into(), "recipient".into()],
        )
        .unwrap_or(Ir::Null);
        let candidates = decision.get("candidates");
        let another = candidates.get("excludeSource").truthy();
        let owned = *candidates.get("ownership") == *"owned";
        // a target it must have, and an effect on it that always happens: no move without one, its damage on its
        // own controller's creatures too
        let modal = decision.get("condition").truthy();
        let mandatory = decision.kind() == "chooseTargets"
            && decision.find("minimum").is_none_or(|m| number(m) >= 1.0)
            && candidates.kind() == "permanents"
            && if modal {
                // (a mode's target, once the mode is chosen: its effect is behind that condition alone)
                mode_chosen(&base, decision.get("condition"))
                    && effect_at(&path).is_some_and(|(_, _, at)| {
                        *node(&source, at).get("condition") == *decision.get("condition")
                            && path.as_str()[at.len()..].matches('.').count() == 1
                    })
            } else {
                !conditional_at(&source, path)
            };
        // damage to "any target" (CR 115.4): a creature of its controller's is one too
        let any_target = candidates.kind() == "anyTarget";
        let foe = Sym::new(if side == "me" { "opponent" } else { "me" });
        let whose = |own: bool| -> Set<Sym> {
            [(foe, foes), (side, owns && own)]
                .into_iter()
                .filter(|(_, allowed)| *allowed)
                .map(|(s, _)| s)
                .collect()
        };
        let mut sides = whose(
            OWN_REMOVALS.contains(&effect.as_str())
                || ((mandatory || any_target) && effect == "dealDamage"),
        );
        // "target attacking or blocking creature": only a creature in combat, in that place
        let combat = combat_zones(edge.get("filter"));
        let mut accepted = if combat.is_some() {
            without_combat(edge.get("filter"))
        } else {
            edge.get("filter").clone()
        };
        let tested = tested_target(&source, path, decision.get("id"));
        if !tested.is_empty() {
            // "destroy it if its mana value is 2 or less": nothing happens to another target
            let operands = Some(accepted.clone())
                .filter(Ir::truthy)
                .into_iter()
                .chain(tested);
            accepted = ir!({"kind": "and", "operands": Ir::list(operands)});
        }
        let mut pump = None;
        if effect == "modifyPowerToughness" {
            // -X/-X until end of turn: the creature dies when X reaches its toughness (CR 704.5f)
            damage = shrink(&source, path);
            if damage.is_none() {
                pump = target_pump(&source, path);
                if pump.is_none() {
                    return same();
                }
                // on either side's creature the filter accepts: its kind's end-of-turn bonus (mine through the
                // grant when a keyword comes with it)
                sides = whose(!self.grant_pump);
                if mandatory && self.grant_pump {
                    self.bare_pumps.insert(base.id); // the grant's base: gone once the grant is made
                }
            }
        }
        let rule = node(&source, path.as_str().split('.').next().unwrap_or_default());
        let mut lost: Option<Becomes> = None;
        let mut attack_trigger = false;
        if effect == "installLoseAllAbilities" {
            lost = becomes(&source, path);
            if lost.is_none() {
                self.said("target:loseAllAbilities");
                return same();
            }
            attack_trigger =
                rule.kind() == "triggeredAbility" && rule.get("event").kind() == "declaredAttacker";
        }
        let taps = effect == "tapPermanent";
        if sides.is_empty() && !(taps && owns) {
            return same();
        }
        // an "any target" ping on a creature of its controller's own: one variant per kind, on any creature of the
        // kind there (its place is not read), to keep the branching bounded
        let own_ping = any_target && !mandatory && effect == "dealDamage";
        let mine_tag = |q: Sym| if q == side { ":mine" } else { "" };
        let aimed = |id: String, label: String, kind: Sym| {
            let mut t = variant(&base, id.into(), label.into());
            t.tell("target", kind);
            t.tell("effect", effect);
            t
        };
        let mut out = same();
        // the opponent's creatures a variant takes, untapped or tapped, for "up to N targets" pairs (and any
        // creature a flicker exiles and returns, with the card it returns)
        let mut singles: Vec<Single> = vec![];
        for ((q, kind), info) in self.sorted_kinds() {
            let mut returned: Option<Sym> = None;
            if !sides.contains(&q)
                || UNKNOWN_KINDS.contains(&kind.as_str())
                || (another && q == side && info.card == base.card)
                || (owned && kind.starts_with("stolen:"))
            {
                continue; // ("target creature you own": not one its owner lost control of to me)
            }
            let definition = self.definition_of(q, kind, &info);
            if accepted.truthy() && !self.kind_accepts(Some(&definition), &info, &accepted) {
                continue;
            }
            if let Some((colors, power, toughness)) = lost {
                // it loses all abilities and becomes the colour and body given until end of turn: it moves to a
                // kind of its own (`_blank_kind`), where it is. Only a creature it may target
                if info.keywords.has("shroud") || (q != side && info.keywords.has("hexproof")) {
                    continue;
                }
                let blank = self.blank_kind(q, kind, &info, colors, power, toughness);
                if blank == kind {
                    continue;
                }
                // on an attack trigger, the defending player's creature is not attacking, and it stays blank only
                // in this turn, past its attackers: it may block, never attack
                let defending = q != side && attack_trigger;
                let held = self
                    .net
                    .kinds_mut()
                    .get_mut(&(q, blank))
                    .expect("just made");
                held.may_attack = Some(held.may_attack.unwrap_or(false) || !defending);
                // whose turn it is blank in: the attacking player's, or any (`blank_moves`)
                let theirs = held.turn_of.is_none_or(|turn| turn == Some(side));
                held.turn_of = Some((attack_trigger && theirs).then_some(side));
                for zone in AIMED_ZONES.iter().take(if defending { 3 } else { 4 }) {
                    let mut t = aimed(
                        format!("{}@{kind}{}{}", base.id, tag(zone), mine_tag(q)),
                        format!("{} -> {kind}", base.label),
                        kind,
                    );
                    t.inputs.push((sym!("{zone}:{q}:{kind}"), one()));
                    t.outputs.push((sym!("{zone}:{q}:{blank}"), one()));
                    if decision.get("id").truthy() {
                        t.tell("targetId", text_of(decision.get("id")));
                        t.tell("targetKind", Ir::tuple([q, blank]));
                    }
                    out.push(t);
                }
                continue;
            }
            if effect == "damageByPower" {
                // the creature stays; its controller loses life equal to its power
                for zone in BATTLEFIELD_ZONES {
                    let mut t = aimed(
                        format!("{}@{kind}{}", base.id, tag(zone)),
                        format!("{} -> {kind} (its power to its controller)", base.label),
                        kind,
                    );
                    t.reads.push((sym!("{zone}:{q}:{kind}"), one()));
                    t.outputs
                        .push((sym!("lifeLost:{q}"), power_of(q, kind, &info)));
                    out.push(t);
                }
                continue;
            }
            if let Some(pump) = pump {
                // +X/+Y on a creature until end of turn: on that creature (`_pump_variants`), in place of the
                // side-wide power the walker gives its controller's creatures
                let wide = base
                    .outputs
                    .iter()
                    .find(|(p, _)| *p == sym!("powerEot:{side}"))
                    .copied();
                let kept = less(&base.outputs, wide);
                let provenance = base.provenance.with("target", kind).with("effect", effect);
                out.extend(self.pump_variants(
                    &base,
                    q,
                    kind,
                    &info,
                    pump,
                    &kept,
                    (sym!("{}@{kind}", base.id), mine_tag(q).into()),
                    &provenance,
                ));
                continue;
            }
            let mut finish: Vec<Guard> = vec![];
            // -X/-X on one of the opponent's creatures of a kind that may have several: that creature's own
            // toughness, not the kind's (CR 613.1), read as damage marked on one creature of the kind
            let shrinks = effect == "modifyPowerToughness";
            let apart = damage.is_some() && shrinks && q != "me" && self.several(q, kind, &info);
            if let Some(damage) = damage.filter(|_| shrinks && !apart) {
                // -X/-X kills it when X reaches its toughness, its bonuses included (CR 704.5f); below, it survives
                // smaller until end of turn: the kind's end-of-turn bonus, like a pump
                let bonus: Vec<(f64, Sym, bool)> = terms_of(toughness_of(q, kind, &info)).collect();
                let rest = |constant: f64| {
                    lin(
                        constant,
                        bonus[1..].iter().map(|(c, p, h)| (-c, *p, *h)),
                        -BIG_GUARD,
                    )
                };
                let kept_alive = (damage >= info.toughness)
                    .then(|| Guard::ge(bonus[0].1, rest(damage - info.toughness + 1.0)));
                for zone in AIMED_ZONES {
                    let survives = if kept_alive.is_some() {
                        ":survives"
                    } else {
                        ""
                    };
                    let mut t = aimed(
                        format!("{}@{kind}{}{}{survives}", base.id, tag(zone), mine_tag(q)),
                        format!("{} -> {kind}", base.label),
                        kind,
                    );
                    t.reads.push((sym!("{zone}:{q}:{kind}"), one()));
                    t.guards.extend(kept_alive);
                    t.outputs
                        .push((sym!("boostEot:{q}:{kind}"), carried_const(-damage)));
                    t.outputs
                        .push((sym!("toughEot:{q}:{kind}"), carried_const(-damage)));
                    out.push(t);
                }
                if kept_alive.is_none() {
                    continue;
                }
                finish = vec![Guard::le(bonus[0].1, rest(damage - info.toughness))];
            }
            let hit = variable.or_else(|| {
                damage
                    .filter(|_| effect == "dealDamage" || apart)
                    .map(constant)
            });
            if variable.is_some() && effect != "dealDamage" {
                continue;
            }
            let dmg = sym!("dmg:{q}:{kind}");
            let kept = less(&base.outputs, face);
            if let Some(hit) = hit {
                // damage it survives is marked on its kind until the cleanup step (CR 120.3e, 514.2): marked while
                // it stays below what its toughness has left, lethal from there (CR 704.5g)
                let toughness = toughness_left(q, kind, &info);
                let (whole, taken) = (
                    toughness.as_lin().expect("a plain count"),
                    hit.as_lin().expect("a plain count"),
                );
                let terms = || terms_of(toughness).chain(terms_of(hit).map(|(c, p, h)| (-c, p, h)));
                let left = lin(whole.constant - taken.constant, terms(), -BIG_GUARD);
                let below = lin(whole.constant - taken.constant - 1.0, terms(), -BIG_GUARD);
                let loose = own_ping && q == side;
                for zone in AIMED_ZONES.iter().take(if loose { 1 } else { 5 }) {
                    let mut t = aimed(
                        format!("{}@{kind}{}:marked{}", base.id, tag(zone), mine_tag(q)),
                        format!("{} -> {kind} (damage marked)", base.label),
                        kind,
                    );
                    if !loose {
                        t.reads.push((sym!("{zone}:{q}:{kind}"), one()));
                    }
                    t.guards.push(Guard::le(dmg, below));
                    if loose {
                        t.tell("targetSide", q); // (no arc of it says whose creature it targets)
                        t.guards.push(present(q, kind));
                    }
                    t.outputs = kept.iter().copied().chain([(dmg, hit)]).collect();
                    out.push(t);
                }
                finish = vec![Guard::ge(dmg, left)];
                if apart {
                    out.extend(self.shrink_another(&base, &kept, q, kind, &info, hit, effect));
                }
            }
            let ready = sym!("bf:{q}:{kind}");
            let counts = [(sym!("creatures:{q}"), one()), (sym!("perms:{q}"), one())];
            let leaves = !taps; // `inputs is leave`
            let mut outputs: Arcs;
            if !leaves {
                outputs = vec![(sym!("tapped:{q}:{kind}"), one())];
            } else if effect == "gainControlPermanent" {
                let stolen = self.stolen_kind(side, q, kind);
                // the creature comes over with what modifies it (counters, Auras, effects)
                outputs = vec![
                    (sym!("bf:{side}:{stolen}"), one()),
                    (sym!("creatures:{side}"), one()),
                    (sym!("perms:{side}"), one()),
                    (
                        sym!("boost:{side}:{stolen}"),
                        carried(sym!("boost:{q}:{kind}")),
                    ),
                    (
                        sym!("tough:{side}:{stolen}"),
                        carried(sym!("tough:{q}:{kind}")),
                    ),
                ];
            } else {
                let zone = match effect.as_str() {
                    "exilePermanent" => "exile",
                    "returnToOwnersHand" => "hand",
                    _ => "gy",
                };
                let owner = owner_of(q, kind);
                let its_card = info.card.filter(|c| !c.is_empty()).unwrap_or(kind);
                outputs = if info.token {
                    vec![]
                } else {
                    vec![(sym!("{zone}:{owner}"), one())]
                };
                if info.card_copy && zone != "exile" {
                    outputs.push((sym!("{zone}:{owner}:{}", who(info.card)), one()));
                }
                if let Some((back, name)) =
                    self.returned_from_exile(&source, path, effect, q, kind, &info)
                {
                    (outputs, returned) = (back, Some(name));
                } else if effect == "exilePermanent" && !info.token {
                    outputs
                        .extend(self.owed_from_exile(&source, path, side, card, owner, its_card));
                    outputs.extend(self.castable_again(&source, path, owner, its_card));
                }
                if !info.token {
                    outputs.extend(self.exile_link(&base, edge, effect, owner, its_card));
                    outputs.extend(self.exiled_with_time(edge, owner, its_card));
                }
            }
            // its damage leaves with it, from whichever place it is taken
            let marked = (!finish.is_empty()).then(|| (dmg, tok(dmg)));
            let from = |suffix: String, zone: &str| -> (String, Arcs) {
                (
                    suffix,
                    std::iter::once((sym!("{zone}:{q}:{kind}"), one()))
                        .chain(counts)
                        .collect(),
                )
            };
            let mut variants: Vec<(String, Arcs)> = if leaves {
                vec![from(String::new(), "bf")]
            } else {
                vec![(String::new(), vec![(ready, one())])]
            };
            if leaves && q != side {
                // an attacking creature removed deals no combat damage: the instant-speed answer
                variants.push(from(":attacking".into(), "atk"));
                if effect != "gainControlPermanent" {
                    // removed while tapped (it attacked on its controller's turn) or just arrived
                    variants.extend(["tapped", "new"].map(|zone| from(format!(":{zone}"), zone)));
                }
            } else if leaves {
                // one of my own, ready, tapped or just arrived
                variants = IDLE_ZONES
                    .map(|zone| from(format!("{}:mine", tag(zone)), zone))
                    .to_vec();
            }
            if let Some(combat) = combat.as_ref().filter(|_| leaves) {
                // an attacking or blocking creature only, taken from that place (CR 506.4)
                let mut zones: Vec<Sym> = combat.iter().copied().collect();
                zones.sort();
                variants = zones
                    .iter()
                    .map(|zone| {
                        let said = if *zone == "atk" {
                            "attacking"
                        } else {
                            zone.as_str()
                        };
                        from(format!(":{said}{}", mine_tag(q)), zone)
                    })
                    .collect();
            } else if leaves && (q != side || shrinks) {
                // a blocker is taken out of combat as one at rest is, and deals no damage; the creature it blocked
                // stays blocked (CR 506.4, 509.1h). -X/-X kills a creature in combat as it kills one at rest
                if q == side {
                    variants.extend(
                        ["atk", "blocking"].map(|zone| from(format!("@{zone}:mine"), zone)),
                    );
                } else {
                    variants.push(from(":blocking".into(), "blocking"));
                }
            }
            for (suffix, taken) in variants {
                let paired = returned.is_some()
                    || (q != side
                        && matches!(suffix.as_str(), "" | ":tapped")
                        && PAIRED_EFFECTS.contains(&effect.as_str()));
                if finish.is_empty() && paired {
                    singles.push((
                        kind,
                        suffix.clone(),
                        taken.clone(),
                        outputs.clone(),
                        returned,
                    ));
                }
                let said = if suffix.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", suffix.trim_start_matches([':', '@']))
                };
                let mut made = aimed(
                    format!("{}@{kind}{suffix}", base.id),
                    format!("{} -> {kind}{said}", base.label),
                    kind,
                );
                made.inputs.extend(taken.iter().copied().chain(marked));
                made.guards.extend(finish.iter().copied());
                made.outputs = kept.iter().chain(&outputs).copied().collect();
                made.outputs.extend(self.fell(taken[0].0, q, kind));
                if let Some(returned) = returned {
                    made.tell("picks", returned);
                }
                if effect == "gainControlPermanent" && q != side {
                    out.extend(self.new_controller_statics(&made, side, q, kind, &info));
                } else {
                    out.push(made);
                }
            }
        }
        if let Some(combat) = &combat {
            let mut index = 0;
            out.retain(|t| {
                index += 1;
                index == 1
                    || self
                        .target_place(&base, t)
                        .is_some_and(|(zone, _, _)| combat.contains(&zone))
            });
        }
        self.follow_target(&mut out[1..], &decision, effect, &sides, side);
        out.extend(self.target_pairs(&base, &decision, effect, side, &singles, face));
        if power_life {
            for t in &mut out[1..] {
                if let Some((_, q, kind)) = self.target_place(&base, t)
                    && let Some(info) = self.net.kinds.get(&(q, kind))
                {
                    t.outputs
                        .push((sym!("lifeGained:{q}"), power_of(q, kind, info)));
                }
            }
        }
        if matches!(resource, "permanents" | "artifacts" | "lands")
            && matches!(
                effect.as_str(),
                "destroyPermanent" | "exilePermanent" | "returnToOwnersHand"
            )
        {
            out.extend(self.noncreature_targets(&base, edge, effect, &sides, side, another));
        } else if taps {
            // a land, an artifact: its controller's own too, which only a filter that names a side keeps out
            let sides = whose(true);
            out.extend(self.noncreature_targets(&base, edge, effect, &sides, side, another));
        }
        let variants = self.departed_variants(&base, ability, &decision, &out[1..]);
        out = same();
        for t in &variants {
            out.extend(self.until_source_there(&base, t, ability));
        }
        let mut alone: Option<Transition> = None;
        if base.is("cast")
            && rule.kind() == "triggeredAbility"
            && rule.get("event").kind() == "enterBattlefield"
        {
            // a permanent spell whose target is its enter trigger's: chosen once it is on the battlefield (CR 603.3d)
            // battlefield, another one when the first is gone
            self.enter_targets.insert(base.id);
            if mandatory && out.len() > 1 {
                alone = self.enters_without_target(
                    &base,
                    face,
                    &rule,
                    &out[1..],
                    effect,
                    (foes, owns),
                    (&accepted, another, resource == "creatures"),
                );
            }
        }
        // the untargeted move they were made from: its costs, and what happens if it fizzles
        let origin = Arc::new(base.clone());
        for t in &out[1..] {
            self.target_bases.insert(t.id, origin.clone());
            self.own_bases.shift_remove(&t.id);
            self.fresh_bases.push(t.id);
        }
        // a target it must have: no move without one (a pump's side-wide base included)
        if mandatory && out.len() > 1 && !(pump.is_some() && self.grant_pump) {
            out.remove(0);
            if let Some(alone) = alone {
                out.insert(0, alone);
            }
        } else if mandatory
            && (modal || base.is("activate") || base.is("cast") && rule.kind() == "spellAbility")
            && matches!(
                effect.as_str(),
                "destroyPermanent" | "exilePermanent" | "returnToOwnersHand"
            )
        {
            // no card of the game may be the target: the spell, the ability or the mode is not chosen (CR 601.2c, 602.2b)
            out.clear();
        } else if mandatory
            && taps
            && base.is("activate")
            && rule.get("effects").items().len() == 1
            && !(owns && self.creature_accepted(side, &accepted))
        {
            out.clear(); // the same, for an ability that only taps
        }
        out
    }

    /// `_enters_without_target`: the cast of a permanent whose enter trigger must have a target, while there is none: it
    /// enters and the trigger does nothing (CR 603.3d). `legal`: the filter, whether it says "another", whether it takes
    /// creatures only. Every permanent the filter accepts keeps this move from being made, those no variant takes too:
    /// such a cast stays unread rather than lose its effect. A permanent that is a target of its own trigger always has
    /// one: reported. Tapping is apart: a permanent already tapped, or itself, may be the one chosen.
    #[allow(clippy::too_many_arguments)]
    fn enters_without_target(
        &mut self,
        base: &Transition,
        face: Option<(Sym, Expr)>,
        rule: &Ir,
        variants: &[Transition],
        effect: Sym,
        (foes, owns): (bool, bool),
        (accepted, another, creatures): (&Ir, bool, bool),
    ) -> Option<Transition> {
        let (side, card) = (who(base.side), who(base.card));
        let definition = self.card_def(side, card);
        let mut targets: Set<(Sym, Sym)> = Set::default();
        for t in variants {
            for (p, _) in arc_difference(&t.inputs, &base.inputs)
                .into_iter()
                .chain(arc_difference(&t.reads, &base.reads))
            {
                let (zone, q, kind) = parts(p);
                if BATTLEFIELD_ZONES.contains(&zone) {
                    targets.insert((q.into(), kind.into()));
                }
            }
        }
        let allowed: Vec<Sym> = self
            .net
            .players
            .iter()
            .copied()
            .filter(|q| if *q == side { owns } else { foes })
            .collect();
        let itself = allowed.contains(&side)
            && !another
            && match self.net.kinds.get(&(side, card)) {
                Some(info) => {
                    !accepted.truthy() || self.kind_accepts(Some(&definition), info, accepted)
                }
                None => !creatures && (!accepted.truthy() || self.matches(&definition, accepted)),
            };
        let mut zones: Vec<&str> = BATTLEFIELD_ZONES.to_vec();
        if effect == "tapPermanent" {
            if itself {
                targets.clear();
            }
            zones = vec!["bf", "new"];
        } else if itself {
            self.said("target:itself");
            return None;
        } else {
            for ((q, kind), of) in self.net.kinds.iter() {
                if allowed.contains(q)
                    && (UNKNOWN_KINDS.contains(&kind.as_str())
                        || !accepted.truthy()
                        || self.kind_accepts(
                            Some(&self.definition_of(*q, *kind, of)),
                            of,
                            accepted,
                        ))
                {
                    targets.insert((*q, *kind));
                }
            }
            for q in allowed.iter().filter(|_| !creatures) {
                for (name, d) in self.definitions.get(q).into_iter().flatten() {
                    if !permanent_types(d).is_empty()
                        && !is_type(d, "Creature".into())
                        && (!accepted.truthy() || self.matches(d, accepted))
                    {
                        targets.insert((*q, *name));
                    }
                }
            }
        }
        let mut places: Vec<Sym> = targets
            .iter()
            .flat_map(|(q, kind)| zones.iter().map(move |zone| sym!("{zone}:{q}:{kind}")))
            .collect();
        places.sort();
        let mut alone = base.clone();
        alone.id = sym!("{}@untargeted", base.id);
        alone.label = sym!("{} (nothing to target)", base.label);
        alone.outputs = less(&base.outputs, face);
        if rule.get("effects").items().len() != 1 {
            alone.outputs.retain(|(p, _)| own_place(*p, side, card)); // its other effects go with the target
        }
        if let Some((first, rest)) = places.split_first() {
            alone.guards.push(Guard::le(
                *first,
                lin(0.0, rest.iter().map(|p| (-1.0, *p, false)), -BIG_GUARD),
            ));
        }
        alone.tell("untargeted", true);
        Some(alone)
    }

    /// `_shrink_another`: -X/-X on a creature of the opponent's kind other than the one already shrunk or damaged.
    #[allow(clippy::too_many_arguments)]
    pub fn shrink_another(
        &mut self,
        base: &Transition,
        kept: &Arcs,
        q: Sym,
        kind: Sym,
        info: &Kind,
        hit: Expr,
        effect: Sym,
    ) -> Vec<Transition> {
        let zones = BATTLEFIELD_ZONES.map(|zone| sym!("{zone}:{q}:{kind}"));
        let toughness = toughness_left(q, kind, info);
        let terms: Vec<(f64, Sym, bool)> = terms_of(toughness).collect();
        let first = terms[0];
        let whole = |e: Expr| e.as_lin().expect("a plain count").constant;
        // the kind's toughness above X: first bonus place >= X + 1 - body - the other terms
        let lives = Guard::ge(
            first.1,
            lin(
                (whole(hit) + 1.0 - whole(toughness)) / first.0,
                terms[1..].iter().map(|(c, p, h)| (-c / first.0, *p, *h)),
                -BIG_GUARD,
            ),
        );
        AIMED_ZONES
            .iter()
            .map(|zone| {
                let place = sym!("{zone}:{q}:{kind}");
                let two = Guard::ge(
                    place,
                    lin(
                        2.0,
                        zones
                            .iter()
                            .filter(|z| **z != place)
                            .map(|z| (-1.0, *z, false)),
                        -BIG_GUARD,
                    ),
                );
                let mut t = variant(
                    base,
                    sym!("{}@{kind}{}:another", base.id, tag(zone)),
                    sym!("{} -> another {kind}", base.label),
                );
                t.reads.push((place, one()));
                t.guards
                    .extend([Guard::ge(sym!("dmg:{q}:{kind}"), one()), two, lives]);
                t.outputs = kept.clone();
                t.tell("target", kind);
                t.tell("effect", effect);
                t
            })
            .collect()
    }

    /// `_fell`: a blocker taken off the battlefield has fallen for the attacking player's combat.
    pub fn fell(&mut self, taken: Sym, q: Sym, kind: Sym) -> Arcs {
        if !taken.starts_with("blocking:") {
            return vec![];
        }
        let foe = other(q);
        vec![(
            self.net
                .place(sym!("fallen:{foe}:{q}:{kind}"), "combat", Some(foe)),
            one(),
        )]
    }

    /// `_target_pairs`: "up to N target creatures", one move per pair beside the single targets. Two at most.
    pub fn target_pairs(
        &mut self,
        base: &Transition,
        decision: &Ir,
        effect: Sym,
        side: Sym,
        singles: &[Single],
        face: Option<(Sym, Expr)>,
    ) -> Vec<Transition> {
        let most = decision.get("maximum");
        let most = if most.is_map() {
            most.get("value")
        } else {
            most
        };
        let most = if most.is_number() { number(most) } else { 0.0 };
        if decision.kind() != "chooseTargets" || most < 2.0 || singles.is_empty() {
            return vec![];
        }
        let capped = most > 2.0 && side != "me";
        let arcs = less(&base.outputs, face);
        let mut out = vec![];
        for (i, (k1, s1, taken1, outs1, back1)) in singles.iter().enumerate() {
            for (k2, s2, taken2, outs2, back2) in &singles[i..] {
                if back1.is_none() != back2.is_none() {
                    continue; // a flicker's pair returns both
                }
                let mut t = variant(
                    base,
                    sym!("{}@{k1}{s1}+{k2}{s2}", base.id),
                    sym!("{} -> {k1}{s1} and {k2}{s2}", base.label),
                );
                t.inputs
                    .extend(summed(&[taken1.as_slice(), taken2].concat()));
                t.outputs = arcs.clone();
                t.outputs
                    .extend(summed(&[outs1.as_slice(), outs2].concat()));
                if capped {
                    t.outputs.push((
                        self.net.place_as("approxTargets", "rule", None, "", false),
                        one(),
                    ));
                }
                t.tell("target", *k1);
                t.tell("targets", Ir::list([*k1, *k2]));
                t.tell("effect", effect);
                if let (Some(one), Some(two)) = (back1, back2) {
                    t.tell("picks", sym!("{one}+{two}"));
                }
                if capped {
                    t.tell("approx", "targets");
                }
                out.push(t);
            }
        }
        out
    }

    /// `_target_place`: (zone, side, kind or card) of the battlefield place the variant `t` takes or reads its
    /// target from.
    pub fn target_place(&self, base: &Transition, t: &Transition) -> Option<(Sym, Sym, Sym)> {
        let target = Some(t.told("target"))
            .filter(|x| !x.is_null())
            .map(text_of)?;
        arc_difference(&t.inputs, &base.inputs)
            .into_iter()
            .chain(arc_difference(&t.reads, &base.reads))
            .find_map(|(place, _)| {
                let (zone, q, held) = parts(place);
                (BATTLEFIELD_ZONES.contains(&zone)
                    && self.net.players.iter().any(|p| *p == *q)
                    && target == *held)
                    .then(|| (zone.into(), q.into(), held.into()))
            })
    }

    /// `_departed_variants`: "if it was a <filter>" after the target left, on each variant whose target's card the
    /// filter accepts.
    pub fn departed_variants(
        &mut self,
        base: &Transition,
        ability: Sym,
        decision: &Ir,
        variants: &[Transition],
    ) -> Vec<Transition> {
        let id = text_of(decision.get("id"));
        let entries: Vec<(Ir, Arcs)> = self
            .departed_arcs
            .get(&ability)
            .into_iter()
            .flatten()
            .filter(|(tid, _, _)| *tid == id)
            .map(|(_, where_, arcs)| (where_.clone(), arcs.clone()))
            .collect();
        variants
            .iter()
            .map(|t| {
                let mut t = t.clone();
                if entries.is_empty() {
                    return t;
                }
                let Some((_, q, kind)) = self.target_place(base, &t) else {
                    return t;
                };
                let card = self
                    .net
                    .kinds
                    .get(&(q, kind))
                    .and_then(|info| info.card)
                    .filter(|c| !c.is_empty())
                    .unwrap_or(kind);
                let foe = other(q);
                let whose = if self.defines(q, card) { q } else { foe }; // (else a stolen card)
                if self.defines(whose, card) {
                    let definition = self.card_def(whose, card);
                    for (filter, arcs) in &entries {
                        if self.matches(&definition, filter) {
                            t.outputs.extend(arcs.iter().copied());
                        }
                    }
                }
                t
            })
            .collect()
    }

    /// `_until_source_there`: an exile until its source leaves, by a move that resolves after its source may have
    /// left: it exiles only while the source is there (CR 610.3c).
    pub fn until_source_there(
        &mut self,
        base: &Transition,
        t: &Transition,
        ability: Sym,
    ) -> Vec<Transition> {
        if base.is("cast") || !t.outputs.iter().any(|(p, _)| self.until_links.contains(p)) {
            return vec![t.clone()];
        }
        let (side, card) = (who(base.side), who(base.card));
        let mut there = t.clone();
        there.guards.push(self.presence_guard(side, card, true));
        let Some((zone, q, kind)) = self.target_place(base, t) else {
            return vec![there];
        };
        let mut gone = variant(
            base,
            sym!("{}:sourceGone", t.id),
            sym!("{} (its source has left: nothing exiled)", t.label),
        );
        (gone.kind, gone.side, gone.card, gone.provenance) =
            (t.kind, t.side, t.card, t.provenance.clone());
        gone.reads.push((sym!("{zone}:{q}:{kind}"), one()));
        gone.guards.push(self.presence_guard(side, card, false));
        for (_, arc) in self.face.iter().filter(|((from, _), _)| *from == ability) {
            gone.outputs = less(&gone.outputs, Some(as_numbered(base, *arc)));
        }
        gone.tell("sourceGone", true);
        if t.provenance.has("targetId") {
            gone.tell("targetKind", Ir::tuple([q, kind]));
        }
        vec![there, gone]
    }

    /// A face-down card an effect would bring back: it comes back face up, a card the net does not know.
    fn returns_hidden(&mut self, card: Sym) -> bool {
        let hidden = card == *FACE_DOWN;
        if hidden {
            self.said("faceDown:returned");
        }
        hidden
    }

    /// `_returned_from_exile`: a creature exiled, then returned to the battlefield by the same effect.
    pub fn returned_from_exile(
        &mut self,
        source: &Ir,
        path: Sym,
        effect: Sym,
        q: Sym,
        kind: Sym,
        info: &Kind,
    ) -> Option<(Arcs, Sym)> {
        if effect != "exilePermanent" || info.token {
            return None;
        }
        let found = flicker(source, path).filter(|found| found.step.is_none())?;
        let card = info.card.filter(|c| !c.is_empty()).unwrap_or(kind);
        let owner = owner_of(q, kind);
        if self.returns_hidden(card) || !self.net.kinds.contains_key(&(owner, card)) {
            return None;
        }
        let types: Set<Sym> = std::iter::once("Creature".into())
            .chain(permanent_types(&self.card_def(owner, card)))
            .collect();
        let mut out = vec![
            (
                self.net
                    .place(sym!("new:{owner}:{card}"), "zone", Some(owner)),
                one(),
            ),
            (sym!("creatures:{owner}"), one()),
            (sym!("perms:{owner}"), one()),
        ];
        // a new object (CR 400.7): what the one exiled had is gone (`marks_leave`)
        let anew = self.net.place_as(
            sym!("anew:{owner}:{card}"),
            "event",
            Some(owner),
            &format!("{card} is back from exile"),
            true,
        );
        out.push((anew, one()));
        if found.counters != 0.0 {
            out.push((
                self.rule_place(sym!("anewWith:{owner}:{card}"), owner),
                constant(found.counters),
            ));
            out.push((sym!("boost:{owner}:{card}"), carried_const(found.counters)));
            out.push((sym!("tough:{owner}:{card}"), carried_const(found.counters)));
            out.push((
                self.rule_place(sym!("ctr:{owner}:{card}"), owner),
                constant(found.counters),
            ));
        }
        out.extend(self.enters_signal(owner, &types.into_iter().collect::<Vec<_>>(), Some(card)));
        Some((out, card))
    }

    /// `_owed_from_exile`: a permanent card exiled until a later step returns it, a token owed.
    pub fn owed_from_exile(
        &mut self,
        source: &Ir,
        path: Sym,
        side: Sym,
        by: Sym,
        owner: Sym,
        card: Sym,
    ) -> Arcs {
        let Some(found) = flicker(source, path) else {
            return vec![];
        };
        let Some(step) = found.step else {
            return vec![];
        };
        if self.returns_hidden(card)
            || !self.defines(owner, card)
            || (!found.owner && owner != side)
            || type_line(&self.card_def(owner, card)).contains("Aura")
        {
            return vec![];
        }
        let step = engine_step(&step).map_or(step, Sym::new);
        let rewarded = found.source_counters != 0.0 && owner == side;
        let place = if rewarded {
            sym!("back:{step}:{owner}:{card}#{by}")
        } else {
            sym!("back:{step}:{owner}:{card}")
        };
        self.delayed_flickers.insert(
            place,
            (
                owner,
                card,
                step,
                rewarded.then_some(by),
                if rewarded { found.source_counters } else { 0.0 },
            ),
        );
        vec![(self.rule_place(place, owner), one())]
    }

    /// `_castable_again`: an exiled permanent card its owner may cast for a given cost while it stays exiled.
    pub fn castable_again(&mut self, source: &Ir, path: Sym, owner: Sym, card: Sym) -> Arcs {
        let Some(cost) = castable_from_exile(source, path) else {
            return vec![];
        };
        if self.returns_hidden(card) || !self.defines(owner, card) || self.is_piece(owner, card) {
            return vec![];
        }
        let place = self
            .net
            .place(sym!("recast:{owner}:{card}"), "card", Some(owner));
        self.recasts.insert(place, (owner, card, cost));
        vec![(place, one())]
    }

    /// `_follow_target`: each variant aimed at a creature kind records the target's id and the kind that creature
    /// is in once the move is made.
    pub fn follow_target(
        &mut self,
        variants: &mut [Transition],
        decision: &Ir,
        effect: Sym,
        sides: &Set<Sym>,
        side: Sym,
    ) {
        if !decision.get("id").truthy() {
            return;
        }
        let id = text_of(decision.get("id"));
        let mut sides: Vec<Sym> = sides.iter().copied().collect();
        sides.sort();
        for t in variants {
            let Some(kind) = Some(t.told("target")).filter(|k| !k.is_null()).map(text_of) else {
                continue;
            };
            if t.provenance.has("targetId") {
                continue;
            }
            let Some(q) = sides.iter().copied().find(|s| {
                t.inputs
                    .iter()
                    .chain(&t.reads)
                    .any(|(p, _)| holds(*p, *s, kind))
            }) else {
                continue;
            };
            let on = |arcs: &Arcs| arcs.iter().any(|(p, _)| holds(*p, q, kind));
            let where_ = if effect == "gainControlPermanent" {
                let stolen = format!("bf:{side}:stolen:");
                t.outputs
                    .iter()
                    .find(|(p, _)| p.starts_with(&stolen))
                    .map(|(p, _)| (side, Sym::new(parts(*p).2)))
            } else if t.told("pumpedKind").truthy() {
                Some((q, text_of(t.told("pumpedKind")))) // pumped alone: in its pumped kind
            } else {
                // tapped, damaged, pumped: it stays; or destroyed, exiled, bounced
                (on(&t.outputs) || !on(&t.inputs)).then_some((q, kind))
            };
            t.tell("targetId", id);
            t.tell("targetKind", where_.map(|(q, kind)| Ir::tuple([q, kind])));
        }
    }

    /// Whether a creature kind of `side` passes the filter.
    fn creature_accepted(&self, side: Sym, accepted: &Ir) -> bool {
        self.sorted_kinds().iter().any(|((q, kind), info)| {
            *q == side
                && !UNKNOWN_KINDS.contains(&kind.as_str())
                && (!accepted.truthy()
                    || self.kind_accepts(
                        Some(&self.definition_of(side, *kind, info)),
                        info,
                        accepted,
                    ))
        })
    }

    /// `_noncreature_targets`: a permanent that is no creature as the target of a destroy, exile, bounce or tap. A tapped one
    /// stays, tapped: only an untapped one is worth a move.
    pub fn noncreature_targets(
        &mut self,
        base: &Transition,
        edge: &Ir,
        effect: Sym,
        sides: &Set<Sym>,
        side: Sym,
        another: bool,
    ) -> Vec<Transition> {
        let (source, by) = (self.card_def(side, who(base.card)), who(base.card));
        let path = path_of(edge);
        let found = if effect == "exilePermanent" {
            flicker(&source, path)
        } else {
            None
        };
        let mut filters = vec![edge.get("filter").clone()];
        filters.extend(tested_target(
            &source,
            path,
            &target_id(&source, path).into(),
        ));
        let mut sides: Vec<Sym> = sides.iter().copied().collect();
        sides.sort();
        let mut out = vec![];
        for q in sides {
            for (name, definition) in self.sorted_definitions(q) {
                let card = self.returned(q, name).unwrap_or(name);
                let is = |kind: &str| is_type(&definition, kind.into());
                if is("Creature")
                    || (self.is_piece(q, name) && card == name)
                    || !["Land", "Artifact", "Enchantment", "Planeswalker"]
                        .iter()
                        .any(|t| is(t))
                    || (another && q == side && name == by)
                    || filters
                        .iter()
                        .any(|w| w.truthy() && !self.matches(&definition, w))
                {
                    continue;
                }
                let mine = if q == side { ":mine" } else { "" };
                if effect == "tapPermanent" {
                    let ready = sym!("bf:{q}:{name}");
                    if self.net.has(ready) {
                        let mut t = variant(
                            base,
                            sym!("{}@{name}{mine}", base.id),
                            sym!("{} -> {name}", base.label),
                        );
                        let tapped = self.net.place(sym!("tapped:{q}:{name}"), "card", Some(q));
                        t.inputs.push((ready, one()));
                        t.outputs.push((tapped, one()));
                        t.tell("target", name);
                        t.tell("effect", effect);
                        t.tell("targetSide", q);
                        out.push(t);
                    }
                    continue;
                }
                let counts: Arcs = [("Land", "lands"), ("Artifact", "artifacts")]
                    .iter()
                    .filter(|(t, _)| is(t))
                    .map(|(_, place)| (sym!("{place}:{q}"), one()))
                    .collect();
                let zone = match effect.as_str() {
                    "exilePermanent" => "exile",
                    "returnToOwnersHand" => "hand",
                    _ => "gy",
                };
                let mut gone: Arcs = vec![(sym!("{zone}:{q}"), one())];
                if zone != "exile" {
                    gone.push((sym!("{zone}:{q}:{card}"), one()));
                }
                gone.extend(self.exile_link(base, edge, effect, q, card));
                if found.is_some() {
                    gone.extend(self.owed_from_exile(&source, path, side, by, q, card));
                }
                let again = found.as_ref().is_some_and(|f| f.step.is_none())
                    && !type_line(&definition).contains("Aura");
                if again {
                    // it never stops being counted: what its statics add while it is there stays too
                    let presence = self
                        .net
                        .cards
                        .get(&sym!("{q}:{name}"))
                        .map(|c| c.presence.clone())
                        .unwrap_or_default();
                    let its = self.card_def(q, card);
                    gone = self.enter_arcs(q, card, &its, false);
                    gone.retain(|arc| {
                        !presence.contains(arc)
                            && !arc.0.starts_with("loyalty")
                            && !arc.0.starts_with("loose:")
                    });
                }
                for zone in ["bf", "tapped"] {
                    let place = sym!("{zone}:{q}:{name}");
                    if !self.net.has(place) {
                        continue;
                    }
                    let mut t = variant(
                        base,
                        sym!("{}@{name}{}{mine}", base.id, tag(zone)),
                        sym!("{} -> {name}", base.label),
                    );
                    t.inputs.extend(
                        [(place, one()), (sym!("perms:{q}"), one())]
                            .into_iter()
                            .chain(counts.iter().copied()),
                    );
                    t.outputs.extend(gone.iter().copied());
                    t.tell("target", name);
                    t.tell("effect", effect);
                    if again {
                        t.tell("picks", card);
                    }
                    out.push(t);
                }
            }
        }
        out
    }

    /// `swap_variants`: a variant per permanent the filter keeps and per card of that player's graveyard that
    /// enters in its place. No move without both (CR 602.2b).
    pub fn swap_variants(&mut self, base: &Transition, swap: &Swap) -> Vec<Transition> {
        let mut out = vec![];
        for q in self.net.players.clone() {
            let mut leaving: Vec<(Sym, &str, Sym, Arcs, Arcs)> = vec![];
            for ((owner, kind), info) in self.sorted_kinds() {
                if owner != q || UNKNOWN_KINDS.contains(&kind.as_str()) {
                    continue;
                }
                let definition = self.definition_of(q, kind, &info);
                if !self.kind_accepts(Some(&definition), &info, &swap.leaves) {
                    continue;
                }
                let to = owner_of(q, kind);
                let buried = gone_to("gy", to, who(info.card), info.token);
                let card = info.card.filter(|c| !c.is_empty()).unwrap_or(kind);
                leaving.extend(BATTLEFIELD_ZONES.map(|zone| {
                    (
                        kind,
                        zone,
                        card,
                        vec![(sym!("creatures:{q}"), one())],
                        buried.clone(),
                    )
                }));
            }
            let cards = self.sorted_definitions(q);
            for (name, definition) in &cards {
                let is = |kind: &str| is_type(definition, kind.into());
                if is("Creature") || !self.matches(definition, &swap.leaves) {
                    continue;
                }
                let counts: Arcs = [("Land", "lands"), ("Artifact", "artifacts")]
                    .iter()
                    .filter(|(t, _)| is(t))
                    .map(|(_, place)| (sym!("{place}:{q}"), one()))
                    .collect();
                let card = self.returned(q, *name).unwrap_or(*name);
                let buried: Arcs = if self.is_piece(q, *name) && card == *name {
                    vec![]
                } else {
                    vec![(sym!("gy:{q}"), one()), (sym!("gy:{q}:{card}"), one())]
                };
                leaving.extend(
                    ["bf", "tapped"]
                        .map(|zone| (*name, zone, *name, counts.clone(), buried.clone())),
                );
            }
            let entering: Vec<&(Sym, Ir)> = cards
                .iter()
                .filter(|(name, definition)| {
                    !self.is_piece(q, *name)
                        && !is_type(definition, "Instant".into())
                        && !is_type(definition, "Sorcery".into())
                        && self.matches(definition, &swap.enters)
                })
                .collect();
            for (kind, zone, gone, counts, buried) in leaving {
                let place = sym!("{zone}:{q}:{kind}");
                if !self.net.has(place) {
                    continue;
                }
                for (name, definition) in &entering {
                    let theirs = if base.side == Some(q) { "" } else { ":theirs" };
                    let mut t = base.clone();
                    t.id = sym!("{}@{kind}{}:{name}{theirs}", base.id, tag(zone));
                    t.label = sym!("{}: {gone} for {name}", base.label);
                    t.inputs.extend(
                        [(place, one()), (sym!("perms:{q}"), one())]
                            .into_iter()
                            .chain(counts.iter().copied())
                            .chain([(sym!("gy:{q}:{name}"), one()), (sym!("gy:{q}"), one())]),
                    );
                    t.outputs.extend(buried.iter().copied());
                    t.outputs
                        .extend(self.enter_arcs(q, *name, definition, false));
                    t.tell("target", kind);
                    t.tell("effect", "sacrificePermanent");
                    t.tell("picks", sym!("{gone}+{name}"));
                    t.tell("swapped", *name);
                    out.push(t);
                }
            }
        }
        out
    }

    /// `_expand_alternatives`: the cards one choice may take from more than one player's zone, a variant per card of
    /// each. Another choice of the same move is not taken, and said.
    pub fn expand_alternatives(&mut self, base: &Transition, picks: &Picks) -> Vec<Transition> {
        let from = |p: &(Ir, Sym, Sym)| (path_of(&p.0), p.1, p.2);
        let ways: Vec<(Ir, Sym, Sym)> = picks
            .iter()
            .filter(|p| from(p) == from(&picks[0]))
            .cloned()
            .collect();
        for (_, source, target) in picks {
            if ways.len() < picks.len() && !ways.iter().any(|p| (p.1, p.2) == (*source, *target)) {
                self.said(sym!("pick:{source}->{target}:another"));
            }
        }
        if ways.len() < 2 || !matches!(ways[0].1.as_str(), "graveyard" | "exile") {
            return self.expand_picked(base, picks);
        }
        let said = self.net.unclassified.clone();
        let mut found: Map<Sym, Transition> = Map::default();
        for way in ways {
            let owner = part(text_of(way.0.get("from")), 1);
            for mut t in self.expand_picked(base, &[way]) {
                if t.id == base.id {
                    continue; // no card of that player's matches
                }
                if found.contains_key(&t.id) {
                    t.id = sym!("{}:{owner}", t.id);
                }
                found.insert(t.id, t);
            }
        }
        if found.is_empty() {
            return vec![base.clone()];
        }
        for (key, times) in &mut self.net.unclassified {
            if key.ends_with(":noMatch") {
                *times = said.get(key).copied().unwrap_or(0); // one of the players has such a card
            }
        }
        self.net.unclassified.retain(|_, times| *times > 0);
        found.into_values().collect()
    }

    /// `_expand_picked`: one variant per card the first pick may take.
    pub fn expand_picked(&mut self, base: &Transition, picks: &Picks) -> Vec<Transition> {
        let Some((edge, source, target)) = picks.first() else {
            return vec![base.clone()];
        };
        let (source, target) = (*source, *target);
        let owner = part(text_of(edge.get("from")), 1);
        let zone = match source.as_str() {
            "library" => "lib",
            "graveyard" => "gy",
            "hand" => "hand",
            "sideboard" => "side",
            _ => panic!("no zone {source}"),
        };
        let wanted = match target.as_str() {
            "lands" => "Land",
            "creatures" => "Creature",
            "artifacts" => "Artifact",
            _ => "",
        };
        let hasty = self.moved_with_haste(base, edge);
        // (the X of the move, in what the card must be)
        let x = base.told("x");
        let by_x = !x.is_null() && mentions_x(edge.get("filter"));
        let filter = if by_x {
            with_x(edge.get("filter"), x)
        } else {
            edge.get("filter").clone()
        };
        let counted = counted_value(&filter);
        let accepted = counted.as_ref().map_or(filter, |(_, rest)| rest.clone());
        let give = edge.get("give");
        let givable = if give.is_null() {
            vec![]
        } else {
            self.givable(owner, give.get("where"))
        };
        // (the top card of the library, not one a player looks for)
        let chance = zone == "lib" && {
            let moved = node(&self.card_of_move(base), &path_of(edge));
            moved.get("cards").get("decisionId").is_null()
        };
        let mut out: Vec<Transition> = vec![];
        let mut left: Vec<Sym> = vec![];
        for (name, definition) in self.sorted_definitions(owner) {
            let card = off_battlefield(&definition); // (what it is where it is picked)
            let is = |kind: &str| is_type(&card, kind.into());
            if chance && accepted.truthy() && !self.matches(&card, &accepted) {
                left.push(name);
                continue;
            }
            if (!wanted.is_empty() && !is(wanted))
                || (target == "permanents" && (is("Instant") || is("Sorcery")))
                || (accepted.truthy() && !self.matches(&card, &accepted))
                || (zone == "side" && !self.wished[&owner].contains_key(&name))
            {
                continue;
            }
            let mut t = variant(
                base,
                sym!("{}:{name}", base.id),
                sym!("{} -> {name}", base.label),
            );
            t.inputs.push((sym!("{zone}:{owner}:{name}"), one()));
            if zone != "side" {
                t.inputs.push((sym!("{zone}:{owner}"), one()));
            }
            if let Some((counter, _)) = &counted {
                // "with mana value equal to the number of charge counters on this"
                let held = self.net.place(
                    sym!("pctr:{}:{}:{counter}", who(base.side), who(base.card)),
                    "counter",
                    base.side,
                );
                let value = constant(mana_value(&definition));
                t.guards
                    .extend([Guard::ge(held, value), Guard::le(held, value)]);
            }
            if zone == "lib" && target != "library" {
                t.outputs.push((sym!("libOut:{owner}"), one()));
            }
            let controller = part(text_of(edge.get("to")), 1);
            if givable.contains(&name) {
                // cast, or left (`given_casts`)
                let waits = give.get("zone").text();
                t.outputs.push((sym!("exile:{owner}"), one()));
                for place in [sym!("{waits}:{owner}"), sym!("{waits}:{owner}:{name}")] {
                    t.outputs.push((self.rule_place(place, owner), one()));
                }
            } else if target == "exile" {
                t.outputs.push((sym!("exile:{owner}"), one()));
            } else if target == "hand" {
                t.outputs.extend([
                    (sym!("hand:{owner}:{name}"), one()),
                    (sym!("hand:{owner}"), one()),
                ]);
            } else if target == "graveyard" {
                let yard = self
                    .net
                    .place(sym!("gy:{owner}:{name}"), "card", Some(owner));
                t.outputs
                    .extend([(yard, one()), (sym!("gy:{owner}"), one())]);
            } else if target == "library" {
                t.outputs.extend([
                    (sym!("lib:{owner}:{name}"), one()),
                    (sym!("lib:{owner}"), one()),
                ]);
                let moved = node(&self.card_of_move(base), &path_of(edge));
                if *moved.get("to").get("position") == *"top" {
                    t.tell("toTop", name); // on top: the known order (`known_library_order`)
                    t.tell("shuffled", zone == "lib");
                }
            } else if controller != owner {
                // another player's card under my control: a creature of mine of a stolen kind, as the reader reads a
                // creature whose owner does not control it
                if !is_type(&definition, "Creature".into()) {
                    continue;
                }
                let (power, toughness, keywords) = match self.net.kinds.get(&(owner, name)) {
                    Some(info) => (
                        info.power,
                        info.toughness,
                        info.keywords.iter().collect::<Vec<_>>(),
                    ),
                    None => (
                        number(definition.get("power")),
                        number(definition.get("toughness")),
                        readers::keywords(&definition).into_iter().collect(),
                    ),
                };
                let stolen = register_kind(
                    &mut self.net,
                    controller,
                    sym!("stolen:{name}"),
                    power,
                    toughness,
                    keywords,
                    Some(name),
                );
                let place = if hasty { "bf" } else { "new" };
                t.outputs.extend([
                    (sym!("{place}:{controller}:{stolen}"), one()),
                    (sym!("creatures:{controller}"), one()),
                    (sym!("perms:{controller}"), one()),
                ]);
                let types: Vec<Sym> = permanent_types(&definition).into_iter().collect();
                t.outputs
                    .extend(self.enters_signal(controller, &types, Some(stolen)));
            } else {
                t.outputs
                    .extend(self.enter_arcs(owner, name, &definition, false));
                if hasty {
                    t.outputs = renamed_arcs(
                        &t.outputs,
                        &Map::from_iter([(sym!("new:{owner}:{name}"), sym!("bf:{owner}:{name}"))]),
                    );
                }
                if zone == "lib" {
                    self.found_tapped(&mut t, edge, owner, name);
                }
                self.leaves_later(&mut t, edge, controller, name);
            }
            t.tell("picks", name);
            if chance {
                t.tell("chance", true);
            }
            out.push(t);
        }
        let unpicked = |id: Sym, label: Sym| {
            let mut t = variant(base, id, label);
            t.tell("picks", Ir::Null);
            if chance {
                t.tell("chance", true);
            }
            t
        };
        if zone == "side" && !out.is_empty() {
            let mut none = base.clone(); // "you may": it takes none
            none.tell("picks", Ir::Null);
            out.push(none);
            return out;
        }
        if zone == "hand"
            && (base.is("cast") || base.is("trigger"))
            && self.may_choose_none(base, edge)
        {
            // "you may put a land card from your hand onto the battlefield": the rest is done without one
            let mut none = base.clone();
            none.tell("picks", Ir::Null);
            out.push(none);
            return out;
        }
        if out.is_empty() {
            if !by_x {
                self.said(sym!("pick:{source}->{target}:noMatch"));
            } // (else too small an X finds no card of the deck)
            return vec![base.clone()];
        }
        if zone == "gy" && base.is("trigger") {
            self.no_card_picked(base, &out, zone.into(), owner);
        }
        if zone != "lib" && mentions_x(edge.get("quantity")) {
            return self.x_picks(base, &out, owner);
        }
        if zone == "gy" && base.is("cast") {
            // the permanent enters whatever its own trigger finds there (CR 603.3d), and "you may" takes none
            let source = self.card_of_move(base);
            let path = path_of(edge);
            let rule = node(&source, path.as_str().split('.').next().unwrap_or_default());
            let trigger = rule.kind() == "triggeredAbility";
            let may = self.may_choose_none(base, edge) || trigger && optional(&rule);
            if walk_effects(rule.get("effects"))
                .iter()
                .any(|e| e.kind() == "mill")
            {
                self.said("pick:graveyard:milledFirst"); // (a card it has just milled is not picked)
            }
            if trigger || may {
                let mut none = base.clone();
                none.tell("picks", Ir::Null);
                if !may {
                    let mut names: Vec<Sym> =
                        out.iter().map(|t| text_of(t.told("picks"))).collect();
                    names.sort();
                    names.dedup();
                    none.guards.extend(
                        names
                            .iter()
                            .map(|name| Guard::le(sym!("gy:{owner}:{name}"), constant(0.0))),
                    );
                }
                out.push(none);
            }
        }
        for name in left {
            // the top card is another one: it stays there
            let mut t = unpicked(
                sym!("{}:{name}", base.id),
                sym!("{} -> {name} stays", base.label),
            );
            t.tell("picks", name);
            t.reads.push((sym!("lib:{owner}:{name}"), one()));
            out.push(t);
        }
        if zone == "lib" {
            // a library whose cards are not all known (the opponent's): a search may find one of the unknown ones; an
            // empty library: it finds nothing, and the costs are still paid
            let lib = sym!("lib:{owner}");
            if matches!(target.as_str(), "hand" | "graveyard") {
                let to = if target == "hand" { "hand" } else { "gy" };
                let named: Vec<Sym> = self
                    .sorted_definitions(owner)
                    .iter()
                    .map(|(name, _)| sym!("lib:{owner}:{name}"))
                    .filter(|place| self.net.has(*place))
                    .collect();
                let mut t = unpicked(
                    sym!("{}:unknown", base.id),
                    sym!("{} -> an unknown card", base.label),
                );
                t.inputs.push((lib, one()));
                t.guards.push(Guard::ge(
                    lib,
                    lin(1.0, named.into_iter().map(|p| (1.0, p, false)), 0.0),
                ));
                t.outputs.extend([
                    (sym!("libOut:{owner}"), one()),
                    (sym!("{to}:{owner}"), one()),
                ]);
                out.push(t);
            }
            let mut t = unpicked(
                sym!("{}:nothing", base.id),
                sym!("{} -> nothing (an empty library)", base.label),
            );
            t.guards.push(Guard::le(lib, constant(0.0)));
            out.push(t);
        }
        out
    }

    /// `_may_choose_none`: the cards the move at `edge` takes are a choice of none or more ("you may").
    fn may_choose_none(&self, base: &Transition, edge: &Ir) -> bool {
        let source = self.card_of_move(base);
        let path = path_of(edge);
        let chosen = node(&source, &path).get("cards").get("decisionId").clone();
        if chosen.is_null() {
            return false;
        }
        let rule = node(&source, path.as_str().split('.').next().unwrap_or_default());
        walk_effects(rule.get("effects"))
            .iter()
            .find(|e| e.kind() == "chooseCards" && *e.get("id") == chosen)
            .is_some_and(|choice| {
                *choice.get("minimum") == ir!({"kind": "integer", "value": 0_i64})
            })
    }

    /// `_found_tapped`: the card a search puts onto the battlefield tapped, unless the same rule untaps it on a count.
    pub fn found_tapped(&mut self, t: &mut Transition, edge: &Ir, side: Sym, name: Sym) {
        let path = path_of(edge);
        let (mover, card) = (who(t.side), who(t.card));
        let holder = if self.defines(mover, card) {
            mover
        } else {
            other(mover)
        };
        let source = self.card_def(holder, card);
        let moved = node(&source, &path);
        if !moved.get("to").get("tapped").truthy() {
            return;
        }
        let found = moved.get("cards").get("decisionId");
        let rule = node(&source, path.as_str().split('.').next().unwrap_or_default());
        let untaps = walk_effects(rule.get("effects")).into_iter().find(|e| {
            e.kind() == "conditionalEffect"
                && !found.is_null()
                && e.get("then").items().iter().any(|n| {
                    n.kind() == "untapPermanents" && n.get("objects").get("decisionId") == found
                })
        });
        let (up, down) = (sym!("bf:{side}:{name}"), sym!("tapped:{side}:{name}"));
        // (one that enters tapped by its own text is there already)
        t.outputs
            .retain(|(p, _)| ![up, down, sym!("new:{side}:{name}")].contains(p));
        t.tell(PUT_TAPPED, true);
        if let Some(untaps) = untaps {
            // the lands after the move: those there before it, one fewer sacrificed to pay for it, the one found
            let met = self.when(untaps.get("condition"), side, true);
            if let Some((met, count)) = met.and_then(|met| match met.node() {
                crate::expr::Node::Least(_, b) => {
                    b.as_lin().map(|count| (met, (count.constant, *b)))
                }
                _ => None,
            }) {
                let fewer = lin(
                    1.0 - count.0,
                    terms_of(count.1).map(|(c, p, h)| (-c, p, h)),
                    0.0,
                );
                t.outputs.extend([(up, met), (down, least(one(), fewer))]);
                return;
            }
            self.said("found:untaps");
        }
        t.outputs.push((down, one()));
    }

    /// `_leaves_later`: the creature the move at `edge` puts onto the battlefield is exiled or sacrificed at a step
    /// to come: `t` owes it (`delayed_exile_moves`).
    pub fn leaves_later(&mut self, t: &mut Transition, edge: &Ir, controller: Sym, kind: Sym) {
        let Some((step, how)) = delayed_leave(&self.card_of_move(t), path_of(edge)) else {
            return;
        };
        if !self.net.kinds.contains_key(&(controller, kind)) {
            self.said("delayed:notACreature");
            return;
        }
        t.outputs.push((
            self.rule_place(sym!("delayed:{controller}:{kind}:{step}"), controller),
            one(),
        ));
        self.delayed_exiles.insert((controller, kind, step));
        self.delayed_how.insert((controller, kind, step), how);
    }

    /// `_no_card_picked`: a trigger that picks a card from a graveyard, with no card there its filter accepts, is
    /// removed as it would be put on the stack (CR 603.3d).
    pub fn no_card_picked(
        &mut self,
        base: &Transition,
        picked: &[Transition],
        zone: Sym,
        owner: Sym,
    ) {
        let id = sym!("{}:nothing", base.id);
        let Some(trig) = base
            .inputs
            .iter()
            .find(|(p, _)| p.starts_with("trig:"))
            .copied()
        else {
            return;
        };
        if self.net.transitions.contains(id) {
            return;
        }
        let mut names: Vec<Sym> = picked.iter().map(|t| text_of(t.told("picks"))).collect();
        names.sort();
        names.dedup();
        self.net.add(Transition {
            inputs: vec![trig],
            guards: names
                .iter()
                .map(|name| Guard::le(sym!("{zone}:{owner}:{name}"), constant(0.0)))
                .collect(),
            urgent: true,
            provenance: base
                .provenance
                .with("picks", Ir::Null)
                .with("noTarget", true),
            ..Transition::new(
                id,
                &base.kind,
                base.side,
                base.card,
                sym!("{}: no card to pick, removed", base.label),
            )
        });
    }

    /// `_x_picks`: a spell that moves X chosen cards, X paid in its cost (CR 107.3, 601.2b): one cast per value of X
    /// and per multiset of X cards, the smaller X first.
    pub fn x_picks(
        &mut self,
        base: &Transition,
        singles: &[Transition],
        owner: Sym,
    ) -> Vec<Transition> {
        let per_x = text_or(self.card_of_move(base).get("manaCost"))
            .matches("{X}")
            .count();
        if per_x == 0 {
            return singles.to_vec();
        }
        let mut deck: Map<Sym, i64> = Map::default();
        for card in self.decks.get(&owner).into_iter().flatten() {
            crate::net::count(&mut deck, text_of(card.get("name")));
        }
        let picks: Vec<Sym> = singles.iter().map(|t| text_of(t.told("picks"))).collect();
        let mut out: Vec<Transition> = vec![];
        for x in 1..=MAX_X_PICKS {
            multisets(singles.len(), x, |chosen| {
                let mut names: Map<Sym, i64> = Map::default();
                chosen
                    .iter()
                    .for_each(|i| crate::net::count(&mut names, picks[*i]));
                if names
                    .iter()
                    .any(|(name, count)| *count > (*deck.get(name).unwrap_or(&1)).max(1))
                {
                    return true;
                }
                if out.len() >= MAX_X_VARIANTS {
                    return false;
                }
                let mut taken: Map<Sym, f64> = Map::default();
                let mut outputs = base.outputs.clone();
                for t in chosen.iter().map(|i| &singles[*i]) {
                    for (place, weight) in &t.inputs[base.inputs.len()..] {
                        // one card of a name, one of the zone's count
                        *taken.entry(*place).or_insert(0.0) +=
                            weight.constant().filter(|w| *w != 0.0).unwrap_or(1.0);
                    }
                    outputs.extend(&t.outputs[base.outputs.len()..]);
                }
                let paid = (per_x * x) as f64;
                let generic = match base.generic {
                    None => Some((who(base.side), constant(paid))),
                    Some((side, weight)) => Some((
                        side,
                        weight.as_lin().map_or(weight, |held| {
                            lin(held.constant + paid, held.terms.iter().copied(), held.floor)
                        }),
                    )),
                };
                names.sort_keys();
                let label: Vec<String> = names
                    .iter()
                    .map(|(name, n)| {
                        if *n == 1 {
                            name.to_string()
                        } else {
                            format!("{n}x{name}")
                        }
                    })
                    .collect();
                let label = label.join("+");
                let mut t = variant(
                    base,
                    sym!("{}:x{x}:{label}", base.id),
                    sym!("{} (X={x}) -> {label}", base.label),
                );
                t.inputs.extend(
                    taken
                        .into_iter()
                        .map(|(place, amount)| (place, constant(amount))),
                );
                (t.outputs, t.generic) = (outputs, generic);
                t.tell("x", x);
                t.tell("picks", label);
                out.push(t);
                true
            });
            if out.len() >= MAX_X_VARIANTS {
                break;
            }
        }
        out
    }

    /// `_moved_with_haste`: the card the move at `edge` puts onto the battlefield gains haste from the same ability.
    pub fn moved_with_haste(&mut self, base: &Transition, edge: &Ir) -> bool {
        let path = path_of(edge);
        let side = base
            .side
            .unwrap_or_else(|| part(text_of(edge.get("from")), 1));
        let definition = self.card_def(side, who(base.card));
        let moved = node(&definition, &path);
        let bind = moved.get("bind");
        let rule = node(
            &definition,
            path.as_str().split('.').next().unwrap_or_default(),
        );
        bind.truthy()
            && walk(rule.get("effects")).iter().any(|e| {
                e.kind() == "grantKeyword"
                    && *e.get("keyword") == *"haste"
                    && e.get("object").get("binding") == bind
            })
    }

    /// `blank_moves`: moves on a creature that lost its abilities by an attack trigger the game never offers.
    pub fn blank_moves(&mut self) {
        let timed: Map<(Sym, Sym), Kind> = self
            .kinds_now()
            .into_iter()
            .filter(|(_, info)| info.blank)
            .collect();
        if timed.is_empty() {
            return;
        }
        for t in self.net.transitions.all() {
            let sorcery = sym!("window:sorcery:{}", who(t.side));
            let slow = t.reads.iter().any(|(p, _)| *p == sorcery)
                || t.guards
                    .iter()
                    .any(|g| g.place == sorcery && g.op == Op::Ge);
            let never = t
                .inputs
                .iter()
                .chain(&t.reads)
                .chain(&t.outputs)
                .any(|(place, _)| {
                    let (zone, q, kind) = parts(*place);
                    BATTLEFIELD_ZONES.contains(&zone)
                        && place.matches(':').count() >= 2
                        && timed.get(&(q.into(), kind.into())).is_some_and(|info| {
                            (zone == "atk" && !info.may_attack.unwrap_or(true))
                                || (slow
                                    && info
                                        .turn_of
                                        .flatten()
                                        .is_some_and(|turn| Some(turn) != t.side))
                        })
                });
            if never {
                self.net.transitions.remove(t.id);
            }
        }
    }

    /// `self_pumps`: a pump on the ability's own creature until end of turn, and counters it puts on itself or
    /// takes off.
    pub fn self_pumps(&mut self, t: &mut Transition, side: Sym, name: Sym, rule: &Ir) {
        if !self.net.kinds.contains_key(&(side, name)) {
            return;
        }
        let holder = sym!("{side}:{name}");
        let (boost, tough) = (sym!("boost:{side}:{name}"), sym!("tough:{side}:{name}"));
        let (plus, minus) = (sym!("ctr:{side}:{name}"), sym!("mctr:{side}:{name}"));
        let counters = sym!("counters:{side}");
        for effect in rule.get("effects").items() {
            let count = effect.get("count");
            let doubled = count.kind() == "counterCountOf"
                && *count.get("counter") == *"+1/+1"
                && count.get("object").kind() == "self";
            let on_itself = effect.get("permanent").kind() == "self";
            let sized = matches!(effect.get("counter").text(), "+1/+1" | "-1/-1");
            let grown = *effect.get("counter") == *"+1/+1";
            if effect.kind() == "putCounters"
                && on_itself
                && grown
                && (count.kind() == "countEventsThisTurn" || doubled)
            {
                // as many +1/+1 counters as something counts as it resolves
                let held = self.rule_place(plus, side);
                let now = if doubled {
                    tok(held)
                } else {
                    self.scope = Some((side, name));
                    let now = self.quantity(count, side);
                    self.scope = None;
                    now
                };
                t.outputs.retain(|arc| arc.0 != counters);
                t.tell("selfPump", holder);
                t.outputs.extend([(boost, now), (tough, now), (held, now)]);
                continue;
            }
            if effect.kind() == "putCounters" && on_itself && sized && count.kind() == "integer" {
                // +1/+1 (or -1/-1) counters on itself: its kind's lasting bonus, in place of the side's counter count
                let amount = number(count.get("value")) * if grown { 1.0 } else { -1.0 };
                if let Some(at) = t.outputs.iter().position(|arc| arc.0 == counters) {
                    t.outputs.remove(at);
                }
                t.tell("selfPump", holder);
                if amount < 0.0 {
                    self.shrunk.insert((side, name)); // it may leave itself no toughness
                }
                t.outputs.extend([
                    (boost, carried_const(amount)),
                    (tough, carried_const(amount)),
                ]);
                let held = self.rule_place(if amount > 0.0 { plus } else { minus }, side);
                t.outputs
                    .push((held, constant(if amount > 0.0 { amount } else { -amount })));
                continue;
            }
            if effect.kind() == "removeCounters" && on_itself && sized {
                // those it has, one or more at a time: its size grows back (or shrinks)
                let off = number(if count.is_map() {
                    count.get("value")
                } else {
                    count
                });
                let held = self.rule_place(if grown { plus } else { minus }, side);
                let gone = least(constant(off), tok(held));
                let changed = if grown {
                    lin(0.0, [(-1.0, held, false)], -off)
                } else {
                    gone
                };
                t.inputs.retain(|arc| arc.0 != counters);
                t.inputs.push((held, gone));
                t.outputs.extend([(boost, changed), (tough, changed)]);
                t.tell("selfPump", holder);
                if grown {
                    self.shrunk.insert((side, name));
                }
                continue;
            }
            if effect.kind() != "modifyPowerToughness"
                || effect.get("object").kind() != "self"
                || !effect.get("duration").truthy()
            {
                continue;
            }
            let values = [effect.get("power"), effect.get("toughness")];
            if values.iter().any(|v| v.kind() != "integer") {
                self.said("selfPump:notConstant");
                continue;
            }
            let [power, toughness] = values.map(|v| carried_const(number(v.get("value"))));
            if let Some(at) = t
                .outputs
                .iter()
                .position(|arc| arc.0 == sym!("powerEot:{side}"))
            {
                t.outputs.remove(at);
            }
            t.outputs.extend([
                (sym!("boostEot:{side}:{name}"), power),
                (sym!("toughEot:{side}:{name}"), toughness),
            ]);
            t.tell("selfPump", holder);
        }
    }

    /// `copies_aimed`: a spell or an ability that makes a token copy of a target cannot be used with nothing to target (CR 601.2c,
    /// 602.2b). The copy is not made (`declared`), so its move names no creature: it asks that one it may target is there.
    /// Only for a filter that creatures alone pass: a permanent of another type is of no kind.
    pub fn copies_aimed(&mut self) {
        let copies =
            |node: &Ir| node.kind() == "copyOf" && node.get("object").kind() == "chosenTarget";
        if !self.any_card(|card| card.get("rules").walk().into_iter().any(copies)) {
            return;
        }
        for t in self.net.transitions.all() {
            let Some(side) = t.side.filter(|_| t.is("activate") || t.is("cast")) else {
                continue;
            };
            let definition = self.card_of_move(&t);
            let rules = self.rules_of_move(&t);
            for (path, made) in effect_paths(definition.get("rules"), "rules".into()) {
                let rule = path.as_str().split('.').next().unwrap_or_default();
                if !copies(&made) || !rules.contains(&node(&definition, rule)) {
                    continue;
                }
                let Some(decision) = target_decision(&definition, path, &["object".into()]) else {
                    continue;
                };
                let candidates = decision.get("candidates");
                let accepted = candidates.get("where");
                let least_of = decision.find("minimum").map_or(1.0, number);
                let others =
                    ir!({"name": "", "typeLine": "Artifact Enchantment Land Planeswalker Battle"});
                if decision.get("condition").truthy()
                    || least_of != 1.0
                    || candidates.kind() != "permanents"
                    || !accepted.truthy()
                    || self.matches(&others, accepted)
                {
                    continue;
                }
                let whose = target_controllers(&definition, path);
                let mut there: Vec<Sym> = vec![];
                for ((q, kind), info) in self.sorted_kinds() {
                    let own = q == side;
                    let named = !UNKNOWN_KINDS.contains(&kind.as_str());
                    let shown = self.definition_of(q, kind, &info);
                    if !whose.contains(&Sym::from(if own { "own" } else { "foe" }))
                        || named && !self.kind_accepts(Some(&shown), &info, accepted)
                        || own && candidates.get("excludeSource").truthy() && info.card == t.card
                        || info.keywords.has("shroud")
                        || !own && info.keywords.has("hexproof")
                    {
                        continue;
                    }
                    there.extend(in_play_places(&self.net, q, kind)); // (in combat too, blocked or not)
                }
                let asked = match there.split_first() {
                    Some((first, rest)) => {
                        let rest = rest.iter().map(|p| (-1.0, *p, false));
                        Guard::ge(*first, lin(1.0, rest, -BIG_GUARD))
                    }
                    None => Guard::ge(sym!("perms:{side}"), constant(BIG_GUARD)),
                };
                self.at(t.id).guards.push(asked);
            }
        }
    }

    /// `targeted_pumps`: "target creature you control gets +X/+Y until end of turn", one move per creature kind of
    /// theirs and place the creature is in, in place of the side-wide power the edge gave.
    pub fn targeted_pumps(&mut self) {
        for t in self.net.transitions.all() {
            let Some(side) = t.side else { continue };
            if t.told("grant").truthy() || t.told("selfPump").truthy() {
                continue;
            }
            let wide: Arcs = t
                .outputs
                .iter()
                .filter(|(p, w)| *p == sym!("powerEot:{side}") && w.constant().is_some())
                .copied()
                .collect();
            let [wide] = wide[..] else { continue };
            let found = self.rules_of_move(&t);
            let mut pump: Option<(f64, f64)> = None;
            for r in &found {
                let decisions = r.get("declaration").get("decisions").items();
                for e in r.get("effects").items() {
                    let target = e.get("object");
                    if e.kind() != "modifyPowerToughness"
                        || !e.get("duration").truthy()
                        || target.kind() != "chosenTarget"
                    {
                        continue;
                    }
                    let id = text_of(target.get("id"));
                    let decision = decisions
                        .iter()
                        .rfind(|d| d.is_map() && text_of(d.get("id")) == id)
                        .unwrap_or(&Ir::Null);
                    let controller = decision.get("candidates").get("controller");
                    let values = [e.get("power"), e.get("toughness")];
                    if controller.kind() == "controllerOf"
                        && controller.get("object").kind() == "self"
                        && values.iter().all(|v| v.kind() == "integer")
                    {
                        pump = Some((
                            number(values[0].get("value")),
                            number(values[1].get("value")),
                        ));
                    }
                }
            }
            let Some(pump) = pump.filter(|pump| wide.1.constant() == Some(pump.0)) else {
                continue;
            };
            let mut kinds: Vec<Sym> = self
                .net
                .kinds
                .keys()
                .filter(|(q, kind)| {
                    *q == side
                        && !UNKNOWN_KINDS.contains(&kind.as_str())
                        && !kind.starts_with("token:")
                })
                .map(|(_, kind)| *kind)
                .collect();
            kinds.sort();
            if kinds.is_empty() {
                continue;
            }
            self.net.transitions.remove(t.id);
            let kept: Arcs = t
                .outputs
                .iter()
                .filter(|arc| **arc != wide)
                .copied()
                .collect();
            for kind in kinds {
                let info = self.net.kinds[&(side, kind)].clone();
                let provenance = t.provenance.with("target", kind).with("pumped", kind);
                for mut made in self.pump_variants(
                    &t,
                    side,
                    kind,
                    &info,
                    pump,
                    &kept,
                    (sym!("{}@pump:{kind}", t.id), "".into()),
                    &provenance,
                ) {
                    // its resets and transfers kept (`_pump_variants` makes a target's variant)
                    (made.resets, made.transfers) = (t.resets.clone(), t.transfers.clone());
                    self.net.add(made);
                }
            }
        }
    }

    /// `self_pumps_shared`: a creature's pump or counters on itself go on its kind, whose bonus places are one
    /// creature's bonus: with N creatures of the kind, one creature's +X is +X/N on each.
    pub fn self_pumps_shared(&mut self) {
        const FAMILIES: [&str; 4] = ["boostEot", "toughEot", "boost", "tough"];
        for id in self.net.transitions.ids() {
            let t = self.net.transitions.listed(id).expect("listed").clone();
            let holder = t.told("selfPump");
            if !holder.truthy() {
                continue;
            }
            let holder = text_of(holder);
            let (side, name) = holder.as_str().split_once(':').expect("side:kind");
            let (side, name) = (Sym::new(side), Sym::new(name));
            // the kind the bonus goes on: the creature's own, or the kind a keyword it gains moves it to
            let name = t
                .outputs
                .iter()
                .map(|(p, _)| (p.matches(':').count(), parts(*p)))
                .find(|(colons, (zone, q, _))| {
                    *colons >= 2 && FAMILIES.contains(zone) && side == **q
                })
                .map_or(name, |(_, (_, _, kind))| kind.into());
            let mut own = FAMILIES.map(|zone| sym!("{zone}:{side}:{name}"));
            let zones: Vec<Sym> = BATTLEFIELD_ZONES
                .iter()
                .chain(&["struck", "done"])
                .map(|zone| sym!("{zone}:{side}:{name}"))
                .filter(|place| self.net.has(*place))
                .collect();
            let Some((&first, others)) = zones.split_first() else {
                continue;
            };
            let rest =
                |constant: f64| lin(constant, others.iter().map(|z| (-1.0, *z, false)), -1e9);
            let there = |arcs: &Arcs| {
                arcs.iter()
                    .any(|(p, _)| BATTLEFIELD_ZONES.contains(&zone_of(p)) && holds(*p, side, name))
            };
            let joins = there(&t.outputs) && !there(&t.inputs);
            let shared_by = |t: &Transition, n: usize, last: bool| {
                let mut guards = t.guards.clone();
                guards.push(Guard::ge(first, rest(n as f64)));
                if !last {
                    guards.push(Guard::le(first, rest(n as f64)));
                }
                guards
            };
            if joins {
                // it joins N creatures of the kind: each bonus place, their average, becomes (N * b + its own) / (N + 1)
                let given: Map<Sym, f64> = t
                    .outputs
                    .iter()
                    .filter(|(p, _)| own.contains(p))
                    .map(|(p, w)| (*p, w.constant().unwrap_or(0.0)))
                    .collect();
                let kept: Arcs = t
                    .outputs
                    .iter()
                    .filter(|(p, _)| !own.contains(p))
                    .copied()
                    .collect();
                own.sort();
                self.net
                    .transitions
                    .get_mut(id)
                    .expect("listed")
                    .guards
                    .push(Guard::le(first, rest(0.0))); // the first of its kind
                for n in 1..SELF_PUMP_COPIES {
                    let whole = (n + 1) as f64;
                    let mut made = (*t).clone();
                    made.id = sym!("{id}@joins{n}");
                    made.label = sym!("{} (joining {n} of its kind)", t.label);
                    made.outputs = kept.clone();
                    made.outputs.extend(
                        own.iter()
                            .filter(|p| self.net.has(**p) || given.contains_key(*p))
                            .map(|p| {
                                (
                                    *p,
                                    lin(
                                        given.get(p).copied().unwrap_or(0.0) / whole,
                                        [(-1.0 / whole, *p, false)],
                                        -1e9,
                                    ),
                                )
                            }),
                    );
                    made.guards = shared_by(&t, n, n == SELF_PUMP_COPIES - 1);
                    made.tell("joins", n);
                    self.net.add(made);
                }
                continue;
            }
            self.net
                .transitions
                .get_mut(id)
                .expect("listed")
                .guards
                .push(Guard::le(first, rest(1.0))); // alone (or gone)
            for n in 2..=SELF_PUMP_COPIES {
                let mut made = (*t).clone();
                made.id = sym!("{id}@copies{n}");
                made.label = sym!("{} ({n} of its kind)", t.label);
                for (place, weight) in &mut made.outputs {
                    if let Some(value) = weight.constant().filter(|_| own.contains(place)) {
                        *weight = carried_const(value / n as f64);
                    }
                }
                made.guards = shared_by(&t, n, n == SELF_PUMP_COPIES);
                made.tell("copies", n);
                self.net.add(made);
            }
        }
    }
}
