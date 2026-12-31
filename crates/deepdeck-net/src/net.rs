//! `petri_net.py`: `Place`, `Guard`, `Transition`, `PetriNet`, and the helpers on arcs and guards.

use crate::build::commanders::one_less;
use crate::expr::{self, Expr, Node, constant};
use crate::ir::Ir;
use crate::kinds::Kind;
use crate::marking::{Marking, Over, Tokens};
use crate::moves::Moves;
use crate::pynum::pymin;
use crate::stop::{Breath, Stop, raise};
use crate::sym;
use crate::sym::Sym;
use crate::zones::COLORS;
use crate::{Map, Set};
use rustc_hash::FxHashMap;
use std::sync::Arc;

pub const SCHEMA: &str = "deepdeck-effect-graph/v2";
/// A bound no count reaches, for a guard's right side that may go below zero.
pub const BIG_GUARD: f64 = 1e6;
/// The places a move that approximates the rules fills.
pub const APPROX_PREFIX: &str = "approx";
pub const GENERIC_FIRST: &str = "@gen:";
pub const NAMING: &str = "#naming:";

/// `(place, weight)`.
pub type Arcs = Vec<(Sym, Expr)>;

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub id: Sym,
    pub kind: Sym,
    pub side: Option<Sym>,
    pub label: Sym,
    /// A conserved place's tokens are spent: the relaxation budgets them.
    pub conserved: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Op {
    Ge,
    Le,
}
impl Op {
    pub fn text(self) -> &'static str {
        if self == Self::Ge { ">=" } else { "<=" }
    }
}

/// What the relaxation makes of a guard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Family {
    /// Kept by the relaxation.
    Structural,
    /// A hoser's inhibitor: the relaxation ignores it.
    Prohibition,
    /// It only puts moves in order: the relaxation ignores it.
    Order,
}
impl Family {
    pub fn text(self) -> &'static str {
        match self {
            Self::Structural => "structural",
            Self::Prohibition => "prohibition",
            Self::Order => "order",
        }
    }
}

/// `place >= rhs` or `place <= rhs`.
///
/// Python fills the right side of some guards at the end of the build, in place, on the object the
/// variants of a move share. Here such a guard holds a ticket (`late`), copied with it, and the build
/// ends with `PetriNet::settle_guards`. A guard built anew from its parts (`Guard(...)` in Python, a
/// renamed or bound one) is a new object there: give it `late: None`, as `ge`/`le`/`renamed` do.
#[derive(Clone, Copy, Debug)]
pub struct Guard {
    pub place: Sym,
    pub rhs: Expr,
    pub op: Op,
    pub family: Family,
    pub late: Option<u32>,
}
impl PartialEq for Guard {
    fn eq(&self, other: &Self) -> bool {
        (self.place, self.rhs, self.op, self.family)
            == (other.place, other.rhs, other.op, other.family)
    }
}
impl Eq for Guard {}
impl std::hash::Hash for Guard {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (self.place, self.rhs, self.op, self.family).hash(state);
    }
}
impl Guard {
    pub fn new(place: impl Into<Sym>, op: Op, rhs: Expr, family: Family) -> Self {
        Self {
            place: place.into(),
            rhs,
            op,
            family,
            late: None,
        }
    }
    /// `Guard(place, ">=", rhs)`.
    pub fn ge(place: impl Into<Sym>, rhs: Expr) -> Self {
        Self::new(place, Op::Ge, rhs, Family::Structural)
    }
    /// `Guard(place, "<=", rhs)`.
    pub fn le(place: impl Into<Sym>, rhs: Expr) -> Self {
        Self::new(place, Op::Le, rhs, Family::Structural)
    }
    pub fn family(mut self, family: Family) -> Self {
        self.family = family;
        self
    }
    /// `Guard(place, g.op, rhs, g.family)`: another object.
    pub fn renamed(&self, place: Sym, rhs: Expr) -> Self {
        Self::new(place, self.op, rhs, self.family)
    }
    pub fn holds<M: Tokens + ?Sized>(&self, marking: &M) -> bool {
        let (left, right) = (marking.tokens(self.place), self.rhs.value(marking));
        if self.op == Op::Ge {
            left >= right
        } else {
            left <= right
        }
    }
    pub fn repr(&self) -> String {
        format!(
            "Guard(place={}, op='{}', rhs={}, family='{}')",
            crate::pynum::str_repr(&self.place),
            self.op.text(),
            self.rhs.repr(),
            self.family.text()
        )
    }
}

