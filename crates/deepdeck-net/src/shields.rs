//! Protections until end of turn, written on demand.
//!
//! A creature may be given any protections (five colours, colourless, any number at once): 64 sets for one creature, each
//! a state with moves of its own. The net writes one *model* kind for all of them, `<kind>+protection:*`, that no creature
//! is ever in. A creature given protection from white and red is in the state `<kind>+protection:WR`, and the moves of
//! that state are written from the model's when a position holds it: the same moves as if the state were a kind of the
//! net (`build_written_net`, the proof), so nothing is approximated.
//!
//! What the model's moves keep for this, in their provenance:
//! - `GIVES`: the letters a grant adds;
//! - `AGAINST`: the letters of the source of a move that targets the creature: not made for a creature protected from one;
//! - `SWEEPS`: the letters of the source of damage dealt to each creature, which leaves out one protected from it;
//! - `NEEDS`: the move is made only for a creature protected from one of these (an Aura or an
//!   Equipment that falls off).

use crate::expr::{Expr, Node, Term, constant, least, lin, unless};
use crate::ir::Ir;
use crate::kinds::{ANY, Keywords, Kind, PROTECTION, PROTECTIONS, is_model, protection_keyword};
use crate::moves::{Moves, Numbers, OPEN, Order};
use crate::net::{Age, Arcs, Family, Guard, Paid, PetriNet, Transition};
use crate::stop::{Stop, raise};
use crate::sym;
use crate::sym::Sym;
use crate::{Map, Set};
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

pub const GIVES: &str = "gives";
pub const AGAINST: &str = "against";
/// The ability that gives something targets the creature it gives it to (`kind`).
pub const AIMS: &str = "aims";
pub const NEEDS: &str = "needsProtection";
/// The letters of the source of damage dealt to each creature: none to a creature protected from one.
pub const SWEEPS: &str = "sweeps";
/// The letters a creature may be given.
const LETTERS: &str = "WUBRGC";
/// Where a creature is, one token each.
const HERE: [&str; 8] = [
    "bf", "tapped", "new", "atk", "struck", "done", "blocking", "pair",
];
/// Damage and what it does to the creature that takes it.
const HARM: [&str; 4] = ["dmg", "dmgEach", "wilt", "doom"];

/// The letters of a source's colours; `C` for none.
pub fn letters(colors: &Set<Sym>) -> Sym {
    let held: String = PROTECTIONS
        .chars()
        .filter(|c| colors.contains(&Sym::from(c.to_string())))
        .collect();
    if held.is_empty() {
        "C".into()
    } else {
        held.into()
    }
}

/// A keyword granted by `t`: a protection adds its letters to those it gives already.
pub fn grant(t: &mut Transition, keyword: Sym) {
    t.tell("grant", keyword);
    if let Some(more) = keyword.as_str().strip_prefix(PROTECTION) {
        let all = mask_of(t.told(GIVES).text()) | mask_of(more);
        t.tell(GIVES, text_of(all).as_str());
    }
}

/// What two moves of one model kind may differ by, besides their arcs.
pub fn told(t: &Transition) -> [Ir; 4] {
    let model = [&t.inputs, &t.reads, &t.outputs]
        .into_iter()
        .flatten()
        .any(|(p, _)| p.contains(ANY));
    if model {
        [GIVES, AGAINST, NEEDS, SWEEPS].map(|key| t.told(key).clone())
    } else {
        Default::default()
    }
}

/// Letters as bits, in the order of `LETTERS`.
fn mask_of(text: &str) -> u8 {
    LETTERS
        .chars()
        .enumerate()
        .filter(|(_, c)| text.contains(*c))
        .fold(0, |m, (i, _)| m | 1 << i)
}
fn text_of(mask: u8) -> String {
    LETTERS
        .chars()
        .enumerate()
        .filter(|(i, _)| mask >> i & 1 == 1)
        .map(|(_, c)| c)
        .collect()
}
/// The letters of a kind's colours, `C` for a colourless one: 0 when they are not known.
fn colors_of(info: &Kind) -> u8 {
    match &info.colors {
        Some(held) if held.is_empty() => mask_of("C"),
        Some(held) => held.iter().fold(0, |m, c| m | mask_of(&c)),
        None => 0,
    }
}

/// A model kind of one side, by its rank in `Models::kinds`.
type Key = u16;

/// A creature state a position holds: a model kind and the letters it was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct State {
    key: Key,
    mask: u8,
}

/// A model kind named in a text: where its `*` is.
#[derive(Clone, Copy, Debug)]
struct Spot {
    key: Key,
    star: usize,
    /// Another one right before it, of the same kind: `<kind>+<kind>`, two blockers of one attacker.
    second: bool,
    first: bool,
}

struct Model {
    side: Sym,
    kind: Sym,
    card: Option<Sym>,
    /// Where its `*` is.
    star: usize,
    /// The protections it has anyway.
    own: u8,
    /// The model kinds it was derived from.
    parents: Vec<Key>,
    /// The letters the net's moves give the creatures of its side.
    given: u8,
    /// The letters of each source that deals damage to each creature, this one included.
    swept: Vec<u8>,
}

/// Where a written move stands among the others: the row of the move it is written from, then the letters of each creature
/// it takes. It depends on nothing else, so a state written later puts its moves between those there and moves none.
pub type Rank = (u32, Box<[u8]>);

/// What a move of the net is for the states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    /// It names no model kind.
    Plain,
    /// It counts, or makes, a creature of a model kind.
    Global,
    /// It takes, reads or aims at one of this kind.
    Of(Key),
}

/// The model kinds of a net and where they are named.
pub struct Models {
    kinds: Vec<Model>,
    keys: FxHashMap<(Sym, Sym), Key>,
    players: Vec<Sym>,
    /// Each place that names a model kind.
    spots: FxHashMap<Sym, Arc<[Spot]>>,
    /// The colours of each kind that has some.
    colors: FxHashMap<(Sym, Sym), u8>,
    /// Which kind stands in a place of `HERE`, for those with no model kind.
    here: FxHashMap<Sym, (Sym, Sym)>,
    /// What each row of the net is for this.
    rows: Vec<Row>,
    /// The model kinds each row takes, reads or aims at (`bound`).
    takes: Vec<Box<[Key]>>,
}
impl std::fmt::Debug for Models {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Models({} kinds)", self.kinds.len())
    }
}

/// `place` up to its first `:`.
fn zone(place: Sym) -> &'static str {
    crate::zones::zone_of(place.as_str())
}

impl Models {
    /// None for a net with no model kind.
    pub fn new(net: &PetriNet) -> Option<Self> {
        let mut out = Self {
            kinds: vec![],
            keys: FxHashMap::default(),
            players: net.players.clone(),
            spots: FxHashMap::default(),
            colors: FxHashMap::default(),
            here: FxHashMap::default(),
            rows: Vec::with_capacity(net.transitions.len()),
            takes: Vec::with_capacity(net.transitions.len()),
        };
        for ((side, kind), info) in net.kinds.iter() {
            let colors = colors_of(info);
            if colors != 0 {
                out.colors.insert((*side, *kind), colors);
            }
            if is_model(info) {
                let own = info
                    .keywords
                    .iter()
                    .filter_map(|k| k.as_str().strip_prefix(PROTECTION))
                    .fold(0, |m, held| m | mask_of(held));
                out.keys.insert((*side, *kind), out.kinds.len() as Key);
                out.kinds.push(Model {
                    side: *side,
                    kind: *kind,
                    card: info.card,
                    star: kind.find(ANY).expect("a model kind") + ANY.len() - 1,
                    own,
                    given: 0,
                    swept: vec![],
                    parents: vec![],
                });
            }
        }
        if out.kinds.is_empty() {
            return None;
        }
        for ((side, kind), key) in &out.keys {
            let parents = net.kinds[&(*side, *kind)]
                .parents
                .iter()
                .filter_map(|p| out.keys.get(&(*side, *p)).copied())
                .filter(|p| p != key)
                .collect();
            out.kinds[*key as usize].parents = parents;
        }
        for place in net.places.keys() {
            if place.contains(ANY) {
                let spots = out.find(place.as_str());
                if !spots.is_empty() {
                    out.spots.insert(*place, spots.into());
                }
            }
        }
        for (side, kind) in net.kinds.keys() {
            for z in HERE.iter().filter(|z| **z != "pair") {
                let place = sym!("{z}:{side}:{kind}");
                if !out.spots.contains_key(&place) {
                    out.here.insert(place, (*side, *kind));
                }
            }
        }
        for (pair, held) in net.pairs.iter() {
            out.here.insert(*pair, *held);
        }
        let mut met: FxHashMap<Expr, bool> = FxHashMap::default();
        for t in net.transitions.values() {
            net.breath.take();
            let gives = mask_of(t.told(GIVES).text());
            if gives != 0 {
                let made = t.outputs.iter().flat_map(|(p, _)| out.spots(*p));
                let sides: Vec<Sym> = made.map(|s| out.kinds[s.key as usize].side).collect();
                let theirs = out.kinds.iter_mut().filter(|m| sides.contains(&m.side));
                theirs.for_each(|m| m.given |= gives);
            }
            let sweeps = t.told(SWEEPS);
            if !sweeps.is_null() {
                let hit = t.outputs.iter().filter(|(p, _)| zone(*p) == "swept");
                let hit: Vec<Key> = hit
                    .flat_map(|(p, _)| out.spots(*p))
                    .map(|s| s.key)
                    .collect();
                for key in hit {
                    let held = &mut out.kinds[key as usize].swept;
                    let letters = mask_of(sweeps.text());
                    if !held.contains(&letters) {
                        held.push(letters);
                    }
                }
            }
            let bound = out.bound(t);
            let row = match bound.first() {
                None if out.names_one(t, &mut met) => Row::Global,
                None => Row::Plain,
                Some(key) => Row::Of(*key),
            };
            out.rows.push(row);
            out.takes.push(bound.into());
        }
        Some(out)
    }

