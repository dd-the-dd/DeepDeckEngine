//! `petri_net.Moves` and `numbers.py`: a net's moves by id, the payments and namings made when asked
//! for, and the moves of a chosen number larger than those written.

use crate::Map;
use crate::expr::{Expr, Node, constant, least, lin, unless};
use crate::ir::Ir;
use crate::net::{
    Age, Family as GuardFamily, GENERIC_FIRST, NAMING, Op, PetriNet, Transition, count,
    entered_naming, paid_first,
};
use crate::sym;
use crate::sym::Sym;
use crate::zones::COLORS;
use rustc_hash::FxHashMap;
use std::sync::{Arc, Mutex, PoisonError};

/// The numbers written out at least.
pub const WRITTEN: i64 = 10;
/// The provenance key of a move whose number has no maximum: the letter of its id tag.
pub const OPEN: &str = "openNumber";

type Made = (Arc<Transition>, Option<Arc<Transition>>);

/// Where each row of a net that has grown stands (`shields::grow`): a row keeps its number for good, and the moves written
/// later go between those there. Both empty while the rows are in order.
#[derive(Clone, Debug, Default)]
pub struct Order {
    rows: Vec<u32>,
    places: Vec<u32>,
}
impl Order {
    /// Of all the rows, in order.
    pub(crate) fn new(rows: Vec<u32>) -> Self {
        let mut places = vec![0; rows.len()];
        for (place, row) in rows.iter().enumerate() {
            places[*row as usize] = place as u32;
        }
        Self { rows, places }
    }
    pub fn is_plain(&self) -> bool {
        self.rows.is_empty()
    }
    /// The row that stands there.
    #[inline]
    pub fn row(&self, place: usize) -> usize {
        self.rows.get(place).map_or(place, |row| *row as usize)
    }
    /// Where a row stands.
    #[inline]
    pub fn place(&self, row: usize) -> usize {
        self.places.get(row).map_or(row, |place| *place as usize)
    }
}

/// A net's moves by id, in the order they were added, or in their `Order`.
#[derive(Debug, Default)]
pub struct Moves {
    /// `None`: a move removed while the net is built. Closing the gap moves every move after it, so many gaps are closed at
    /// once (`close`).
    held: Map<Sym, Option<Arc<Transition>>>,
    order: Arc<Order>,
    /// How many of them are `None`.
    gone: usize,
    /// Each payment (or name) asked for, with the move it was made from.
    paid: Mutex<FxHashMap<Sym, Made>>,
    pub numbers: Option<Arc<Numbers>>,
}

impl Clone for Moves {
    fn clone(&self) -> Self {
        Self {
            held: self.held.clone(),
            order: self.order.clone(),
            gone: self.gone,
            paid: Mutex::default(),
            numbers: self.numbers.clone(),
        }
    }
}
impl FromIterator<Arc<Transition>> for Moves {
    fn from_iter<I: IntoIterator<Item = Arc<Transition>>>(moves: I) -> Self {
        Self {
            held: moves.into_iter().map(|t| (t.id, Some(t))).collect(),
            ..Self::default()
        }
    }
}

type Row<'a> = (&'a Sym, &'a Option<Arc<Transition>>);

/// The rows of a net's moves, in order: one after the other while they are in order themselves, which is far quicker for the
/// many readers that go through all the moves.
enum Walk<'a> {
    Plain(indexmap::map::Iter<'a, Sym, Option<Arc<Transition>>>),
    Placed(&'a Moves, std::slice::Iter<'a, u32>),
}
impl<'a> Walk<'a> {
    #[inline]
    fn next(&mut self) -> Option<Row<'a>> {
        match self {
            Self::Plain(rows) => rows.next(),
            Self::Placed(moves, rows) => moves.held.get_index(*rows.next()? as usize),
        }
    }
    fn next_back(&mut self) -> Option<Row<'a>> {
        match self {
            Self::Plain(rows) => rows.next_back(),
            Self::Placed(moves, rows) => moves.held.get_index(*rows.next_back()? as usize),
        }
    }
}