/// Which writing of a net's creature states a move is of (`shields::grow`): none for one written for no state. It is not part
/// of what the move does: two moves that differ only by it are equal.
#[derive(Clone, Copy, Default)]
pub struct Age(pub Option<u32>);
impl PartialEq for Age {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl std::fmt::Debug for Age {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("_")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Transition {
    pub id: Sym,
    pub kind: Sym,
    pub side: Option<Sym>,
    pub card: Option<Sym>,
    pub label: Sym,
    pub inputs: Arcs,
    pub reads: Arcs,
    pub guards: Vec<Guard>,
    pub outputs: Arcs,
    pub resets: Vec<Sym>,
    pub transfers: Vec<(Sym, Sym)>,
    /// (side, amount): the generic part of a mana cost, also taken from the colour places.
    pub generic: Option<(Sym, Expr)>,
    pub max_fires: Option<i64>,
    /// Only when no other move that takes a token of this place can be made: what becomes of a trigger that can do nothing
    /// (CR 603.3d).
    pub last_resort: Option<Sym>,
    pub urgent: bool,
    /// Among urgent transitions, the higher fire first.
    pub priority: i32,
    /// Fired once per identical token of a kind: the k firings of one step are one choice.
    pub batch: bool,
    /// A mapping (`Ir::Map`).
    pub provenance: Ir,
    /// What an activated ability takes and gives as its cost: paid as it is activated, and so even if it is countered
    /// (CR 601.2h, 602.2b). The rest is its effect. None: the builder did not tell them apart.
    pub paid: Option<Arc<Paid>>,
    pub age: Age,
}

/// The arcs of a move that pay its cost, but for its mana: mana always pays a cost, and how is chosen later.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paid {
    pub inputs: Arcs,
    pub outputs: Arcs,
}

impl Paid {
    /// The arcs of a cost, its mana left out.
    pub fn of(inputs: &[(Sym, Expr)], outputs: &[(Sym, Expr)]) -> Self {
        let kept = |arcs: &[(Sym, Expr)]| -> Arcs {
            let mana = |p: &Sym| p.starts_with("mana:");
            arcs.iter().filter(|(p, _)| !mana(p)).copied().collect()
        };
        Self {
            inputs: kept(inputs),
            outputs: kept(outputs),
        }
    }
}

impl Transition {
    /// `Transition(id, kind, side, card, label)`, the rest empty. A copy with changes, Python's
    /// `replace(t, id=..., inputs=...)`, is `Transition { id, inputs, ..t.clone() }`.
    pub fn new(
        id: impl Into<Sym>,
        kind: &str,
        side: Option<Sym>,
        card: Option<Sym>,
        label: impl Into<Sym>,
    ) -> Self {
        Self {
            id: id.into(),
            kind: kind.into(),
            side,
            card,
            label: label.into(),
            inputs: vec![],
            reads: vec![],
            guards: vec![],
            outputs: vec![],
            resets: vec![],
            transfers: vec![],
            generic: None,
            max_fires: None,
            last_resort: None,
            urgent: false,
            priority: 0,
            batch: false,
            provenance: Ir::empty(),
            paid: None,
            age: Age::default(),
        }
    }
    /// Whether it takes a token of the place, and not as the last resort.
    pub fn is_other_taker(&self, place: Sym) -> bool {
        self.last_resort.is_none() && self.takes(place)
    }
    /// More arcs its cost takes and gives. (The cost of a move that says it: an activated ability.)
    pub fn pays(&mut self, inputs: &[(Sym, Expr)], outputs: &[(Sym, Expr)]) {
        self.inputs.extend_from_slice(inputs);
        self.outputs.extend_from_slice(outputs);
        if let Some(paid) = &mut self.paid {
            let paid = Arc::make_mut(paid);
            paid.inputs.extend_from_slice(inputs);
            paid.outputs.extend_from_slice(outputs);
        }
    }
    /// Its cost, the numbers its weights read known.
    pub fn paid_bound(&self, stats: &Map<Sym, Expr>) -> Option<Arc<Paid>> {
        self.paid.as_ref().map(|paid| {
            Arc::new(Paid {
                inputs: bind_arcs(&paid.inputs, stats),
                outputs: bind_arcs(&paid.outputs, stats),
            })
        })
    }
    /// Its cost, the places renamed.
    pub fn paid_renamed(&self, to: &Map<Sym, Sym>) -> Option<Arc<Paid>> {
        self.paid.as_ref().map(|paid| {
            Arc::new(Paid {
                inputs: renamed_arcs(&paid.inputs, to),
                outputs: renamed_arcs(&paid.outputs, to),
            })
        })
    }
    /// `t.side == side`.
    pub fn of(&self, side: &str) -> bool {
        self.side.is_some_and(|s| s == *side)
    }
    pub fn is(&self, kind: &str) -> bool {
        self.kind == *kind
    }
    /// A number was chosen for it (`chosen_variants`): the arcs the builder noted before have that number in them now
    /// (`as_numbered`).
    pub fn renumbered(&self) -> bool {
        self.provenance.has("chosen")
    }
    /// `t.provenance.get(key)`.
    pub fn told(&self, key: &str) -> &Ir {
        self.provenance.get(key)
    }
    /// `t.provenance = {**t.provenance, key: value}`.
    pub fn tell(&mut self, key: &str, value: impl Into<Ir>) {
        self.provenance = self.provenance.with(key, value);
    }
    pub fn takes(&self, place: Sym) -> bool {
        self.inputs.iter().any(|(p, _)| *p == place)
    }