    /// The model kinds named in `text`.
    fn find(&self, text: &str) -> Vec<Spot> {
        let mut out: Vec<(usize, Spot)> = Vec::new();
        let mut from = 0;
        while let Some(at) = text[from..].find(ANY) {
            let star = from + at + ANY.len() - 1;
            from = star + 1;
            // the longest kind named around this star
            let mut best: Option<(usize, usize, Sym)> = None;
            for model in &self.kinds {
                let name = model.kind.as_str();
                let Some(start) = star.checked_sub(model.star) else {
                    continue;
                };
                let end = start + name.len();
                if text.get(start..end) == Some(name)
                    && (start == 0 || b":+@^~ (".contains(&text.as_bytes()[start - 1]))
                    && best.is_none_or(|(s, e, _)| end - start > e - s)
                {
                    best = Some((start, end, model.kind));
                }
            }
            let Some((start, end, kind)) = best else {
                continue;
            };
            let side = text[..start]
                .split([':', '@'])
                .rev()
                .find_map(|part| self.players.iter().find(|p| **p == *part));
            let key = side
                .and_then(|side| self.keys.get(&(*side, kind)))
                .or_else(|| self.players.iter().find_map(|p| self.keys.get(&(*p, kind))));
            let Some(key) = key.copied() else { continue };
            let second = out.last().is_some_and(|(e, last): &(usize, Spot)| {
                last.key == key && *e + 1 == start && text.as_bytes()[*e] == b'+'
            });
            if second && let Some((_, last)) = out.last_mut() {
                last.first = true;
            }
            out.push((
                end,
                Spot {
                    key,
                    star,
                    second,
                    first: false,
                },
            ));
        }
        out.into_iter().map(|(_, spot)| spot).collect()
    }

    fn spots(&self, place: Sym) -> &[Spot] {
        self.spots.get(&place).map_or(&[], |held| held)
    }

    /// The model kinds a move takes, reads or aims at: it is written once per state of theirs.
    fn bound(&self, t: &Transition) -> Vec<Key> {
        let mut out: Vec<Key> = Vec::new();
        for (p, _) in t.inputs.iter().chain(&t.reads) {
            for spot in self.spots(*p) {
                if !out.contains(&spot.key) {
                    out.push(spot.key);
                }
            }
        }
        // a creature that has to be there: any state of it will do, one move each
        for g in t.guards.iter().filter(|g| asks_one(g)) {
            for spot in self.spots(g.place) {
                if !out.contains(&spot.key) {
                    out.push(spot.key);
                }
            }
        }
        // (a grant makes the state it puts there)
        if t.id.contains(ANY) && t.told(GIVES).is_null() {
            for (p, _) in &t.outputs {
                for spot in self.spots(*p) {
                    let kind = self.kinds[spot.key as usize].kind;
                    if !out.contains(&spot.key) && self.names(t.id, kind) {
                        out.push(spot.key);
                    }
                }
            }
        }
        out
    }

    /// Whether `id` names `kind`, and not only a kind whose name begins with its own.
    fn names(&self, id: Sym, kind: Sym) -> bool {
        let id = id.as_str();
        id.match_indices(kind.as_str()).any(|(at, _)| {
            let mut longer = self.kinds.iter().filter(|m| m.kind.len() > kind.len());
            !longer.any(|m| id[at..].starts_with(m.kind.as_str()))
        })
    }

    fn weight_names(&self, w: Expr, met: &mut FxHashMap<Expr, bool>) -> bool {
        if let Some(known) = met.get(&w) {
            return *known;
        }
        let names = match w.node() {
            Node::Lin(l) => l.terms.iter().any(|t| self.spots.contains_key(&t.place)),
            Node::Unless(p, inner) => self.spots.contains_key(p) || self.weight_names(*inner, met),
            Node::Least(a, b) => self.weight_names(*a, met) || self.weight_names(*b, met),
        };
        met.insert(w, names);
        names
    }

    fn names_one(&self, t: &Transition, met: &mut FxHashMap<Expr, bool>) -> bool {
        let known = |p: &Sym| self.spots.contains_key(p);
        t.inputs
            .iter()
            .chain(&t.reads)
            .chain(&t.outputs)
            .any(|(p, w)| known(p) || self.weight_names(*w, met))
            || t.guards
                .iter()
                .any(|g| known(&g.place) || self.weight_names(g.rhs, met))
            || t.resets.iter().any(known)
            || t.transfers.iter().any(|(a, b)| known(a) || known(b))
            || t.generic.is_some_and(|(_, w)| self.weight_names(w, met))
    }

    // -- states of a position

    /// The model's place behind the place of a state, with the states it names.
    pub fn model_place(&self, net: &PetriNet, place: Sym) -> Option<(Sym, Vec<State>)> {
        let text = place.as_str();
        // each run of letters after `protection:` that may be a state's
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut from = 0;
        while let Some(at) = text[from..].find(PROTECTION) {
            let start = from + at + PROTECTION.len();
            let len = text[start..]
                .bytes()
                .take_while(|b| LETTERS.as_bytes().contains(b))
                .count();
            if len > 0 {
                runs.push((start, start + len));
            }
            from = start;
        }
        if runs.is_empty() || runs.len() > 8 {
            return None;
        }
        // all of them first, then fewer: a kind may have a protection of its own in its name
        for chosen in (1u32..1 << runs.len()).rev() {
            let (mut model, mut masks, mut from) = (String::new(), Vec::new(), 0);
            for (i, (start, end)) in runs.iter().enumerate() {
                if chosen >> i & 1 == 1 {
                    model.push_str(&text[from..*start]);
                    model.push('*');
                    masks.push(mask_of(&text[*start..*end]));
                    from = *end;
                }
            }
            model.push_str(&text[from..]);
            let model = Sym::new(&model);
            let fired = model.as_str().strip_prefix("fired:");
            if !net.has(model) && fired.is_none() {
                continue;
            }
            let found = match self.spots.get(&model) {
                Some(held) => held.to_vec(),
                None => self.find(model.as_str()),
            };
            if found.len() == masks.len() {
                let states = found
                    .iter()
                    .zip(masks)
                    .map(|(spot, mask)| State {
                        key: spot.key,
                        mask,
                    })
                    .collect();
                return Some((model, states));
            }
        }
        None
    }

    /// The name of a state's kind.
    pub fn name(&self, state: State) -> Sym {
        let kind = self.kinds[state.key as usize].kind;
        kind.as_str()
            .replace(ANY, &format!("{PROTECTION}{}", text_of(state.mask)))
            .into()
    }
    pub fn side(&self, state: State) -> Sym {
        self.kinds[state.key as usize].side
    }

    // -- writing moves

    /// Every state of at most `most` of the letters the net gives.
    pub fn every(&self, most: u32) -> Vec<State> {
        (0..self.kinds.len() as Key)
            .flat_map(|key| (1..1u8 << LETTERS.len()).map(move |mask| State { key, mask }))
            .filter(|state| {
                let given = self.kinds[state.key as usize].given;
                state.mask & !given == 0 && state.mask.count_ones() <= most
            })
            .collect()
    }

    /// The states of one letter each that the net's moves may give this kind.
    pub fn one_more(&self, state: State) -> impl Iterator<Item = State> + '_ {
        let letters = (0..LETTERS.len()).map(|i| 1u8 << i);
        letters
            .filter(move |letter| self.kinds[state.key as usize].given & letter != 0)
            .map(move |letter| State {
                mask: state.mask | letter,
                ..state
            })
    }
    /// The state with no letter of the model kind this creature becomes once it is given a protection.
    pub fn plain(&self, net: &PetriNet, side: Sym, kind: Sym) -> Option<State> {
        let info = net.kinds.get(&(side, kind))?;
        let at = |kind: Sym| self.keys.get(&(side, kind)).copied();
        let of = |key: Key| State { key, mask: 0 };
        // the model derived from it, its size and plain keywords the same
        let plain = |info: &Kind| -> Keywords {
            let held = info.keywords.iter();
            held.filter(|k| !k.starts_with(PROTECTION)).collect()
        };
        at(kind).map(of).or_else(|| {
            let mine = plain(info);
            let mut models = self.kinds.iter().filter(|m| m.side == side);
            let model = models.find(|m| {
                let its = &net.kinds[&(side, m.kind)];
                its.parents.contains(&kind)
                    && (its.power, its.toughness, its.pumped)
                        == (info.power, info.toughness, info.pumped)
                    && plain(its) == mine
            })?;
            at(model.kind).map(of)
        })
    }

    /// A place that names model kinds, once per choice of these states for them, with the choice.
    fn stated(&self, place: Sym, states: &[State]) -> Vec<(Sym, Vec<State>)> {
        let found = match self.spots.get(&place) {
            Some(held) => held.to_vec(),
            None => self.find(place.as_str()),
        };
        let mut picks: Vec<Vec<State>> = vec![vec![]];
        for spot in &found {
            let of = |pick: &Vec<State>| {
                let last = pick.last().copied().filter(|_| spot.second);
                let mine = states.iter().filter(|s| s.key == spot.key).copied();
                mine.filter(move |s| last.is_none_or(|last| last.mask <= s.mask))
                    .map(|s| pick.iter().copied().chain([s]).collect())
                    .collect::<Vec<Vec<State>>>()
            };
            picks = picks.iter().flat_map(of).collect();
        }
        if found.is_empty() {
            return vec![];
        }
        let named = |pick: Vec<State>| {
            let (mut text, mut from) = (String::with_capacity(place.len() + 4), 0);
            for (spot, state) in found.iter().zip(&pick) {
                text.push_str(&place.as_str()[from..spot.star]);
                text.push_str(&text_of(state.mask));
                from = spot.star + 1;
            }
            text.push_str(&place.as_str()[from..]);
            (Sym::from(text), pick)
        };
        picks.into_iter().map(named).collect()
    }

    /// `t`, the move of a row, ready to be written for these states.
    fn row<'a>(
        &'a self,
        net: &'a PetriNet,
        row: usize,
        t: &'a Transition,
        states: &'a [State],
        memo: &'a Memo,
    ) -> Written<'a> {
        let slots = self.takes[row]
            .iter()
            .map(|key| (*key, self.slots(t, *key)))
            .collect();
        let mut out = Written {
            models: self,
            net,
            t,
            states,
            memo,
            slots,
            hidden: vec![],
            colors: None,
        };
        // which creatures its name says nothing of: asked with other letters for each
        let several = out.several();
        if several > 0 {
            let each: Vec<u8> = (1..=several as u8).collect();
            let mut probe = out.writer(&each);
            probe.single = false;
            let hidden = probe.unsaid();
            out.hidden = hidden;
        }
        out
    }

    /// The creatures of one model kind a move takes, reads or aims at, in the order it names them.
    fn slots(&self, t: &Transition, key: Key) -> Vec<Role> {
        let kind = self.kinds[key as usize].kind;
        let (source, cost) = (
            t.id.contains(&format!("^{kind}")),
            t.id.contains(&format!("~{kind}")),
        );
        let mut n = 0;
        let mut alike = false;
        for (p, w) in t.inputs.iter().chain(&t.reads) {
            let spots = self.spots(*p);
            if spots.iter().any(|s| s.key == key && s.second) {
                return vec![Role::Alike; 2];
            }
            if HERE.contains(&zone(*p)) && spots.iter().any(|s| s.key == key) {
                let times = w.constant().unwrap_or(1.0).max(1.0) as usize;
                alike |= times > 1;
                n += times;
            }
        }
        if alike {
            return vec![Role::Alike; n];
        }
        // (one aimed at is only guarded present, or marked)
        let aimed = *t.told("target") == *kind.as_str();
        if source && cost {
            return vec![Role::Source, Role::Target, Role::Cost][..n.clamp(2, 3)].to_vec();
        }
        match (source, cost, n.max(1)) {
            (true, _, 1) => vec![Role::Source],
            (true, _, _) => vec![Role::Source, Role::Target],
            (_, true, 1) if aimed => vec![Role::Target, Role::Cost],
            (_, true, 1) => vec![Role::Cost],
            (_, true, _) => vec![Role::Target, Role::Cost],
            (_, _, 1) => vec![Role::Target],
            _ => vec![Role::Target; n],
        }
    }
}

