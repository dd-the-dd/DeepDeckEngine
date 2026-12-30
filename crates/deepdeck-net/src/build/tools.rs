//! What lot B's files share: places taken apart, arcs dropped, variants made, cards and kinds looked up.

pub use super::combat_moves::{one, rest_after, rest_of, terms_of, tok};
use super::core::Builder;
use crate::cards::readers::node_at;
use crate::net::Family;
use crate::zones::PRIORITY_MOVES;
use crate::{Arcs, Guard, Ir, Kind, Sym, Transition, constant, sym};
use std::sync::Arc;

/// Where what is said of no card in particular is listed.
pub const THE_DECKS: &str = "(the decks)";

/// `str(x)` of a name that may be None.
pub fn who(name: Option<Sym>) -> Sym {
    name.unwrap_or_else(|| "None".into())
}
/// `str(x)` of a value, as a name.
pub fn text_of(value: &Ir) -> Sym {
    value.sym().unwrap_or_else(|| value.py_str().into())
}
/// `str(x or "")`.
pub fn text_or(value: &Ir) -> Sym {
    if value.truthy() {
        text_of(value)
    } else {
        "".into()
    }
}
/// `place.split(':', 2)`: the zone, the side and the rest; "" for what is missing.
pub fn parts(place: Sym) -> (&'static str, &'static str, &'static str) {
    place.parts()
}
/// `place.split(':')[n]`; "" when missing.
pub fn part(place: Sym, n: usize) -> Sym {
    place.as_str().split(':').nth(n).unwrap_or_default().into()
}
/// `place.split(':', 2)[1:] == [side, kind]`.
pub fn holds(place: Sym, side: Sym, kind: Sym) -> bool {
    let (_, q, rest) = parts(place);
    side == *q && kind == *rest && place.colons() >= 2
}
/// `'' if zone == 'bf' else '@' + zone`.
pub fn tag(zone: &str) -> String {
    if zone == "bf" {
        String::new()
    } else {
        format!("@{zone}")
    }
}
/// `str(edge.get("provenance", {}).get("path", ""))`.
pub fn path_of(edge: &Ir) -> Sym {
    edge.get("provenance")
        .find("path")
        .map_or_else(|| "".into(), text_of)
}
/// `r"rules\[(\d+)\]"` at the start of a path: its number, and how long it is.
pub fn rule_at(path: &str) -> Option<(i64, usize)> {
    let inner = path.strip_prefix("rules[")?;
    let end = inner.find(']')?;
    let digits = &inner[..end];
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| (digits.parse().unwrap_or(0), "rules[]".len() + end))
}
/// `r"rules\[(\d+)\]\.effects\[\d+\]"` at the start of a path: (rule number, the rule's path, the effect's).
pub fn effect_at(path: &str) -> Option<(i64, &str, &str)> {
    let (number, length) = rule_at(path)?;
    let inner = path[length..].strip_prefix(".effects[")?;
    let end = inner.find(']')?;
    if end == 0 || !inner[..end].bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((
        number,
        &path[..length],
        &path[..length + ".effects[]".len() + end],
    ))
}
/// `_node_at(definition.get("rules"), path)`.
pub fn node(definition: &Ir, path: &str) -> Ir {
    node_at(definition.get("rules"), path.into())
}
/// The arcs without the first one equal to `gone` (Python compares by identity: `arc is not face`).
pub fn less(arcs: &Arcs, gone: Option<(Sym, crate::Expr)>) -> Arcs {
    let mut out = arcs.clone();
    if let Some(at) = gone.and_then(|gone| out.iter().position(|arc| *arc == gone)) {
        out.remove(at);
    }
    out
}
/// An arc noted as the ability was read, as `t` has it: `chosen_variants` wrote the number chosen in its place.
pub fn as_numbered(t: &Transition, arc: (Sym, crate::Expr)) -> (Sym, crate::Expr) {
    let Some(n) = t.told("chosen").num() else {
        return arc;
    };
    if t.outputs.contains(&arc) || t.inputs.contains(&arc) {
        return arc;
    }
    let numbers = arc.1.reads().into_iter();
    let numbers = numbers.filter(|p| p.starts_with("bound:chosen:"));
    let stats = numbers
        .map(|p| (p, constant(n)))
        .collect::<crate::Map<_, _>>();
    (arc.0, arc.1.bound_to(&stats))
}
/// `Transition(id, base.kind, base.side, base.card, label, ...)` with the base's inputs, reads, guards, outputs,
/// generic cost, most fires and provenance: no reset, transfer, urgency nor batch.
pub fn variant(base: &Transition, id: Sym, label: Sym) -> Transition {
    Transition {
        id,
        label,
        resets: vec![],
        transfers: vec![],
        urgent: false,
        priority: 0,
        batch: false,
        ..base.clone()
    }
}
/// `card.get("typeLine") or ""`.
pub fn type_line(definition: &Ir) -> Sym {
    text_or(definition.get("typeLine"))
}