    /// `to_dict`.
    pub fn to_ir(&self) -> Ir {
        let arcs = |arcs: &Arcs| {
            Ir::list(
                arcs.iter()
                    .map(|(p, w)| Ir::map([("place", Ir::Str(*p)), ("weight", w.to_ir())])),
            )
        };
        let mut item = Ir::map([
            ("id", Ir::Str(self.id)),
            ("kind", Ir::Str(self.kind)),
            ("side", self.side.into()),
            ("card", self.card.into()),
            ("label", Ir::Str(self.label)),
        ]);
        for (key, held) in [
            ("inputs", &self.inputs),
            ("reads", &self.reads),
            ("outputs", &self.outputs),
        ] {
            if !held.is_empty() {
                item = item.with(key, arcs(held));
            }
        }
        if let Some((side, amount)) = self.generic {
            item = item.with(
                "generic",
                Ir::map([("side", Ir::Str(side)), ("amount", amount.to_ir())]),
            );
        }
        if !self.guards.is_empty() {
            item = item.with(
                "guards",
                Ir::list(self.guards.iter().map(|g| {
                    Ir::map([
                        ("place", Ir::Str(g.place)),
                        ("op", g.op.text().into()),
                        ("rhs", g.rhs.to_ir()),
                        ("family", g.family.text().into()),
                    ])
                })),
            );
        }
        if !self.resets.is_empty() {
            item = item.with("resets", self.resets.clone());
        }
        if !self.transfers.is_empty() {
            item = item.with(
                "transfers",
                Ir::list(
                    self.transfers
                        .iter()
                        .map(|(a, b)| Ir::map([("from", *a), ("to", *b)])),
                ),
            );
        }
        if let Some(most) = self.max_fires {
            item = item.with("maxFires", most);
        }
        if self.urgent {
            item = item
                .with("urgent", true)
                .with("priority", i64::from(self.priority));
        }
        if self.batch {
            item = item.with("batch", true);
        }
        if self.provenance.truthy() {
            item = item.with("provenance", self.provenance.clone());
        }
        item
    }
}

/// What being on the battlefield adds, per side and card name (`net.cards`).
#[derive(Clone, Debug, Default)]
pub struct CardInfo {
    pub presence: Arcs,
    /// (place, what must hold, arcs): what is added only while a condition holds.
    pub gated: Vec<(Sym, Guard, Arcs)>,
    /// The same for a bonus of the kind itself: once, however many copies there are.
    pub own_size: Vec<(Sym, Guard, Arcs)>,
    pub power: f64,
    pub creature: bool,
    pub land: bool,
    pub rules: Vec<Ir>,
}

/// An Equipment: what it gives the creature it is attached to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gear {
    pub power: f64,
    pub toughness: f64,
    pub keywords: Vec<Sym>,
    pub hasty: bool,
}

/// One amount a counterspell asks for: the comparisons it is asked under (left, op, right, whether it
/// must hold), the amount (None: not read), how many times it is asked.
#[derive(Clone, Debug)]
pub struct Ask {
    pub under: Vec<(Expr, Op, Expr, bool)>,
    pub amount: Option<Expr>,
    pub times: Expr,
}

/// Spells of a player that can't be countered (CR 701.6): those `where_` accepts, or this card alone, while a token is in
/// `place` when there is one.
#[derive(Clone, Debug)]
pub struct Uncounterable {
    pub side: Sym,
    pub card: Option<Sym>,
    pub where_: Ir,
    pub place: Option<Sym>,
}

/// The net of a deck pair. The large tables are shared by the nets pruned from it (`prune::pruned`).
#[derive(Clone, Debug, Default)]
pub struct PetriNet {
    pub players: Vec<Sym>,
    pub places: Arc<Map<Sym, Place>>,
    pub transitions: Moves,
    /// The transitions it may have while it is built (`Stop::TooLarge` beyond).
    pub most: Option<usize>,
    /// The net of the proof: each set of protections a kind of its own (`Builder::written`).
    pub written: bool,
    pub unclassified: Map<Sym, i64>,
    pub unread: Map<Sym, Vec<Sym>>,
    pub families: Map<Sym, i64>,
    /// By `side:name`.
    pub cards: Arc<Map<Sym, CardInfo>>,
    /// By (side, kind).
    pub kinds: Arc<Map<(Sym, Sym), Kind>>,
    pub builder_base_kinds: Set<(Sym, Sym)>,
    /// BlockedBy pair place -> (attacking side, attacker kind).
    pub pairs: Arc<Map<Sym, (Sym, Sym)>>,
    /// Per side, (keyword, source card).
    pub counter_grants: Map<Sym, Vec<(Sym, Sym)>>,
    pub equipment: Map<(Sym, Sym), Gear>,
    pub poison_keywords: Map<(Sym, Sym), (f64, Vec<Sym>)>,
    pub asks: Map<Sym, Vec<Ask>>,
    pub aimless: Set<Sym>,
    pub uncounterable: Vec<Uncounterable>,
    /// Those of `aimless` whose target is on the stack: no player's choice there (`Mover`). A reader of the stack pays for
    /// one by naming it.
    pub needs_stack: Set<Sym>,
    /// Per (player, card name) put into a graveyard: (trigger place, tokens, the zone it must come from).
    pub arrivals: Map<(Sym, Sym), Vec<(Sym, Expr, Option<Sym>)>>,
    /// Per (protected player, source side): (place, only combat damage).
    pub shields: Map<(Sym, Sym), Vec<(Sym, bool)>>,
    /// Per attacking side: (place, the power each of its attackers loses while it is marked) (`kinds::attack_power`).
    pub weakened: Map<Sym, Vec<(Sym, f64)>>,
    pub counted: Map<Sym, Expr>,
    pub counted_per: Map<Sym, f64>,
    pub count_unborn: Vec<(Sym, Sym, Sym, f64)>,
    /// Per (side, card) that chooses a creature type as it enters: the counters it has for that type, and per type the place
    /// that holds them (`Builder::typed_counters`; `any`: a type not listed).
    pub chosen_types: Map<(Sym, Sym), (Sym, Map<Sym, Sym>)>,
    /// What a tax "for each other spell that player has cast this turn" counts (`perCast:`): the place of the spells cast, and
    /// those of its source's copies in play. It holds the product of the two (`Builder::taxes_per_spell`).
    pub per_cast: Map<Sym, (Sym, Vec<Sym>)>,
    /// Per place that counts spells cast: (by whom, the whole game, the cards counted or None for all).
    pub cast_counts: Map<Sym, (Sym, bool, Option<Set<Sym>>)>,
    pub fired_once: Map<Sym, (Sym, Sym)>,
    pub wished: Map<Sym, f64>,
    /// The creature states this one was written for (`shields::written_for`).
    pub states: Option<Arc<crate::shields::States>>,
    /// The net this one was pruned from.
    pub full: Option<Arc<PetriNet>>,
    /// Each `held:` place's resolutions and fizzle, in order, by the moves' ids.
    pub resolvers: Map<Sym, Vec<Sym>>,
    /// What `add` and the long loops call once per transition.
    pub breath: Breath,
}