/// A move of the net to write: once per choice of states for the model kinds it takes; once, the states counted, when it
/// takes none.
struct Written<'a> {
    models: &'a Models,
    net: &'a PetriNet,
    t: &'a Transition,
    states: &'a [State],
    memo: &'a Memo,
    slots: Vec<(Key, Vec<Role>)>,
    /// Of each creature taken: whether the move's name says nothing of its letters.
    hidden: Vec<bool>,
    colors: Option<u8>,
}
impl Written<'_> {
    /// How many creatures of the model kinds it takes.
    fn several(&self) -> usize {
        self.slots.iter().map(|(_, roles)| roles.len()).sum()
    }
    /// The letters of each creature, once per choice, in order. `new`: only the choices with one of these states.
    fn picks(&self, new: Option<&[State]>) -> Vec<Vec<u8>> {
        // (with the choice, whether it has a new one)
        let mut picks: Vec<(Vec<u8>, bool)> = vec![(vec![], new.is_none())];
        for (key, roles) in &self.slots {
            for (n, role) in roles.iter().enumerate() {
                // two alike are one choice, whatever their order
                let alike = n > 0 && *role == Role::Alike;
                let mut next = Vec::new();
                for (pick, fresh) in &picks {
                    for state in self.states.iter().filter(|s| s.key == *key) {
                        if !alike || pick.last().is_some_and(|last| *last <= state.mask) {
                            let pick = pick.iter().copied().chain([state.mask]).collect();
                            let fresh = *fresh || new.is_some_and(|new| new.contains(state));
                            next.push((pick, fresh));
                        }
                    }
                }
                picks = next;
            }
        }
        let fresh = picks.into_iter().filter(|(_, fresh)| *fresh);
        fresh.map(|(pick, _)| pick).collect()
    }
    fn writer(&self, pick: &[u8]) -> Writer<'_> {
        let mut rest = pick;
        let mut of = |(key, roles): &(Key, Vec<Role>)| {
            let (own, more) = rest.split_at(roles.len());
            rest = more;
            Bound {
                key: *key,
                roles: roles.clone(),
                masks: own.to_vec(),
            }
        };
        let bound: Vec<Bound> = self.slots.iter().map(&mut of).collect();
        Writer {
            models: self.models,
            net: self.net,
            t: self.t,
            states: self.states,
            single: bound.iter().all(|b| b.masks.len() == 1),
            bound,
            hidden: &self.hidden,
            colors: self.colors.unwrap_or(0),
            memo: self.memo,
        }
    }
    /// The moves of one choice, each with its letters (`Rank`), and what they read of the states.
    fn write(&mut self, pick: &[u8]) -> (Vec<(Box<[u8]>, Transition)>, Arc<Reads>) {
        if self.t.is("strike") && self.colors.is_none() {
            let colors = self.writer(pick).striker();
            self.colors = Some(colors);
        }
        self.memo.reads.take();
        let mut written = Vec::with_capacity(1);
        self.writer(pick).write(&mut written);
        let reads = Arc::new(self.memo.reads.take());
        let of = |(n, new): (usize, Transition)| {
            // (two of one choice: each of two alike strikes in turn)
            let last = (n > 0).then_some(n as u8);
            (pick.iter().copied().chain(last).collect(), new)
        };
        (written.into_iter().enumerate().map(of).collect(), reads)
    }
}

/// What a written move reads of which states there are, but for those of the creatures it takes: with one more of these, it
/// is another move.
#[derive(Clone, Debug, Default)]
pub struct Reads {
    /// Every state of these kinds, a bit each.
    all: Vec<u64>,
    /// The states of a kind with some of these letters only: those a creature may have been in before.
    within: Vec<(Key, u8)>,
}
impl Reads {
    fn all(&mut self, key: Key) {
        let (word, bit) = (key as usize / 64, 1u64 << (key % 64));
        if self.all.len() <= word {
            self.all.resize(word + 1, 0);
        }
        self.all[word] |= bit;
    }
    fn within(&mut self, key: Key, mask: u8) {
        if !self.within.contains(&(key, mask)) {
            self.within.push((key, mask));
        }
    }
    fn join(&mut self, other: &Self) {
        if self.all.len() < other.all.len() {
            self.all.resize(other.all.len(), 0);
        }
        self.all
            .iter_mut()
            .zip(&other.all)
            .for_each(|(a, b)| *a |= b);
        other.within.iter().for_each(|(k, m)| self.within(*k, *m));
    }
    fn one_of(&self, new: &[State]) -> bool {
        new.iter().any(|s| {
            let word = self.all.get(s.key as usize / 64).copied().unwrap_or(0);
            word & (1 << (s.key % 64)) != 0
                || self
                    .within
                    .iter()
                    .any(|(k, m)| *k == s.key && s.mask & !m == 0)
        })
    }
}

/// What the writing of one net finds again and again.
#[derive(Default)]
struct Memo {
    /// What the move being written has read of the states so far.
    reads: RefCell<Reads>,
    /// The model kinds a text names.
    spots: RefCell<FxHashMap<Sym, Rc<[Spot]>>>,
    /// Whether a weight names one.
    names: RefCell<FxHashMap<Expr, bool>>,
    /// Weights and guards, by the letters of the creatures taken.
    weights: RefCell<FxHashMap<(Expr, Env), (Expr, Rc<Reads>)>>,
    /// (`late` is no part of what makes two guards equal.)
    guards: RefCell<FxHashMap<(Guard, Option<u32>, Env, bool), (Rc<[Guard]>, Rc<Reads>)>>,
    /// Places, by the letters of each kind they name.
    places: RefCell<FxHashMap<(Sym, u64), Sym>>,
    /// All the protections of the creature a place of harm is about.
    shields: RefCell<FxHashMap<Sym, u8>>,
}
impl Memo {
    /// What `make` gives, and what it read of the states, which the move being written reads too.
    fn reading<T>(&self, make: impl FnOnce() -> T) -> (T, Rc<Reads>) {
        let before = self.reads.take();
        let made = make();
        let own = Rc::new(self.reads.replace(before));
        self.reads.borrow_mut().join(&own);
        (made, own)
    }
}

/// What a creature is to a move that names two of one model kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    /// The permanent whose ability it is (`^<kind>`).
    Source,
    Target,
    /// Sacrificed or tapped to pay (`~<kind>`).
    Cost,
    /// One of several taken together.
    Alike,
}

#[derive(Debug)]
struct Bound {
    key: Key,
    roles: Vec<Role>,
    masks: Vec<u8>,
}
impl Bound {
    fn at(&self, role: Role) -> Option<u8> {
        self.roles
            .iter()
            .position(|r| *r == role)
            .map(|i| self.masks[i])
    }
    /// The creature damage, a size or a bonus is about.
    fn target(&self) -> u8 {
        self.at(Role::Target).unwrap_or(self.masks[0])
    }
}

/// The letters each model kind has where a thing is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Env {
    held: [(Key, u8); 8],
    n: u8,
}
impl Env {
    fn new() -> Self {
        Self::default()
    }
    fn push(&mut self, one: (Key, u8)) {
        assert!(
            (self.n as usize) < self.held.len(),
            "more than {} creatures given protection taken by one move: the net cannot write it",
            self.held.len()
        );
        self.held[self.n as usize] = one;
        self.n += 1;
    }
}
impl std::ops::Deref for Env {
    type Target = [(Key, u8)];
    fn deref(&self) -> &Self::Target {
        &self.held[..self.n as usize]
    }
}
impl std::ops::DerefMut for Env {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.held[..self.n as usize]
    }
}
impl FromIterator<(Key, u8)> for Env {
    fn from_iter<I: IntoIterator<Item = (Key, u8)>>(all: I) -> Self {
        let mut out = Self::new();
        all.into_iter().for_each(|one| out.push(one));
        out
    }
}
fn held(env: &[(Key, u8)], key: Key) -> Option<u8> {
    env.iter().find(|(k, _)| *k == key).map(|(_, m)| *m)
}

/// One move being written.
struct Writer<'a> {
    models: &'a Models,
    net: &'a PetriNet,
    t: &'a Transition,
    states: &'a [State],
    bound: Vec<Bound>,
    /// Of each creature of `bound`, in order: whether the move's name says nothing of its letters.
    hidden: &'a [bool],
    /// At most one creature of each model kind is taken: the letters say everything.
    single: bool,
    /// The letters of the creature whose strike this is.
    colors: u8,
    memo: &'a Memo,
}