/// The moves that are not removed, in order: `left` of them.
struct Listed<'a> {
    walk: Walk<'a>,
    left: usize,
}
impl<'a> Iterator for Listed<'a> {
    type Item = (Sym, &'a Arc<Transition>);
    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let (id, Some(t)) = self.walk.next()? {
                self.left -= 1;
                return Some((*id, t));
            }
        }
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.left, Some(self.left))
    }
}
impl DoubleEndedIterator for Listed<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        loop {
            if let (id, Some(t)) = self.walk.next_back()? {
                self.left -= 1;
                return Some((*id, t));
            }
        }
    }
}
impl ExactSizeIterator for Listed<'_> {}

impl Moves {
    pub fn len(&self) -> usize {
        self.held.len() - self.gone
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// The listed moves, in order.
    pub fn values(&self) -> impl ExactSizeIterator<Item = &Arc<Transition>> + DoubleEndedIterator {
        self.iter().map(|(_, t)| t)
    }
    pub fn iter(
        &self,
    ) -> impl ExactSizeIterator<Item = (Sym, &Arc<Transition>)> + DoubleEndedIterator {
        let walk = if self.order.is_plain() {
            Walk::Plain(self.held.iter())
        } else {
            Walk::Placed(self, self.order.rows.iter())
        };
        Listed {
            walk,
            left: self.len(),
        }
    }
    /// `list(net.transitions)`: to change the net while going through it.
    pub fn ids(&self) -> Vec<Sym> {
        self.iter().map(|(id, _)| id).collect()
    }
    /// `list(net.transitions.values())`: the moves as they are now (a later `get_mut` does not change these).
    pub fn all(&self) -> Vec<Arc<Transition>> {
        self.values().cloned().collect()
    }
    /// A move of the net itself: no payment, name or larger number.
    pub fn listed(&self, id: Sym) -> Option<&Arc<Transition>> {
        self.held.get(&id)?.as_ref()
    }
    /// By its place in the order, once the net is built (no gap is left).
    pub fn at(&self, index: usize) -> &Arc<Transition> {
        debug_assert_eq!(self.gone, 0);
        self.at_row(self.order.row(index))
    }
    pub fn index_of(&self, id: Sym) -> Option<usize> {
        self.row_of(id).map(|row| self.order.place(row))
    }

    // the rows: a move keeps its own when the net grows, its place in the order does not

    pub fn order(&self) -> &Arc<Order> {
        &self.order
    }
    pub fn at_row(&self, row: usize) -> &Arc<Transition> {
        self.held[row].as_ref().expect("a listed move")
    }
    pub fn row_of(&self, id: Sym) -> Option<usize> {
        debug_assert_eq!(self.gone, 0);
        self.held.get_index_of(&id)
    }
    /// The move of a row, written again: the same name.
    pub(crate) fn rewrite(&mut self, row: usize, t: Arc<Transition>) {
        let (id, held) = self.held.get_index_mut(row).expect("a listed move");
        assert_eq!(*id, t.id, "a move written again keeps its name");
        *held = Some(t);
    }
    /// A move of a row of its own, the last: `put_in_order` says where it stands.
    pub(crate) fn add_row(&mut self, t: Arc<Transition>) {
        let (id, known) = (t.id, self.held.insert(t.id, Some(t)));
        assert!(known.is_none(), "two moves named {id}");
    }
    pub(crate) fn put_in_order(&mut self, order: Order) {
        assert_eq!(order.rows.len(), self.held.len(), "every row has its place");
        self.order = Arc::new(order);
    }
    /// The rows in order again, before the net is changed otherwise than by growing.
    fn plain(&mut self) {
        if !self.order.is_plain() {
            let held = self.iter().map(|(id, t)| (id, Some(t.clone()))).collect();
            self.held = held;
            self.order = Arc::default();
            self.gone = 0;
        }
    }
    pub(crate) fn insert(&mut self, t: Transition) {
        self.push(Arc::new(t));
    }
    /// A move shared with another net.
    pub(crate) fn push(&mut self, t: Arc<Transition>) {
        self.plain();
        if self.held.get(&t.id).is_some_and(Option::is_none) {
            self.held.shift_remove(&t.id); // (removed, then added: the last of the list)
            self.gone -= 1;
        }
        self.held.insert(t.id, Some(t));
    }
    /// A listed move, to change in place. An `Arc` taken before keeps what the move was: read it again by
    /// its id where Python goes on with the same object.
    pub fn get_mut(&mut self, id: Sym) -> Option<&mut Transition> {
        self.held.get_mut(&id)?.as_mut().map(Arc::make_mut)
    }
    /// `del net.transitions[id]`: the others keep their order.
    pub fn remove(&mut self, id: Sym) -> Option<Arc<Transition>> {
        self.plain();
        let old = self.held.get_mut(&id)?.take()?;
        self.gone += 1;
        if self.gone * 2 > self.held.len() {
            self.close();
        }
        Some(old)
    }
    /// Many at once, in one pass.
    pub fn retain(&mut self, keep: impl Fn(Sym) -> bool) {
        self.plain();
        self.held.retain(|id, t| t.is_some() && keep(*id));
        self.gone = 0;
    }
    /// Close the gaps the removed moves left.
    pub(crate) fn close(&mut self) {
        if self.gone > 0 {
            self.retain(|_| true);
        }
    }

    /// `id in net.transitions`: a payment, a name or a larger number is one.
    pub fn contains(&self, id: Sym) -> bool {
        self.listed(id).is_some() || self.payment(id).is_some() || self.larger_of(id).is_some()
    }
    /// `net.transitions.get(id)`.
    pub fn get(&self, id: Sym) -> Option<Arc<Transition>> {
        self.listed(id)
            .cloned()
            .or_else(|| self.payment(id))
            .or_else(|| self.larger_of(id))
    }
    /// `net.transitions[id]`.
    pub fn need(&self, id: Sym) -> Arc<Transition> {
        self.get(id).unwrap_or_else(|| panic!("no move {id}"))
    }

    fn larger_of(&self, id: Sym) -> Option<Arc<Transition>> {
        self.numbers.as_ref().and_then(|n| n.make(id))
    }

    fn made(
        &self,
        id: Sym,
        from: Arc<Transition>,
        make: impl FnOnce(&Transition) -> Option<Transition>,
    ) -> Option<Arc<Transition>> {
        let mut paid = self.paid.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((held, made)) = paid.get(&id).filter(|(held, _)| Arc::ptr_eq(held, &from)) {
            let _ = held;
            return made.clone();
        }
        let made = make(&from).map(Arc::new);
        paid.insert(id, (from, made.clone()));
        made
    }

    /// `payment`: the move a tagged id asks for (`<move>#naming:<card>`, `<move>@gen:<colour>`).
    pub fn payment(&self, id: Sym) -> Option<Arc<Transition>> {
        if let Some((plain, name)) = id.as_str().split_once(NAMING) {
            return self.made(id, self.get(plain.into())?, |t| entered_naming(t, name));
        }
        let (base, color) = id.as_str().rsplit_once(GENERIC_FIRST)?;
        let base = Sym::new(base);
        let t = self
            .listed(base)
            .cloned()
            .or_else(|| self.larger_of(base))?;
        if color.len() != 1 || !COLORS.contains(color) {
            return None;
        }
        self.made(id, t, |t| paid_first(t, color))
    }

    /// The other payments of a move, one per colour it may pay its generic with first.
    pub fn payments(&self, t: &Transition) -> Vec<Arc<Transition>> {
        if t.generic.is_none() {
            return vec![];
        }
        COLORS
            .chars()
            .filter_map(|c| self.payment(sym!("{}{GENERIC_FIRST}{c}", t.id)))
            .collect()
    }
}

// -- numbers

/// A number's tag in a name: `:n7` or `:x7` before the end or one of `:~@^#`.
struct Tag {
    letter: char,
    n: i64,
}

fn tags(text: &str) -> Vec<Tag> {
    let bytes = text.as_bytes();
    let (mut out, mut at) = (Vec::new(), 0);
    while at < bytes.len() {
        if bytes[at] == b':' && matches!(bytes.get(at + 1), Some(b'n' | b'x')) {
            let digits = bytes[at + 2..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            let end = at + 2 + digits;
            if digits > 0
                && ends(bytes, end)
                && let Ok(n) = text[at + 2..end].parse()
            {
                out.push(Tag {
                    letter: char::from(bytes[at + 1]),
                    n,
                });
                at = end;
                continue;
            }
        }
        at += 1;
    }
    out
}

fn ends(bytes: &[u8], at: usize) -> bool {
    bytes.get(at).is_none_or(|b| b":~@^#".contains(b))
}

/// Each `:<letter><n>` tag of `name` as `:<letter><with>`.
fn retagged(name: &str, letter: char, n: i64, with: &str) -> Sym {
    let tag = format!(":{letter}{n}");
    let (mut out, mut rest) = (String::with_capacity(name.len()), name);
    while let Some(at) = rest.find(&tag) {
        let end = at + tag.len();
        out.push_str(&rest[..at]);
        if ends(rest.as_bytes(), end) {
            out.push_str(&format!(":{letter}{with}"));
        } else {
            out.push_str(&tag);
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out.into()
}

pub fn template(name: &str, letter: char, n: i64) -> Sym {
    retagged(name, letter, n, "*")
}

/// The shape of a weight (itself, its constants at 0) and its constants.
fn constants(expr: Expr, out: &mut Vec<f64>) -> Expr {
    match expr.node() {
        Node::Lin(l) => {
            out.push(l.constant);
            lin(0.0, l.terms.iter().copied(), l.floor)
        }
        Node::Unless(place, inner) => unless(*place, constants(*inner, out)),
        Node::Least(a, b) => {
            let a = constants(*a, out);
            least(a, constants(*b, out))
        }
    }
}

/// `last` grown `k` times by what it has more than `before` (the same shape).
fn grown(last: Expr, before: Expr, k: f64) -> Expr {
    match (last.node(), before.node()) {
        (Node::Lin(l), Node::Lin(b)) if l.constant != b.constant => lin(
            l.constant + k * (l.constant - b.constant),
            l.terms.iter().copied(),
            l.floor,
        ),
        (Node::Unless(place, l), Node::Unless(_, b)) => unless(*place, grown(*l, *b, k)),
        (Node::Least(a, b), Node::Least(c, d)) => least(grown(*a, *c, k), grown(*b, *d, k)),
        _ => last,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArcKind {
    In,
    Read,
    Out,
    Guard(Op, GuardFamily),
    Generic,
}

fn weights(t: &Transition) -> Vec<(ArcKind, Sym, Expr)> {
    let arcs = |kind: ArcKind, arcs: &[(Sym, Expr)]| {
        arcs.iter().map(|(p, w)| (kind, *p, *w)).collect::<Vec<_>>()
    };
    let mut out = arcs(ArcKind::In, &t.inputs);
    out.extend(arcs(ArcKind::Read, &t.reads));
    out.extend(arcs(ArcKind::Out, &t.outputs));
    out.extend(
        t.guards
            .iter()
            .map(|g| (ArcKind::Guard(g.op, g.family), g.place, g.rhs)),
    );
    out.extend(t.generic.map(|(side, w)| (ArcKind::Generic, side, w)));
    out
}

/// The last two moves written of one choice of a number, and that number.
#[derive(Debug)]
pub struct Family {
    pub template: Sym,
    pub letter: char,
    pub before: Arc<Transition>,
    pub last: Arc<Transition>,
    pub n: i64,
}

impl Family {
    /// (kind of arc, place, what one more adds) for each arc that grows by a plain amount.
    pub fn slopes(&self) -> Vec<(ArcKind, Sym, f64)> {
        weights(&self.before)
            .into_iter()
            .zip(weights(&self.last))
            .filter_map(|((kind, place, a), (_, _, b))| {
                let (mut low, mut high) = (vec![], vec![]);
                constants(a, &mut low);
                constants(b, &mut high);
                let (low, high) = (
                    low.iter().fold(0.0, |s, v| s + v),
                    high.iter().fold(0.0, |s, v| s + v),
                );
                (high != low).then_some((kind, place, high - low))
            })
            .collect()
    }

    /// Whether some number is too large for what there is: it takes more, or what a guard asks for grows.
    fn grows_cost(&self) -> bool {
        self.slopes().iter().any(|(kind, _, more)| match kind {
            ArcKind::In | ArcKind::Generic | ArcKind::Guard(Op::Ge, _) => *more > 0.0,
            ArcKind::Guard(Op::Le, _) => *more < 0.0,
            _ => false,
        })
    }

    /// The move of the number `n`.
    fn written_for(&self, n: i64) -> Transition {
        let (before, last) = (&self.before, &self.last);
        let k = (n - self.n) as f64;
        let name = |text: &str| retagged(text, self.letter, self.n, &n.to_string());
        let arcs = |a: &[(Sym, Expr)], b: &[(Sym, Expr)]| {
            a.iter()
                .zip(b)
                .map(|((_, v), (p, w))| (name(p), grown(*w, *v, k)))
                .collect::<Vec<_>>()
        };
        let provenance = Ir::map(
            last.provenance
                .entries()
                .iter()
                .filter(|(key, _)| *key != *"merged")
                .map(|(key, value)| {
                    let value = match value {
                        _ if matches!(key.as_str(), "chosen" | "x") => Ir::Int(n),
                        Ir::Str(text) => Ir::Str(name(text)),
                        other => other.clone(),
                    };
                    (*key, value)
                }),
        );
        let label = last
            .label
            .replace(&format!("(chooses {})", self.n), &format!("(chooses {n})"))
            .replace(&format!("(X={})", self.n), &format!("(X={n})"));
        Transition {
            id: name(&last.id),
            label: label.into(),
            inputs: arcs(&before.inputs, &last.inputs),
            reads: arcs(&before.reads, &last.reads),
            outputs: arcs(&before.outputs, &last.outputs),
            generic: match (last.generic, before.generic) {
                (Some((side, w)), Some((_, v))) => Some((side, grown(w, v, k))),
                (held, _) => held,
            },
            guards: before
                .guards
                .iter()
                .zip(&last.guards)
                .map(|(b, g)| g.renamed(name(&g.place), grown(g.rhs, b.rhs, k)))
                .collect(),
            provenance,
            // (either one written again makes another move of it)
            age: Age(last.age.0.max(before.age.0)),
            ..Transition::clone(last)
        }
    }
}

type AtPlace = Vec<(Arc<Family>, Arc<Transition>)>;

/// The families of one net, by the id of their last move written.
#[derive(Debug, Default)]
pub struct Numbers {
    pub families: Map<Sym, Arc<Family>>,
    templates: FxHashMap<Sym, Arc<Family>>,
    /// The last move of each family that does not grow evenly.
    pub uneven: Vec<Sym>,
    places: FxHashMap<Sym, Vec<Arc<Family>>>,
    made: Mutex<FxHashMap<Sym, Arc<Transition>>>,
    at: Mutex<FxHashMap<Sym, AtPlace>>,
}

impl Numbers {
    pub fn new(moves: &Moves) -> Self {
        let mut groups: Map<(Sym, char), Map<i64, Arc<Transition>>> = Map::default();
        for t in moves.values() {
            if let Some(letter) = t.told(OPEN).text().chars().next() {
                let n = t
                    .told(if letter == 'n' { "chosen" } else { "x" })
                    .num()
                    .unwrap_or_default() as i64;
                groups
                    .entry((template(&t.id, letter, n), letter))
                    .or_default()
                    .insert(n, t.clone());
            }
        }
        let mut out = Self::default();
        for ((template, letter), moves) in groups {
            let n = moves.keys().copied().max().unwrap_or_default();
            let last = moves[&n].id;
            match even(
                template,
                letter,
                [2, 1, 0].map(|k| moves.get(&(n - k)).cloned()),
                n,
            ) {
                Some(family) => {
                    let family = Arc::new(family);
                    out.families.insert(last, family.clone());
                    out.templates.insert(template, family);
                }
                None => out.uneven.push(last),
            }
        }
        for family in out.families.values() {
            for (place, _) in &family.last.inputs {
                let named = self::template(place, family.letter, family.n);
                if named != *place {
                    out.places.entry(named).or_default().push(family.clone());
                }
            }
        }
        out
    }

    /// The move of this id, when it is a written one with a larger number.
    pub fn make(&self, id: Sym) -> Option<Arc<Transition>> {
        let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(done) = made.get(&id) {
            return Some(done.clone());
        }
        let (family, n) = tags(&id).into_iter().find_map(|tag| {
            self.templates
                .get(&template(&id, tag.letter, tag.n))
                .filter(|f| tag.n > f.n)
                .map(|f| (f, tag.n))
        })?;
        let t = Arc::new(family.written_for(n));
        made.insert(id, t.clone());
        Some(t)
    }

    /// After the last move written of a choice, the moves of its larger numbers, without end when they cost more.
    pub fn larger(&self, t: &Transition) -> impl Iterator<Item = Arc<Transition>> + '_ {
        let family = self.families.get(&t.id).filter(|f| f.grows_cost());
        let id = t.id;
        family.into_iter().flat_map(move |f| {
            (f.n + 1..).map_while(move |n| self.make(retagged(&id, f.letter, f.n, &n.to_string())))
        })
    }

    /// The moves that take a token of `place`, named after a number larger than the written ones.
    pub fn at(&self, place: Sym) -> AtPlace {
        let mut at = self.at.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = at.get(&place) {
            return found.clone();
        }
        let mut found = Vec::new();
        for tag in tags(&place) {
            for family in self
                .places
                .get(&template(&place, tag.letter, tag.n))
                .into_iter()
                .flatten()
            {
                if family.letter == tag.letter && tag.n > family.n {
                    let t = Arc::new(family.written_for(tag.n));
                    let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
                    found.push((family.clone(), made.entry(t.id).or_insert(t).clone()));
                }
            }
        }
        at.insert(place, found.clone());
        found
    }
}

fn even(
    template: Sym,
    letter: char,
    moves: [Option<Arc<Transition>>; 3],
    n: i64,
) -> Option<Family> {
    let [Some(one), Some(two), Some(three)] = moves else {
        return None;
    };
    let mut read = [&one, &two, &three].into_iter().enumerate().map(|(k, t)| {
        let mut values = Vec::new();
        let row: Vec<_> = weights(t)
            .into_iter()
            .map(|(kind, place, w)| {
                (
                    kind,
                    self::template(&place, letter, n - 2 + k as i64),
                    constants(w, &mut values),
                )
            })
            .collect();
        (
            (
                row,
                t.resets.clone(),
                t.transfers.clone(),
                t.kind,
                t.batch,
                t.max_fires,
                t.urgent,
                t.priority,
            ),
            values,
        )
    });
    let (Some((r1, a)), Some((r2, b)), Some((r3, c))) = (read.next(), read.next(), read.next())
    else {
        return None;
    };
    drop(read);
    let steady = a
        .iter()
        .zip(&b)
        .zip(&c)
        .all(|((a, b), c)| (a + c - 2.0 * b).abs() <= 1e-9);
    (r1 == r2 && r2 == r3 && steady).then_some(Family {
        template,
        letter,
        before: two,
        last: three,
        n,
    })
}

/// `numbers.attach`: reads the families of `net`; one that does not grow evenly stops at its last number.
pub fn attach(net: &mut PetriNet) {
    let found = Arc::new(Numbers::new(&net.transitions));
    for id in &found.uneven {
        count(&mut net.unclassified, "chooseNumber:uneven");
        let theirs = net
            .transitions
            .listed(*id)
            .is_some_and(|t| !t.of("me") && !t.told("approximate").truthy());
        if theirs {
            let place = net.place_as("approxXCap", "rule", None, "", false);
            if let Some(t) = net.transitions.get_mut(*id) {
                t.outputs.push((place, constant(1.0)));
                t.tell("approximate", "its number stops at the last one written");
            }
        }
    }
    net.transitions.numbers = Some(found);
}

/// `optimistic`: the last move written of a choice, with what it gives read for the largest number its
/// controller could pay. None when `t` is no such move, or gives no more for more.
pub fn optimistic(net: &PetriNet, t: &Transition) -> Option<Transition> {
    let family = net.transitions.numbers.as_ref()?.families.get(&t.id)?;
    // what is left once the last number is paid (a constant, and the places that make it), and what one more takes of it
    let mut paid: Option<(f64, Vec<(f64, Sym)>, f64)> = None;
    for ((kind, place, a), (_, _, b)) in weights(&family.before)
        .into_iter()
        .zip(weights(&family.last))
    {
        if let (ArcKind::In | ArcKind::Generic, Some(low), Some(high)) =
            (kind, a.constant(), b.constant())
            && high > low
            && (paid.is_none() || kind == ArcKind::Generic)
        {
            let pool = if kind == ArcKind::Generic {
                sym!("mana:{place}")
            } else {
                place
            };
            paid = Some((-high, vec![(1.0, pool)], high - low));
        } else if let (None, ArcKind::Guard(Op::Le, _), Some(before), Some(last)) =
            (&paid, kind, a.as_lin(), b.as_lin())
            && last.constant < before.constant
        {
            // (the life there is: what it has lost already is left out)
            let room = last.terms.iter().filter(|t| t.coef > 0.0);
            paid = Some((
                last.constant,
                room.map(|t| (t.coef, t.place)).collect(),
                before.constant - last.constant,
            ));
        }
    }
    let (left, room, step) = paid?;
    let mut changed = false;
    let outputs = family
        .before
        .outputs
        .iter()
        .zip(&family.last.outputs)
        .map(|((_, a), (p, b))| match (a.constant(), b.constant()) {
            (Some(low), Some(high)) if high > low => {
                let more = (high - low) / step;
                changed = true;
                let room = room.iter().map(|(n, place)| (more * n, *place, false));
                (*p, lin(high + more * left, room, 0.0))
            }
            _ => (*p, *b),
        })
        .collect();
    changed.then(|| Transition {
        outputs,
        ..t.clone()
    })
}

/// `compared`: whether some filter or condition of these rules reads the chosen number.
pub fn compared(rules: &Ir, mentions_x: &dyn Fn(&Ir) -> bool) -> bool {
    match rules {
        Ir::Map(entries) => entries.iter().any(|(key, value)| {
            matches!(
                key.as_str(),
                "where" | "condition" | "filter" | "left" | "right"
            ) && mentions_x(value)
                || compared(value, mentions_x)
        }),
        _ => rules.items().iter().any(|r| compared(r, mentions_x)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moves(ids: &[&str]) -> Moves {
        let named = |id: &&str| Arc::new(Transition::new(*id, "mana", None, None, *id));
        ids.iter().map(named).collect()
    }
    fn ids(moves: &Moves) -> Vec<&'static str> {
        moves.ids().into_iter().map(|id| id.as_str()).collect()
    }

    #[test]
    fn a_removed_move_leaves_the_others_in_order() {
        let mut held = moves(&["a", "b", "c", "d", "e"]);
        assert_eq!(held.remove("b".into()).map(|t| t.id), Some("b".into()));
        assert!(held.remove("b".into()).is_none());
        assert!(held.listed("b".into()).is_none() && held.get_mut("b".into()).is_none());
        assert!(!held.contains("b".into()));
        assert_eq!((held.len(), held.values().len()), (4, 4));
        assert_eq!(ids(&held), ["a", "c", "d", "e"]);
        assert_eq!(held.values().next_back().map(|t| t.id), Some("e".into()));
        held.close();
        assert_eq!(ids(&held), ["a", "c", "d", "e"]);
        assert_eq!(held.index_of("c".into()), Some(1));
        assert_eq!(held.at(1).id, "c");
    }

    #[test]
    fn a_move_removed_then_added_is_the_last() {
        let mut held = moves(&["a", "b", "c", "d"]);
        held.remove("b".into());
        held.insert(Transition::new("b", "mana", None, None, "b"));
        assert_eq!((held.len(), ids(&held)), (4, vec!["a", "c", "d", "b"]));
    }

    #[test]
    fn most_moves_removed_close_the_gaps() {
        let mut held = moves(&["a", "b", "c", "d"]);
        for id in ["a", "b", "d"] {
            held.remove(id.into());
        }
        assert_eq!((held.gone, ids(&held)), (0, vec!["c"]));
        held.retain(|_| false);
        assert!(held.is_empty());
    }
}