/// `counter[key] += 1`.
pub fn count(counter: &mut Map<Sym, i64>, key: impl Into<Sym>) {
    *counter.entry(key.into()).or_insert(0) += 1;
}

impl PetriNet {
    pub fn new(players: &[&str]) -> Self {
        Self {
            players: players.iter().map(|p| Sym::new(p)).collect(),
            ..Self::default()
        }
    }

    // building

    /// `net.place(id, kind, side)`: labelled by its id, conserved.
    pub fn place(&mut self, id: impl Into<Sym>, kind: &str, side: Option<Sym>) -> Sym {
        self.place_as(id, kind, side, "", true)
    }
    /// `net.place(id, kind, side, label, conserved=...)`: a known place stays as it is.
    pub fn place_as(
        &mut self,
        id: impl Into<Sym>,
        kind: &str,
        side: Option<Sym>,
        label: &str,
        conserved: bool,
    ) -> Sym {
        let id = id.into();
        if !self.places.contains_key(&id) {
            let label = if label.is_empty() { id } else { label.into() };
            Arc::make_mut(&mut self.places).insert(
                id,
                Place {
                    id,
                    kind: kind.into(),
                    side,
                    label,
                    conserved,
                },
            );
        }
        id
    }
    /// `place in net.places`.
    pub fn has(&self, place: Sym) -> bool {
        self.places.contains_key(&place)
    }
    /// `net.places.pop(place, None)`.
    pub fn drop_place(&mut self, place: Sym) {
        Arc::make_mut(&mut self.places).shift_remove(&place);
    }
    /// `sorted(net.places)` that start with `prefix`.
    pub fn places_from(&self, prefix: &str) -> Vec<Sym> {
        let mut out: Vec<Sym> = self
            .places
            .keys()
            .copied()
            .filter(|p| p.starts_with(prefix))
            .collect();
        out.sort_unstable();
        out
    }
    pub fn kinds_mut(&mut self) -> &mut Map<(Sym, Sym), Kind> {
        Arc::make_mut(&mut self.kinds)
    }
    pub fn cards_mut(&mut self) -> &mut Map<Sym, CardInfo> {
        Arc::make_mut(&mut self.cards)
    }
    pub fn pairs_mut(&mut self) -> &mut Map<Sym, (Sym, Sym)> {
        Arc::make_mut(&mut self.pairs)
    }

    /// `net.add(t)`: the id it is listed under (`id#2` when taken). `Stop::TooLarge` beyond `most`.
    pub fn add(&mut self, mut t: Transition) -> Sym {
        self.breath.take();
        if let Some(most) = self.most.filter(|most| self.transitions.len() >= *most) {
            raise(Stop::TooLarge(most));
        }
        let (base, mut n) = (t.id, 1);
        while self.transitions.contains(t.id) {
            n += 1;
            t.id = sym!("{base}#{n}");
        }
        for (place, _) in t.inputs.iter().chain(&t.reads).chain(&t.outputs) {
            if !self.places.contains_key(place) {
                self.place(*place, "resource", None);
            }
        }
        let id = t.id;
        self.transitions.insert(t);
        id
    }