impl Writer<'_> {
    fn model(&self, key: Key) -> &Model {
        &self.models.kinds[key as usize]
    }
    /// The states of a kind that are there.
    fn of(&self, key: Key) -> impl Iterator<Item = u8> + '_ {
        self.memo.reads.borrow_mut().all(key);
        self.masks(key)
    }
    /// Those with some of these letters, and no other.
    fn before_it(&self, key: Key, mask: u8) -> impl Iterator<Item = u8> + '_ {
        self.memo.reads.borrow_mut().within(key, mask);
        self.masks(key)
            .filter(move |m| *m != mask && m & !mask == 0)
    }
    fn masks(&self, key: Key) -> impl Iterator<Item = u8> + '_ {
        self.states
            .iter()
            .filter(move |s| s.key == key)
            .map(|s| s.mask)
    }
    /// All the protections of a creature of the kind given these.
    fn whole(&self, key: Key, mask: u8) -> u8 {
        mask | self.model(key).own
    }

    /// `text` with each star replaced by the letters `pick` gives.
    fn named(text: &str, spots: &[Spot], pick: impl Fn(&Spot) -> Option<u8>) -> Sym {
        let (mut out, mut from) = (String::with_capacity(text.len() + 4), 0);
        for spot in spots {
            if let Some(mask) = pick(spot) {
                out.push_str(&text[from..spot.star]);
                out.push_str(&text_of(mask));
                from = spot.star + 1;
            }
        }
        out.push_str(&text[from..]);
        out.into()
    }
    /// The letters a spot has: of the two blockers named together, the first or the second.
    fn pick(&self, env: &Env, spot: &Spot) -> Option<u8> {
        if (spot.first || spot.second)
            && let Some(bound) = self.bound.iter().find(|b| b.key == spot.key)
            && bound.masks.len() == 2
        {
            return Some(bound.masks[usize::from(spot.second)]);
        }
        self.mask(env, spot.key)
    }
    /// A kind's letters: its own, or those of the kind derived from it.
    fn mask(&self, env: &Env, key: Key) -> Option<u8> {
        held(env, key).or_else(|| {
            env.iter()
                .find(|(k, _)| self.model(*k).parents.contains(&key))
                .map(|(_, m)| *m)
        })
    }
    fn place(&self, place: Sym, env: &Env) -> Sym {
        let spots = self.models.spots(place);
        if spots.is_empty() {
            return place;
        }
        assert!(
            spots.len() <= 8,
            "a place that names more than 8 creatures given protection: {place}"
        );
        let packed = spots.iter().fold(0_u64, |all, s| {
            all << 8 | u64::from(self.pick(env, s).unwrap_or(u8::MAX))
        });
        let mut held = self.memo.places.borrow_mut();
        let found = held.entry((place, packed));
        *found.or_insert_with(|| Self::named(&place, spots, |s| self.pick(env, s)))
    }

    /// Each way to give letters to the model kinds of `places` that have none in `env`.
    fn cases(&self, env: &Env, places: &[Sym]) -> Vec<Env> {
        let mut out = vec![*env];
        for spot in places.iter().flat_map(|p| self.models.spots(*p)) {
            if out.first().is_none_or(|e| self.mask(e, spot.key).is_some()) {
                continue;
            }
            out = out
                .iter()
                .flat_map(|e| {
                    self.of(spot.key)
                        .map(|mask| e.iter().copied().chain([(spot.key, mask)]).collect())
                })
                .collect();
        }
        out
    }

    /// Whose place it is, in a zone of `HERE`.
    fn whose(&self, place: Sym) -> Option<(Sym, Sym)> {
        if let Some(found) = self.models.here.get(&place) {
            return Some(*found);
        }
        let spot = self.models.spots(place).first()?;
        HERE.contains(&zone(place)).then(|| {
            let model = self.model(spot.key);
            (model.side, model.kind)
        })
    }
    /// Whether a sum counts the creatures of several kinds of one side: then every state counts, not only the one the move
    /// is about.
    fn counts(&self, terms: &[Term], with: Option<Sym>) -> bool {
        let mut first: Option<(Sym, Sym)> = None;
        terms
            .iter()
            .map(|t| t.place)
            .chain(with)
            .filter_map(|p| self.whose(p))
            .any(|held| *first.get_or_insert(held) != held)
    }

    /// The model kinds named in `text`, read once.
    fn find(&self, text: Sym) -> Rc<[Spot]> {
        let mut held = self.memo.spots.borrow_mut();
        let found = held.entry(text);
        found
            .or_insert_with(|| self.models.find(text.as_str()).into())
            .clone()
    }

    fn weight(&self, w: Expr, env: &Env) -> Expr {
        if !self
            .models
            .weight_names(w, &mut self.memo.names.borrow_mut())
        {
            return w;
        }
        if !self.single {
            return self.weighed(w, env);
        }
        let key = (w, *env);
        if let Some((found, reads)) = self.memo.weights.borrow().get(&key) {
            self.memo.reads.borrow_mut().join(reads);
            return *found;
        }
        let made = self.memo.reading(|| self.weighed(w, env));
        let weight = made.0;
        self.memo.weights.borrow_mut().insert(key, made);
        weight
    }
    fn weighed(&self, w: Expr, env: &Env) -> Expr {
        match w.node() {
            Node::Lin(l) => {
                let all = self.counts(&l.terms, None);
                lin(l.constant, self.terms(&l.terms, env, all, None), l.floor)
            }
            Node::Unless(place, inner) => {
                let inner = self.weight(*inner, env);
                if self.models.spots(*place).is_empty() {
                    return unless(*place, inner);
                }
                self.cases(env, &[*place])
                    .iter()
                    .fold(inner, |inner, env| unless(self.place(*place, env), inner))
            }
            Node::Least(a, b) => least(self.weight(*a, env), self.weight(*b, env)),
        }
    }
    /// The terms of a sum. `all`: it counts creatures of several kinds; `attacker`: blockers of its colours are left out.
    fn terms(
        &self,
        terms: &[Term],
        env: &Env,
        all: bool,
        attacker: Option<(Sym, u8)>,
    ) -> Vec<Term> {
        let mut out = Vec::with_capacity(terms.len());
        // the creatures one Aura may be on: every one of them counts, whichever the move is about
        let links = terms.iter().filter(|t| zone(t.place) == "enchants").count() > 1;
        for t in terms {
            if let Some((foe, mask)) = attacker
                && let Some(who) = self.whose(t.place)
                && who.0 != foe
                && self.models.colors.get(&who).is_some_and(|c| c & mask != 0)
            {
                continue;
            }
            if self.models.spots(t.place).is_empty() {
                out.push(*t);
                continue;
            }
            // two blockers of one kind in different states: what counts twice counts once for each
            if let Some(two) = self.two(t.place)
                && t.coef.abs() >= 2.0
            {
                for mask in two {
                    let env = Env::from_iter([(self.models.spots(t.place)[0].key, mask)]);
                    out.push(Term {
                        coef: t.coef / 2.0,
                        place: self.place(t.place, &env),
                        ..*t
                    });
                }
                continue;
            }
            // its bonuses are read from the states it may have been in before: one protection less, or several
            if crate::zones::BONUS_ZONES.contains(&zone(t.place))
                && let [spot] = self.models.spots(t.place)
                && let Some(mask) = self.mask(env, spot.key)
            {
                let before = self.before_it(spot.key, mask);
                for (m, harmful) in
                    std::iter::once((mask, t.harmful)).chain(before.map(|m| (m, true)))
                {
                    out.push(Term {
                        place: Self::named(&t.place, &[*spot], |_| Some(m)),
                        harmful,
                        ..*t
                    });
                }
                continue;
            }
            // an attacker counted wherever it is: whoever blocks it, in any state
            let whose = self.whose(t.place);
            let its: Env = if terms.len() > 1 && zone(t.place) == "pair" {
                let mine = |key: &Key| {
                    let m = self.model(*key);
                    whose == Some((m.side, m.kind))
                };
                env.iter().filter(|(k, _)| mine(k)).copied().collect()
            } else {
                *env
            };
            let none = Env::new();
            let here = HERE.contains(&zone(t.place));
            let each = all && here || links && zone(t.place) == "enchants";
            for env in self.cases(if each { &none } else { &its }, &[t.place]) {
                out.push(Term {
                    place: self.place(t.place, &env),
                    ..*t
                });
            }
        }
        out
    }
    /// The two states of a place's kind when the move takes two alike in different states.
    fn two(&self, place: Sym) -> Option<[u8; 2]> {
        let [spot] = self.models.spots(place) else {
            return None;
        };
        let bound = self.bound.iter().find(|b| b.key == spot.key)?;
        match (&bound.roles[..], &bound.masks[..]) {
            ([Role::Alike, Role::Alike], [a, b]) if a != b => Some([*a, *b]),
            _ => None,
        }
    }

    fn guard(&self, g: &Guard, env: &Env, all: bool, out: &mut Vec<Guard>) {
        if !self.single {
            return self.guarded(g, env, all, out);
        }
        let key = (*g, g.late, *env, all);
        if let Some((found, reads)) = self.memo.guards.borrow().get(&key) {
            self.memo.reads.borrow_mut().join(reads);
            return out.extend_from_slice(found);
        }
        let from = out.len();
        let ((), reads) = self.memo.reading(|| self.guarded(g, env, all, out));
        let made = (out[from..].into(), reads);
        self.memo.guards.borrow_mut().insert(key, made);
    }
    fn guarded(&self, g: &Guard, env: &Env, all: bool, out: &mut Vec<Guard>) {
        let spots = self.models.spots(g.place);
        let terms = g.rhs.as_lin().map_or(&[][..], |l| &l.terms);
        let named = terms.iter().any(|t| !self.models.spots(t.place).is_empty());
        if spots.is_empty() && !named && !matches!(g.rhs.node(), Node::Least(..) | Node::Unless(..))
        {
            out.push(*g);
            return;
        }
        if let Some(l) = g.rhs.as_lin().filter(|l| {
            HERE.contains(&zone(g.place)) && self.counts(&l.terms, Some(g.place)) && {
                // (not a guard on an attacker that counts its possible blockers)
                let side = self.whose(g.place).map(|w| w.0);
                l.terms
                    .iter()
                    .any(|t| self.whose(t.place).is_some_and(|w| Some(w.0) == side))
            }
        }) {
            // a count of several kinds, one of them on the left: the states go to the right
            let mut sum = self.terms(&l.terms, env, true, None);
            if !spots.is_empty() {
                for env in self.cases(&Env::new(), &[g.place]) {
                    sum.push(Term {
                        coef: -1.0,
                        place: self.place(g.place, &env),
                        harmful: false,
                    });
                }
            }
            out.push(Guard {
                rhs: lin(l.constant, sum, l.floor),
                late: None,
                ..*g
            });
            return;
        }
        let none = Env::new();
        for env in self.cases(if all && !asks_one(g) { &none } else { env }, &[g.place]) {
            let place = self.place(g.place, &env);
            let rhs = match g.rhs.as_lin() {
                // an attacker that must be blocked: by those that may block it
                Some(l)
                    if g.family == Family::Order && zone(g.place) == "atk" && !spots.is_empty() =>
                {
                    let spot = &spots[0];
                    let mask = self.whole(spot.key, self.mask(&env, spot.key).unwrap_or(0));
                    let who = self.model(spot.key).side;
                    let left = self.terms(&l.terms, &env, true, Some((who, mask)));
                    if left.is_empty() && !l.terms.is_empty() {
                        continue;
                    }
                    lin(l.constant, left, l.floor)
                }
                _ => self.weight(g.rhs, &env),
            };
            // every creature able to must block it: not one of a colour it is protected from
            if g.family == Family::Order
                && let Some(blocker) = self.whose(g.place)
                && let Some(l) = rhs.as_lin()
                && l.terms.iter().any(|t| zone(t.place) == "blockedKind")
            {
                let colors = self.models.colors.get(&blocker).copied().unwrap_or(0);
                let kept: Vec<Term> = l
                    .terms
                    .iter()
                    .filter(|t| {
                        self.models
                            .model_place(self.net, t.place)
                            .is_none_or(|(_, states)| {
                                states
                                    .iter()
                                    .all(|s| self.whole(s.key, s.mask) & colors == 0)
                            })
                    })
                    .copied()
                    .collect();
                if kept.is_empty() && !l.terms.is_empty() {
                    continue;
                }
            }
            out.push(Guard {
                place,
                rhs,
                late: None,
                ..*g
            });
        }
    }

    /// The letters of the creature whose strike this is.
    fn striker(&self) -> u8 {
        let mut parts = self.t.id.as_str().splitn(3, ':');
        let (_, side, rest) = (parts.next(), parts.next(), parts.next().unwrap_or(""));
        let Some(side) = side.map(Sym::new) else {
            return 0;
        };
        // the longest kind the rest starts with
        self.net
            .kinds
            .keys()
            .filter(|(q, k)| {
                *q == side
                    && rest
                        .strip_prefix(k.as_str())
                        .is_some_and(|more| more.starts_with(':'))
            })
            .max_by_key(|(_, k)| k.len())
            .and_then(|who| self.models.colors.get(who))
            .copied()
            .unwrap_or(0)
    }

    fn write(&self, out: &mut Vec<Transition>) {
        let t = self.t;
        let env: Env = self.bound.iter().map(|b| (b.key, b.target())).collect();
        // a spell or ability of a colour does not target what is protected from it
        let against = mask_of(t.told(AGAINST).text());
        let needs = mask_of(t.told(NEEDS).text());
        if against | needs != 0 {
            let given = t.told("kind").sym().filter(|_| t.told(AIMS).truthy());
            let target = t
                .told("target")
                .sym()
                .or(t.told("enchants").sym())
                .or(given);
            let aimed = self
                .bound
                .iter()
                .filter(|b| Some(self.model(b.key).kind) == target)
                .min_by_key(|b| self.model(b.key).side != self.aimed_side())
                .or(self.bound.first());
            if let Some(b) = aimed {
                let has = self.whole(b.key, b.target());
                if has & against != 0 || needs != 0 && has & needs == 0 {
                    return;
                }
            }
        }
        // no damage to each creature reaches one protected from every source of it: nothing becomes of it
        if t.id.starts_with("swept:")
            && let Some(spot) = t
                .inputs
                .iter()
                .map(|(p, _)| *p)
                .chain(t.guards.iter().map(|g| g.place))
                .filter(|p| zone(*p) == "swept")
                .find_map(|p| self.models.spots(p).first())
            && let Some(mask) = self.mask(&env, spot.key)
        {
            let has = self.whole(spot.key, mask);
            if self.model(spot.key).swept.iter().all(|c| c & has != 0) {
                return;
            }
        }
        // nothing of a colour blocks what is protected from it
        if t.is("block") && self.forbidden_block(&env) {
            return;
        }
        // two alike in different states: each strikes in turn
        let trailing = t.is("strike")
            && t.inputs.iter().any(|(p, _)| {
                let spots = self.models.spots(*p);
                zone(*p) == "owedB"
                    && spots.iter().any(|s| s.second)
                    && !spots.last().is_some_and(|s| s.second)
            });
        let two = self
            .bound
            .iter()
            .find(|b| trailing && b.masks.len() == 2 && b.masks[0] != b.masks[1])
            .map(|b| (b.key, b.masks.clone()));
        match two {
            Some((key, masks)) => {
                for mask in masks {
                    let env = env
                        .iter()
                        .map(|(k, m)| (*k, if *k == key { mask } else { *m }))
                        .collect();
                    out.push(self.written(&env));
                }
            }
            None => out.push(self.written(&env)),
        }
    }

    fn forbidden_block(&self, env: &Env) -> bool {
        let kinds: Vec<(Sym, u8, u8)> = env
            .iter()
            .map(|(key, mask)| {
                let m = self.model(*key);
                let colors = self.models.colors.get(&(m.side, m.kind)).copied();
                (m.side, self.whole(*key, *mask), colors.unwrap_or(0))
            })
            .collect();
        // `block:<attacker's side>:<attacker>:<blocker's side>:<blockers>`
        let attacker = self.t.id.as_str().split(':').nth(1).map(Sym::new);
        let Some((_, mask, _)) = kinds.iter().find(|(side, _, _)| Some(*side) == attacker) else {
            return false;
        };
        // the blockers are what the move takes or reads on the other side
        self.t.inputs.iter().any(|(p, _)| {
            self.whose(*p).is_some_and(|who| {
                Some(who.0) != attacker
                    && self.models.colors.get(&who).is_some_and(|c| c & mask != 0)
            })
        })
    }

    /// The states made by the move: a model kind it puts somewhere without taking it. As many as there are kinds, when it
    /// gives something to each creature.
    fn made(&self, env: &Env) -> Vec<(Key, u8)> {
        let t = self.t;
        let gives = mask_of(t.told(GIVES).text());
        let mut out: Vec<(Key, u8)> = Vec::new();
        let mut meet = |place: Sym| {
            for spot in self.models.spots(place) {
                if held(env, spot.key).is_some() || held(&out, spot.key).is_some() {
                    continue;
                }
                let model = self.model(spot.key);
                // the creature it was: the target, else the one of its card
                let from = self
                    .bound
                    .iter()
                    .filter(|b| {
                        let m = self.model(b.key);
                        m.side == model.side && m.card == model.card
                    })
                    .map(Bound::target)
                    .next();
                if gives != 0 || from.is_some() {
                    out.push((spot.key, from.unwrap_or(0) | gives));
                }
            }
        };
        for (p, _) in &t.outputs {
            if HERE.contains(&zone(*p)) {
                meet(*p);
            }
        }
        if t.transfers.len() < 2 || t.told("kind").truthy() {
            t.transfers.iter().for_each(|(_, to)| meet(*to));
        }
        out
    }

    /// Whether a list names creatures of several kinds in one zone: then it is about all of them.
    fn several(&self, places: impl Iterator<Item = Sym>) -> bool {
        let mut seen: FxHashMap<&str, &str> = FxHashMap::default();
        for place in places {
            let Some((zone, who)) = place.as_str().split_once(':') else {
                continue;
            };
            if (HERE.contains(&zone)
                || HARM.contains(&zone)
                || crate::zones::BONUS_ZONES.contains(&zone)
                || crate::zones::COMBAT_SCRATCH.contains(&zone))
                && *seen.entry(zone).or_insert(who) != who
            {
                return true;
            }
        }
        false
    }

    fn written(&self, env: &Env) -> Transition {
        let t = self.t;
        let gives = mask_of(t.told(GIVES).text());
        let sweeps = mask_of(t.told(SWEEPS).text());
        let made = self.made(env);
        // the target of a grant, when it is in a model kind already
        let granted: Option<Key> = (gives != 0)
            .then(|| t.told("kind").sym())
            .flatten()
            .and_then(|kind| {
                self.bound.iter().map(|b| b.key).find(|k| {
                    let who = (self.model(*k).side, kind);
                    self.model(*k).kind == kind
                        && t.outputs.iter().any(|(p, _)| self.whose(*p) == Some(who))
                })
            });
        let mut new = Transition {
            guards: vec![],
            inputs: vec![],
            reads: vec![],
            outputs: vec![],
            resets: vec![],
            transfers: vec![],
            ..t.clone()
        };

        // the creatures taken, in order
        let mut taken: FxHashMap<Key, usize> = FxHashMap::default();
        // where what is written of each arc begins: of what it takes, reads and makes
        let mut begins: Vec<Vec<usize>> = Vec::with_capacity(3);
        for (from, to, back) in [
            (&t.inputs, &mut new.inputs, false),
            (&t.reads, &mut new.reads, false),
            (&t.outputs, &mut new.outputs, true),
        ] {
            if back {
                taken.clear();
            }
            let last = from
                .iter()
                .rposition(|(p, _)| HERE.contains(&zone(*p)) && !self.models.spots(*p).is_empty());
            let all =
                back && self.several(from.iter().map(|(p, _)| *p).filter(|p| {
                    !HERE.contains(&zone(*p)) && zone(*p) != "firstB" && zone(*p) != "owedB"
                })) && gives == 0;
            let mut begin = Vec::with_capacity(from.len() + 1);
            for (at, (p, w)) in from.iter().enumerate() {
                begin.push(to.len());
                let spots = self.models.spots(*p);
                if spots.is_empty() {
                    to.push((*p, self.weight(*w, env)));
                    continue;
                }
                let key = spots[0].key;
                let bound = self
                    .bound
                    .iter()
                    .find(|b| spots.iter().any(|s| s.key == b.key) && b.masks.len() > 1);
                let here = HERE.contains(&zone(*p));
                let mut mine = *env;
                if let Some(b) = bound
                    && !(spots.iter().any(|s| s.second))
                {
                    if b.roles[0] == Role::Alike {
                        // as many of each state as were taken of it
                        let times = w.constant().unwrap_or(1.0);
                        let n = b.masks.len();
                        if times >= 2.0 && (here || zone(*p) == "firstB") {
                            let from = if here {
                                *taken.entry(b.key).or_default()
                            } else {
                                0
                            };
                            let masks = &b.masks[from.min(n)..(from + times as usize).min(n)];
                            if here {
                                *taken.entry(b.key).or_default() += times as usize;
                            }
                            let mut counted: Map<u8, f64> = Map::default();
                            masks
                                .iter()
                                .for_each(|m| *counted.entry(*m).or_insert(0.0) += 1.0);
                            for (mask, n) in counted {
                                let env = with(env, b.key, mask);
                                to.push((self.place(*p, &env), constant(n)));
                            }
                            continue;
                        }
                        if here {
                            let i = taken.entry(b.key).or_default();
                            mine = with(env, b.key, b.masks[(*i).min(n - 1)]);
                            *i += 1;
                        }
                    } else if here {
                        let i = taken.entry(b.key).or_default();
                        if let Some(mask) = b.masks.get(*i) {
                            mine = with(env, b.key, *mask);
                        }
                        *i += 1;
                    } else if !back
                        && let Some(mask) = b.at(Role::Cost)
                        && matches!(zone(*p), "boost" | "boostEot")
                    {
                        mine = with(env, b.key, mask);
                    }
                }
                // the two strikes of a pair of blockers alike, as they are declared
                if back
                    && zone(*p) == "owedB"
                    && spots.iter().any(|s| s.second)
                    && let Some(b) = bound
                {
                    let i = taken.entry(Key::MAX).or_default();
                    mine = with(env, b.key, b.masks[(*i).min(1)]);
                    *i += 1;
                }
                if back {
                    if let Some(mask) = held(&made, key) {
                        mine = with(&mine, key, mask);
                    } else if let Some(target) =
                        granted.filter(|k| spots.iter().any(|s| s.key == *k))
                    {
                        // given one more: where it ends, and what goes with it
                        if !here || Some(at) == last {
                            let had = env
                                .iter()
                                .find(|(k, _)| *k == target)
                                .map_or(0, |(_, m)| *m);
                            mine = with(&mine, target, had | gives);
                        }
                    } else if gives != 0 && here && Some(at) == last && granted.is_none() {
                        // a creature of the plain kind, made one of the source's own kind
                        mine = with(&mine, key, gives);
                    } else if gives != 0 && !here && granted.is_none() {
                        mine = with(&mine, key, gives);
                    }
                }
                let none = Env::new();
                // (damage a source deals to each creature; what becomes of it is of one state)
                let swept = back && !t.told(SWEEPS).is_null() && zone(*p) == "swept";
                for case in self.cases(if all && !here || swept { &none } else { &mine }, &[*p]) {
                    if swept
                        && spots.iter().any(|s| {
                            let mask = self.mask(&case, s.key).unwrap_or(0);
                            self.whole(s.key, mask) & sweeps != 0
                        })
                    {
                        continue; // its damage is prevented (CR 702.16e)
                    }
                    // (a weight reads what the creature was)
                    let read = if back && !all {
                        self.reading(env, &case)
                    } else {
                        case
                    };
                    to.push((self.place(*p, &case), self.weight(*w, &read)));
                }
            }
            begin.push(to.len());
            begins.push(begin);
        }
        new.paid = t.paid.as_ref().map(|paid| {
            Arc::new(Paid {
                inputs: self.cost(&paid.inputs, &t.inputs, &new.inputs, &begins[0], env),
                outputs: self.cost(&paid.outputs, &t.outputs, &new.outputs, &begins[2], env),
            })
        });

        let guards = |zones: Vec<Sym>| self.several(zones.into_iter());
        let all = guards(
            t.guards
                .iter()
                .map(|g| g.place)
                .filter(|p| HERE.contains(&zone(*p)))
                .collect(),
        );
        for g in &t.guards {
            self.guard(g, env, all, &mut new.guards);
        }

        let all = self.several(t.resets.iter().copied()) || self.bound.is_empty();
        for p in &t.resets {
            let none = Env::new();
            for case in self.cases(if all { &none } else { env }, &[*p]) {
                new.resets.push(self.place(*p, &case));
            }
        }

        // (what an Aura or an Equipment falls off is one creature)
        let one = !t.told(NEEDS).is_null();
        let all =
            !one && self.several(t.transfers.iter().map(|(a, _)| *a)) && !t.told("kind").truthy();
        for (a, b) in &t.transfers {
            let none = Env::new();
            // what goes with a creature about those of the other side is about every state of theirs, but its own pair's
            let its: Env = if matches!(zone(*a), "owedA" | "owedB" | "pair") {
                *env
            } else {
                let side = crate::build::tools::parts(*a).1;
                let mine = |key: &Key| self.model(*key).side == *side;
                env.iter().filter(|(k, _)| mine(k)).copied().collect()
            };
            for case in self.cases(if all { &none } else { &its }, &[*a]) {
                let mut after = case;
                for spot in self.models.spots(*b) {
                    let had = held(&case, spot.key);
                    let mask = match (had, held(&made, spot.key)) {
                        (None, Some(mask)) => mask,
                        (Some(m), _) if all || granted == Some(spot.key) => m | gives,
                        (Some(m), _) => m,
                        (None, None) if gives != 0 => gives,
                        (None, None) => continue,
                    };
                    after = with(&after, spot.key, mask);
                }
                // (a blocker of the other side, in a place this one shares, is every state of it)
                let to = self.place(*b, &after);
                let from = self.place(*a, &case);
                new.transfers.push((from, to));
                // its bonuses are read from the states it may have been in before (`terms`): they go along
                if one
                    && crate::zones::BONUS_ZONES.contains(&zone(*a))
                    && let [spot] = self.models.spots(*a)
                    && let Some(mask) = self.mask(&case, spot.key)
                {
                    for before in self.before_it(spot.key, mask) {
                        let from = Self::named(a, &[*spot], |_| Some(before));
                        new.transfers.push((from, to));
                    }
                }
            }
        }
        new.generic = t.generic.map(|(side, w)| (side, self.weight(w, env)));

        self.prevented(&mut new);
        let spots = self.id_spots();
        let written = Self::named(&t.id, &spots, |s| self.named_mask(env, s, &t.id));
        new.id = written;
        // (the letters its name does not say: never a number, which would depend on the states written before)
        let masks = self.bound.iter().flat_map(|b| &b.masks);
        let unsaid = masks.zip(self.hidden).filter(|(_, hidden)| **hidden);
        let unsaid: String = unsaid
            .map(|(mask, _)| format!("#{}", text_of(*mask)))
            .collect();
        if !unsaid.is_empty() {
            new.id = sym!("{}{unsaid}", new.id);
        }
        new.label = self.label(env, &spots);
        new.provenance = self.renamed(&t.provenance, env);
        new
    }

    /// The arcs of the cost, for these states: what is written of the same arcs of the move. `begins`: where what is `written`
    /// of each arc of the move, `all`, begins. An arc the effect undoes is in no move, and it is about the source.
    fn cost(
        &self,
        paid: &[(Sym, Expr)],
        all: &[(Sym, Expr)],
        written: &[(Sym, Expr)],
        begins: &[usize],
        env: &Env,
    ) -> Arcs {
        let mut used = vec![false; all.len()];
        let mut out: Arcs = Vec::with_capacity(paid.len());
        for arc in paid {
            let free = |n: &usize| !used[*n] && all[*n] == *arc;
            if let Some(at) = (0..all.len()).find(free) {
                used[at] = true;
                out.extend_from_slice(&written[begins[at]..begins[at + 1]]);
                continue;
            }
            let mut its = *env;
            for b in &self.bound {
                if let Some(mask) = b.at(Role::Source) {
                    its = with(&its, b.key, mask);
                }
            }
            out.push((self.place(arc.0, &its), self.weight(arc.1, env)));
        }
        out
    }

    /// The model kinds the move's name holds. A blocker's strike names the blockers last, after the attacker of the other
    /// side: `strike:<side>:<blocker>:<other side>:<attacker>:<blockers>:<step>`.
    fn id_spots(&self) -> Vec<Spot> {
        let t = self.t;
        let mut spots = self.find(t.id).to_vec();
        let owed = t.inputs.iter().find(|(p, _)| zone(*p) == "owedB");
        let (Some((owed, _)), Some(side)) = (owed.filter(|_| t.is("strike")), t.side) else {
            return spots;
        };
        // `owedB:<other side>:<attacker>:<side>:<blockers>:<blocker>`
        let body = &owed.as_str()["owedB:".len()..];
        let after = body
            .find(&format!(":{side}:"))
            .and_then(|end| Some(t.id.find(&format!(":{}:", &body[..end]))? + end + 2));
        for spot in spots
            .iter_mut()
            .filter(|s| after.is_some_and(|at| s.star >= at))
        {
            let kind = self.model(spot.key).kind;
            if let Some(key) = self.models.keys.get(&(side, kind)) {
                spot.key = *key;
            }
        }
        spots
    }

    /// Of each creature taken, whether the move's name says nothing of its letters. Each has other letters here.
    fn unsaid(&self) -> Vec<bool> {
        let env: Env = self.bound.iter().map(|b| (b.key, b.target())).collect();
        let spots = self.id_spots();
        let named = |s: &Spot| self.named_mask(&env, s, &self.t.id);
        let said: Vec<u8> = spots.iter().filter_map(named).collect();
        let masks = self.bound.iter().flat_map(|b| &b.masks);
        masks.map(|mask| !said.contains(mask)).collect()
    }

    /// What a weight reads of a kind: the letters it had before the move.
    fn reading(&self, env: &Env, case: &Env) -> Env {
        let mut out = *case;
        for (key, mask) in out.iter_mut() {
            if let Some(had) = held(env, *key) {
                *mask = had;
            }
        }
        out
    }

    /// What stands right before a kind in a text.
    fn before(&self, text: &str, spot: &Spot) -> Option<u8> {
        let start = spot.star - self.model(spot.key).star;
        Some(text.as_bytes()[start.checked_sub(1)?])
    }
    /// The letters of a kind in the move's name: the source's after `^`, the cost's after `~`.
    fn named_mask(&self, env: &Env, spot: &Spot, id: &str) -> Option<u8> {
        if let Some(b) = self
            .bound
            .iter()
            .find(|b| b.key == spot.key && b.masks.len() > 1 && !spot.first && !spot.second)
        {
            let role = match self.before(id, spot) {
                Some(b'^') => b.at(Role::Source),
                Some(b'~') => b.at(Role::Cost),
                _ => None,
            };
            if role.is_some() {
                return role;
            }
        }
        self.pick(env, spot)
    }
    /// Whose creature a move aims at, when both sides have one of that name.
    fn aimed_side(&self) -> Sym {
        let t = self.t;
        let mine = t.side.unwrap_or(self.models.players[0]);
        if !t.told(GIVES).is_null() || t.id.contains(":mine") {
            return mine;
        }
        crate::zones::other(mine.as_str()).into()
    }
    /// The move's label. Two creatures of one name, one on each side, are said in the order the move's name has them; the
    /// one that takes damage is said first and named last.
    fn label(&self, env: &Env, named: &[Spot]) -> Sym {
        let kind = |s: &Spot| self.model(s.key).kind;
        let found = self.find(self.t.label);
        let twins = |s: &Spot| {
            let its = named.iter().filter(|n| kind(n) == kind(s));
            let mut keys: Vec<Key> = its.map(|n| n.key).collect();
            keys.dedup();
            if self.t.id.starts_with("take:") {
                keys.reverse();
            }
            keys
        };
        if found.len() < 2 || !found.iter().any(|s| twins(s).len() > 1) {
            return self.text(self.t.label, env, None, self.aimed_side());
        }
        Self::named(&self.t.label, &found, |s| {
            let nth = found
                .iter()
                .filter(|f| kind(f) == kind(s) && f.star < s.star)
                .count();
            twins(s)
                .get(nth)
                .and_then(|key| held(env, *key))
                .or_else(|| self.pick(env, s))
        })
    }
    /// A name or a label: `side` is that of the creature when the text does not say it, `role` what it is to the move.
    fn text(&self, text: Sym, env: &Env, role: Option<Role>, side: Sym) -> Sym {
        if text.contains(ANY) {
            let said = text
                .split([':', '@'])
                .any(|part| self.models.players.iter().any(|p| **p == *part));
            let unsaid = |s: &Spot| {
                let kind = self.model(s.key).kind;
                env.iter()
                    .filter(|(k, _)| self.model(*k).kind == kind)
                    .min_by_key(|(k, _)| self.model(*k).side != side)
                    .map(|(key, mask)| {
                        let bound = self.bound.iter().find(|b| b.key == *key);
                        let its = bound.and_then(|b| role.and_then(|role| b.at(role)));
                        its.unwrap_or(*mask)
                    })
            };
            Self::named(&text, &self.find(text), |s| {
                // (a label ends with the source, between parentheses)
                let source = || {
                    let bound = self.bound.iter().find(|b| b.key == s.key)?;
                    bound.at(Role::Source)
                };
                if self.before(&text, s) == Some(b'(')
                    && let Some(mask) = source()
                {
                    Some(mask)
                } else if said || s.first || s.second {
                    self.pick(env, s).or_else(|| unsaid(s))
                } else {
                    unsaid(s).or_else(|| self.pick(env, s))
                }
            })
        } else {
            text
        }
    }
    fn renamed(&self, ir: &Ir, env: &Env) -> Ir {
        self.renamed_as(ir, env, None, self.aimed_side())
    }
    fn renamed_as(&self, ir: &Ir, env: &Env, role: Option<Role>, side: Sym) -> Ir {
        match ir {
            Ir::Str(s) if s.contains(ANY) => Ir::Str(self.text(*s, env, role, side)),
            _ if ir.is_map() => {
                if !ir.entries().iter().any(|(_, v)| mentions(v)) {
                    return ir.clone();
                }
                let own = self.t.side.unwrap_or(side);
                Ir::map(ir.entries().iter().map(|(k, v)| {
                    let (role, side) = match k.as_str() {
                        "sacrifices" | "returnsCost" => (Some(Role::Cost), own),
                        "sourceKind" => (Some(Role::Source), own),
                        _ => (role, side),
                    };
                    (*k, self.renamed_as(v, env, role, side))
                }))
            }
            _ if ir.is_list() && ir.items().iter().any(mentions) => Ir::list(
                ir.items()
                    .iter()
                    .map(|v| self.renamed_as(v, env, role, side)),
            ),
            _ => ir.clone(),
        }
    }

    /// Damage a creature deals to one protected from its colour is prevented (CR 702.16e), and so is what it would do.
    fn prevented(&self, new: &mut Transition) {
        if !self.t.is("strike") {
            return;
        }
        let colors = self.colors;
        if colors == 0 {
            return;
        }
        let shielded = |place: Sym| {
            HARM.contains(&zone(place)) && {
                let mut held = self.memo.shields.borrow_mut();
                let read = || {
                    let found = self.models.model_place(self.net, place);
                    let states = found.map_or(vec![], |(_, states)| states);
                    let each = states.iter().map(|s| self.whole(s.key, s.mask));
                    each.fold(0, |all, mask| all | mask)
                };
                held.entry(place).or_insert_with(read).to_owned() & colors != 0
            }
        };
        if !new.outputs.iter().any(|(p, _)| shielded(*p)) {
            return;
        }
        new.outputs.retain(|(p, _)| !shielded(*p));
        // it gains life for the damage dealt: what goes over to the player, if anything
        let over = new
            .outputs
            .iter()
            .find(|(p, _)| matches!(zone(*p), "lifeLost" | "poison"))
            .map(|(_, w)| *w);
        new.outputs = std::mem::take(&mut new.outputs)
            .into_iter()
            .filter_map(|(p, w)| match (zone(p), over) {
                ("lifeGained", None) => None,
                ("lifeGained", Some(over)) => Some((p, over)),
                _ => Some((p, w)),
            })
            .collect();
    }
}

