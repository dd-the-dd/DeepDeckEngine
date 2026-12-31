//! An exact search on the net itself: no game is played at random, no hand is dealt, nothing is asked of v5's playouts.
//!
//! A node is a position and who, or what, decides there. My moves and the other side's are choices; a draw, a card seen on top, a
//! milled card, a hidden hand are chance nodes with one branch per card name, its probability counted in what is left. Each node
//! has two bounds, proven for the game below, and only those are used to choose what to open next: the best move so far for the
//! side to move, and at a chance node the branch whose probability times the gap of its bounds is the largest. Positions reached
//! in several ways are one node.
//!
//! Only a `Finished` position can be given a number: nothing waits on the stack, no automatic move, draw, look or choice is
//! still due. Everything else has to be opened.
//!
//! What I do never depends on cards I have not seen. Before the hidden hand is dealt my node takes its best move. After it is,
//! the node knows more than I do: its upper bound still takes the best move (knowing more never hurts), its lower bound and its
//! estimate only what I can commit to blindly, to pass. The other side is taken to know my hand, the worst case for me.
//!
//! Both players act whenever they get priority: on each spell, ability and trigger, and in each step, the active one first. A
//! moment is left out only when it is the same as the next one of that player: nothing has changed since it last let things go
//! on, nor has the other one given up a move (`Mark::idle`). What the active player may do in its draw step waits for its main
//! phase, and what the other one may do at the end of a main phase for the step that follows.
//!
//! The game searched is still smaller than the real one: each cost is paid one way; a counterspell stops the spell on top of the
//! stack, whose player pays what is asked whenever it can; nobody answers its own spell, ability or trigger; what is pinned on
//! an attack before blocks is chosen with the blocks. A request this search cannot read is `stuck`: it keeps the bounds -1 and 1.
//!
//! A first pass takes one side's spells and abilities away (`mutes`); it still attacks, blocks and does what is forced. Fewer
//! choices for the other side: its value is a ceiling of mine. Fewer for me: a floor. No hand has to be dealt for the first, so
//! it is a much smaller search, and what it proves of a position is where the full search starts from (`Proven`).

use super::belief::Belief;
use super::cells::{Cells, kinds};
use super::held::{LATE, Lots};
use super::position::{Hidden, Position};
use super::ranked::{Need, Unseen};
use super::read::{Reader, Threat};
use crate::search::mover::Mover;
use crate::search::turn_tree::Contresort;
use deepdeck_net::zones::{STEPS, is_priority_step, phase_place};
use deepdeck_net::{Ir, Live, Map, Marking, Sym, Transition, ir, marking_key, sym};
use rustc_hash::{FxHashMap, FxHashSet, FxHasher};
use std::cell::{Cell, OnceCell, RefCell};
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

/// Zones that hold something still to be done.
const DUE: [&str; 9] = [
    "trig",
    "held",
    "stack",
    "owed",
    "owedA",
    "owedB",
    "owedH",
    "untapOwed",
    "digLeft",
];

/// The moves nobody owes.
const FREE: [&str; 13] = [
    "cast", "land", "activate", "attack", "block", "pass", "mana", "convoke", "resolve", "offer",
    "claim", "draw", "look",
];

/// A position where nothing is left to happen by itself: the only kind that has a value.
pub struct Finished<'a>(&'a Marking);

impl<'a> Finished<'a> {
    /// The place that still waits, otherwise.
    pub fn of(net: &Live, marking: &'a Marking) -> Result<Self, Sym> {
        // (nor a combat half resolved)
        let fights = |p: &Sym| p.starts_with("atk:") || p.starts_with("blocking:");
        let fight = marking.iter().find(|(p, n)| *n >= 1.0 && fights(p));
        if let Some(place) = due(marking).or(fight.map(|(p, _)| p)) {
            return Err(place);
        }
        if let Some(t) = net.enabled_transitions(marking).iter().find(|t| t.urgent) {
            return Err(t.id);
        }
        match net
            .players
            .iter()
            .find(|q| unnamed_in_graveyard(marking, **q) > 0)
        {
            Some(q) => Err(sym!("gy:{q}")),
            None => Ok(Self(marking)),
        }
    }
    pub fn marking(&self) -> &Marking {
        self.0
    }
}

fn due(marking: &Marking) -> Option<Sym> {
    let waits = |place: Sym| {
        let zone = place.as_str().split(':').next().unwrap_or("");
        DUE.contains(&zone) || zone.ends_with("Req")
    };
    let mut found: Vec<Sym> = marking
        .iter()
        .filter(|(p, n)| *n >= 1.0 && waits(*p))
        .map(|(p, _)| p)
        .collect();
    found.sort_unstable();
    found.first().copied()
}

fn named(marking: &Marking, zone: &str, q: Sym) -> Vec<(Sym, i64)> {
    let prefix = format!("{zone}:{q}:");
    let mut found: Vec<(Sym, i64)> = marking
        .iter()
        .filter(|(_, n)| *n >= 1.0)
        .filter_map(|(p, n)| Some((Sym::new(p.as_str().strip_prefix(&prefix)?), n as i64)))
        .collect();
    found.sort_unstable();
    found
}
/// The position with nothing of this hand named, its cards back among the unseen ones.
pub(super) fn unnamed(m: &Marking, q: Sym) -> Marking {
    let mut out = m.clone();
    for (card, n) in named(m, "hand", q) {
        out.add(sym!("hand:{q}:{card}"), -(n as f64));
        out.add(sym!("lib:{q}:{card}"), n as f64);
    }
    out.compact()
}
/// All that can be told of a position by who does not see the hands and libraries of `others`: everything but the names there.
pub(super) fn view(m: &Marking, others: &[Sym], said: impl Hash) -> u64 {
    let zones = ["hand", "lib", "top", "told"];
    let hidden: Vec<String> = others
        .iter()
        .flat_map(|o| zones.map(|zone| format!("{zone}:{o}:")))
        .collect();
    let mut seen: Vec<(Sym, u64)> = m
        .iter()
        .filter(|(p, n)| *n != 0.0 && !hidden.iter().any(|h| p.starts_with(h.as_str())))
        .map(|(p, n)| (p, n.to_bits()))
        .collect();
    seen.sort_unstable();
    let mut hasher = FxHasher::default();
    seen.hash(&mut hasher);
    said.hash(&mut hasher);
    hasher.finish()
}
/// What the other side hears of a choice: that a card was put back or kept, not which one.
pub(super) fn heard(name: Sym) -> Sym {
    let said = name.as_str();
    match () {
        () if said.starts_with(PUTS_BACK) => sym!("puts a card back"),
        () if said.starts_with(KEEPS) => sym!("keeps"),
        () if said.ends_with(ON_TOP) => sym!("an order"),
        () if said.starts_with("a card") => sym!("a card"),
        () => name,
    }
}
const PUTS_BACK: &str = "puts back ";
const KEEPS: &str = "keeps ";
const ON_TOP: &str = " on top";
fn count(of: &[(Sym, i64)]) -> i64 {
    of.iter().map(|(_, n)| n).sum()
}
/// The cards of the graveyard that came from the top of a library: which ones is still to be told.
fn unnamed_in_graveyard(marking: &Marking, q: Sym) -> i64 {
    marking.at(sym!("gy:{q}")) as i64 - count(&named(marking, "gy", q))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Open,
    Mine,
    Theirs,
    /// The other side's choice, some of its plays made with cards I do not see: the worst for me, times the chance to hold it.
    Ranked,
    Chance,
    End,
    Stuck,
}

/// A branch: its probability (1 for a choice), where it leads, what it is called.
type Branch = (f64, u32, Sym);

struct Node {
    kind: Kind,
    low: f64,
    high: f64,
    /// The same bounds with nothing taken from an estimate: only games won and lost count.
    sure: (f64, f64),
    /// From the finished positions reached so far, chances weighed. None: none was.
    seen: Option<f64>,
    branches: Vec<Branch>,
    /// Kept until the node is opened.
    at: Option<Marking>,
    /// 0 my turn, 1 theirs, 2 my next one: the end of what is read.
    round: u8,
    /// Nothing under it is left to open.
    spent: bool,
    /// The times it was gone through to open another.
    tried: u32,
    mark: Mark,
    plays: Option<Box<Plays>>,
}

/// A play of theirs, the chance they can make it, what it takes from my chance to win, and what it breaks.
type Hurt = (Sym, f64, f64, Vec<Sym>);

/// What the plays of a `Ranked` node need, by branch: none for what can be done for sure.
struct Plays {
    unseen: Unseen,
    /// The cards `unseen` counts, and what is known of those they hold.
    pool: Vec<(Sym, i64)>,
    belief: Belief,
    needs: Vec<Option<Need>>,
    /// The chances, by ranking already met.
    known: FxHashMap<Vec<u8>, Vec<f64>>,
    /// Where it leads when they let it be, to be read again once that says what they do not hold.
    rest: Option<(Marking, u8, Mark)>,
    /// By plays they would have made, the position after they let it be; and which one stands now.
    quiet: FxHashMap<Vec<u8>, u32>,
    now: Option<u32>,
}

impl Plays {
    /// By branch, the chance that it is the worst I can meet, `worth` being what each leaves me; then the value.
    /// A branch with no worth yet is left out; none for sure has one: nothing to say.
    fn read(&mut self, worth: &[Option<f64>]) -> Option<(Vec<f64>, f64)> {
        self.order(worth).map(|(odds, value, _, _)| (odds, value))
    }
    /// The same, with the branch taken when they have nothing better, and the plays ranked before it.
    fn order(&mut self, worth: &[Option<f64>]) -> Option<(Vec<f64>, f64, usize, Vec<u8>)> {
        let sure = (0..worth.len()).filter(|i| self.needs[*i].is_none());
        let rest = sure
            .filter_map(|i| Some((i, worth[i]?)))
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))?;
        let mut order: Vec<u8> = (0..worth.len())
            .filter(|i| self.needs[*i].is_some() && worth[*i].is_some_and(|w| w < rest.1))
            .map(|i| i as u8)
            .collect();
        let of = |i: &u8| worth[usize::from(*i)].unwrap_or(1.0);
        order.sort_by(|a, b| of(a).total_cmp(&of(b)).then(a.cmp(b)));
        let chances = self.chances(&order);
        let mut odds = vec![0.0; worth.len()];
        for (i, p) in order.iter().zip(chances) {
            odds[usize::from(*i)] = p;
        }
        odds[rest.0] = (1.0 - odds.iter().sum::<f64>()).max(0.0);
        let value = odds
            .iter()
            .zip(worth)
            .map(|(p, w)| p * w.unwrap_or(0.0))
            .sum();
        Some((odds, value, rest.0, order))
    }
    fn cards(&self, need: &Need) -> Vec<Sym> {
        need.0.iter().map(|i| self.pool[*i].0).collect()
    }
    fn chances(&mut self, order: &[u8]) -> Vec<f64> {
        if let Some(known) = self.known.get(order) {
            return known.clone();
        }
        let needs: Vec<&Need> = order
            .iter()
            .filter_map(|i| self.needs[usize::from(*i)].as_ref())
            .collect();
        let found = if self.belief.says_nothing() {
            self.unseen.firsts(&needs)
        } else {
            let needs: Vec<Vec<Sym>> = needs.iter().map(|need| self.cards(need)).collect();
            self.belief
                .firsts(&self.pool, self.unseen.cards as i64, &needs)
        };
        self.known.insert(order.to_vec(), found.clone());
        found
    }
    /// What to read next: all the plays not settled, taken at the worst they may still be.
    fn hopes(&mut self, bounds: &[(f64, f64)]) -> Vec<f64> {
        let worst: Vec<Option<f64>> = bounds
            .iter()
            .enumerate()
            .map(|(i, b)| {
                Some(if self.needs[i].is_some() {
                    b.0 - 1e-9
                } else {
                    b.0
                })
            })
            .collect();
        self.read(&worst).map_or(vec![], |found| found.0)
    }
}

/// What a position asks for: a kind of node, and its branches still to be made.
pub(super) type Next = (Kind, Vec<(f64, Marking, Sym, Mark)>);
/// Whether each side's hand is all named by now, and what is to be dealt next: whose, and from which card of its list on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct Mark {
    pub dealt: [bool; 2],
    pub deal: Option<(u8, u8)>,
    /// Announced and not resolved, the last one on top: spells and abilities, their costs paid (`paid:` keeps what they took)
    /// and nothing else done yet; and triggers.
    pub cast: [Option<Sym>; DEEP],
    /// By side, whether it let things go on in this step, all in a row.
    pub passed: [bool; 2],
    /// By side, whether nothing has changed since it last let things go on.
    pub idle: [bool; 2],
    /// The blocks are chosen.
    pub blocked: bool,
    /// Something changed as this step began.
    pub moved: bool,
    /// What is known of the other side's hidden hand, by its number in the search: 0, nothing.
    pub belief: u32,
    /// By side, what its player knows of the cards of its hand that nothing has asked for yet (`Lots`, by number).
    pub lots: [u32; 2],
}
/// Answers to answers that are told apart; one more resolves at once.
pub(super) const DEEP: usize = 3;
impl Mark {
    fn top(&self) -> Option<Sym> {
        self.cast.iter().rev().find_map(|id| *id)
    }
    fn deep(&self) -> usize {
        self.cast.iter().flatten().count()
    }
    /// What both players know of it.
    pub(super) fn seen(self) -> impl Hash {
        (self.cast, self.passed, self.idle, self.blocked)
    }
    /// Something was done: both players have a say again.
    fn acted(mut self) -> Self {
        (self.passed, self.idle) = ([false; 2], [false; 2]);
        self
    }
    /// Side `i` lets things go on; `real`: it could have done something, as far as the other can tell.
    fn passes(mut self, i: usize, real: bool) -> Self {
        (self.passed[i], self.idle[i]) = (true, true);
        if real {
            self.idle[1 - i] = false;
        }
        self
    }
    fn with(mut self, id: Sym) -> Self {
        if let Some(free) = self.cast.iter_mut().find(|c| c.is_none()) {
            *free = Some(id);
        }
        self
    }
    /// What the player of side `i` alone knows of it.
    pub(super) fn own(self, i: usize) -> impl Hash {
        self.lots[i]
    }
    fn less(mut self) -> Self {
        if let Some(last) = self.cast.iter_mut().rev().find(|c| c.is_some()) {
            *last = None;
        }
        self
    }
}

/// A move: where it leads, what it is called, the position it is announced in when it can be answered there, and whether it ends
/// what waited (a counterspell).
struct Act {
    after: Marking,
    name: Sym,
    announced: Option<Marking>,
    ends: bool,
}
/// Mine is known, theirs is not.
const THEIRS: Mark = Mark {
    dealt: [true, false],
    deal: None,
    cast: [None; DEEP],
    passed: [false; 2],
    idle: [false; 2],
    blocked: false,
    moved: false,
    belief: 0,
    lots: [0; 2],
};

pub struct Search<'a> {
    net: Rc<Live>,
    movers: [Mover; 2],
    players: [Sym; 2],
    reader: &'a Reader,
    /// 1: up to the end of my turn; 2: of theirs too.
    rounds: u8,
    nodes: Vec<Node>,
    known: FxHashMap<u64, u32>,
    pub merged: usize,
    pub opened: usize,
    pub valued: usize,
    /// What the estimates left unread, summed over them.
    unread: f64,
    pub stuck: Map<Sym, i64>,
    /// The branches that lead back to a position on their own way: not gone down again.
    loops: FxHashSet<(u32, u32)>,
    /// Their hidden plays are ranked by what they do to me, and no hand is dealt; else hands are dealt card by card.
    ranks: bool,
    /// Before a player chooses, the cards of its hidden hand that may change something in what is read (`Held::matters`) are
    /// named, all of them, and the hands that differ only by the others stay one.
    asks: bool,
    held: Held,
    /// By side and rank, the places of a card. `told`: how many cards of its cell were told apart by their cell alone; the
    /// library still names them, and a card of the cell stands for them where they lie.
    spots: [Vec<Spots>; 2],
    /// A player may have to put cards back on top.
    puts: bool,
    /// By side, the cards its list names in the hand and the library beyond what the two are said to hold, at the start.
    beyond: [i64; 2],
    /// The other side knows my hand.
    shown: bool,
    /// By side, the casts that need a spell to aim at: its counterspells. (A mover offers none of them by itself.)
    stops: [Vec<Arc<Transition>>; 2],
    /// A trigger of this net may be answered before it resolves.
    triggers: bool,
    /// What may be known of their hidden hand, and the number of each.
    beliefs: Vec<Belief>,
    belief_ids: FxHashMap<u64, u32>,
    /// Where it began.
    origin: Marking,
    /// The side that casts and activates nothing.
    mutes: Option<usize>,
    /// What first passes proved, and how many positions it settled or narrowed here.
    proven: Proven,
    closed: usize,
    narrowed: usize,
}