    /// The end of the build: each guard with a ticket takes its right side, as `rhs(ticket)` reads it now.
    pub fn settle_guards(&mut self, rhs: &FxHashMap<u32, Expr>) {
        for id in self.transitions.ids() {
            let held = self
                .transitions
                .listed(id)
                .is_some_and(|t| t.guards.iter().any(|g| g.late.is_some()));
            if held && let Some(t) = self.transitions.get_mut(id) {
                for g in &mut t.guards {
                    if let Some(read) = g.late.and_then(|ticket| rhs.get(&ticket)) {
                        g.rhs = *read;
                    }
                }
            }
        }
        // the guards the marking reads for what a condition gives
        for (_, g, _) in self
            .cards_mut()
            .values_mut()
            .flat_map(|card| card.gated.iter_mut().chain(&mut card.own_size))
        {
            if let Some(read) = g.late.and_then(|ticket| rhs.get(&ticket)) {
                g.rhs = *read;
            }
        }
    }

    // semantics, on any move (listed, or made when asked for): `kernel::Live` is the quick way

    pub fn enabled(&self, marking: &Marking, t: &Transition) -> bool {
        if t.max_fires
            .is_some_and(|most| marking.at(sym!("fired:{}", t.id)) >= most as f64)
        {
            return false;
        }
        if !t
            .inputs
            .iter()
            .all(|(p, w)| !(marking.at(*p) < w.value(marking)))
        {
            return false;
        }
        let twice = taken_twice(&t.inputs);
        if !twice.is_empty() && input_takes(marking, &t.inputs, &twice).is_none() {
            return false;
        }
        if !t
            .reads
            .iter()
            .all(|(p, w)| !(marking.at(*p) < w.value(marking)))
        {
            return false;
        }
        if let Some((side, amount)) = t.generic {
            let pool = sym!("mana:{side}");
            let mut pips = 0.0;
            for (_, w) in t.inputs.iter().filter(|(p, _)| *p == pool) {
                pips += w.value(marking);
            }
            if marking.at(pool) - pips < amount.value(marking) {
                return false;
            }
        }
        t.guards.iter().all(|g| g.holds(marking))
            && t.last_resort.is_none_or(|place| {
                let mut others = self
                    .transitions
                    .values()
                    .filter(|u| u.is_other_taker(place));
                others.all(|u| !self.enabled(marking, u))
            })
    }

    /// The marking after `t` fires. It must be enabled.
    #[track_caller]
    pub fn fire(&self, before: &Marking, t: &Transition) -> Marking {
        assert!(self.enabled(before, t), "{} is not enabled", t.id);
        let mut after = before.clone();
        let produced: Vec<f64> = t.outputs.iter().map(|(_, w)| w.value(before)).collect();
        let twice = taken_twice(&t.inputs);
        let takes = if twice.is_empty() {
            t.inputs.iter().map(|(_, w)| w.value(before)).collect()
        } else {
            input_takes(before, &t.inputs, &twice).expect("an enabled move has what it takes")
        };
        for ((place, _), take) in t.inputs.iter().zip(takes) {
            after.set(*place, after.at(*place) - take);
        }
        if let Some((side, amount)) = t.generic {
            pay_generic(&mut after, side, amount.value(before));
        }
        for (source, target) in &t.transfers {
            let moved = after.at(*source);
            after.set(*source, 0.0);
            after.set(*target, after.at(*target) + moved);
        }
        for place in &t.resets {
            after.set(*place, 0.0);
        }
        for ((place, _), gain) in t.outputs.iter().zip(produced) {
            after.set(*place, after.at(*place) + gain);
        }
        if t.max_fires.is_some() {
            after.add(sym!("fired:{}", t.id), 1.0);
        }
        after.compact()
    }

    /// The moves that resolve what waits at `place`: those of the net, or of a number larger than it writes.
    pub fn resolving(&self, place: Sym) -> Vec<Arc<Transition>> {
        if let Some(found) = self.resolvers.get(&place) {
            return found
                .iter()
                .filter_map(|id| self.transitions.get(*id))
                .collect();
        }
        match &self.transitions.numbers {
            Some(numbers) if place.starts_with("held:") => numbers
                .at(place)
                .into_iter()
                .map(|(_, t)| t)
                .filter(|t| t.told("held").truthy())
                .collect(),
            _ => vec![],
        }
    }

    /// The moves waiting on the stack, the last one first.
    pub fn waiting(&self, marking: &Marking) -> Vec<Sym> {
        let mut out: Vec<Sym> = marking
            .iter()
            .filter(|(p, v)| {
                *v > 0.0
                    && (self.resolvers.contains_key(p)
                        || p.starts_with("held:") && !self.resolving(*p).is_empty())
            })
            .map(|(p, _)| p)
            .collect();
        out.sort_unstable_by(|a, b| b.cmp(a));
        out
    }

    /// `to_dict`, for the comparison with Python (`docs`: the harness).
    pub fn to_ir(&self) -> Ir {
        let counts = |held: &Map<Sym, i64>| Ir::map(held.iter().map(|(k, n)| (*k, *n)));
        let mut families: Vec<_> = self.families.iter().map(|(k, n)| (*k, *n)).collect();
        families.sort_unstable();
        let mut unread: Vec<_> = self
            .unread
            .iter()
            .map(|(k, parts)| (*k, parts.clone()))
            .collect();
        unread.sort_unstable();
        Ir::map([
            ("schemaVersion", SCHEMA.into()),
            ("players", Ir::list(self.players.iter().copied())),
            (
                "places",
                Ir::list(self.places.values().map(|p| {
                    Ir::map([
                        ("id", Ir::Str(p.id)),
                        ("kind", Ir::Str(p.kind)),
                        ("side", p.side.into()),
                        ("label", Ir::Str(p.label)),
                        ("conserved", Ir::Bool(p.conserved)),
                    ])
                })),
            ),
            (
                "transitions",
                Ir::list(self.transitions.values().map(|t| t.to_ir())),
            ),
            ("staticFamilies", Ir::map(families)),
            ("unclassified", counts(&self.unclassified)),
            ("unread", Ir::map(unread)),
            (
                "creatureKinds",
                Ir::list(self.kinds.iter().map(|((s, k), info)| info.to_ir(*s, *k))),
            ),
        ])
    }
}