fn with(env: &Env, key: Key, mask: u8) -> Env {
    env.iter()
        .copied()
        .filter(|(k, _)| *k != key)
        .chain([(key, mask)])
        .collect()
}
/// Whether a guard asks for one creature at a place where creatures are.
fn asks_one(g: &Guard) -> bool {
    HERE.contains(&zone(g.place))
        && g.op == crate::net::Op::Ge
        && g.rhs.constant().is_some_and(|n| n > 0.0)
}
fn mentions(ir: &Ir) -> bool {
    match ir {
        Ir::Str(s) => s.contains(ANY),
        _ if ir.is_map() => ir.entries().iter().any(|(_, v)| mentions(v)),
        _ if ir.is_list() => ir.items().iter().any(mentions),
        _ => false,
    }
}

/// The kind of a state, from its model's: the letters given with those it has.
pub fn kind_of(model: &Kind, given: u8) -> Kind {
    let own = model
        .keywords
        .iter()
        .filter_map(|k| k.as_str().strip_prefix(PROTECTION))
        .fold(0, |m, held| m | mask_of(held));
    let keywords: Keywords = model
        .keywords
        .iter()
        .filter(|k| !k.starts_with(PROTECTION))
        .chain([protection_keyword(text_of(own | given).chars())])
        .collect();
    Kind {
        keywords,
        ..model.clone()
    }
}