/// What a play takes from a hand: the card itself, and how many copies of each name in all.
struct Play {
    own: Option<Sym>,
    uses: Vec<(Sym, i64)>,
}
/// What could be done with any hand the unseen cards can make, and the cards of a hand that could be used for it, by rank.
struct Could {
    plays: Vec<Play>,
    cards: u128,
}

#[derive(Clone, Copy)]
struct Spots {
    lib: Sym,
    hand: Sym,
    gy: Sym,
    told: Sym,
}

/// What naming only the cards that matter remembers.
#[derive(Default)]
struct Held {
    /// By side, the names that stand for one another in this reading.
    cells: [RefCell<Rc<Cells>>; 2],
    /// By side, the names told apart where everybody sees them, and whether one comes there in what is read.
    kinds: [OnceCell<Vec<u8>>; 2],
    piles: [Cell<bool>; 2],
    /// By side, whether its player has to know the cells of all its cards: they change the odds of what is seen next, or it may
    /// put one of them where it is told apart.
    sorts: [Cell<bool>; 2],
    lots: RefCell<Vec<Lots>>,
    numbers: RefCell<FxHashMap<Lots, u32>>,
    /// What could be done, by what everybody sees.
    plays: RefCell<FxHashMap<u64, Rc<Could>>>,
    /// By side, the names some position read so far could use from the hand, by rank.
    matters: [Cell<u128>; 2],
    /// Something to tell apart was found since the reading began: the choices before it were made without knowing it.
    more: Cell<bool>,
    /// The cards no name could be given to, and those put back deeper than the net keeps in order: not exact when it is not 0.
    lost: Cell<usize>,
}

/// Floors and ceilings by position, from searches of smaller games.
#[derive(Default)]
pub struct Proven(FxHashMap<u64, (f64, f64)>);