fn taken_twice(inputs: &Arcs) -> Vec<Sym> {
    let mut out = Vec::new();
    for (i, (place, _)) in inputs.iter().enumerate() {
        if inputs[..i].iter().any(|(p, _)| p == place) && !out.contains(place) {
            out.push(*place);
        }
    }
    out
}

/// `_input_takes`: what each input arc takes, or None when a place lacks it. The arcs on a place taken
/// `twice`: the fixed amounts first, then, in order, the weights that read the marking, each read with
/// the place holding what the arcs before it left.
fn input_takes(marking: &Marking, inputs: &Arcs, twice: &[Sym]) -> Option<Vec<f64>> {
    let mut left = Marking::new();
    let mut takes: Vec<f64> = inputs
        .iter()
        .map(|(p, w)| {
            if twice.contains(p) {
                0.0
            } else {
                w.value(marking)
            }
        })
        .collect();
    for fixed in [true, false] {
        for (i, (place, weight)) in inputs.iter().enumerate() {
            if !twice.contains(place) || weight.constant().is_some() != fixed {
                continue;
            }
            let view = Over {
                over: &left,
                under: marking,
            };
            let (take, have) = (weight.value(&view), view.tokens(*place));
            if have < take {
                return None;
            }
            left.set(*place, have - take);
            takes[i] = take;
        }
    }
    Some(takes)
}

/// `_pay_generic`: colourless first, then the most plentiful colour.
fn pay_generic(marking: &mut Marking, side: Sym, amount: f64) {
    let mut left = amount;
    let mut order: Vec<(bool, f64, Sym)> = COLORS
        .chars()
        .map(|c| {
            let place = sym!("mana:{side}:{c}");
            (c != 'C', -marking.at(place), place)
        })
        .collect();
    order.sort_by(|a, b| (a.0, a.1).partial_cmp(&(b.0, b.1)).expect("a count"));
    for (_, _, place) in order {
        if left <= 0.0 {
            break;
        }
        let take = pymin(left, marking.at(place));
        marking.set(place, marking.at(place) - take);
        left -= take;
    }
    let pool = sym!("mana:{side}");
    marking.set(pool, marking.at(pool) - amount);
}

// -- helpers on arcs, guards and moves

/// `entered_naming`: `t`, its permanent entering with `name` as its chosen card name.
pub fn entered_naming(t: &Transition, name: &str) -> Option<Transition> {
    let names = t.told("names");
    let place = names
        .items()
        .iter()
        .rev()
        .find(|pair| pair.items().first().is_some_and(|n| *n == *name))
        .and_then(|pair| pair.items().get(1))
        .or_else(|| names.find(name))?
        .sym()?;
    let mut out = Transition {
        id: sym!("{}{NAMING}{name}", t.id),
        label: sym!("{}, naming {name}", t.label),
        ..t.clone()
    };
    out.outputs.push((place, constant(1.0)));
    out.tell("naming", name);
    Some(out)
}

/// `paid_first`: `t` paying one of its generic mana with `color`, the rest as before.
pub fn paid_first(t: &Transition, color: &str) -> Option<Transition> {
    let (side, amount) = t.generic?;
    let (left, due) = match amount.constant() {
        _ if color == "C" => return None,
        Some(n) if n >= 1.0 => ((n > 1.0).then(|| constant(n - 1.0)), None),
        Some(_) => return None,
        None => one_less(amount).map(|(left, due)| (Some(left), due))?,
    };
    let mut out = t.clone();
    for target in [sym!("mana:{side}:{color}"), sym!("mana:{side}")] {
        let at: Vec<usize> = (0..out.inputs.len())
            .filter(|i| out.inputs[*i].0 == target)
            .collect();
        match at[..] {
            [] => out.inputs.push((target, constant(1.0))),
            [i] => out.inputs[i].1 = constant(out.inputs[i].1.constant()? + 1.0),
            _ => return None,
        }
    }
    if let Some(most) = t.max_fires {
        let fired = sym!("fired:{}", t.id);
        out.guards
            .push(Guard::le(fired, constant((most - 1) as f64)));
        out.outputs.push((fired, constant(1.0)));
    }
    out.id = sym!("{}{GENERIC_FIRST}{color}", t.id);
    out.label = sym!("{} (pays its generic with {color} first)", t.label);
    out.max_fires = None;
    out.generic = left.map(|left| (side, left));
    out.guards.extend(due);
    out.tell("genericFirst", color);
    Some(out)
}