// -- a net for some states

/// What a net written for some states keeps of where it comes from.
pub struct States {
    /// The net of the two decks, its model kinds and their moves.
    pub base: Arc<PetriNet>,
    pub models: Arc<Models>,
    /// In order.
    pub held: Vec<State>,
    /// Where each move of this net stands, by its row.
    pub ranks: Vec<Rank>,
    /// What each reads of the states, by its row; none for one that names no model kind.
    reads: Vec<Option<Arc<Reads>>>,
    /// How many times the net has grown.
    age: u32,
    /// Those a position held that are not among them: `Stop::Unwritten` was raised for them.
    missed: Mutex<Vec<State>>,
}
impl std::fmt::Debug for States {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names = self.held.iter().map(|s| self.models.name(*s));
        f.debug_list().entries(names).finish()
    }
}

impl Models {
    /// How many moves name no model kind, count or make one, take one.
    pub fn sizes(&self) -> [usize; 3] {
        let of = |f: fn(&Row) -> bool| self.rows.iter().filter(|r| f(r)).count();
        [
            of(|r| *r == Row::Plain),
            of(|r| *r == Row::Global),
            of(|r| matches!(r, Row::Of(_))),
        ]
    }
}

impl States {
    /// The states a place names, when one of them is not written.
    fn lacks(&self, place: Sym) -> Option<Vec<State>> {
        if !place.contains(PROTECTION) {
            return None;
        }
        let (_, named) = self.models.model_place(&self.base, place)?;
        let mut lacked: Vec<State> = named;
        lacked.retain(|s| self.held.binary_search(s).is_err());
        (!lacked.is_empty()).then_some(lacked)
    }
    pub fn is_lacking(&self, place: Sym) -> bool {
        self.lacks(place).is_some()
    }
    /// Ends the computation: this place names a state no move was written for (`written_for` makes the net that has it).
    pub fn miss(&self, place: Sym) -> ! {
        let lacked = self.lacks(place).unwrap_or_default();
        let mut missed = self.missed.lock().unwrap_or_else(PoisonError::into_inner);
        missed.extend(lacked);
        missed.sort_unstable();
        missed.dedup();
        drop(missed);
        raise(Stop::Unwritten)
    }
    /// The names of the states a position held and this net does not have.
    pub fn missed(&self) -> Vec<Sym> {
        let missed = self.missed.lock().unwrap_or_else(PoisonError::into_inner);
        missed.iter().map(|s| self.models.name(*s)).collect()
    }
}