/// What a trigger does: what it takes, what it gives, what it picks (`effect_arcs`).
pub type Entry = (Arcs, Arcs, Vec<(Ir, Sym, Sym)>);

/// `Guard(place, "<=", const(0))`.
pub fn none_in(place: impl Into<Sym>) -> Guard {
    Guard::le(place, constant(0.0))
}
/// `Guard(place, ">=", const(1))`.
pub fn some_in(place: impl Into<Sym>) -> Guard {
    Guard::ge(place, one())
}
/// `Guard(place, "<=", const(0), ORDER)`.
pub fn waits_for(place: impl Into<Sym>) -> Guard {
    none_in(place).family(Family::Order)
}

impl Builder {
    /// A listed move, to change.
    pub fn at(&mut self, id: Sym) -> &mut Transition {
        self.net.transitions.get_mut(id).expect("a listed move")
    }
    /// No step ends and nobody has priority while one of `waits` does not hold.
    pub fn nobody_before(&mut self, waits: &[Guard]) {
        for id in if waits.is_empty() {
            vec![]
        } else {
            self.net.transitions.ids()
        } {
            let t = self.at(id);
            if t.is("pass") || (PRIORITY_MOVES.contains(&t.kind.as_str()) && t.side.is_some()) {
                t.guards.extend(waits);
            }
        }
    }
    /// The rule a move's path names; for a cast (its path is its mana cost), the card's spell abilities.
    pub fn rules_of_move(&self, t: &Transition) -> Vec<Ir> {
        let card = self.card_of_move(t);
        let rule = node_at(card.get("rules"), text_or(t.told("path")));
        if rule.has("effects") {
            vec![rule]
        } else if t.is("cast") {
            card.get("rules")
                .items()
                .iter()
                .filter(|r| r.kind() == "spellAbility")
                .cloned()
                .collect()
        } else {
            vec![]
        }
    }
    /// `self.definitions.get(side, {}).get(name) or {}`.
    pub fn card_def(&self, side: Sym, name: Sym) -> Ir {
        self.definitions
            .get(&side)
            .and_then(|cards| cards.get(&name))
            .cloned()
            .unwrap_or_else(Ir::empty)
    }
    /// Whether a card of either side is one of these: a pass about none of the cards goes through no move.
    pub fn any_card(&self, is: impl Fn(&Ir) -> bool) -> bool {
        self.definitions.values().flat_map(|d| d.values()).any(is)
    }
    /// The card of a move: `self.definitions.get(str(t.side), {}).get(str(t.card)) or {}`.
    pub fn card_of_move(&self, t: &Transition) -> Ir {
        self.card_def(who(t.side), who(t.card))
    }
    /// `self.definitions.get(side, {}).items()`.
    pub fn cards_of(&self, side: Sym) -> Vec<(Sym, Ir)> {
        self.definitions
            .get(&side)
            .into_iter()
            .flatten()
            .map(|(name, card)| (*name, card.clone()))
            .collect()
    }
    /// `list(self.net.kinds.items())`.
    pub fn kinds_now(&self) -> Vec<((Sym, Sym), Kind)> {
        self.net
            .kinds
            .iter()
            .map(|(key, info)| (*key, info.clone()))
            .collect()
    }
    /// `name in self.pieces.get(side, set())`.
    pub fn is_piece(&self, side: Sym, name: Sym) -> bool {
        self.pieces
            .get(&side)
            .is_some_and(|held| held.contains(&name))
    }
    /// `self.returned_as.get(side, {}).get(name)`.
    pub fn returned(&self, side: Sym, name: Sym) -> Option<Sym> {
        self.returned_as
            .get(&side)
            .and_then(|held| held.get(&name))
            .copied()
    }
    /// `net.place(id, "rule", side)`.
    pub fn rule_place(&mut self, id: Sym, side: Sym) -> Sym {
        self.net.place(id, "rule", Some(side))
    }
    /// What keeps this spell from being countered while it holds: nothing for a spell that can always be countered, None
    /// for one that never can.
    pub fn uncountered_by(&self, side: Sym, card: Sym) -> Option<Vec<Sym>> {
        let mut out = vec![];
        for held in self.net.uncounterable.iter().filter(|u| u.side == side) {
            let is_it = held.card.map_or_else(
                || {
                    self.defined(side, card)
                        .is_some_and(|d| self.matches(d, &held.where_))
                },
                |own| own == card,
            );
            if is_it {
                out.push(held.place?);
            }
        }
        Some(out)
    }