/// `mark_approximate`: `t`, a move that approximates the rules, fills `approx<reason>` and says why.
pub fn mark_approximate(
    net: &mut PetriNet,
    t: &Transition,
    reason: &str,
    note: &str,
) -> Transition {
    let place = net.place_as(sym!("{APPROX_PREFIX}{reason}"), "rule", None, "", false);
    let mut out = t.clone();
    out.outputs.push((place, constant(1.0)));
    out.tell("approximate", note);
    out
}

/// `_arc_difference`: the arcs of a variant that its base move does not have (one for one, by place).
pub fn arc_difference(arcs: &[(Sym, Expr)], base: &[(Sym, Expr)]) -> Arcs {
    let mut left: Vec<Sym> = base.iter().map(|(p, _)| *p).collect();
    arcs.iter()
        .filter(|(place, _)| match left.iter().position(|p| p == place) {
            Some(at) => {
                left.remove(at);
                false
            }
            None => true,
        })
        .copied()
        .collect()
}

/// The arcs that are among `these`, each of which is used once, and the others.
pub fn split_arcs(arcs: &[(Sym, Expr)], these: &[(Sym, Expr)]) -> (Arcs, Arcs) {
    let mut left = these.to_vec();
    arcs.iter()
        .copied()
        .partition(|arc| match left.iter().position(|a| a == arc) {
            Some(at) => {
                left.remove(at);
                true
            }
            None => false,
        })
}

/// `_guard_difference`.
pub fn guard_difference(guards: &[Guard], base: &[Guard]) -> Vec<Guard> {
    let mut left = base.to_vec();
    guards
        .iter()
        .filter(|g| match left.iter().position(|h| h == *g) {
            Some(at) => {
                left.remove(at);
                false
            }
            None => true,
        })
        .copied()
        .collect()
}

/// `_bind_arcs`.
pub fn bind_arcs(arcs: &[(Sym, Expr)], stats: &Map<Sym, Expr>) -> Arcs {
    arcs.iter().map(|(p, w)| (*p, w.bound_to(stats))).collect()
}

/// `bind_arcs` for guards.
pub fn bind_guards(guards: &[Guard], stats: &Map<Sym, Expr>) -> Vec<Guard> {
    let bound = |g: &Guard| Guard {
        rhs: g.rhs.bound_to(stats),
        ..*g
    };
    guards.iter().map(bound).collect()
}

/// `_renamed_arcs`.
pub fn renamed_arcs(arcs: &[(Sym, Expr)], to: &Map<Sym, Sym>) -> Arcs {
    arcs.iter()
        .map(|(p, w)| (to.get(p).copied().unwrap_or(*p), *w))
        .collect()
}

/// `_summed`: constant arcs on the same place added up, then the others.
pub fn summed(arcs: &[(Sym, Expr)]) -> Arcs {
    let mut total: Map<Sym, f64> = Map::default();
    let mut rest = Vec::new();
    for (place, weight) in arcs {
        match weight.constant() {
            Some(value) => *total.entry(*place).or_insert(0.0) += value,
            None => rest.push((*place, *weight)),
        }
    }
    total
        .into_iter()
        .map(|(p, v)| (p, constant(v)))
        .chain(rest)
        .collect()
}

/// Arcs and guards in any order, as a key (by address: equal keys mean equal arcs, their order nothing).
type ArcKey = Vec<(Sym, Expr)>;
type GuardKey = Vec<(Sym, Op, Expr, Family)>;

fn arc_key(arcs: &Arcs) -> ArcKey {
    let mut out = arcs.clone();
    out.sort_unstable_by_key(|(p, w)| (p.id(), w.id()));
    out
}
fn guard_key(guards: &[Guard]) -> GuardKey {
    let mut out: GuardKey = guards
        .iter()
        .map(|g| (g.place, g.op, g.rhs, g.family))
        .collect();
    out.sort_unstable_by_key(|(p, op, w, f)| (p.id(), *op, w.id(), *f));
    out
}

/// `_move_key`: what a move does, whatever choices named it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MoveKey(
    ArcKey,
    ArcKey,
    ArcKey,
    GuardKey,
    Vec<(Sym, Sym)>,
    Vec<Sym>,
    Option<(Sym, Expr)>,
    /// What a model kind's moves differ by (`shields`).
    [Ir; 4],
);

pub fn move_key(t: &Transition) -> MoveKey {
    MoveKey(
        arc_key(&t.inputs),
        arc_key(&t.outputs),
        arc_key(&t.reads),
        guard_key(&t.guards),
        t.transfers.clone(),
        t.resets.clone(),
        t.generic,
        crate::shields::told(t),
    )
}

/// `_transition_key`: what a transition does and whose move it is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct TransitionKey(
    MoveKey,
    Sym,
    Option<Sym>,
    Option<Sym>,
    Option<i64>,
    bool,
    i32,
    bool,
    bool,
    Ir,
    PaidKey,
);

/// What of a move is its cost: two moves that do the same are not one when a counter leaves another part of them.
pub type PaidKey = Option<(ArcKey, ArcKey)>;
pub fn paid_key(t: &Transition) -> PaidKey {
    t.paid
        .as_ref()
        .map(|paid| (arc_key(&paid.inputs), arc_key(&paid.outputs)))
}