/// The state of a creature of `kind` that is given these protections; None when no move of the two decks gives one to it.
/// `Stop::Unwritten` when `net` has no moves for that state.
pub fn state_named(net: &PetriNet, side: Sym, kind: Sym, given: &str) -> Option<Sym> {
    let states = net.states.as_ref()?;
    let plain = states.models.plain(&states.base, side, kind)?;
    let own = states.models.kinds[plain.key as usize].own;
    let mask = mask_of(given) & !own;
    if mask == 0 {
        return None;
    }
    let name = states.models.name(State { mask, ..plain });
    if !net.kinds.contains_key(&(side, name)) {
        states.miss(sym!("bf:{side}:{name}"));
    }
    Some(name)
}

/// The net with the model kinds of `base` replaced by these states: their kinds, their places and their moves; the moves that
/// name no model kind are shared. The order the states are given in changes nothing, and a net with more states keeps the
/// name and the order of what this one has (`Rank`). It is what the whole net (`build_written_net`) is while no other state is reached, and a
/// position that holds another ends the computation (`States::miss`).
pub fn written_for(base: &Arc<PetriNet>, models: &Arc<Models>, states: &[State]) -> PetriNet {
    written(None, base, models, states).0
}

/// What growing a net did to its rows: those from `first` on are new, those of `changed` were written again; the others are
/// the same moves.
#[derive(Clone, Debug, Default)]
pub struct Grown {
    pub first: u32,
    pub changed: Vec<u32>,
}

/// `net`, written for some states, with these too and those a position held and it did not have (`States::miss`): what
/// `written_for` makes of them all, but for the numbers of the rows.
pub fn grow(net: &PetriNet, more: &[State]) -> (PetriNet, Grown) {
    let net = net.full.as_deref().unwrap_or(net);
    let held = net.states.as_ref().expect("a net written for states");
    let missed = held.missed.lock().unwrap_or_else(PoisonError::into_inner);
    let all: Vec<State> = [&held.held[..], &missed[..], more].concat();
    drop(missed);
    written(Some(net), &held.base, &held.models, &all)
}

/// MEASURE ONLY: by what a rewritten move changed (or "new"), how many and the seconds spent writing them.
pub static CAUSES: Mutex<std::collections::BTreeMap<String, (usize, f64)>> =
    Mutex::new(std::collections::BTreeMap::new());