    /// `self.net.unclassified[key] += 1`, and the same of the card it is said of, among what the net does not read of it
    /// (`build_petri_net` keeps there what stands once the net is whole), alone and with the rule it is in when that is
    /// known. `THE_DECKS`: the card is not known here. A pick with no card to take in these decks (`:noMatch`) is no loss.
    pub fn said(&mut self, key: impl Into<Sym>) {
        let key: Sym = key.into();
        crate::net::count(&mut self.net.unclassified, key);
        let scope = self.scope.map(|(_, name)| name);
        let card = self.reading.map(|(card, _)| card).or(scope);
        let held = self
            .net
            .unread
            .entry(card.unwrap_or_else(|| THE_DECKS.into()));
        let held = held.or_default();
        if !held.contains(&key) {
            held.push(key);
        }
        let Some((card, rule)) = self.reading.filter(|(_, rule)| *rule >= 0) else {
            return;
        };
        if key.ends_with(":noMatch") {
            return;
        }
        let part = sym!("{key}@rules[{rule}]");
        if !self.unread_parts.contains(&(card, part)) {
            self.unread_parts.push((card, part));
        }
    }
    /// What is said unread from now on is about this rule of `name` (-1: about the whole card), told under the card a face
    /// or an adventure is of.
    pub fn now_reading(&mut self, side: Sym, name: Sym, rule: i64) {
        let whole = [&self.faces, &self.adventures]
            .into_iter()
            .find_map(|held| held.get(&side).and_then(|held| held.get(&name)));
        let turned = self
            .defined(side, name)
            .and_then(|d| d.get("transformedFrom").sym());
        self.reading = Some((whole.copied().or(turned).unwrap_or(name), rule));
    }
    /// `self.target_bases.get(id)`: the untargeted move, as it is listed now when it is one of the net's (Python
    /// holds the same object in both).
    pub fn base_of(&self, id: Sym) -> Option<Arc<Transition>> {
        let base = self.target_bases.get(&id)?;
        let listed = if self.own_bases.contains_key(&id) {
            None
        } else {
            self.net.transitions.listed(base.id)
        };
        Some(listed.unwrap_or(base).clone())
    }
    /// `self.target_bases[made] = self.target_bases[from]`.
    pub fn same_base(&mut self, made: Sym, from: Sym) {
        if let Some(base) = self.target_bases.get(&from).cloned() {
            self.target_bases.insert(made, base);
            if let Some(own) = self.own_bases.get(&from).copied() {
                self.own_bases.insert(made, own);
            }
        }
    }
    pub fn own_base(&self) -> u32 {
        self.own_bases.values().max().map_or(0, |last| last + 1)
    }
    /// `self.target_bases.get(id) is self.target_bases[of]`.
    pub fn shares_base(&self, id: Sym, of: Sym) -> bool {
        let key = |id: Sym| {
            self.target_bases
                .get(&id)
                .map(|base| (base.id, self.own_bases.get(&id)))
        };
        key(id).is_some() && key(id) == key(of)
    }
    /// Once the moves `expand_targets` made are listed: a base whose id names another object in the net (the move was
    /// made anew, with its chosen player, before it was added) is its own; what changes the listed one leaves it as it was.
    pub fn settle_bases(&mut self) {
        let mut own: crate::Map<*const Transition, u32> = crate::Map::default();
        for id in std::mem::take(&mut self.fresh_bases) {
            let Some(base) = self.target_bases.get(&id).cloned() else {
                continue;
            };
            if self.own_bases.contains_key(&id)
                || self
                    .net
                    .transitions
                    .listed(base.id)
                    .is_none_or(|t| **t == *base)
            {
                continue;
            }
            let next = self.own_base();
            let n = *own.entry(Arc::as_ptr(&base)).or_insert(next);
            self.own_bases.insert(id, n);
        }
    }
    /// `{zone}:{side}:{kind}` arcs of one token.
    pub fn arc(zone: &str, side: Sym, kind: Sym) -> (Sym, crate::Expr) {
        (sym!("{zone}:{side}:{kind}"), one())
    }
}