fn transition_key(t: &Transition) -> TransitionKey {
    let mut key = move_key(t);
    key.5.sort_unstable();
    TransitionKey(
        key,
        t.kind,
        t.side,
        t.card,
        t.max_fires,
        t.urgent,
        t.priority,
        t.batch,
        t.told("unlikely").truthy(),
        t.told("approximate").clone(),
        paid_key(t),
    )
}

/// `merge_duplicates`: moves built twice under two ids become one, the first; a limited move stays.
pub fn merge_duplicates(net: &mut PetriNet) {
    let mut kept: FxHashMap<TransitionKey, Sym> = FxHashMap::default();
    let mut alias: Map<Sym, Sym> = Map::default();
    for (id, t) in net.transitions.iter() {
        net.breath.take();
        if t.max_fires.is_none() {
            let first = *kept.entry(transition_key(t)).or_insert(id);
            if first != id {
                alias.insert(id, first);
            }
        }
    }
    if alias.is_empty() {
        return;
    }
    for (id, first) in &alias {
        if let Some(t) = net.transitions.get_mut(*first) {
            let merged = Ir::list(
                t.told("merged")
                    .items()
                    .iter()
                    .cloned()
                    .chain([Ir::Str(*id)]),
            );
            t.tell("merged", merged);
        }
    }
    net.transitions.retain(|id| !alias.contains_key(&id));
    for steps in net.resolvers.values_mut() {
        let named: Set<Sym> = steps
            .iter()
            .map(|s| alias.get(s).copied().unwrap_or(*s))
            .collect();
        *steps = named.into_iter().collect();
    }
}

/// `dead_places`: the places that cannot change whether a player wins or loses.
pub fn dead_places(net: &PetriNet, seeds: &[&str]) -> Set<Sym> {
    struct Flow {
        reads: Set<Sym>,
        writes: Set<Sym>,
        gives: Vec<(Sym, Set<Sym>)>,
        kept: bool,
    }
    let mut universe: Set<Sym> = net.places.keys().copied().collect();
    let mut flows = Vec::with_capacity(net.transitions.len());
    for t in net.transitions.values() {
        let mut reads: Set<Sym> = Set::default();
        for (p, w) in &t.inputs {
            let r = w.reads();
            if !(matches!(w.node(), Node::Least(..)) && r.len() == 1 && r.contains(p)) {
                reads.insert(*p);
                reads.extend(r);
            }
        }
        for (p, w) in t
            .reads
            .iter()
            .copied()
            .chain(t.guards.iter().map(|g| (g.place, g.rhs)))
        {
            reads.insert(p);
            reads.extend(w.reads());
        }
        let mut writes: Set<Sym> = t
            .inputs
            .iter()
            .chain(&t.outputs)
            .map(|(p, _)| *p)
            .chain(t.resets.iter().copied())
            .collect();
        writes.extend(t.transfers.iter().flat_map(|(a, b)| [*a, *b]));
        if let Some((side, amount)) = t.generic {
            let pool: Vec<Sym> = std::iter::once(sym!("mana:{side}"))
                .chain(COLORS.chars().map(|c| sym!("mana:{side}:{c}")))
                .collect();
            reads.extend(pool.iter().copied());
            reads.extend(amount.reads());
            writes.extend(pool);
        }
        if t.max_fires.is_some() {
            let fired = sym!("fired:{}", t.id);
            reads.insert(fired);
            writes.insert(fired);
        }
        universe.extend(reads.iter().chain(&writes).copied());
        let gives = t
            .outputs
            .iter()
            .map(|(p, w)| (*p, w.reads()))
            .chain(t.transfers.iter().map(|(a, b)| (*b, Set::from_iter([*a]))))
            .collect();
        flows.push(Flow {
            reads,
            writes,
            gives,
            kept: false,
        });
    }
    let mut live: Set<Sym> = universe
        .iter()
        .copied()
        .filter(|p| {
            p.starts_with("Victory:")
                || p.starts_with("Lost:")
                || seeds.iter().any(|s| p.starts_with(s))
        })
        .collect();
    let mut grew = true;
    while grew {
        grew = false;
        for flow in &mut flows {
            if !flow.kept && flow.writes.iter().any(|p| live.contains(p)) {
                flow.kept = true;
                live.extend(flow.reads.iter().copied());
                grew = true;
            }
            if flow.kept {
                for (p, need) in &flow.gives {
                    if live.contains(p) && !need.iter().all(|q| live.contains(q)) {
                        live.extend(need.iter().copied());
                        grew = true;
                    }
                }
            }
        }
    }
    universe.into_iter().filter(|p| !live.contains(p)).collect()
}

/// `net_summary`.
pub fn net_summary(net: &PetriNet) -> Ir {
    let mut kinds: Map<Sym, i64> = Map::default();
    net.transitions
        .values()
        .for_each(|t| count(&mut kinds, t.kind));
    kinds.sort_unstable_keys();
    Ir::map([
        ("places", Ir::from(net.places.len())),
        ("transitions", net.transitions.len().into()),
        ("byKind", Ir::map(kinds)),
        ("unclassified", Ir::map(net.unclassified.clone())),
        ("weightsKept", expr::kept().into()),
    ])
}