impl Proven {
    /// Keeps what a finished first pass proved: its ceilings when the other side was mute, its floors when I was.
    pub fn takes(&mut self, from: &Search) {
        let Some(mute) = from.mutes else { return };
        for (key, id) in &from.known {
            let (low, high) = from.nodes[*id as usize].sure;
            let (low, high) = if mute == 1 { (-1.0, high) } else { (low, 1.0) };
            if low > -1.0 || high < 1.0 {
                let known = self.0.entry(*key).or_insert((-1.0, 1.0));
                *known = (known.0.max(low), known.1.min(high));
            }
        }
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

fn key(marking: &Marking, round: u8, mark: Mark) -> u64 {
    let mut hasher = FxHasher::default();
    marking_key(marking).hash(&mut hasher);
    (round, mark).hash(&mut hasher);
    hasher.finish()
}

fn ways(n: i64, k: i64) -> f64 {
    if k < 0 || k > n {
        return 0.0;
    }
    (0..k.min(n - k)).fold(1.0, |all, i| all * (n - i) as f64 / (i + 1) as f64)
}

impl<'a> Search<'a> {
    /// Built for one kind of position only: `theirs` counted, `mine` shown (what it finds is then a floor, my secrets worth nothing).
    /// `root`: a position of the net with my library named. The other side's unseen cards are named here, by what its list has
    /// left, hidden hand included: any of them is as likely as any other to be next.
    pub fn new(
        net: Rc<Live>,
        reader: &'a Reader,
        root: &Position,
        rounds: u8,
        mutes: Option<usize>,
        proven: Proven,
    ) -> Self {
        let players = [reader.player(0), reader.player(1)];
        let mover = |q: Sym| Mover::new(net.clone(), q, None, true, true, None);
        let mut start = net.settle(&root.seen);
        let o = players[1];
        if named(&start, "lib", o).is_empty() {
            if let Hidden::Counted { among, .. } = &root.theirs {
                for (name, n) in among {
                    start.set(sym!("lib:{o}:{name}"), f64::from(*n));
                }
            }
        }
        let stops = [0, 1].map(|i| {
            let of = |t: &&Arc<Transition>| {
                let card = t
                    .card
                    .filter(|_| t.is("cast") && t.side == Some(players[i]));
                card.is_some_and(|c| reader.counter(i, c).is_some())
                    && net.needs_stack.contains(&t.id)
            };
            net.transitions.values().filter(of).cloned().collect()
        });
        let triggers = net
            .transitions
            .values()
            .any(|t| t.urgent && t.is("trigger"));
        let spots = [0, 1].map(|i| {
            let (q, names) = (players[i], reader.names(i).iter());
            let of = |c: &Sym| Spots {
                lib: sym!("lib:{q}:{c}"),
                hand: sym!("hand:{q}:{c}"),
                gy: sym!("gy:{q}:{c}"),
                told: sym!("told:{q}:{c}"),
            };
            names.map(of).collect()
        });
        let puts = players.iter().any(|q| net.has(sym!("putBackReq:{q}:top")));
        let mut out = Self {
            spots,
            puts,
            movers: [mover(players[0]), mover(players[1])],
            stops,
            triggers,
            shown: true,
            beliefs: vec![Belief::default()],
            belief_ids: FxHashMap::default(),
            net,
            players,
            reader,
            rounds,
            nodes: vec![],
            known: FxHashMap::default(),
            merged: 0,
            opened: 0,
            valued: 0,
            unread: 0.0,
            stuck: Map::default(),
            loops: FxHashSet::default(),
            ranks: true,
            asks: false,
            held: Held::default(),
            beyond: [0; 2],
            origin: start.clone(),
            mutes,
            proven,
            closed: 0,
            narrowed: 0,
        };
        out.again();
        out.beyond = [0, 1].map(|i| out.left_both(&start, i));
        out.put(start, 0, THEIRS);
        out
    }

    /// Deals the hidden hands card by card at every choice instead: every hand is read apart. To check the ranking.
    /// `shown`: the other side knows mine.
    pub fn deal(&mut self, shown: bool) {
        (self.ranks, self.shown) = (false, shown);
    }

    /// Names, before each choice, the cards of the hand of its player that matter to what is read, and no other.
    pub fn ask(&mut self, shown: bool) {
        (self.ranks, self.shown, self.asks) = (false, shown, true);
        self.again();
    }
    /// Another reading begins, with all the cards known to matter so far.
    pub(super) fn again(&self) {
        for i in 0..2 {
            let names = self.reader.names(i);
            let cells = if self.asks {
                let kinds: &[u8] = match self.held.piles[i].get() {
                    true => self.held.kinds[i].get_or_init(|| {
                        kinds(
                            self.net.net(),
                            self.players[i],
                            names,
                            &self.reader.returned(i),
                        )
                    }),
                    false => &[],
                };
                Cells::new(names.len(), self.held.matters[i].get(), kinds)
            } else {
                Cells::apart(names.len())
            };
            *self.held.cells[i].borrow_mut() = Rc::new(cells);
        }
        self.held.lost.set(0);
        self.held.more.set(false);
    }
    /// Whether a card that matters was found since: what was read before that has to be read again.
    pub(super) fn finds_more(&self) -> bool {
        self.held.more.get()
    }
    /// By side, the names that matter so far.
    pub(super) fn matters(&self) -> [Vec<Sym>; 2] {
        [0, 1].map(|i| {
            let all = self.held.matters[i].get();
            let names = self.reader.names(i).iter().enumerate();
            let kept = names.filter(|(rank, _)| *rank < 128 && all >> rank & 1 == 1);
            kept.map(|c| *c.1).collect()
        })
    }
    pub(super) fn lost(&self) -> usize {
        self.held.lost.get()
    }

    /// The position it starts from, the other side's unseen cards named.
    pub(super) fn start(&self) -> Option<Marking> {
        self.nodes[0].at.clone()
    }

    fn put(&mut self, at: Marking, round: u8, mark: Mark) -> u32 {
        let key = key(&at, round, mark);
        if let Some(found) = self.known.get(&key) {
            self.merged += 1;
            return *found;
        }
        let id = self.nodes.len() as u32;
        let sure = self.proven.0.get(&key).copied().unwrap_or((-1.0, 1.0));
        self.narrowed += usize::from(sure != (-1.0, 1.0));
        self.closed += usize::from(sure.0 >= sure.1);
        self.nodes.push(Node {
            kind: Kind::Open,
            low: sure.0,
            high: sure.1,
            sure,
            seen: (sure.0 >= sure.1).then_some(sure.0),
            branches: vec![],
            at: Some(at),
            round,
            spent: false,
            tried: 0,
            mark,
            plays: None,
        });
        self.known.insert(key, id);
        id
    }

    pub(super) fn result(&self, m: &Marking) -> Option<f64> {
        let lost = |i: usize| {
            let (q, o) = (self.players[i], self.players[1 - i]);
            m.at(sym!("Lost:{q}")) >= 1.0 || m.at(sym!("Victory:{o}")) >= 1.0
        };
        match (lost(0), lost(1)) {
            (true, true) => Some(0.0),
            (true, false) => Some(-1.0),
            (false, true) => Some(1.0),
            (false, false) => None,
        }
    }

    pub(super) fn active(&self, m: &Marking) -> Option<(usize, &'static str)> {
        (0..2).find_map(|i| {
            let step = STEPS
                .iter()
                .find(|step| m.at(phase_place(&self.players[i], step)) >= 1.0);
            step.map(|step| (i, *step))
        })
    }

    fn hidden(&self, m: &Marking, i: usize) -> i64 {
        let o = self.players[i];
        m.at(sym!("hand:{o}")) as i64 - count(&named(m, "hand", o))
    }

    /// The cards named in the hand and the library of side `i`, less how many the two are said to hold.
    fn named_beyond(&self, m: &Marking, i: usize) -> i64 {
        let q = self.players[i];
        let names = count(&named(m, "lib", q)) + count(&named(m, "hand", q));
        names - m.at(sym!("lib:{q}")) as i64 - m.at(sym!("hand:{q}")) as i64
    }
    /// How many cards left both the hand and the library of side `i` with no name, those it milled apart.
    fn left_both(&self, m: &Marking, i: usize) -> i64 {
        let milled = unnamed_in_graveyard(m, self.players[i]).max(0);
        self.named_beyond(m, i) - self.beyond[i] - milled - self.told_apart(m, i)
    }
    fn told_apart(&self, m: &Marking, i: usize) -> i64 {
        self.spots[i].iter().map(|c| m.at(c.told) as i64).sum()
    }
    fn cells(&self, i: usize) -> Rc<Cells> {
        self.held.cells[i].borrow().clone()
    }
    /// What everybody can count: by cell, the cards of side `i` nobody has shown yet, wherever they are.
    pub(super) fn unshown(&self, m: &Marking, i: usize) -> Vec<i64> {
        let cells = self.cells(i);
        let mut out = vec![0; self.spots[i].len()];
        for (k, c) in self.spots[i].iter().enumerate() {
            out[cells.of(k)] += (m.at(c.lib) + m.at(c.hand) - m.at(c.told)) as i64;
        }
        out
    }
    /// The position as the estimate takes it: a card told by its cell alone has no name in a hand or on top of a library.
    pub(super) fn plain(&self, m: &Marking) -> Marking {
        let mut out = m.clone();
        for i in 0..2 {
            let (q, cells) = (self.players[i], self.cells(i));
            for (k, c) in self.spots[i].iter().enumerate() {
                let told = m.at(c.told);
                if told > 0.0 {
                    out.set(c.told, 0.0);
                    out.add(c.hand, -told.min(m.at(c.hand)));
                }
                if cells.many(k) && m.at(sym!("known:{q}")) >= 1.0 {
                    let card = self.reader.names(i)[k];
                    (1..=m.at(sym!("known:{q}")) as i64)
                        .for_each(|depth| out.set(sym!("top:{q}:{depth}:{card}"), 0.0));
                }
            }
        }
        out.compact()
    }
    fn index(&self, i: usize, card: Sym) -> Option<usize> {
        self.reader.names(i).iter().position(|c| *c == card)
    }
    /// `n` cards of the library, or of the unnamed ones, turn out to be of this cell: they are named when it is a single name.
    fn tells(&self, out: &mut Marking, i: usize, card: Sym, n: f64) {
        let known = self.index(i, card).expect("a card of the list");
        let (cells, c) = (self.cells(i), self.spots[i][known]);
        match cells.many(known) {
            true => out.add(self.spots[i][cells.of(known)].told, n),
            false => out.add(c.lib, -n),
        }
    }
    /// A named card goes among those of the library again.
    fn goes_back(&self, out: &mut Marking, i: usize, card: Sym) {
        let Some(k) = self.index(i, card) else { return };
        let told = self.spots[i][self.cells(i).of(k)].told;
        match out.at(told) >= 1.0 {
            true => out.add(told, -1.0),
            false => out.add(self.spots[i][k].lib, 1.0),
        }
    }
    /// The same cards on top, each under the first name of its cell the library still has: one position, one marking.
    fn laid(&self, m: &Marking, i: usize, cards: &[Sym]) -> Vec<Sym> {
        let (cells, names) = (self.cells(i), self.reader.names(i));
        let mut out: Vec<Sym> = vec![];
        for card in cards {
            let k = self.index(i, *card).filter(|k| cells.many(*k));
            let name = k.and_then(|k| {
                (0..names.len()).find(|j| {
                    let used = out.iter().filter(|c| **c == names[*j]).count();
                    cells.of(*j) == cells.of(k) && m.at(self.spots[i][*j].lib) > used as f64
                })
            });
            out.push(name.map_or(*card, |j| names[j]));
        }
        out
    }
    /// A card of side `i` comes where everybody sees it: what is read there of it is told apart.
    fn shows(&self, i: usize) {
        if self.asks && !self.held.piles[i].replace(true) {
            self.held.more.set(true);
        }
    }
    /// The player of side `i` has to know all its cards by their cells, when the unnamed ones may be of several.
    fn sort(&self, m: &Marking, i: usize, mark: Mark) {
        if !self.asks || self.held.sorts[i].get() || self.hidden(m, i) <= 0 {
            return;
        }
        let (all, lots) = (self.held.matters[i].get(), self.lots(m, i, mark));
        let pool = self.pool(m, i);
        let others = pool
            .iter()
            .filter(|c| c.2 != LATE && all >> c.2 & 1 == 0 && lots.may_hold(c.2));
        if others.count() > 1 {
            self.held.sorts[i].set(true);
            self.held.more.set(true);
        }
    }
    /// What a move of the net did to the libraries, said by cells. The net moves a card known on top under the name it has there,
    /// which may only stand for its cell. A card it looked for by name matters: a hidden one may be the last.
    fn mends(&self, before: &Marking, mut after: Marking) -> Marking {
        if !self.asks {
            return after;
        }
        for (i, q) in self.players.into_iter().enumerate() {
            if before.at(sym!("lib:{q}")) <= after.at(sym!("lib:{q}")) {
                continue;
            }
            let (cells, tops) = (self.cells(i), self.top(before, q));
            let buried = after.at(sym!("gy:{q}")) > before.at(sym!("gy:{q}"));
            for (k, c) in self.spots[i].iter().enumerate() {
                let gone = before.at(c.lib) - after.at(c.lib);
                if gone <= 0.0 {
                    continue;
                }
                let name = self.reader.names(i)[k];
                let known = tops.iter().filter(|t| **t == name).count() as f64;
                if gone > known && k < 128 {
                    self.matter(i, 1 << k);
                }
                let moved = gone.min(known);
                if moved > 0.0 && buried {
                    self.shows(i);
                }
                if moved <= 0.0 || !cells.many(k) {
                    continue;
                }
                let first = self.spots[i][cells.of(k)];
                after.add(first.told, moved);
                after.add(c.lib, moved);
                for (from, to) in [(c.hand, first.hand), (c.gy, first.gy)] {
                    let n = (after.at(from) - before.at(from)).clamp(0.0, moved);
                    after.add(from, -n);
                    after.add(to, n);
                }
            }
        }
        after.compact()
    }
    /// The move, with no name lent to the cards it mills: the net gives one as soon as a library may hold no other, and here it
    /// still names the cards that left it with no name.
    fn tries(&self, m: &Marking, t: &Transition) -> Option<Marking> {
        let mut at = None;
        let mut lent = vec![];
        for (i, q) in self.players.into_iter().enumerate().filter(|_| self.asks) {
            let most = m.at(sym!("lib:{q}")) + m.at(sym!("known:{q}")) - 1.0;
            for c in self.spots[i].iter().filter(|c| m.at(c.lib) > most.max(0.0)) {
                if !t.takes(sym!("lib:{q}")) || t.is("draw") {
                    continue;
                }
                let more = m.at(c.lib) - most.max(0.0);
                at.get_or_insert_with(|| m.clone()).add(c.lib, -more);
                lent.push((c.lib, more));
            }
        }
        let Some(at) = at else {
            return self.net.try_fire(m, t);
        };
        let Some(mut after) = self.net.try_fire(&at, t) else {
            return self.net.try_fire(m, t);
        };
        lent.into_iter().for_each(|(p, n)| after.add(p, n));
        Some(after)
    }
    /// The cards of a hand nobody has named, as its player counts them: a loss with no name is not known to be one of them.
    fn unnamed_held(&self, i: usize, mark: Mark) -> i64 {
        match mark.lots[i] {
            0 => 0,
            id => self.held.lots.borrow()[id as usize - 1].cards(),
        }
    }
    /// The hands of `at` before anything is asked of them.
    pub(super) fn knows(&self, at: &Marking, mut mark: Mark) -> Mark {
        if self.asks {
            mark.lots = [0, 1].map(|i| self.number(Lots::of(self.hidden(at, i))));
        }
        mark
    }

    fn side(&self, i: usize) -> Kind {
        if i == 0 { Kind::Mine } else { Kind::Theirs }
    }

    /// The position after `t` and all that happens by itself, up to the first trigger: it may be answered.
    fn fires(&self, m: &Marking, t: &Transition) -> Marking {
        let fired = self.tries(m, t);
        let fired = fired.unwrap_or_else(|| self.net.fire(m, t));
        self.mends(m, self.settles(fired))
    }
    fn settles(&self, m: Marking) -> Marking {
        let puts = self.puts && !self.ranks;
        if !puts && (!self.triggers || self.mutes.is_some()) {
            return self.net.settle(&m);
        }
        let mut at = m;
        for _ in 0..500 {
            // (which card goes back is a choice: the net would put any of them)
            if puts && self.put_back_due(&at).is_some() {
                return at;
            }
            match self.net.enabled_transitions(&at).first() {
                Some(t) if t.urgent && !t.is("trigger") => at = self.net.fire(&at, t),
                _ => return at,
            }
        }
        self.net.settle(&at)
    }

    /// The side that has to put a card of its hand on top of its library now.
    fn put_back_due(&self, m: &Marking) -> Option<usize> {
        (0..2).find(|i| {
            let q = self.players[*i];
            m.at(sym!("putBackReq:{q}:top")) >= 1.0
                && m.at(sym!("hand:{q}")) >= 1.0
                && m.at(sym!("drawReq:{q}")) < 1.0
        })
    }
    /// It chooses which: its player knows it is there until the library is shuffled, the other one that a card went back.
    fn puts_back(&self, m: &Marking, i: usize, mark: Mark) -> Next {
        let q = self.players[i];
        self.sort(m, i, mark);
        let mut base = m.clone();
        base.add(sym!("putBackReq:{q}:top"), -1.0);
        base.add(sym!("hand:{q}"), -1.0);
        base.add(sym!("lib:{q}"), 1.0);
        let lay = |after: Marking, card: Sym| {
            let mut top = self.top(m, q);
            top.insert(0, card);
            if !self
                .net
                .has(sym!("top:{q}:{}:{}", top.len(), top[top.len() - 1]))
            {
                top.pop(); // (too deep for the net: it goes among the others)
                self.held.lost.set(self.held.lost.get() + 1);
            }
            self.settles(self.with_top(&after, q, &top))
        };
        let mut made = vec![];
        for (card, _) in named(m, "hand", q) {
            let mut after = base.clone();
            after.add(sym!("hand:{q}:{card}"), -1.0);
            self.goes_back(&mut after, i, card);
            made.push((1.0, lay(after, card), sym!("{PUTS_BACK}{card}"), mark));
        }
        let lots = self.lots(m, i, mark);
        if self.asks && !lots.is_empty() {
            let pool = self.pool(m, i);
            // (all those of several names have been asked for: one cell is left)
            let rest = pool.iter().filter(|c| c.2 == LATE || lots.may_hold(c.2));
            let rest = rest.max_by_key(|c| (Some(c.2) == self.cells(i).rest(), c.1));
            if let Some((card, _, _)) = rest {
                for (n, lots) in lots.less(&pool).into_iter().enumerate() {
                    let mut then = mark;
                    then.lots[i] = self.number(lots);
                    let name = sym!("{PUTS_BACK}a card of lot {n}");
                    made.push((1.0, lay(base.clone(), *card), name, then));
                }
            }
        }
        (self.side(i), made)
    }

    fn open(&mut self, id: u32) {
        let node = &mut self.nodes[id as usize];
        let at = node.at.take().expect("a node is opened once");
        let (round, mark) = (node.round, node.mark);
        self.opened += 1;
        if let Some(value) = self.result(&at) {
            let node = &mut self.nodes[id as usize];
            (node.kind, node.low, node.high) = (Kind::End, value, value);
            node.spent = true;
            (node.sure, node.seen) = ((value, value), Some(value));
            return;
        }
        // (the last cleanup read: just before the other side renews, for all that comes before takes no time)
        let last = round + 1 == self.rounds;
        let ends = round >= self.rounds
            || last && self.active(&at).is_some_and(|(_, step)| step == "cleanup");
        // (what is still due is opened first, even past the last turn read)
        if ends && let Ok(done) = Finished::of(&self.net, &at) {
            let found = self.reader.stands(&done);
            self.valued += 1;
            self.unread += found.unread;
            let node = &mut self.nodes[id as usize];
            node.kind = Kind::End;
            node.spent = true;
            // (an estimate is no bound: it closes nothing. Nothing read: no estimate, and not one half)
            node.seen = found.value().map(|value| 2.0 * value - 1.0);
            return;
        }
        let (kind, made) = match self.next(&at, mark) {
            Ok(found) => found,
            Err(place) => {
                *self.stuck.entry(place).or_insert(0) += 1;
                let node = &mut self.nodes[id as usize];
                (node.kind, node.spent) = (Kind::Stuck, true);
                return;
            }
        };
        let mut branches: Vec<Branch> = vec![];
        let mut plays = (kind == Kind::Ranked).then(|| Box::new(self.unseen(&at, mark)));
        for (p, after, name, mut mark) in made {
            // (a play made with cards I do not see: which of them left the unseen ones)
            let need = plays
                .as_ref()
                .filter(|_| p == 0.0)
                .map(|_| self.used(&at, &after));
            let used = need
                .iter()
                .zip(&plays)
                .flat_map(|(need, plays)| plays.cards(need));
            mark.belief = self.learns(&at, &after, mark.belief, &used.collect::<Vec<_>>());
            let turned = matches!(
                (round, self.active(&after)),
                (0, Some((1, _))) | (1, Some((0, _)))
            );
            let next = round + u8::from(turned);
            if let Some(plays) = plays.as_mut().filter(|plays| plays.needs.is_empty()) {
                plays.rest = Some((after.clone(), next, mark));
            }
            let child = self.put(after, next, mark);
            if child == id {
                self.loops.insert((id, id));
                continue; // (nothing changed: no more than waiting)
            }
            if let Some(plays) = &mut plays {
                plays.needs.push(need);
                branches.push((p, child, name));
                continue;
            }
            match branches.iter_mut().find(|(_, to, _)| *to == child) {
                Some(known) if kind == Kind::Chance => known.0 += p,
                Some(_) => {}
                None => branches.push((p, child, name)),
            }
        }
        let node = &mut self.nodes[id as usize];
        node.kind = if branches.is_empty() {
            Kind::Stuck
        } else {
            kind
        };
        (node.branches, node.plays) = (branches, plays);
    }

    /// The cards of the other side nobody has named, those of its hand among them.
    fn unseen(&self, m: &Marking, mark: Mark) -> Plays {
        let pool = named(m, "lib", self.players[1]);
        Plays {
            belief: self.beliefs[mark.belief as usize].clone(),
            rest: None,
            quiet: FxHashMap::default(),
            now: None,
            unseen: Unseen {
                copies: pool.iter().map(|(_, n)| *n as u8).collect(),
                size: count(&pool) as usize,
                cards: self.hidden(m, 1) as usize,
            },
            pool,
            needs: vec![],
            known: FxHashMap::default(),
        }
    }
    /// What is known of their hidden hand once `before` has become `after`, these cards of it used.
    fn learns(&mut self, before: &Marking, after: &Marking, known: u32, used: &[Sym]) -> u32 {
        if !self.ranks || known == 0 && used.is_empty() {
            return known;
        }
        let (mut pool, hidden) = (
            named(before, "lib", self.players[1]),
            self.hidden(before, 1),
        );
        let belief = self.beliefs[known as usize].after(&pool, hidden, used, &[]);
        for card in used {
            pool.iter_mut()
                .filter(|c| c.0 == *card)
                .for_each(|c| c.1 -= 1);
        }
        self.follows(belief, pool, hidden - used.len() as i64, after)
    }
    /// The number of what is known once these cards have become those of `after`: some drawn, some named.
    fn follows(
        &mut self,
        mut belief: Belief,
        mut pool: Vec<(Sym, i64)>,
        mut hidden: i64,
        after: &Marking,
    ) -> u32 {
        let o = self.players[1];
        let then = self.hidden(after, 1);
        // (named since then: out of the hand when it has fewer cards, else out of the library)
        let gone = pool.clone().into_iter().flat_map(|(card, n)| {
            let left = after.at(sym!("lib:{o}:{card}")) as i64;
            vec![card; (n - left).max(0) as usize]
        });
        for card in gone {
            if belief.says_nothing() {
                break;
            }
            if hidden > then {
                belief = belief.after(&pool, hidden, &[card], &[]);
                hidden -= 1;
            } else {
                belief = belief.seen(&pool, hidden, card);
            }
            pool.iter_mut()
                .filter(|c| c.0 == card)
                .for_each(|c| c.1 -= 1);
        }
        while hidden != then && !belief.says_nothing() {
            if hidden < then {
                belief = belief.draws(&pool, hidden);
                hidden += 1;
            } else {
                belief = belief.loses(&pool, hidden);
                hidden -= 1;
            }
        }
        if belief.says_nothing() {
            return 0;
        }
        let mut hasher = FxHasher::default();
        belief.told().hash(&mut hasher);
        let next = self.beliefs.len() as u32;
        let id = *self.belief_ids.entry(hasher.finish()).or_insert(next);
        if id == next {
            self.beliefs.push(belief);
        }
        id
    }
    fn used(&self, before: &Marking, after: &Marking) -> Need {
        let o = self.players[1];
        let pool = named(before, "lib", o).into_iter().enumerate();
        let gone = pool.flat_map(|(i, (card, n))| {
            let left = after.at(sym!("lib:{o}:{card}")) as i64;
            vec![i; (n - left).max(0) as usize]
        });
        Need(gone.collect())
    }

    /// The plays side `i` could make now with cards nobody has named, each with what is left once they are used.
    fn unseen_plays(&self, m: &Marking, i: usize, waits: Option<(&Transition, usize)>) -> Vec<Act> {
        let o = self.players[i];
        let hidden = self.hidden(m, i);
        let pool = named(m, "lib", o);
        // (two of each at most: a card, and another copy to pay for it)
        let mut all = m.clone();
        let lent = |n: i64| n.min(2) as f64;
        for (card, n) in &pool {
            all.add(sym!("hand:{o}:{card}"), lent(*n));
        }
        let mut out = vec![];
        for mut act in self.moves(&all, i, waits) {
            let mut used = 0;
            for (card, n) in &pool {
                let (hand, library) = (sym!("hand:{o}:{card}"), sym!("lib:{o}:{card}"));
                let gone = (lent(*n) - act.after.at(hand).min(lent(*n))).max(0.0);
                // (what the play leaves of the lent ones goes back; those shown before are kept)
                for at in [Some(&mut act.after), act.announced.as_mut()]
                    .into_iter()
                    .flatten()
                {
                    at.add(hand, gone - lent(*n));
                    at.add(library, -gone);
                }
                used += gone as i64;
            }
            if used > 0 && used <= hidden {
                act.after = act.after.compact();
                act.announced = act.announced.map(|m| m.compact());
                out.push(act);
            }
        }
        out
    }

    /// One branch per card of the library of `q`, as likely as it has copies there.
    fn cards(&self, m: &Marking, q: Sym, known: &[(Sym, i64)], mark: Mark) -> Vec<(f64, Sym)> {
        if self.asks {
            let i = usize::from(q != self.players[0]);
            self.sort(m, i, mark);
            let left = self.lots(m, i, mark).library(&self.pool(m, i));
            let all: f64 = left.iter().map(|c| c.1).sum();
            let some = left.into_iter().filter(|c| c.1 > 1e-9);
            return some.map(|(c, n)| (n / all, c)).collect();
        }
        let mut pool = named(m, "lib", q);
        let belief = &self.beliefs[mark.belief as usize];
        if q == self.players[1] && known.is_empty() && !belief.says_nothing() {
            let hidden = self.hidden(m, 1);
            let left = |card| belief.left(&pool, hidden, card);
            let left: Vec<(f64, Sym)> = pool.iter().map(|(c, _)| (left(*c), *c)).collect();
            let all: f64 = left.iter().map(|c| c.0).sum();
            let some = left.into_iter().filter(|c| c.0 > 1e-9);
            return some.map(|(n, c)| (n / all, c)).collect();
        }
        for (name, n) in known {
            if let Some(left) = pool.iter_mut().find(|(c, _)| c == name) {
                left.1 -= n;
            }
        }
        pool.retain(|(_, n)| *n > 0);
        let all = count(&pool) as f64;
        pool.into_iter().map(|(c, n)| (n as f64 / all, c)).collect()
    }

    /// The known cards on top, from the top down.
    fn top(&self, m: &Marking, q: Sym) -> Vec<Sym> {
        (1..=m.at(sym!("known:{q}")) as i64)
            .filter_map(|depth| {
                named(m, &format!("top:{q}"), sym!("{depth}"))
                    .first()
                    .map(|c| c.0)
            })
            .collect()
    }
    fn with_top(&self, m: &Marking, q: Sym, cards: &[Sym]) -> Marking {
        let cards = self.laid(m, usize::from(q != self.players[0]), cards);
        let prefix = format!("top:{q}:");
        let old: Vec<Sym> = m
            .iter()
            .map(|(p, _)| p)
            .filter(|p| p.starts_with(&prefix))
            .collect();
        let mut out = m.clone();
        old.into_iter().for_each(|p| out.set(p, 0.0));
        for (i, card) in cards.iter().enumerate() {
            out.set(sym!("top:{q}:{}:{card}", i + 1), 1.0);
        }
        out.set(sym!("known:{q}"), cards.len() as f64);
        out.compact()
    }

    /// What `m` asks for. Whoever chooses knows its own hand first: all of it, or all that matters.
    pub(super) fn next(&self, m: &Marking, mark: Mark) -> Result<Next, Sym> {
        let found = self.next_of(m, mark)?;
        let side = match found.0 {
            Kind::Mine => 0,
            Kind::Theirs => 1,
            _ => return Ok(found),
        };
        if self.deals_hand(m, side, mark) {
            return Ok(Self::hand(m, side, mark));
        }
        Ok(self.untold(m, side, mark).unwrap_or(found))
    }
    fn next_of(&self, m: &Marking, mark: Mark) -> Result<Next, Sym> {
        let keep = |list: Vec<(f64, Marking, Sym)>| {
            list.into_iter()
                .map(|(p, m, name)| (p, m, name, mark))
                .collect()
        };
        if let Some((side, class)) = mark.deal {
            return Ok(self.deals(m, usize::from(side), class, mark));
        }
        if self.puts
            && !self.ranks
            && let Some(i) = self.put_back_due(m)
        {
            return Ok(self.puts_back(m, i, mark));
        }
        let enabled = self.net.enabled_transitions(m);
        // a trigger: the other side may answer it before it resolves
        if let Some(t) = enabled
            .first()
            .filter(|t| t.urgent && mark.top() != Some(t.id))
        {
            if !t.is("trigger") {
                return self.next(&self.mends(m, self.settles(m.clone())), mark);
            }
            if mark.deep() < DEEP {
                return self.replies(m, t.id, mark.with(t.id));
            }
            return self.onward(self.fires(m, t), mark);
        }
        if let Some(id) = mark.top() {
            return self.replies(m, id, mark);
        }
        if let Some(lost) = self.loses(m, mark) {
            return Ok(lost);
        }
        // the cards a library just put into the graveyard, one at a time
        for (i, q) in self.players.into_iter().enumerate() {
            if unnamed_in_graveyard(m, q) > 0 {
                // (exiled instead: it never comes there, and nothing sees it come)
                let comes = m.at(sym!("gyExile:{q}")) < 1.0;
                if comes {
                    self.shows(i);
                }
                let top: Vec<(Sym, i64)> = self.top(m, q).into_iter().map(|c| (c, 1)).collect();
                let made = self.cards(m, q, &top, mark).into_iter().map(|(p, card)| {
                    let mut after = m.clone();
                    self.tells(&mut after, i, card, 1.0);
                    after.add(sym!("gy:{q}:{card}"), 1.0);
                    let arrivals = self.net.arrivals.get(&(q, card)).filter(|_| comes);
                    for (place, w, zone) in arrivals.into_iter().flatten() {
                        if !zone.is_some_and(|z| z == "battlefield") {
                            let more = w.value(&after);
                            after.add(*place, more);
                        }
                    }
                    (p, self.settles(after.compact()), card)
                });
                let made: Vec<_> = made.collect();
                return if made.is_empty() {
                    Err(sym!("gy:{q}"))
                } else {
                    Ok((Kind::Chance, keep(made)))
                };
            }
        }
        if let Some(t) = enabled.iter().find(|t| t.is("claim")) {
            return Ok((Kind::Mine, keep(vec![(1.0, self.fires(m, t), t.id)])));
        }
        if let Some((q, request)) = self.look(m) {
            return self
                .looks(m, q, request, mark)
                .map(|(kind, made)| (kind, keep(made)));
        }
        for (i, q) in self.players.into_iter().enumerate() {
            if m.at(sym!("drawReq:{q}")) >= 1.0
                && let Some(made) = self.draws(m, q, &enabled, mark.dealt[i] && !self.asks)
            {
                // (one more card of its hand that its player has not been asked about)
                let made = made.into_iter().map(|(p, after, name)| {
                    let mut then = mark;
                    if self.asks {
                        let mut lots = self.lots(m, i, mark);
                        // (cards to put back may be gone already with the last one drawn: which ones is still to be said)
                        let known = i64::from(name.as_str() != "a card");
                        lots.holds(lots.cards() + 1 - known);
                        then.lots[i] = self.number(lots);
                    }
                    (p, after, name, then)
                });
                return Ok((Kind::Chance, made.collect()));
            }
        }
        let waiting = self.net.waiting(m);
        if let Some(first) = waiting.first() {
            return self.answers(m, *first, mark);
        }
        if let Some(place) = due(m) {
            if let Some(asked) = self.owes_unnamed(m, mark) {
                return Ok(asked);
            }
            let found = self.owed(m, &enabled);
            return found.map(|(kind, made)| (kind, keep(made))).ok_or(place);
        }
        self.plays(m, &enabled, mark)
    }

    /// A hand has fewer cards than those its player has: it says which one goes. Back into the library, or, when a cost took it,
    /// out of both, for all to see. One it never had to name is "a card": nothing read uses any of them from the hand.
    fn loses(&self, m: &Marking, mark: Mark) -> Option<Next> {
        for (i, q) in self.players.into_iter().enumerate() {
            let (hand, held) = (named(m, "hand", q), m.at(sym!("hand:{q}")) as i64);
            let unnamed = self.unnamed_held(i, mark);
            let discards = self.active(m).is_some_and(|a| a.1 == "cleanup");
            let left = self.left_both(m, i);
            let unsaid = sym!("unsaid:{q}");
            if count(&hand) + unnamed <= held {
                // (a card nobody named was paid with: now everybody sees which)
                if m.at(unsaid) >= 1.0 {
                    let (all, pool) = (self.held.matters[i].get(), self.pool(m, i));
                    let (sorts, rest) = (self.held.sorts[i].get(), self.cells(i).rest());
                    let other = |c: &&(Sym, i64, u8)| {
                        c.2 == LATE || all >> c.2 & 1 == 0 && (!sorts || Some(c.2) == rest)
                    };
                    let some: Vec<&(Sym, i64, u8)> = pool.iter().filter(other).collect();
                    let whole: i64 = some.iter().map(|c| c.1).sum();
                    let made = some.into_iter().map(|(card, n, _)| {
                        let mut after = m.clone();
                        self.tells(&mut after, i, *card, 1.0);
                        after.add(unsaid, -1.0);
                        (*n as f64 / whole as f64, after.compact(), *card, mark)
                    });
                    let made: Vec<_> = made.collect();
                    return (!made.is_empty()).then_some((Kind::Chance, made));
                }
                continue;
            }
            if discards && unnamed > 0 {
                // (it goes where everybody sees it: its player knows what each of its cards would be there)
                if m.at(sym!("gyExile:{q}")) < 1.0 {
                    self.shows(i);
                }
                self.sort(m, i, mark);
                let lots = self.lots(m, i, mark);
                let pool = self.pool(m, i);
                if let Some(c) = pool.iter().find(|c| lots.may_hold(c.2)) {
                    return Some(self.names(m, i, c.0, mark));
                }
            }
            let mut made = vec![];
            for (card, _) in hand {
                let mut after = m.clone();
                after.add(sym!("hand:{q}:{card}"), -1.0);
                if discards {
                    if m.at(sym!("gyExile:{q}")) < 1.0 {
                        after.add(sym!("gy:{q}:{card}"), 1.0);
                    }
                } else if left <= 0 {
                    self.goes_back(&mut after, i, card);
                }
                let back = !discards && left <= 0;
                let name = if back {
                    sym!("{PUTS_BACK}{card}")
                } else {
                    card
                };
                made.push((1.0, self.net.settle(&after.compact()), name, mark));
            }
            if unnamed > 0 {
                let mut after = m.clone();
                if left > 0 {
                    after.add(unsaid, 1.0);
                }
                let lots = self.lots(m, i, mark).less(&self.pool(m, i));
                for (n, lots) in lots.into_iter().enumerate() {
                    let mut then = mark;
                    then.lots[i] = self.number(lots);
                    let name = if n == 0 {
                        sym!("a card")
                    } else {
                        sym!("a card, lot {n}")
                    };
                    made.push((1.0, after.clone(), name, then));
                }
            }
            return Some((self.side(i), made));
        }
        None
    }

    /// Who is asked, and in which step, while both let everything go on (what `goes` names is done when it can be).
    pub fn moments(&self, goes: &dyn Fn(&str) -> bool) -> Vec<(Sym, String)> {
        let mut out = vec![];
        let start = &self.nodes[0];
        let mut now = start.at.clone().map(|at| (at, start.mark));
        while let Some((at, mark)) = now.take().filter(|_| out.len() < 100) {
            let Ok((kind, made)) = self.next(&at, mark) else {
                break;
            };
            let side = match kind {
                Kind::Mine => Some(0),
                Kind::Theirs | Kind::Ranked => Some(1),
                _ => None,
            };
            // (the first move is to let it go on, and says the step)
            if let Some(side) = side.filter(|_| made.len() > 1) {
                let step = made[0].2.as_str().rsplit(':').next().unwrap_or("");
                out.push((self.players[side], step.to_owned()));
            }
            let done = made.iter().position(|(_, _, name, _)| goes(name.as_str()));
            let mut made = made.into_iter();
            let next = made.nth(done.unwrap_or(0));
            now = next.map(|(_, at, _, mark)| (at, mark));
        }
        out
    }

    /// What `m` asks for, or `m` itself when it has to be a position of its own: the game over, another turn, the last step.
    fn onward(&self, m: Marking, mark: Mark) -> Result<Next, Sym> {
        let apart = match self.active(&m) {
            Some((_, step)) => step == "untap" || step == "cleanup",
            None => true,
        };
        if apart || self.result(&m).is_some() {
            return Ok((Kind::Chance, vec![(1.0, m, sym!("on"), mark)]));
        }
        self.next(&m, mark)
    }

    /// The hidden hand, a class of cards at a time: how many of its copies it holds.
    fn deals(&self, m: &Marking, i: usize, class: u8, mark: Mark) -> Next {
        let o = self.players[i];
        let hidden = self.hidden(m, i);
        let mut done = mark;
        (done.dealt[i], done.deal) = (true, None);
        let pool = named(m, "lib", o);
        // (the list the ranks stand for: every name still in it, those dealt out included)
        let names = self.reader.names(i);
        let left: Vec<(Sym, i64)> = names[usize::from(class).min(names.len())..]
            .iter()
            .filter_map(|c| pool.iter().find(|(name, _)| name == c).copied())
            .collect();
        let Some((card, copies)) = left.first().copied().filter(|_| hidden > 0) else {
            return (Kind::Chance, vec![(1.0, m.clone(), sym!("hand"), done)]);
        };
        let rank = names
            .iter()
            .position(|c| *c == card)
            .expect("a card of the list");
        let rest = count(&left) - copies;
        let all = ways(copies + rest, hidden);
        let made = (0..=copies.min(hidden)).filter_map(|k| {
            let p = ways(copies, k) * ways(rest, hidden - k) / all;
            let mut after = m.clone();
            after.add(sym!("hand:{o}:{card}"), k as f64);
            after.add(sym!("lib:{o}:{card}"), -(k as f64));
            let mark = Mark {
                deal: Some((i as u8, rank as u8 + 1)),
                ..done
            };
            (p > 0.0).then(|| (p, after.compact(), sym!("{k} {card}"), mark))
        });
        (Kind::Chance, made.collect())
    }

    fn draws(
        &self,
        m: &Marking,
        q: Sym,
        enabled: &[Arc<Transition>],
        dealt: bool,
    ) -> Option<Vec<(f64, Marking, Sym)>> {
        let mine = |t: &&Arc<Transition>| t.is("draw") && t.side == Some(q);
        let moves: Vec<&Arc<Transition>> = enabled.iter().filter(mine).collect();
        if let Some(t) = moves.iter().find(|t| t.told("knownTop").truthy()) {
            return Some(vec![(1.0, self.fires(m, t), t.card.unwrap_or(t.id))]); // (known: certain)
        }
        let of = |t: &Transition| t.card.map_or(0.0, |c| m.at(sym!("lib:{q}:{c}")));
        let all: f64 = moves.iter().map(|t| of(t)).sum();
        if all <= 0.0 {
            return None;
        }
        if !dealt {
            // (one more card of a hand that is not dealt yet: no need to say which)
            let t = moves.iter().find(|t| of(t) > 0.0)?;
            let card = t.card?;
            let mut after = self.settles(self.net.fire(m, t));
            let place = sym!("hand:{q}:{card}");
            if after.at(place) > m.at(place) {
                after.add(place, -1.0);
                after.add(sym!("lib:{q}:{card}"), 1.0);
            }
            return Some(vec![(1.0, after.compact(), sym!("a card"))]);
        }
        let made = moves.iter().filter(|t| of(t) > 0.0);
        Some(
            made.map(|t| (of(t) / all, self.fires(m, t), t.card.unwrap_or(t.id)))
                .collect(),
        )
    }

    /// A look at the top of a library that is due: whose, and the place that asks.
    fn look(&self, m: &Marking) -> Option<(Sym, Sym)> {
        let mut asked: Vec<Sym> = m
            .iter()
            .filter(|(p, n)| *n >= 1.0 && p.starts_with("lookReq:"))
            .map(|(p, _)| p)
            .collect();
        asked.sort_unstable();
        let request = *asked.first()?;
        let q = request.as_str().split(':').nth(1)?;
        Some((Sym::new(q), request))
    }

    fn looks(
        &self,
        m: &Marking,
        q: Sym,
        request: Sym,
        mark: Mark,
    ) -> Result<(Kind, Vec<(f64, Marking, Sym)>), Sym> {
        let base = format!(
            "look:{}",
            request.as_str().strip_prefix("lookReq:").unwrap_or("")
        );
        let sort = request.as_str().split(':').nth(2).unwrap_or("");
        let (orders, puts) = (sort.starts_with("order"), sort == "surveil");
        let asked = m.at(request) as usize;
        let library = count(&named(m, "lib", q)) as usize;
        let top = self.top(m, q);
        let get = |end: &str| {
            let t = self.net.transitions.get(sym!("{base}:{end}"));
            t.filter(|t| self.net.enabled(m, t))
        };
        let Some(keep) = get("keep").filter(|_| orders || puts && asked == 1) else {
            return Err(request);
        };
        if top.len() < asked.min(library) {
            // the next one down is seen: chance, then the choice
            if !self.net.has(sym!(
                "top:{q}:{}:{}",
                top.len() + 1,
                self.cards(m, q, &[], mark)[0].1
            )) {
                return Err(request);
            }
            let seen: Vec<(Sym, i64)> = top.iter().map(|c| (*c, 1)).collect();
            let made = self.cards(m, q, &seen, mark).into_iter().map(|(p, card)| {
                let mut now = top.clone();
                now.push(card);
                if orders {
                    now.sort_unstable(); // (they are put in an order after)
                }
                (p, self.with_top(m, q, &now), card)
            });
            return Ok((Kind::Chance, made.collect()));
        }
        let side = self.side(usize::from(q != self.players[0]));
        let kept = self.fires(m, &keep);
        let mut made = vec![];
        if orders {
            for way in orders_of(&top) {
                let name = sym!("{}{ON_TOP}", way.first().map_or("nothing", |c| c.as_str()));
                made.push((1.0, self.with_top(&kept, q, &way), name));
            }
            if sort != "order" {
                made.push((1.0, self.with_top(&kept, q, &[]), sym!("shuffle")));
            }
            return Ok((side, made));
        }
        let name = sym!("{KEEPS}{}", top[0]);
        made.push((1.0, self.with_top(&kept, q, &top), name));
        if let Some(away) = get("away") {
            let card = top[0];
            let (yard, library) = (sym!("gy:{q}:{card}"), sym!("lib:{q}:{card}"));
            let mut after = self.net.fire(m, &away);
            if after.at(yard) <= m.at(yard) && m.at(sym!("gyExile:{q}")) < 1.0 {
                after.add(yard, 1.0);
            }
            if after.at(library) >= m.at(library) {
                after.add(library, -1.0);
            }
            let after = self.mends(m, self.with_top(&after, q, &top[1..]));
            let after = self.mends(m, self.settles(after));
            made.push((1.0, after, sym!("{card} away")));
        }
        Ok((side, made))
    }

    /// The stack: the player who does not own what is on top answers it or lets it resolve.
    fn answers(&self, m: &Marking, first: Sym, mark: Mark) -> Result<Next, Sym> {
        let owner = first.as_str().split(':').nth(1).unwrap_or("");
        let i = usize::from(self.players[0] == owner);
        let resolving = self.net.resolving(first);
        let step = resolving
            .iter()
            .find(|t| self.net.enabled(m, t))
            .ok_or(first)?;
        if let Some(asked) = self.asked(m, i, mark, None) {
            return Ok(asked);
        }
        let quick = self.named_moves(m, i, None);
        let then = mark.acted();
        if self.ranks && self.asks_hand(m, i, mark) {
            let unseen = self.unseen_plays(m, i, None);
            let mut made = vec![(1.0, self.fires(m, step), sym!("resolves"), then)];
            made.extend(quick.into_iter().map(|act| self.led(act, mark, 1.0)));
            return Ok(self.ranked(i, made, unseen, mark));
        }
        if self.deals_hand(m, i, mark) && self.could_answer(m, i, None) {
            return Ok(Self::hand(m, i, mark));
        }
        let mut made = vec![(1.0, self.fires(m, step), sym!("resolves"), then)];
        made.extend(quick.into_iter().map(|act| self.led(act, mark, 1.0)));
        Ok((self.side(i), made))
    }

    /// A choice, with what may be done with unseen cards as well.
    fn ranked(
        &self,
        i: usize,
        mut made: Vec<(f64, Marking, Sym, Mark)>,
        unseen: Vec<Act>,
        mark: Mark,
    ) -> Next {
        if unseen.is_empty() {
            return (self.side(i), made);
        }
        made.extend(unseen.into_iter().map(|act| self.led(act, mark, 0.0)));
        (Kind::Ranked, made)
    }

    /// Whether every card of this hand is to be named before its player chooses.
    fn deals_hand(&self, m: &Marking, i: usize, mark: Mark) -> bool {
        !self.ranks && !self.asks && self.asks_hand(m, i, mark)
    }
    /// Whether this hand is still to be dealt before its player chooses.
    fn asks_hand(&self, m: &Marking, i: usize, mark: Mark) -> bool {
        self.mutes != Some(i) && !mark.dealt[i] && self.hidden(m, i) > 0
    }
    fn hand(m: &Marking, i: usize, mark: Mark) -> Next {
        let mark = Mark {
            deal: Some((i as u8, 0)),
            ..mark
        };
        (Kind::Chance, vec![(1.0, m.clone(), sym!("hand"), mark)])
    }

    /// Whether some unseen card could be cast now, if it were in the hidden hand.
    fn could_answer(&self, m: &Marking, i: usize, waits: Option<(&Transition, usize)>) -> bool {
        let o = self.players[i];
        if self.asks {
            return !self.plays_seen(m, i, waits).plays.is_empty();
        }
        let mut all = m.clone();
        for (card, _) in named(m, "lib", o) {
            all.add(sym!("hand:{o}:{card}"), 1.0);
        }
        !self.moves(&all, i, waits).is_empty()
    }
    /// All that side `i` could do with any hand its cards can make: by what everybody sees, the same whatever the hand is.
    fn plays_seen(&self, m: &Marking, i: usize, waits: Option<(&Transition, usize)>) -> Rc<Could> {
        let q = self.players[i];
        let on = waits.map(|(t, deep)| (t.id, deep));
        let key = view(m, &self.players, (i, on, self.unshown(m, i)));
        if let Some(known) = self.held.plays.borrow().get(&key) {
            return known.clone();
        }
        let mut all = unnamed(m, q);
        for (card, n) in named(&all, "lib", q) {
            all.add(sym!("hand:{q}:{card}"), n.min(2) as f64);
        }
        let first = self.moves(&all, i, waits);
        let plays = first.iter().map(|act| {
            let gone = |c: Sym| all.at(sym!("hand:{q}:{c}")) - act.after.at(sym!("hand:{q}:{c}"));
            let uses = self.uses(&all, act, i).into_iter();
            Play {
                own: self.net.transitions.need(act.name).card,
                uses: uses.map(|c| (c, gone(c).max(1.0) as i64)).collect(),
            }
        });
        let plays: Vec<Play> = plays.collect();
        // (a play is paid one way: what else could pay for it is found with what paid taken away, until nothing pays)
        let mut cards = 0;
        let mut left = all.clone();
        let mut acts = first;
        loop {
            let mut paid: Vec<Sym> = vec![];
            for act in &acts {
                let own = self.net.transitions.need(act.name).card;
                for card in self.uses(&left, act, i) {
                    cards |= self.rank(i, card).map_or(0, |rank| 1 << rank);
                    if own != Some(card) && !paid.contains(&card) {
                        paid.push(card);
                    }
                }
            }
            if paid.is_empty() {
                break;
            }
            for card in paid {
                left.set(sym!("hand:{q}:{card}"), 0.0);
            }
            acts = self.moves(&left, i, waits);
        }
        let found = Rc::new(Could { plays, cards });
        self.held.plays.borrow_mut().insert(key, found.clone());
        found
    }
    /// The moves of side `i` with the cards that are named, none looked for when what everybody sees tells there is none.
    fn named_moves(&self, m: &Marking, i: usize, waits: Option<(&Transition, usize)>) -> Vec<Act> {
        if self.asks {
            let q = self.players[i];
            let holds = |(c, n): &(Sym, i64)| m.at(sym!("hand:{q}:{c}")) >= *n as f64;
            // (one way to pay is seen of each: with the card itself held, there may be another)
            let may = |p: &Play| {
                let paid = p.uses.iter().any(|u| Some(u.0) != p.own);
                let own = p.uses.iter().filter(|u| Some(u.0) == p.own);
                own.clone().count() > 0 && paid && own.clone().all(holds)
                    || p.uses.iter().all(holds)
                    || own.count() == 0 && paid
            };
            if !self.plays_seen(m, i, waits).plays.iter().any(may) {
                return vec![];
            }
        }
        self.moves(m, i, waits)
    }

    /// The cards nobody has named of side `i`, by cells, but for those known to be on top of its library.
    fn pool(&self, m: &Marking, i: usize) -> Vec<(Sym, i64, u8)> {
        let (cells, names) = (self.cells(i), self.reader.names(i));
        let mut left = vec![0; names.len()];
        for (k, c) in self.spots[i].iter().enumerate() {
            left[cells.of(k)] += (m.at(c.lib) - m.at(c.told)) as i64;
        }
        for card in self.top(m, self.players[i]) {
            if let Some(k) = self.index(i, card) {
                left[cells.of(k)] -= 1;
            }
        }
        let pool = left.into_iter().enumerate().filter(|(_, n)| *n > 0);
        let rank = |k: usize| if k < 128 { k as u8 } else { LATE };
        pool.map(|(k, n)| (names[k], n, rank(k))).collect()
    }
    /// What its player knows of the unnamed cards of its hand, those drawn since then included.
    fn lots(&self, m: &Marking, i: usize, mark: Mark) -> Lots {
        let mut lots = match mark.lots[i] {
            0 => Lots::default(),
            id => self.held.lots.borrow()[id as usize - 1].clone(),
        };
        // (fewer cards than it knows of: which one goes is still to be said, `loses`)
        let hidden = self.hidden(m, i);
        if hidden > lots.cards() {
            lots.holds(hidden);
        }
        lots
    }
    fn number(&self, lots: Lots) -> u32 {
        if lots.is_empty() {
            return 0;
        }
        let mut all = self.held.lots.borrow_mut();
        let next = all.len() as u32 + 1;
        let mut numbers = self.held.numbers.borrow_mut();
        *numbers.entry(lots).or_insert_with_key(|lots| {
            all.push(lots.clone());
            next
        })
    }
    fn rank(&self, i: usize, card: Sym) -> Option<u8> {
        let at = self.reader.names(i).iter().position(|c| *c == card)?;
        (at < 128).then_some(at as u8)
    }

    /// One name asked for: how many copies of it the hand holds, each number at its exact odds, and nothing said of the rest.
    fn names(&self, m: &Marking, i: usize, card: Sym, mark: Mark) -> Next {
        let o = self.players[i];
        let rank = self.rank(i, card).expect("a card of the list");
        let found = self.lots(m, i, mark).asked(&self.pool(m, i), card, rank);
        let made = found.into_iter().map(|(p, k, lots)| {
            let mut after = m.clone();
            after.add(sym!("hand:{o}:{card}"), k as f64);
            self.tells(&mut after, i, card, k as f64);
            let mut then = mark;
            then.lots[i] = self.number(lots);
            (p, after.compact(), sym!("{k} {card}"), then)
        });
        (Kind::Chance, made.collect())
    }

    /// The next name that matters its player has not looked for in its hand yet, none when it knows all it has to.
    fn untold(&self, m: &Marking, i: usize, mark: Mark) -> Option<Next> {
        if !self.asks || self.mutes == Some(i) {
            return None;
        }
        let (all, lots) = (self.held.matters[i].get(), self.lots(m, i, mark));
        if lots.is_empty() {
            return None;
        }
        let pool = self.pool(m, i);
        let (sorts, rest) = (self.held.sorts[i].get(), self.cells(i).rest());
        let asked = pool.iter().filter(|c| {
            let matters = c.2 != LATE && all >> c.2 & 1 == 1;
            (matters || c.2 != LATE && sorts && Some(c.2) != rest) && lots.may_hold(c.2)
        });
        let card = asked.min_by_key(|c| c.2)?.0;
        Some(self.names(m, i, card, mark))
    }

    /// What the player of side `i` is to be told of its own hand before it chooses here. What could be done here with a card not
    /// known to matter so far makes it matter.
    fn asked(
        &self,
        m: &Marking,
        i: usize,
        mark: Mark,
        waits: Option<(&Transition, usize)>,
    ) -> Option<Next> {
        if !self.asks || self.mutes == Some(i) || self.hidden(m, i) <= 0 {
            return None;
        }
        let could = self.plays_seen(m, i, waits);
        self.matter(i, could.cards);
        if could.plays.is_empty() {
            return None;
        }
        self.untold(m, i, mark)
    }
    fn matter(&self, i: usize, cards: u128) {
        let known = self.held.matters[i].get();
        if cards & !known != 0 {
            self.held.matters[i].set(known | cards);
            self.held.more.set(true);
        }
    }

    /// The cards of its hand a play uses.
    fn uses(&self, before: &Marking, act: &Act, i: usize) -> Vec<Sym> {
        let q = self.players[i];
        let t = self.net.transitions.need(act.name);
        let own = t.card.filter(|c| t.takes(sym!("hand:{q}:{c}")));
        let mut out: Vec<Sym> = named(before, "hand", q)
            .into_iter()
            .filter(|(c, n)| own == Some(*c) || act.after.at(sym!("hand:{q}:{c}")) < *n as f64)
            .map(|c| c.0)
            .collect();
        out.extend(own.filter(|c| !out.contains(c)));
        out
    }

    /// A player who has to give up or put back cards of its hand: it is asked for all those it could choose.
    fn owes_unnamed(&self, m: &Marking, mark: Mark) -> Option<Next> {
        if !self.asks {
            return None;
        }
        (0..2).find_map(|i| {
            if self.hidden(m, i) <= 0 {
                return None;
            }
            let (q, lots) = (self.players[i], self.lots(m, i, mark));
            let (cells, list) = (self.cells(i), self.reader.names(i));
            let mut all = m.clone();
            let mut names = vec![];
            for (k, c) in self.spots[i].iter().enumerate() {
                if m.at(c.lib) >= 1.0 && lots.may_hold(cells.of(k).min(255) as u8) {
                    all.add(c.hand, 1.0);
                    names.push(k);
                }
            }
            let could = self.net.enabled_transitions(&all);
            let free = |t: &&Arc<Transition>| t.side == Some(q) && !FREE.contains(&t.kind.as_str());
            let could: Vec<_> = could.iter().filter(free).collect();
            let takes = |k: &usize| could.iter().any(|t| t.takes(self.spots[i][*k].hand));
            let (some, not): (Vec<usize>, Vec<usize>) = names.into_iter().partition(takes);
            // (a cell some names of which could go and others not is none)
            for k in some.iter().filter(|k| **k < 128) {
                if not.iter().any(|j| cells.of(*j) == cells.of(*k)) {
                    self.matter(i, 1 << k);
                }
            }
            let card = list[cells.of(*some.first()?)];
            self.shows(i);
            self.sort(m, i, mark);
            Some(self.names(m, i, card, mark))
        })
    }

    /// Whether side `i`, who has `own` moves, could have some as far as the other side can tell.
    fn seems_able(
        &self,
        m: &Marking,
        i: usize,
        own: bool,
        waits: Option<(&Transition, usize)>,
    ) -> bool {
        let known = self.ranks || i == 0 && self.shown || self.mutes == Some(i);
        own || !known
            && m.at(sym!("hand:{}", self.players[i])) >= 1.0
            && self.could_answer(m, i, waits)
    }

    /// The casts, lands and abilities of a player, each paid for.
    /// A counterspell is one only with a spell of the other side on top of the stack that it stops.
    /// `waits`: what is announced on top, and how many things are.
    fn moves(&self, m: &Marking, i: usize, waits: Option<(&Transition, usize)>) -> Vec<Act> {
        if self.mutes == Some(i) {
            return vec![];
        }
        let q = self.players[i];
        let mut made = self.movers[i].moves(m, None, false, None, true, false);
        let deep = waits.map_or(0, |w| w.1);
        if waits.is_some_and(|(spell, _)| spell.is("cast")) || !self.net.waiting(m).is_empty() {
            let in_hand =
                |t: &&Arc<Transition>| t.card.is_some_and(|c| m.at(sym!("hand:{q}:{c}")) >= 1.0);
            let stops: Vec<Arc<Transition>> =
                self.stops[i].iter().filter(in_hand).cloned().collect();
            if !stops.is_empty() {
                made.extend(self.movers[i].moves(m, Some(&stops), false, None, true, false));
            }
        }
        let mut out = vec![];
        for (steps, after) in made {
            let Some(last) = steps.last() else { continue };
            let t = self.net.transitions.need(last.transition);
            if t.side == Some(q)
                && ["cast", "land", "activate", "attach"].contains(&t.kind.as_str())
            {
                let by = t.card.and_then(|c| self.reader.counter(i, c));
                let after = match (by, waits) {
                    (Some(by), Some((spell, _))) => self.stopped(m, after, i, by, spell, deep - 1),
                    (Some(by), None) => self.countered(m, after, i, by),
                    // (one more than the search announces: before what is under it)
                    (None, Some(_)) if deep >= DEEP => self.at_once(m, after),
                    (None, _) => Some(after),
                };
                // (the net itself keeps some on its stack)
                let atomic = matches!(t.kind.as_str(), "cast" | "activate")
                    && (by.is_none() || waits.is_some())
                    && deep < DEEP
                    && self.mutes != Some(1 - i);
                let announced = atomic.then(|| {
                    let mut at = m.clone();
                    for step in &steps[..steps.len() - 1] {
                        let t = self.net.transitions.need(step.transition);
                        for _ in 0..step.times {
                            at = self.net.fire(&at, &t);
                        }
                    }
                    self.pays_for(&at, &t, deep)
                });
                out.extend(after.map(|after| Act {
                    after: self.mends(m, after),
                    name: last.transition,
                    announced,
                    ends: by.is_some() && waits.is_some(),
                }));
            }
        }
        out
    }

    /// Where a move leads: to its announcement when it can be answered, else to what it does.
    fn led(&self, act: Act, mark: Mark, p: f64) -> (f64, Marking, Sym, Mark) {
        match act.announced {
            Some(at) => (p, at, act.name, mark.acted().with(act.name)),
            None if act.ends => (p, act.after, act.name, mark.acted().less()),
            None => (p, act.after, act.name, mark.acted()),
        }
    }

    /// `at` once the cost of `t` is paid and nothing else is done. What it took and gave is kept in places of its own, by how
    /// many things were announced before: it is given back when `t` resolves, which then pays it as the net has it.
    fn pays_for(&self, at: &Marking, t: &Transition, deep: usize) -> Marking {
        let Some(fired) = self.net.try_fire(at, t) else {
            return at.clone();
        };
        let r = t.side.unwrap_or(self.players[0]);
        let of = |zone: &str, p: &Sym| {
            let place = p
                .as_str()
                .strip_prefix(zone)
                .and_then(|p| p.strip_prefix(':'));
            place.is_some_and(|p| {
                r == p
                    || p.strip_prefix(r.as_str())
                        .is_some_and(|p| p.starts_with(':'))
            })
        };
        let own = |p: &Sym| of("mana", p) || t.paid.is_none() && of("hand", p);
        let mut costs: Vec<(Sym, f64)> = at
            .iter()
            .filter(|(p, _)| own(p))
            .map(|(p, n)| (p, fired.at(p) - n))
            .filter(|(_, n)| *n < 0.0)
            .collect();
        if let Some(paid) = &t.paid {
            let took = paid.inputs.iter().map(|(p, w)| (*p, -w.value(at)));
            let gave = paid.outputs.iter().map(|(p, w)| (*p, w.value(at)));
            costs.extend(took.chain(gave));
        }
        let mut out = at.clone();
        for (p, n) in costs {
            out.add(p, n);
            out.add(sym!("paid:{deep}:{p}"), n);
        }
        out.compact()
    }
    /// The position without what was kept of the cost paid at this depth, given back or not.
    fn unkept(&self, m: &Marking, deep: usize, back: bool) -> Marking {
        let prefix = format!("paid:{deep}:");
        let kept: Vec<(Sym, Sym, f64)> = m
            .iter()
            .filter_map(|(p, n)| Some((p, Sym::new(p.as_str().strip_prefix(&prefix)?), n)))
            .collect();
        let mut out = m.clone();
        for (place, of, n) in kept {
            out.set(place, 0.0);
            if back {
                out.add(of, -n);
            }
        }
        out.compact()
    }

    /// What the net makes wait has been answered already: it resolves at once. None when what it aims at is gone.
    fn at_once(&self, before: &Marking, after: Marking) -> Option<Marking> {
        let old = self.net.waiting(before);
        let held = self.net.waiting(&after);
        let Some(first) = held.iter().find(|p| !old.contains(p)) else {
            return Some(after);
        };
        let step = self.net.resolving(*first);
        let step = step.iter().find(|t| self.net.enabled(&after, t))?;
        Some(self.fires(&after, step))
    }

    /// What is on top once it resolves: where it leads, and what is still announced then.
    fn resolves(&self, m: &Marking, t: &Transition, mark: Mark) -> (Marking, Mark) {
        let below = mark.less().acted();
        let deep = mark.deep() - 1;
        let back = self.unkept(m, deep, true);
        let after = self.tries(&back, t);
        let after = after.map(|after| self.mends(&back, self.settles(after)));
        let after = after.and_then(|after| self.at_once(&back, after));
        let after = after.unwrap_or_else(|| self.settles(self.given_up(m, t, deep)));
        let i = usize::from(t.side != Some(self.players[0]));
        let by = t
            .card
            .filter(|_| t.is("cast"))
            .and_then(|c| self.reader.counter(i, c));
        if let (Some(by), Some(id)) = (by, below.top()) {
            let spell = self.net.transitions.need(id);
            if let Some(after) = self.stopped(m, after.clone(), i, by, &spell, deep - 1) {
                return (after, below.less());
            }
        }
        (after, below)
    }

    /// A spell, an ability or a trigger is announced: the other side lets it resolve or answers, and that is announced in its turn.
    fn replies(&self, m: &Marking, id: Sym, mark: Mark) -> Result<Next, Sym> {
        let t = self.net.transitions.need(id);
        let j = usize::from(t.side == Some(self.players[0]));
        let (resolved, done) = self.resolves(m, &t, mark);
        let asks = self.asks_hand(m, j, mark);
        let on = Some((&*t, mark.deep()));
        if self.deals_hand(m, j, mark) && self.could_answer(m, j, on) {
            return Ok(Self::hand(m, j, mark));
        }
        if let Some(asked) = self.asked(m, j, mark, on) {
            return Ok(asked);
        }
        let quick = self.named_moves(m, j, on);
        let unseen = if asks && self.ranks {
            self.unseen_plays(m, j, on)
        } else {
            vec![]
        };
        if unseen.is_empty() && !self.seems_able(m, j, !quick.is_empty(), on) {
            return self.onward(resolved, done);
        }
        let hidden = !unseen.is_empty();
        let mut made = vec![(1.0, resolved, sym!("resolves"), done)];
        made.extend(quick.into_iter().map(|act| self.led(act, mark, 1.0)));
        made.extend(unseen.into_iter().map(|act| self.led(act, mark, 0.0)));
        Ok((if hidden { Kind::Ranked } else { self.side(j) }, made))
    }

    /// The position once `t`, announced at this depth, comes to nothing: its cost stays paid, its card is in the graveyard.
    fn given_up(&self, m: &Marking, t: &Transition, deep: usize) -> Marking {
        let r = t.side.unwrap_or(self.players[0]);
        let mut out = self.unkept(m, deep, false);
        if let Some(card) = t.card.filter(|c| t.takes(sym!("hand:{r}:{c}")))
            && out.at(sym!("gyExile:{r}")) < 1.0
        {
            out.add(sym!("gy:{r}:{card}"), 1.0);
            out.add(sym!("gy:{r}"), 1.0);
        }
        out.compact()
    }

    /// `after`: this counterspell was paid for, against `spell`, announced at this depth in `before`. It is countered, unless
    /// its player can pay what is asked: it does then, and the spell resolves.
    fn stopped(
        &self,
        before: &Marking,
        after: Marking,
        i: usize,
        by: &Contresort,
        spell: &Transition,
        deep: usize,
    ) -> Option<Marking> {
        if !spell.is("cast") || !self.reader.stops(i, by, spell, before) {
            return None;
        }
        let r = self.players[1 - i];
        let back = self.unkept(&after, deep, true);
        if let Some(n) = by.taxe
            && let Some(paid) = self.pays(&self.unkept(&after, deep, false), r, n as f64)
            && self.net.enabled(&back, spell)
        {
            // (the mana it takes for that is what is gone from one to the other)
            let mut out = self.fires(&back, spell);
            let rest = self.unkept(&after, deep, false);
            for (p, n) in rest.iter().filter(|(p, n)| paid.at(*p) != *n) {
                out.add(p, paid.at(p) - n);
            }
            for (p, n) in paid.iter().filter(|(p, _)| !rest.has(*p)) {
                out.add(p, n);
            }
            return Some(out.compact());
        }
        Some(self.settles(self.given_up(&after, spell, deep)))
    }

    /// `after`: this counterspell was paid for. The spell on top of the stack goes to the graveyard, unless its player can pay
    /// what is asked: it does then.
    fn countered(
        &self,
        before: &Marking,
        after: Marking,
        i: usize,
        by: &Contresort,
    ) -> Option<Marking> {
        let r = self.players[1 - i];
        let held = *self.net.waiting(before).first()?;
        let id = held.as_str().strip_prefix(&format!("held:{r}:"))?;
        let spell = self.net.transitions.get(Sym::new(id))?;
        if !self.reader.stops(i, by, &spell, before) {
            return None;
        }
        if let Some(paid) = by.taxe.and_then(|n| self.pays(&after, r, n as f64)) {
            return Some(paid);
        }
        let mut out = after;
        for place in self.net.waiting(&out) {
            out.set(place, 0.0);
        }
        if let Some(card) = spell.card.filter(|c| spell.takes(sym!("hand:{r}:{c}"))) {
            if out.at(sym!("gyExile:{r}")) < 1.0 {
                out.add(sym!("gy:{r}:{card}"), 1.0);
                out.add(sym!("gy:{r}"), 1.0);
            }
        }
        Some(self.settles(out.compact()))
    }
    /// So much mana paid by `q`, None if it cannot.
    fn pays(&self, m: &Marking, q: Sym, n: f64) -> Option<Marking> {
        let pool = sym!("mana:{q}");
        let mut out = m.clone();
        while out.at(pool) < n {
            let moves = self.net.enabled_transitions(&out);
            let make = moves.iter().find(|t| t.is("mana") && t.side == Some(q))?;
            let after = self.net.fire(&out, make);
            if after.at(pool) <= out.at(pool) {
                return None;
            }
            out = after;
        }
        out.add(pool, -n);
        for c in ["W", "U", "B", "R", "G"] {
            // (no more of a colour than there is in all)
            let place = sym!("mana:{q}:{c}");
            out.set(place, out.at(place).min(out.at(pool)));
        }
        Some(out.compact())
    }

    /// What a player owes: a trigger, a card put back or discarded, a permanent given up.
    fn owed(
        &self,
        m: &Marking,
        enabled: &[Arc<Transition>],
    ) -> Option<(Kind, Vec<(f64, Marking, Sym)>)> {
        for (i, q) in self.players.into_iter().enumerate() {
            let mine = enabled.iter().filter(|t| {
                t.side == Some(q)
                    && !FREE.contains(&t.kind.as_str())
                    && !t.told("chance").truthy()
                    && !t.told("topHidden").truthy()
            });
            let made: Vec<(f64, Marking, Sym)> =
                mine.map(|t| (1.0, self.fires(m, t), t.id)).collect();
            if !made.is_empty() {
                return Some((self.side(i), made));
            }
        }
        None
    }

    /// Nothing waits: the players in turn, the active one first, until both let the step end.
    fn plays(&self, m: &Marking, enabled: &[Arc<Transition>], mark: Mark) -> Result<Next, Sym> {
        let (a, step) = self.active(m).ok_or(sym!("no step"))?;
        let own = |kind: &str| -> Vec<&Arc<Transition>> {
            enabled.iter().filter(|t| t.is(kind)).collect()
        };
        let does = |made: &mut Vec<(f64, Marking, Sym, Mark)>, all: Vec<&Arc<Transition>>| {
            made.extend(
                all.into_iter()
                    .map(|t| (1.0, self.fires(m, t), t.id, mark.acted())),
            );
        };
        let assigns = own("assign");
        if !assigns.is_empty() {
            let mut made = vec![];
            does(&mut made, own("pass"));
            does(&mut made, assigns);
            return Ok((self.side(a), made));
        }
        let main = step == "main1" || step == "main2";
        let fight = self.fights(m);
        let priority = is_priority_step(step);
        let combat = ["declareBlockers", "firstStrikeDamage", "combatDamage"].contains(&step);
        for i in [a, 1 - a] {
            let blocks = i != a && step == "declareBlockers" && fight && !mark.blocked;
            let attacks = i == a && step == "declareAttackers";
            // (its next moment is the same one, or a better one)
            let waits = match i == a {
                true => step == "draw" || combat && !fight,
                false => main || attacks_step(step) || combat && !fight && !mark.moved,
            };
            let waits = waits || step == "endCombat";
            let speaks = priority && !waits && !mark.passed[i] && !mark.idle[i];
            let declares = (main && i == a || attacks || blocks) && !mark.passed[i];
            if !speaks && !declares {
                continue;
            }
            let acts = speaks || main || blocks;
            let asks = acts && self.asks_hand(m, i, mark);
            if acts
                && self.deals_hand(m, i, mark)
                && (main || blocks || self.could_answer(m, i, None))
            {
                return Ok(Self::hand(m, i, mark));
            }
            if acts && let Some(asked) = self.asked(m, i, mark, None) {
                return Ok(asked);
            }
            let mut made = vec![];
            if attacks {
                does(&mut made, own("attack"));
            }
            if blocks {
                does(&mut made, own("block"));
            }
            if acts {
                let quick = self.named_moves(m, i, None).into_iter();
                made.extend(quick.map(|act| self.led(act, mark, 1.0)));
            }
            let unseen = if asks && self.ranks {
                self.unseen_plays(m, i, None)
            } else {
                vec![]
            };
            let real = !unseen.is_empty()
                || self.seems_able(m, i, !made.is_empty(), None) && (acts || !made.is_empty());
            let mut then = mark.passes(i, real);
            then.blocked |= blocks;
            if blocks {
                // (its attackers and what blocks them are there now)
                then.passed[a] = false;
            }
            let on = self.goes_on(m, enabled, a, step, then);
            if !real {
                let (after, then) = on?;
                return self.onward(after, then);
            }
            // (the pass first: what a player does who does not look; an attack may be forced)
            match on {
                Ok((after, then)) => {
                    let name = own("pass").first().map_or(sym!("pass"), |t| t.id);
                    made.insert(0, (1.0, after, name, then));
                }
                Err(place) if made.is_empty() && unseen.is_empty() => return Err(place),
                Err(_) => {}
            }
            return Ok(self.ranked(i, made, unseen, mark));
        }
        let (after, then) = self.steps_on(m, enabled, step, mark)?;
        self.onward(after, then)
    }
    /// After one player has let things go on: the other one's turn to speak, or the next step.
    fn goes_on(
        &self,
        m: &Marking,
        enabled: &[Arc<Transition>],
        a: usize,
        step: &str,
        mark: Mark,
    ) -> Result<(Marking, Mark), Sym> {
        // (in these steps the active player's word is the last)
        let last = step == "main1" || step == "main2" || attacks_step(step);
        if last && mark.passed[a] || mark.passed == [true; 2] {
            return self.steps_on(m, enabled, step, mark);
        }
        Ok((m.clone(), mark))
    }
    fn steps_on(
        &self,
        m: &Marking,
        enabled: &[Arc<Transition>],
        step: &str,
        mark: Mark,
    ) -> Result<(Marking, Mark), Sym> {
        let pass = enabled.iter().find(|t| t.is("pass"));
        let after = self.fires(m, pass.ok_or(sym!("nothing at {step}"))?);
        let of = |m: &Marking| -> Vec<(Sym, u64)> {
            let clock = |p: &Sym| {
                ["phase:", "window:", "mana:"]
                    .iter()
                    .any(|z| p.starts_with(z))
            };
            let mut all: Vec<(Sym, u64)> = m
                .iter()
                .filter(|(p, n)| *n != 0.0 && !clock(p))
                .map(|(p, n)| (p, n.to_bits()))
                .collect();
            all.sort_unstable();
            all
        };
        let mut then = mark;
        then.moved = of(m) != of(&after);
        (then.passed, then.blocked) = ([false; 2], false);
        if then.moved {
            then.idle = [false; 2];
        }
        Ok((after, then))
    }

    fn fights(&self, m: &Marking) -> bool {
        m.iter().any(|(p, n)| n >= 1.0 && p.starts_with("atk:"))
    }

    fn weigh(&mut self, id: u32) {
        let bounds = |n: &Node| (n.low, n.high);
        let sure = weighed(&self.nodes, id, &|n| n.sure).unwrap_or((-1.0, 1.0));
        let ((low, high), seen) = if self.nodes[id as usize].kind == Kind::Ranked {
            self.ranking(id)
        } else {
            let Some(found) = weighed(&self.nodes, id, &bounds) else {
                return;
            };
            (found, estimated(&self.nodes, id))
        };
        // (a branch that leads back is not gone down again)
        let spent = self.nodes[id as usize]
            .branches
            .iter()
            .all(|(_, to, _)| self.shut(*to) || self.loops.contains(&(id, *to)));
        let now = self.nodes[id as usize].plays.as_ref().and_then(|p| p.now);
        let spent = spent && now.is_none_or(|to| self.shut(to) || self.loops.contains(&(id, to)));
        let node = &mut self.nodes[id as usize];
        node.spent |= spent;
        // (bounds never widen: another way to the same position may have been weighed since)
        (node.low, node.high, node.seen) = (node.low.max(low), node.high.min(high), seen);
        node.sure = (node.sure.0.max(sure.0), node.sure.1.min(sure.1));
    }

    /// The bounds and the estimate of a `Ranked` node; the chance of each play, for the explanation, is left on its branch.
    fn ranking(&mut self, id: u32) -> ((f64, f64), Option<f64>) {
        let Some(mut plays) = self.nodes[id as usize].plays.take() else {
            return ((-1.0, 1.0), None);
        };
        let of = |get: &dyn Fn(&Node) -> Option<f64>| -> Vec<Option<f64>> {
            let kids = self.nodes[id as usize].branches.iter();
            kids.map(|b| get(&self.nodes[b.1 as usize])).collect()
        };
        let (low, high) = (of(&|n| Some(n.low)), of(&|n| Some(n.high)));
        let low = plays.read(&low).map_or(-1.0, |x| x.1);
        let high = plays.read(&high).map_or(1.0, |x| x.1);
        let worth = of(&|n| n.seen);
        let mut seen = None;
        plays.now = None;
        if let Some((odds, mut value, rest, before)) = plays.order(&worth) {
            // (they would have made one of these plays: that they let it be says they hold none of them)
            if rest == 0 && !before.is_empty() && odds[0] > 0.0 {
                let to = self.let_be(id, &mut plays, &before);
                plays.now = Some(to);
                if let (Some(then), Some(known)) = (self.nodes[to as usize].seen, worth[0]) {
                    value += odds[0] * (then - known);
                }
            }
            seen = Some((odds, value));
        }
        let node = &mut self.nodes[id as usize];
        if let Some((odds, _)) = &seen {
            for (branch, p) in node.branches.iter_mut().zip(odds) {
                branch.0 = *p;
            }
        }
        node.plays = Some(plays);
        ((low, high), seen.map(|x| x.1))
    }

    /// The position after they let it be, when they would have made any of these plays.
    fn let_be(&mut self, id: u32, plays: &mut Plays, before: &[u8]) -> u32 {
        let mut would = before.to_vec();
        would.sort_unstable();
        if let Some(known) = plays.quiet.get(&would) {
            return *known;
        }
        let (after, round, mark) = plays.rest.clone().expect("kept when it was opened");
        let not: Vec<Vec<Sym>> = would
            .iter()
            .filter_map(|i| plays.needs[usize::from(*i)].as_ref())
            .map(|need| plays.cards(need))
            .collect();
        // (what was known before is in `plays`: the hand is what it was there, and may have drawn since)
        let hidden = plays.unseen.cards as i64;
        let known = plays.belief.after(&plays.pool, hidden, &[], &not);
        let belief = self.follows(known, plays.pool.clone(), hidden, &after);
        let to = self.put(after, round, Mark { belief, ..mark });
        plays.quiet.insert(would, to);
        if to == id {
            self.nodes[id as usize].branches[0].1
        } else {
            to
        }
    }

    /// Proven, or nothing left to open under it.
    fn shut(&self, id: u32) -> bool {
        let node = &self.nodes[id as usize];
        node.spent || node.high - node.low <= 1e-12
    }

    /// The branch to go down, none when all of them are settled or lead back. `wide`: at a choice the move read the least, not
    /// the best so far. As long as no bound is known the best one is all that is ever read, and the others keep the value of the
    /// one line read under them.
    fn follow(&mut self, id: u32, path: &[u32], wide: bool) -> Option<u32> {
        let node = &self.nodes[id as usize];
        // (a line begun is read to its end before another: until then it says nothing)
        let begun = node.branches.iter().map(|b| b.1).filter(|to| {
            let kid = &self.nodes[*to as usize];
            kid.tried > 0 && kid.seen.is_none() && !self.shut(*to) && !path.contains(to)
        });
        if let Some(to) = begun.max_by_key(|to| self.nodes[*to as usize].tried) {
            return Some(to);
        }
        if wide && matches!(node.kind, Kind::Mine | Kind::Theirs) {
            let open = node.branches.iter().map(|b| b.1);
            let open = open.filter(|to| !self.shut(*to) && !path.contains(to));
            if let Some(to) = open.min_by_key(|to| self.nodes[*to as usize].tried) {
                return Some(to);
            }
        }
        // (what happens when they let it be is read first: without it no play of theirs can be compared to anything)
        if let Some(plays) = &self.nodes[id as usize].plays {
            let all = self.nodes[id as usize].branches.iter().zip(&plays.needs);
            let sure = all.filter(|(_, need)| need.is_none()).map(|(b, _)| b.1);
            let unread = sure
                .clone()
                .all(|to| self.nodes[to as usize].seen.is_none());
            let first = sure
                .filter(|_| unread)
                .find(|to| !self.shut(*to) && !path.contains(to));
            if first.is_some() {
                return first;
            }
        }
        // (their plays: the largest chance times what is not known of it)
        let mut hopes = vec![];
        if let Some(mut plays) = self.nodes[id as usize].plays.take() {
            let kids = self.nodes[id as usize].branches.iter();
            let bounds: Vec<(f64, f64)> = kids
                .map(|b| &self.nodes[b.1 as usize])
                .map(|n| (n.low, n.high))
                .collect();
            hopes = plays.hopes(&bounds);
            self.nodes[id as usize].plays = Some(plays);
        }
        let node = &self.nodes[id as usize];
        // (what chance decides: each its share of what is opened, by its odds. A width that does not move would keep to the
        // likeliest one, and no other choice of mine would ever be read)
        let gap = |n: &Node| (n.high - n.low) / f64::from(n.tried + 1);
        let mut best: Option<((f64, f64), u32)> = None;
        for (i, (p, to, _)) in node.branches.iter().enumerate() {
            let kid = &self.nodes[*to as usize];
            if path.contains(to) {
                self.loops.insert((id, *to));
                continue;
            }
            if self.shut(*to) {
                continue;
            }
            let rank = match node.kind {
                Kind::Mine => (kid.high, kid.seen.unwrap_or(1.0)),
                Kind::Theirs => (-kid.low, -kid.seen.unwrap_or(-1.0)),
                Kind::Ranked => (
                    hopes.get(i).unwrap_or(&0.0) * gap(kid),
                    -kid.seen.unwrap_or(-1.0),
                ),
                _ => (p * gap(kid), 0.0),
            };
            if best.is_none_or(|(known, _)| rank > known) {
                best = Some((rank, *to));
            }
        }
        let best = best.map(|(_, to)| to);
        // (when they let it be: with what that says of their hand, by turns with what is read before that is known)
        let now = node.plays.as_ref().and_then(|p| p.now);
        let now = now.filter(|to| !self.shut(*to) && !path.contains(to));
        let first = node.branches.first().map(|b| b.1);
        match now {
            Some(to)
                if best.is_none()
                    || best == first
                        && (self.nodes[to as usize].seen.is_none() || self.opened % 2 == 0) =>
            {
                Some(to)
            }
            _ => best,
        }
    }

    /// Every position weighed again from the last ones up: one reached in several ways moves all those before it, not only the
    /// ones it was opened from.
    fn sweep(&mut self) {
        let mut state = vec![false; self.nodes.len()];
        let mut stack = vec![(0u32, 0usize)];
        state[0] = true;
        while let Some((id, next)) = stack.pop() {
            let node = &self.nodes[id as usize];
            let now = node.plays.as_ref().and_then(|p| p.now);
            let to = node
                .branches
                .get(next)
                .map(|b| b.1)
                .or(now.filter(|_| next == node.branches.len()));
            match to {
                Some(to) => {
                    stack.push((id, next + 1));
                    if !std::mem::replace(&mut state[to as usize], true) {
                        stack.push((to, 0));
                    }
                }
                None if self.nodes[id as usize].branches.is_empty() => {}
                None => {
                    self.weigh(id);
                    state.resize(self.nodes.len(), true);
                }
            }
        }
    }

    /// Opens positions until `stop` says so, or until one move is proven best, or nothing is left to open.
    pub fn run(&mut self, stop: &dyn Fn(&Self) -> bool) {
        let mut again = self.opened + 500;
        while !stop(self) && !self.decided() && !self.nodes[0].spent {
            if self.opened >= again {
                self.sweep();
                again = self.opened + (self.opened / 4).max(500);
            }
            let mut path: Vec<u32> = vec![0];
            // (at the root each move in turn, the one whose value is the least known: they are what is compared)
            loop {
                let here = *path.last().expect("the root");
                if self.nodes[here as usize].kind == Kind::Open {
                    break;
                }
                let wide = path
                    .get(1)
                    .is_some_and(|to| self.nodes[*to as usize].tried % 4 == 3);
                let next = if here == 0 {
                    self.widest()
                } else {
                    self.follow(here, &path, wide)
                };
                match next {
                    Some(next) => path.push(next),
                    None => break,
                }
            }
            if self.nodes[path[path.len() - 1] as usize].kind != Kind::Open {
                let Some(left) = self.left() else { break };
                path = left;
            }
            self.open(path[path.len() - 1]);
            for id in path.iter().rev() {
                self.nodes[*id as usize].tried += 1;
                self.weigh(*id);
            }
        }
        self.sweep();
    }
    /// The shortest way to a position still to open, none when nothing is left: the best branches may all lead back to where
    /// they come from while others wait.
    fn left(&self) -> Option<Vec<u32>> {
        let mut from = vec![u32::MAX; self.nodes.len()];
        let mut next = std::collections::VecDeque::from([0u32]);
        from[0] = 0;
        while let Some(id) = next.pop_front() {
            let node = &self.nodes[id as usize];
            if node.kind == Kind::Open {
                let mut path = vec![id];
                while path[path.len() - 1] != 0 {
                    path.push(from[path[path.len() - 1] as usize]);
                }
                path.reverse();
                return Some(path);
            }
            let now = node.plays.as_ref().and_then(|p| p.now);
            for to in node.branches.iter().map(|b| b.1).chain(now) {
                if from[to as usize] == u32::MAX && !self.shut(to) {
                    from[to as usize] = id;
                    next.push_back(to);
                }
            }
        }
        None
    }

    fn widest(&self) -> Option<u32> {
        let gap = |to: &u32| {
            let kid = &self.nodes[*to as usize];
            kid.high - kid.low
        };
        let mut open: Vec<u32> = self.nodes[0].branches.iter().map(|b| b.1).collect();
        // (a move whose ceiling is under the floor of another is out)
        let floor = open
            .iter()
            .map(|to| self.nodes[*to as usize].sure.0)
            .fold(-1.0, f64::max);
        open.retain(|to| {
            let kid = &self.nodes[*to as usize];
            !self.shut(*to) && kid.sure.1 >= floor
        });
        // (as wide: the one opened the least, by turns)
        open.sort_by(|a, b| gap(b).total_cmp(&gap(a)));
        let first = open.first()?;
        let tied: Vec<u32> = open
            .iter()
            .copied()
            .filter(|to| gap(first) - gap(to) < 1e-9)
            .collect();
        let tried = |to: &u32| self.nodes[*to as usize].tried;
        tied.into_iter().min_by_key(tried)
    }
    /// The moves of the root, best estimate first, with what the other side then threatens. For order and explanation: no proof.
    pub fn threats(&self) -> Vec<(Sym, Option<Threat>)> {
        let root = &self.nodes[0];
        let mut out: Vec<(Sym, Option<Threat>)> = root
            .branches
            .iter()
            .map(|b| {
                let node = &self.nodes[b.1 as usize];
                let at = node.at.as_ref().map(|m| self.done(m, node.mark));
                (b.2, at.map(|m| self.reader.threat(&self.quiet(&m))))
            })
            .collect();
        let value = |t: &Option<Threat>| t.as_ref().and_then(|t| t.value).unwrap_or(0.5);
        out.sort_by(|a, b| value(&b.1).total_cmp(&value(&a.1)));
        out
    }
    /// The position once what is announced has resolved.
    fn done(&self, m: &Marking, mark: Mark) -> Marking {
        let (mut at, mut mark) = (m.clone(), mark);
        while let Some(id) = mark.top() {
            (at, mark) = self.resolves(&at, &self.net.transitions.need(id), mark);
        }
        at
    }
    /// The position once what waits has resolved by itself, nobody answering.
    fn quiet(&self, m: &Marking) -> Marking {
        let mut at = m.clone();
        for _ in 0..20 {
            let waiting = self.net.waiting(&at);
            let step = waiting.first().and_then(|first| {
                let ways = self.net.resolving(*first);
                ways.into_iter().find(|t| self.net.enabled(&at, t))
            });
            match step {
                Some(t) => at = self.fires(&at, &t),
                None => break,
            }
        }
        at
    }
    /// Opens the root, to have its moves.
    pub fn begin(&mut self) {
        if self.nodes[0].kind == Kind::Open {
            self.open(0);
            self.weigh(0);
        }
    }
    /// Reads the moves in this order.
    pub fn sorts(&mut self, order: &[Sym]) {
        let rank = |name: &Sym| order.iter().position(|o| o == name).unwrap_or(usize::MAX);
        self.nodes[0].branches.sort_by_key(|b| rank(&b.2));
    }
    pub fn positions(&self) -> usize {
        self.nodes.len()
    }
    /// Whether a move is proven best: its floor is at least the ceiling of every other, no estimate counted.
    fn decided(&self) -> bool {
        let root = &self.nodes[0];
        let sure = |b: &Branch| self.nodes[b.1 as usize].sure;
        let best = |b: &Branch| {
            let others = root.branches.iter().filter(|c| c.1 != b.1);
            others.into_iter().all(|c| sure(c).1 <= sure(b).0)
        };
        // (a first pass is there for its bounds, not for its best move)
        self.mutes.is_none() && root.kind != Kind::Open && root.branches.iter().any(best)
    }

    /// By move of the root: the plays they may hold that hurt the line read after it, each at the moment it hurts the most.
    /// What it breaks: what I have less of than if they had let it be.
    pub fn harms(&self) -> Ir {
        let root = &self.nodes[0];
        let moves = root.branches.iter().map(|(_, to, name)| {
            let mut found: Vec<Hurt> = vec![];
            let (mut at, mut here, mut way) = (self.origin.clone(), 0u32, (*to, *name));
            for _ in 0..40 {
                let mark = self.nodes[here as usize].mark;
                let Ok((_, made)) = self.next(&at, mark) else { break };
                let round = self.nodes[way.0 as usize].round;
                let same = |m: &(f64, Marking, Sym, Mark)| {
                    m.2 == way.1 && self.known.get(&key(&m.1, round, m.3)) == Some(&way.0)
                };
                let Some(after) = made.into_iter().find(same) else { break };
                (at, here) = (after.1, way.0);
                let node = &self.nodes[here as usize];
                let value = |b: &Branch| self.nodes[b.1 as usize].seen;
                let read = |b: &&Branch| value(b).is_some();
                let on = match node.kind {
                    Kind::Mine => node.branches.iter().filter(read).max_by(|a, b| {
                        value(a).partial_cmp(&value(b)).expect("a number")
                    }),
                    Kind::Theirs => node.branches.iter().filter(read).min_by(|a, b| {
                        value(a).partial_cmp(&value(b)).expect("a number")
                    }),
                    Kind::Chance => node.branches.iter().max_by(|a, b| a.0.total_cmp(&b.0)),
                    Kind::Ranked => {
                        let needs = node.plays.as_ref().map_or(&[][..], |p| &p.needs);
                        let all = || node.branches.iter().zip(needs);
                        let rest = all()
                            .filter(|(b, need)| need.is_none() && value(b).is_some())
                            .min_by(|a, b| {
                                value(a.0).partial_cmp(&value(b.0)).expect("a number")
                            });
                        let Some((rest, _)) = rest else { break };
                        self.hurts(&at, here, rest, &mut found);
                        Some(rest)
                    }
                    _ => None,
                };
                let Some(next) = on else { break };
                way = (next.1, next.2);
            }
            found.sort_by(|a, b| (b.1 * b.2).total_cmp(&(a.1 * a.2)).then(a.0.cmp(&b.0)));
            let share = |x: f64| Ir::from((1e4 * x).round() / 1e4);
            let told = found.into_iter().take(8).map(|(play, p, loss, breaks)| {
                let breaks: Vec<Ir> = breaks.iter().map(|b| Ir::from(*b)).collect();
                ir!({"play": play, "chance": share(p), "loss": share(loss), "breaks": Ir::list(breaks)})
            });
            ir!({"move": *name, "plays": Ir::list(told.collect::<Vec<Ir>>())})
        });
        Ir::list(moves.collect::<Vec<Ir>>())
    }
    /// The plays of this node worse for me than `rest`, with their chance, what I lose (chance to win), and what they break.
    fn hurts(&self, at: &Marking, id: u32, rest: &Branch, found: &mut Vec<Hurt>) {
        let node = &self.nodes[id as usize];
        let Ok((_, mut made)) = self.next(at, node.mark) else {
            return;
        };
        // (as when it was opened: what changes nothing is no play)
        made.retain(|m| self.known.get(&key(&m.1, node.round, m.3)) != Some(&id));
        let seen = |to: u32| self.nodes[to as usize].seen;
        let Some(base) = seen(rest.1) else { return };
        let needs = node.plays.as_ref().map_or(&[][..], |p| &p.needs);
        let left = made.iter().zip(&node.branches).find(|(_, b)| b.1 == rest.1);
        let Some(left) = left.map(|(m, _)| self.quiet(&self.done(&m.1, m.3))) else {
            return;
        };
        for ((m, b), need) in made.iter().zip(&node.branches).zip(needs) {
            let Some(loss) = seen(b.1).map(|v| (base - v) / 2.0) else {
                continue;
            };
            if need.is_none() || b.0 <= 0.0 || loss <= 1e-6 {
                continue;
            }
            let worse = |f: &Hurt| f.0 == b.2 && f.1 * f.2 >= b.0 * loss;
            if found.iter().any(worse) {
                continue;
            }
            found.retain(|f| f.0 != b.2);
            found.push((
                b.2,
                b.0,
                loss,
                self.broken(&left, &self.quiet(&self.done(&m.1, m.3))),
            ));
        }
    }
    fn broken(&self, left: &Marking, after: &Marking) -> Vec<Sym> {
        let (q, o) = (self.players[0], self.players[1]);
        let mine =
            ["bf", "gy", "hand", "life", "untapped", "mana"].map(|zone| format!("{zone}:{q}"));
        let less = left
            .iter()
            .filter(|(p, n)| mine.iter().any(|z| p.starts_with(z.as_str())) && after.at(*p) < *n);
        let mut out: Vec<Sym> = less.map(|(p, _)| p).collect();
        // (their life I took and would not)
        let life = sym!("life:{o}");
        if after.at(life) > left.at(life) {
            out.push(life);
        }
        out.sort_unstable();
        out.truncate(6);
        out
    }

    pub fn told(&self) -> Ir {
        // (my chance to win: a game nobody won counts for one half)
        let share = |x: f64| Ir::from((5_000.0 * (x + 1.0)).round() / 10_000.0);
        let sure = |n: &Node| Ir::list(vec![share(n.sure.0), share(n.sure.1)]);
        let seen = |n: &Node| n.seen.map_or(Ir::Null, share);
        let root = &self.nodes[0];
        let moves = root.branches.iter().map(|(p, to, name)| {
            let kid = &self.nodes[*to as usize];
            ir!({"move": *name, "chance": *p, "low": share(kid.low), "high": share(kid.high), "seen": seen(kid), "sure": sure(kid)})
        });
        let won = |round: u8| {
            let end = |n: &&Node| n.kind == Kind::End && n.round == round && n.seen == Some(1.0);
            Ir::from(self.nodes.iter().filter(end).count() as i64)
        };
        let kinds = |k: Kind| self.nodes.iter().filter(|n| n.kind == k).count() as i64;
        let stuck = self.stuck.iter().map(|(p, n)| (*p, Ir::from(*n)));
        ir!({
            "low": share(root.low), "high": share(root.high), "seen": seen(root), "sure": sure(root), "decided": self.decided(),
            "moves": Ir::list(moves.collect::<Vec<Ir>>()),
            // (the ways to win found, by the renewals the other side had before)
            "won": Ir::list((0..self.rounds).map(won).collect::<Vec<Ir>>()),
            "hand": "shown", "opened": self.opened as i64, "positions": self.nodes.len() as i64, "merged": self.merged as i64,
            "valued": self.valued as i64, "closed": self.closed as i64, "narrowed": self.narrowed as i64, "unread": self.unread / self.valued.max(1) as f64, "waiting": kinds(Kind::Open), "loops": self.loops.len() as i64, "mine": kinds(Kind::Mine),
            "theirs": kinds(Kind::Theirs), "ranked": kinds(Kind::Ranked), "chances": kinds(Kind::Chance), "stuck": Ir::map(stuck.collect::<Vec<_>>())
        })
    }
}

/// The whole reading of one decision within `seconds`: what is lost or won without answers, what the other side threatens after
/// each move, then the full search, the moves that meet the threat first. As JSON for the record.
pub fn decide(
    net: &Rc<Live>,
    reader: &Reader,
    at: &Marking,
    rounds: u8,
    seconds: f64,
    positions: usize,
) -> Ir {
    let began = std::time::Instant::now();
    let asked = reader.asked(at);
    let past = |share: f64| began.elapsed().as_secs_f64() >= share * seconds;
    let mut proven = Proven::default();
    let mut passes = vec![];
    for (mute, until) in [(1, 0.25), (0, 0.35)] {
        let empty = Proven::default();
        let mut pass = Search::new(net.clone(), reader, &asked, rounds, Some(mute), empty);
        pass.run(&|s| past(until) || s.positions() >= positions / 4);
        proven.takes(&pass);
        let told = pass.told();
        passes.push(
            ir!({"mute": if mute == 1 { "other" } else { "me" }, "opened": pass.opened as i64,
            "waiting": told.get("waiting").clone(), "moves": told.get("moves").clone(),
            "seconds": began.elapsed().as_secs_f64()}),
        );
    }
    let known = proven.len() as i64;
    let mut search = Search::new(net.clone(), reader, &asked, rounds, None, proven);
    search.begin();
    let threats = search.threats();
    let order: Vec<Sym> = threats.iter().map(|t| t.0).collect();
    search.sorts(&order);
    search.run(&|s| past(1.0) || s.positions() >= positions);
    let share = |x: f64| Ir::from((1e4 * x).round() / 1e4);
    let threats = threats.iter().map(|(name, threat)| {
        let Some(t) = threat else {
            return ir!({"move": *name});
        };
        ir!({"move": *name, "next": share(t.next), "board": share(t.board), "soon": share(t.soon),
            "value": t.value.map_or(Ir::Null, share), "plan": t.plan.as_str(), "left": t.left})
    });
    search
        .told()
        .with("passes", Ir::list(passes))
        .with("plays", search.harms())
        .with("proven", known)
        .with("threats", Ir::list(threats.collect::<Vec<Ir>>()))
        .with("seconds", began.elapsed().as_secs_f64())
}

/// The bounds and the estimate of a node, from its branches. My nodes before the hidden hand is dealt take one move for all
/// the hands it may be: the chances are weighed below that choice, never above it.
fn weighed(nodes: &[Node], id: u32, of: &dyn Fn(&Node) -> (f64, f64)) -> Option<(f64, f64)> {
    let node = &nodes[id as usize];
    let kids = || {
        node.branches
            .iter()
            .map(|(p, to, _)| (*p, of(&nodes[*to as usize])))
    };
    Some(match node.kind {
        Kind::Mine => {
            let (low, high) = kids().fold((-1.0, -1.0), |(a, b): (f64, f64), (_, (l, h))| {
                (a.max(l), b.max(h))
            });
            let blind = kids().next().map_or(-1.0, |(_, (low, _))| low);
            (if node.mark.dealt[1] { blind } else { low }, high)
        }
        Kind::Theirs => kids().fold((1.0, 1.0), |(a, b): (f64, f64), (_, (l, h))| {
            (a.min(l), b.min(h))
        }),
        // (proven only: at the worst they hold everything, at the best nothing)
        Kind::Ranked => {
            let needs = node.plays.as_ref().map_or(&[][..], |p| &p.needs);
            let low = kids().fold(1.0, |a: f64, (_, (l, _))| a.min(l));
            let sure = kids().zip(needs).filter(|(_, need)| need.is_none());
            (low, sure.fold(1.0, |a: f64, ((_, (_, h)), _)| a.min(h)))
        }
        Kind::Chance => kids().fold((0.0, 0.0), |(a, b), (p, (l, h))| (a + p * l, b + p * h)),
        _ => return None,
    })
}

/// The estimate of a node from those of its branches that have one.
fn estimated(nodes: &[Node], id: u32) -> Option<f64> {
    let node = &nodes[id as usize];
    let seen = |b: &Branch| nodes[b.1 as usize].seen.map(|v| (b.0, v));
    let mut kids = node.branches.iter().filter_map(seen);
    match node.kind {
        Kind::Mine if node.mark.dealt[1] => node.branches.first().and_then(seen).map(|(_, v)| v),
        Kind::Mine => kids.map(|(_, v)| v).reduce(f64::max),
        Kind::Theirs => kids.map(|(_, v)| v).reduce(f64::min),
        Kind::Chance => {
            let first = kids.next()?;
            let (all, sum) = kids.fold((first.0, first.0 * first.1), |(all, sum), (p, v)| {
                (all + p, sum + p * v)
            });
            (all > 0.0).then(|| sum / all)
        }
        _ => None,
    }
}

fn attacks_step(step: &str) -> bool {
    step == "declareAttackers"
}

/// The orders of these cards, each once.
fn orders_of(cards: &[Sym]) -> Vec<Vec<Sym>> {
    if cards.is_empty() {
        return vec![vec![]];
    }
    let mut out: Vec<Vec<Sym>> = vec![];
    for (i, card) in cards.iter().enumerate() {
        if cards[..i].contains(card) {
            continue;
        }
        let mut rest = cards.to_vec();
        rest.remove(i);
        for mut way in orders_of(&rest) {
            way.insert(0, *card);
            out.push(way);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepdeck_net::PetriNet;

    fn holding(places: &[(&str, f64)]) -> Marking {
        let mut m = Marking::new();
        places.iter().for_each(|(p, n)| m.set(Sym::new(p), *n));
        m
    }

    #[test]
    fn only_a_position_with_nothing_due_can_be_valued() {
        let net = Live::new(Arc::new(PetriNet::new(&["me", "opponent"])));
        let rest = holding(&[("hand:me", 2.0), ("gy:me", 1.0), ("gy:me:Swamp", 1.0)]);
        assert!(Finished::of(&net, &rest).is_ok());
        for waits in [
            "drawReq:me",
            "lookReq:me:surveil:first",
            "putBackReq:me:top",
            "trig:opponent:Mockingbird:0",
            "held:me:cast:me:Ponder",
            "stack:me",
            "owed:legend:me",
            "atk:me:Mockingbird",
        ] {
            let mut m = rest.clone();
            m.set(Sym::new(waits), 1.0);
            assert_eq!(Finished::of(&net, &m).err(), Some(Sym::new(waits)));
        }
        // a milled card nobody has named yet
        let mut m = rest.clone();
        m.set(Sym::new("gy:me"), 2.0);
        assert!(Finished::of(&net, &m).is_err());
    }

    #[test]
    fn an_automatic_move_left_is_not_a_finished_position() {
        let mut net = PetriNet::new(&["me", "opponent"]);
        let (from, to) = (Sym::new("bf:me:Bear"), Sym::new("gone"));
        net.place(from, "card", None);
        net.place(to, "resource", None);
        let one = deepdeck_net::expr::lin(1.0, Vec::<(f64, Sym, bool)>::new(), 0.0);
        net.add(Transition {
            inputs: vec![(from, one)],
            outputs: vec![(to, one)],
            urgent: true,
            ..Transition::new("dies", "die", None, None, "")
        });
        let net = Live::new(Arc::new(net));
        assert!(Finished::of(&net, &holding(&[("bf:me:Bear", 1.0)])).is_err());
        assert!(Finished::of(&net, &holding(&[("gone", 1.0)])).is_ok());
    }

    fn node(kind: Kind, value: f64, dealt: bool, branches: &[(f64, u32)]) -> Node {
        let end = kind == Kind::End;
        Node {
            kind,
            low: if end { value } else { -1.0 },
            high: if end { value } else { 1.0 },
            sure: (-1.0, 1.0),
            seen: end.then_some(value),
            branches: branches
                .iter()
                .map(|(p, to)| (*p, *to, sym!("{to}")))
                .collect(),
            at: None,
            round: 0,
            spent: end,
            tried: 0,
            plays: None,
            mark: Mark {
                dealt: [true, dealt],
                ..Mark::default()
            },
        }
    }

    #[test]
    fn one_play_is_chosen_for_all_the_hands_it_may_meet() {
        // two answers, each held half the time; each of my two plays beats one of them and loses to the other
        let end = |value| node(Kind::End, value, true, &[]);
        let hand = |a, b| node(Kind::Chance, 0.0, false, &[(0.5, a), (0.5, b)]);
        let mut nodes = vec![
            node(Kind::Mine, 0.0, false, &[(1.0, 1), (1.0, 2)]),
            hand(3, 4),
            hand(4, 3),
        ];
        nodes.extend([end(1.0), end(-1.0)]);
        for id in [1, 2, 0] {
            let (low, high) =
                weighed(&nodes, id, &|n| (n.low, n.high)).expect("a choice or a chance");
            let seen = estimated(&nodes, id);
            let it = &mut nodes[id as usize];
            (it.low, it.high, it.seen) = (low, high, seen);
        }
        // (won less lost: 0 is one half, and not the 1 of who would know which answer it is)
        assert_eq!(
            (nodes[0].low, nodes[0].high, nodes[0].seen),
            (0.0, 0.0, Some(0.0))
        );
        // chosen after the deal, it is not claimed as mine: the floor is what I do blindly, only the ceiling sees the hand
        let mine = node(Kind::Mine, 0.0, true, &[(1.0, 1), (1.0, 0)]);
        let known = vec![end(1.0), end(-1.0), mine];
        assert_eq!(weighed(&known, 2, &|n| (n.low, n.high)), Some((-1.0, 1.0)));
        assert_eq!(estimated(&known, 2), Some(-1.0));
    }

    #[test]
    fn the_orders_of_three_cards_are_six_and_equal_ones_are_one() {
        let of = |names: &[&str]| {
            orders_of(&names.iter().map(|n| Sym::new(n)).collect::<Vec<_>>()).len()
        };
        assert_eq!(
            (
                of(&["a", "b", "c"]),
                of(&["a", "a", "b"]),
                of(&["a", "a", "a"])
            ),
            (6, 3, 1)
        );
    }

    #[test]
    fn a_hidden_hand_is_dealt_with_the_whole_probability() {
        // 7 cards, 3 of them of one class, 2 hidden: none 6/21, one 12/21, two 3/21
        let p = |k: i64| ways(3, k) * ways(4, 2 - k) / ways(7, 2);
        assert!((p(0) - 6.0 / 21.0).abs() < 1e-12 && (p(1) - 12.0 / 21.0).abs() < 1e-12);
        assert!(((0..3).map(p).sum::<f64>() - 1.0).abs() < 1e-12);
    }
}