fn caused(why: String, since: std::time::Instant) {
    let mut held = CAUSES.lock().unwrap_or_else(PoisonError::into_inner);
    let one = held.entry(why).or_insert((0, 0.0));
    one.0 += 1;
    one.1 += since.elapsed().as_secs_f64();
}
fn differ(a: &Transition, b: &Transition) -> String {
    let parts = [
        (
            "arcs",
            a.inputs != b.inputs || a.reads != b.reads || a.outputs != b.outputs,
        ),
        ("guards", a.guards != b.guards),
        ("resets", a.resets != b.resets),
        ("transfers", a.transfers != b.transfers),
        ("generic", a.generic != b.generic),
    ];
    let parts: Vec<&str> = parts.iter().filter(|(_, d)| *d).map(|(p, _)| *p).collect();
    parts.join("+")
}

fn written(
    from: Option<&PetriNet>,
    base: &Arc<PetriNet>,
    models: &Arc<Models>,
    states: &[State],
) -> (PetriNet, Grown) {
    let mut states = states.to_vec();
    states.sort_unstable();
    states.dedup();
    let states = &states[..];
    let mut out = PetriNet::clone(base);
    let named = |s: Sym| s.contains(ANY);

    let kinds = Arc::make_mut(&mut out.kinds);
    kinds.retain(|(_, kind), _| !named(*kind));
    for state in states {
        let model = &models.kinds[state.key as usize];
        let renamed = |k: Sym| -> Sym {
            k.as_str()
                .replace(ANY, &format!("{PROTECTION}{}", text_of(state.mask)))
                .into()
        };
        let mut info = kind_of(&base.kinds[&(model.side, model.kind)], state.mask);
        info.parents = info.parents.iter().copied().map(renamed).collect();
        for other in [&mut info.base, &mut info.uncounted, &mut info.copy_of] {
            *other = other.map(renamed);
        }
        kinds.insert((model.side, models.name(*state)), info);
    }

    let places = Arc::make_mut(&mut out.places);
    let pairs = Arc::make_mut(&mut out.pairs);
    places.retain(|p, _| !models.spots.contains_key(p));
    pairs.retain(|p, _| !models.spots.contains_key(p));
    for place in base.places.keys().filter(|p| models.spots.contains_key(p)) {
        let model = &base.places[place];
        let pair = base.pairs.get(place).copied();
        for (id, pick) in models.stated(*place, states) {
            if let Some((side, kind)) = pair {
                let key = models.keys.get(&(side, kind));
                let its = pick.iter().find(|s| Some(&s.key) == key);
                pairs.insert(id, (side, its.map_or(kind, |s| models.name(*s))));
            }
            let label = if model.label == *place {
                id
            } else {
                model.label
            };
            places.insert(
                id,
                crate::net::Place {
                    id,
                    label,
                    ..model.clone()
                },
            );
        }
    }
    base.breath.stage("states: kinds and places", &out);
    let before = from.and_then(|net| net.states.as_ref());
    let known = |s: &State| before.is_some_and(|b| b.held.binary_search(s).is_ok());
    let new: Vec<State> = states.iter().filter(|s| !known(s)).copied().collect();
    let keys: FxHashSet<Key> = states.iter().map(|s| s.key).collect();
    let mut moves = from.map_or_else(Moves::default, |net| net.transitions.clone());
    let (mut ranks, mut reads) = before.map_or_else(
        || (Vec::with_capacity(base.transitions.len()), vec![]),
        |b| (b.ranks.clone(), b.reads.clone()),
    );
    let age = before.map_or(0, |b| b.age + 1);
    let there = moves.order().clone();
    let first = moves.len();
    let mut changed: Vec<u32> = vec![];
    let mut open = from.is_none();
    let memo = Memo::default();
    let mut end = 0;
    for (row, t) in base.transitions.values().enumerate() {
        // its moves already there, in order
        let begin = end;
        while end < first && ranks[there.row(end)].0 as usize == row {
            end += 1;
        }
        let kind = models.rows[row];
        if kind == Row::Plain {
            if from.is_none() {
                moves.add_row(t.clone());
                ranks.push((row as u32, Box::default()));
                reads.push(None);
            }
            continue;
        }
        let takes = &models.takes[row];
        if !takes.iter().all(|key| keys.contains(key)) {
            continue;
        }
        let taken = from.is_none() || new.iter().any(|s| takes.contains(&s.key));
        let stale: Vec<usize> = (begin..end)
            .map(|place| there.row(place))
            .filter(|i| reads[*i].as_ref().is_some_and(|r| r.one_of(&new)))
            .collect();
        if !taken && stale.is_empty() {
            continue;
        }
        let mut one = models.row(base, row, t, states, &memo);
        let n = one.several();
        let mut last: Option<Box<[u8]>> = None;
        for i in stale {
            let pick: Box<[u8]> = ranks[i].1[..n].into();
            if last.as_ref() == Some(&pick) {
                continue; // (the second of one choice, written with the first)
            }
            let since = std::time::Instant::now();
            let mut why = String::from("written again, the same");
            let (written, read) = one.write(&pick);
            for (letters, mut new) in written {
                let of = |place: &usize| ranks[there.row(*place)].1 == letters;
                let place = (begin..end).find(of).expect("a move written before");
                let i = there.row(place);
                reads[i] = Some(read.clone());
                if **moves.at_row(i) != new {
                    why = differ(moves.at_row(i), &new);
                    new.age = Age(Some(age));
                    open |= !new.told(OPEN).is_null();
                    moves.rewrite(i, Arc::new(new));
                    changed.push(i as u32);
                }
            }
            caused(why, since);
            last = Some(pick);
        }
        if !taken {
            continue;
        }
        for pick in one.picks(from.map(|_| &new[..])) {
            let since = std::time::Instant::now();
            let (written, read) = one.write(&pick);
            for (letters, mut new) in written {
                new.age = Age(Some(age));
                open |= !new.told(OPEN).is_null();
                moves.add_row(Arc::new(new));
                ranks.push((row as u32, letters));
                reads.push(Some(read.clone()));
            }
            caused("new".into(), since);
        }
    }
    if from.is_some() && moves.len() > first {
        // the new ones are in order: each goes before the first of a higher rank
        let mut order: Vec<u32> = Vec::with_capacity(moves.len());
        let mut at = 0;
        for i in first..moves.len() {
            let (mut low, mut high) = (at, first);
            while low < high {
                let middle = low.midpoint(high);
                if ranks[there.row(middle)] < ranks[i] {
                    low = middle + 1;
                } else {
                    high = middle;
                }
            }
            order.extend((at..low).map(|place| there.row(place) as u32));
            order.push(i as u32);
            at = low;
        }
        order.extend((at..first).map(|place| there.row(place) as u32));
        moves.put_in_order(Order::new(order));
    }
    // where the moves of each row of the model net begin
    let mut starts: Vec<usize> = Vec::with_capacity(base.transitions.len() + 1);
    for place in 0..moves.len() {
        let row = ranks[moves.order().row(place)].0 as usize;
        while starts.len() <= row {
            starts.push(place);
        }
    }
    starts.resize(base.transitions.len() + 1, moves.len());
    let now = |id: &Sym| -> Vec<Sym> {
        let row = base.transitions.index_of(*id);
        row.map_or_else(
            || vec![*id],
            |row| {
                (starts[row]..starts[row + 1])
                    .map(|place| moves.at(place).id)
                    .collect()
            },
        )
    };

    base.breath.stage("states: moves", &out);

    // what waits on the stack: the moves of each mark, by the mark they take
    out.resolvers = Map::default();
    for (mark, steps) in &base.resolvers {
        if !named(*mark) {
            out.resolvers.insert(*mark, vec![]);
        }
        for id in steps.iter().flat_map(now) {
            let t = moves.listed(id).expect("a move of the net");
            let mut held = t.inputs.iter().map(|(p, _)| *p);
            let at = held.find(|p| p.starts_with("held:")).unwrap_or(*mark);
            out.resolvers.entry(at).or_default().push(id);
        }
    }
    let of = |ids: &Set<Sym>| ids.iter().flat_map(now).collect::<Set<Sym>>();
    (out.aimless, out.needs_stack) = (of(&base.aimless), of(&base.needs_stack));
    let asks = base.asks.iter();
    out.asks = asks
        .flat_map(|(id, asked)| now(id).into_iter().map(move |id| (id, asked.clone())))
        .collect();

    base.breath.stage("states: resolvers and asks", &out);

    // the tables of what is counted
    let nothing = Transition::new("", "", None, None, "");
    let writer = Writer {
        models,
        net: base,
        t: &nothing,
        states,
        bound: vec![],
        hidden: &[],
        single: true,
        colors: 0,
        memo: &memo,
    };
    let none = Env::new();
    let mut met = FxHashMap::default();
    let mut weigh = |w: &mut Expr| {
        if models.weight_names(*w, &mut met) {
            *w = writer.weight(*w, &none);
        }
    };
    out.counted.values_mut().for_each(&mut weigh);
    let arrivals = out.arrivals.values_mut().flatten();
    arrivals.for_each(|(_, w, _)| weigh(w));
    for ask in out.asks.values_mut().flatten() {
        weigh(&mut ask.times);
        ask.amount.iter_mut().for_each(&mut weigh);
        for (left, _, right, _) in &mut ask.under {
            weigh(left);
            weigh(right);
        }
    }
    for (_, copies) in out.per_cast.values_mut() {
        *copies = copies
            .iter()
            .flat_map(|p| {
                if named(*p) {
                    models
                        .stated(*p, states)
                        .into_iter()
                        .map(|(p, _)| p)
                        .collect()
                } else {
                    vec![*p]
                }
            })
            .collect();
    }
    let mut cards = Map::clone(&base.cards);
    for info in cards.values_mut() {
        info.presence.iter_mut().for_each(|(_, w)| weigh(w));
        for (_, guard, arcs) in info.gated.iter_mut().chain(&mut info.own_size) {
            weigh(&mut guard.rhs);
            arcs.iter_mut().for_each(|(_, w)| weigh(w));
        }
    }
    out.cards = Arc::new(cards);

    base.breath.stage("states: what is counted", &out);
    if open && base.transitions.numbers.is_some() {
        moves.numbers = Some(Arc::new(Numbers::new(&moves)));
    }
    out.transitions = moves;
    base.breath.stage("states: numbers", &out);
    out.full = None;
    out.states = Some(Arc::new(States {
        base: base.clone(),
        models: models.clone(),
        held: states.to_vec(),
        ranks,
        reads,
        age,
        missed: Mutex::default(),
    }));
    let grown = Grown {
        first: first as u32,
        changed,
    };
    (out, grown)
}
