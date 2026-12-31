//! Port of `net_tree.py`: the turn searched as a whole, its moves played out over the next turns, what the opponent is
//! taken to play, and the choices asked as a card resolves. The struct is in `value.rs`.

use crate::agent::adversary::{card_name, mana_made};
use crate::agent::ahead::{Ahead, Tables};
use crate::agent::decision::{
    Action, Card, Decision, action_id, attempt, mapping, played, text, whole,
};
use crate::agent::loop_shortcut::{
    LOOP_SHORTCUT_ITERATIONS, PROPOSE_LOOP_SHORTCUT, asked_each_time, loop_shortcut_response,
    repeats_allowed,
};
use crate::agent::mulligan::{
    HAND, Hands, HandsAtHand, OpeningHands, PLAYOUTS, SMALLEST, cards_it_finds, clearly_worse,
    combinations, prepare_at_hand,
};
use crate::agent::naming::{
    self, LOOKED, NONE, Reach, STATED, among, applied, entering, left_to_cast, listed_of_type,
    meets, nameable, stated_as, target_of, what_it_does, with_name,
};
use crate::agent::pending_stack::until_resolved;
use crate::agent::planner::{
    PASSES, Planner, acting_card, kind_name, meet, names, net_id, or_all, permanent_state,
    played_from, source_state, stacked_spells, tally,
};
use crate::agent::playouts::{PRIOR, exact, fitted, scores};
use crate::agent::stack::{
    Act, LEAST_GAIN, Pending, between, ends, nothing_new, on_targets, play_out, read_stack, seen,
    seen_on, target_unread, target_unweighed, ways, weigh,
};
use crate::agent::value::{
    AT_HAND, Back, Found, NoNet, Seat, Timed, TreeAgent, acts, me, others, percent, said,
    scenarios, signed,
};
use crate::deck::card_sets::admits;
use crate::deck::win::{COMMANDER_LIFE, LIFE};
use crate::later;
use crate::search::combat_search::CombatSearch;
use crate::search::comparator::{ON_BATTLEFIELD, compare, view};
use crate::search::debts::on_scale;
use crate::search::premove::{Plan, Point, once_less};
use crate::search::relevant::postponed;
use crate::search::repeats::{Effort, Growing, move_at, repeated_or_growing};
use crate::search::scenarios::{Choice, Line, PLAYS};
use crate::search::step::Step;
use crate::search::turn_tree::{Bras, Objet, Ordre, Ouvre, Partie, Tirage, TurnTree};
use crate::search::win_now::{Etat, PAR_VISITE};
use crate::search::win_share::{EPS, OPEN, WinShare};
use deepdeck_net::build::commanders::is_commander;
use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::cards::readers::{dig, mana_value};
use deepdeck_net::holdings::Holdings;
use deepdeck_net::marking::MarkingKey;
use deepdeck_net::net::{NAMING, Uncounterable};
use deepdeck_net::pynum::{first_max, first_min, pymax, round_int, round_to};
use deepdeck_net::pyrandom::Random;
use deepdeck_net::stop::{Stop, catching, raise};
use deepdeck_net::zones::STEPS;
use deepdeck_net::{Ir, Live, Map, Marking, PetriNet, Set, Sym, Transition, ir, sym};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::rc::Rc;
use std::sync::Arc;

mod carried;
mod commander_zone;
mod copy_targets;
mod costs;
mod digs;
mod discards;
mod draws;
mod entries;
mod given;
mod looks;
mod offers;
mod optional;
mod order;
mod picks;
mod replaced;
pub(crate) mod sets;
mod shares;
mod stack_wins;
mod taken;
mod targets;
mod tolls;
mod unless;
mod ways;
pub use carried::{Carried, Told, checks};
pub use digs::Script;
pub use optional::Performed;

pub const V5: &str = "turn-tree-v5";
/// The part of a decision's time a search for moves that repeat may take at most: it ends by itself, once it has gone on from so
/// many positions (`Effort`), and before that when nothing comes back.
const REPEAT_SHARE: f64 = 0.25;
pub const CANDIDATES: usize = 8;
pub const TURNS: usize = 4;
/// The playouts per move aimed at before the most promising ones have the rest.
pub const LEAST: i64 = 3;
/// With `TreeAgent::stake`: the whole playouts each move has before what more of them would bring is asked. Fewer say too little
/// of how much they vary.
pub const STAKE_PLAYOUTS: i64 = 5;
/// The part of the time left that searches my turn as a whole; the playouts have the rest.
pub const TURN_SHARE: f64 = 1.0 / 3.0;
/// The games what a move is worth otherwise counts for, beside the turns played to their end from it.
pub const ALL_IN_PRIOR: f64 = 8.0;
/// The part of the time left that plays this turn to its end, for the odds of winning in it.
pub const ALL_IN_SHARE: f64 = 1.0 / 3.0;
/// The part of the time left that first looks for a line that wins this turn (`win_now`). The playouts go on with it, and end
/// before their time only once none is left to read.
pub const WIN_SHARE: f64 = 0.1;
/// What a land played adds to a score when the moves are ranked: enough to break a tie, no more.
pub const LAND_DROP: f64 = 0.005;
/// What a sure win loses when it waits for a later move of the same turn: less than a turn (`win_share::LATER`).
pub const WAITED: f64 = 1e-4;
pub const FIRST_SHARE: f64 = 0.3;
pub const FIRST_SECONDS: f64 = 3.0;
pub const ELSEWHERE_MS: f64 = 1000.0;
pub const DEALS: usize = 400;
/// The chance given to a card seen that a deck's list does not have.
pub const UNSEEN: f64 = 1e-3;
pub const PREPARE_SECONDS: f64 = 100.0;
/// Before the first game, for what a mulligan of my deck is worth.
pub const MULLIGAN_SECONDS: f64 = 15.0;
/// The format whose first mulligan costs no card.
const FREE_MULLIGAN: &str = "commander";
/// The last nets kept, fewer when they are large; the last one and the one in use always are.
pub const KEPT_NETS: usize = 3;
pub const KEPT_TRANSITIONS: usize = 15_000;
/// The transitions of the net of an opening hand and what it reaches, made in the seconds of a mulligan.
pub const HAND_LARGE: usize = 6_000;
pub const GUESSES: usize = 2;
/// A deck is guessed from this probability on (the decks that share its list counted with it).
pub const SURE: f64 = 0.25;
/// The part of the time left that finds the best name of a card about to be played.
pub const NAMING_SHARE: f64 = 1.0 / 3.0;
const OPEN_STEPS: [&str; 6] = [
    "upkeep",
    "draw",
    "precombatMain",
    "postcombatMain",
    "end",
    "endStep",
];
/// On how many deals of the cards not seen passing and acting are compared before their playouts.
pub const STACK_DEALS: usize = 6;
/// `petri_marking.ONCE_PER_TURN_FLAGS`
const ONCE_PER_TURN_FLAGS: [&str; 2] = ["activationRestriction", "loyaltyAbility"];

type Move = Arc<Transition>;
/// The playouts of a move, by number: its deal and how it was played.
pub type Games = Map<usize, (Rc<Tirage>, Rc<Partie>)>;
/// A move played on a deal.
type Play<'a> = &'a dyn Fn(Sym, &Rc<Tirage>) -> Rc<Partie>;
/// The next move to play out beside the others: its first score and its name. None when there is no other.
type More<'a> = &'a mut dyn FnMut() -> Option<(Sym, f64, Sym)>;

/// The playouts of the last decision, for the next one if the game went as they had it.
pub struct Tried {
    pub net: Rc<Live>,
    pub root: Marking,
    /// By move: its line, and its playouts.
    pub moves: Map<Sym, (Vec<Step>, Games)>,
}

pub fn front(name: &str) -> &str {
    name.split(" // ").next().unwrap_or(name)
}

pub fn names_of(cards: &[Ir]) -> Map<Sym, i64> {
    let mut out: Map<Sym, i64> = Map::default();
    for card in cards.iter().filter(|c| c.is_map()) {
        *out.entry(Sym::from(card.get("name").py_str())).or_insert(0) += 1;
    }
    out
}

/// Whether two counts are equal, whatever their order.
pub fn same_counts(a: &Map<Sym, i64>, b: &Map<Sym, i64>) -> bool {
    a.len() == b.len() && a.iter().all(|(name, n)| b.get(name) == Some(n))
}

fn definition(card: &Ir) -> &Ir {
    let found = card.get("definition");
    if found.is_map() { found } else { card }
}

/// One list: how many copies of each card (main deck), and the cards with their rules once they are read.
#[derive(Debug)]
pub struct DeckList {
    pub id: Sym,
    pub copies: Map<Sym, i64>,
    cards: RefCell<Option<Rc<Vec<Ir>>>>,
    /// Only the cards seen in the earlier games of a match, not a whole list.
    pub partial: bool,
}

impl DeckList {
    /// `deck_list`. `counted`: each entry has its `quantity`; off, there is an entry per copy. `whole`: the entries have their
    /// rules; off, the caller reads them (`Ahead::rules`).
    pub fn of(id: Sym, cards: &[Ir], counted: bool, whole_: bool) -> Self {
        let main = cards.iter().filter(|c| {
            let section = c.find("section").map_or_else(|| Sym::new("main"), text);
            !c.get("isSideboard").truthy()
                && (section == *"main" || section == *"commander")
                && !c.get("isToken").truthy()
                && c.get("name").truthy()
        });
        let (mut copies, mut single): (Map<Sym, i64>, Map<Sym, Ir>) = Default::default();
        for card in main {
            let name = Sym::from(card.get("name").py_str());
            let n = if counted {
                whole(card.get("quantity")).filter(|n| *n != 0).unwrap_or(1)
            } else {
                1
            };
            *copies.entry(name).or_insert(0) += n;
            single.insert(name, card.clone());
        }
        let cards = whole_.then(|| Rc::new(single.into_values().collect()));
        Self {
            id,
            copies,
            cards: RefCell::new(cards),
            partial: false,
        }
    }

    /// The cards, once each, with their rules; None until they are read.
    pub fn listed(&self) -> Option<Rc<Vec<Ir>>> {
        self.cards.borrow().clone()
    }

    /// Whether the cards are here; asks for them, beside the decisions unless `wait`.
    pub fn ready(&self, ahead: &dyn Ahead, wait: bool) -> bool {
        if self.cards.borrow().is_none() {
            *self.cards.borrow_mut() = ahead.rules(self.id, wait).map(Rc::new);
        }
        self.cards.borrow().is_some()
    }
}

/// The opponent's cards an observation shows, those on the stack among them.
pub fn definitions_seen(raw: &Ir, player_id: Sym) -> Vec<Ir> {
    let zones = raw.get("players").items().iter().flat_map(|p| {
        ["battlefield", "graveyard", "exile", "hand", "commandZone"]
            .into_iter()
            .flat_map(|z| p.get(z).items())
    });
    let stack = raw
        .get("stack")
        .items()
        .iter()
        .filter(|o| o.get("card").is_map() && !o.get("abilityKind").truthy())
        .map(|o| o.get("card"));
    zones
        .chain(stack)
        .filter(|card| {
            let definition = definition(card);
            let name = text(definition.get("name"));
            card.get("owner").py_str() != player_id.as_str()
                && !name.is_empty()
                && name != *"Hidden card"
                && !definition.get("isToken").truthy()
                && !card.get("isToken").truthy()
        })
        .map(|card| definition(card).clone())
        .collect()
}

fn front_of(card: &Ir) -> Sym {
    Sym::new(front(&card.get("name").py_str()))
}

/// How many of each the opponent's cards an observation shows are (front names).
pub fn cards_seen(raw: &Ir, player_id: Sym) -> Map<Sym, i64> {
    let mut out: Map<Sym, i64> = Map::default();
    definitions_seen(raw, player_id)
        .iter()
        .for_each(|c| *out.entry(front_of(c)).or_insert(0) += 1);
    out
}

/// `math.comb`, as the float Python makes of it.
fn comb(n: i64, k: i64) -> f64 {
    if k < 0 || k > n {
        return 0.0;
    }
    let (n, k) = (n as u128, k.min(n - k) as u128);
    let mut out: u128 = 1;
    for i in 0..k {
        match out.checked_mul(n - i) {
            Some(more) => out = more / (i + 1),
            None => return (i..k).fold(out as f64, |out, j| out * (n - j) as f64 / (j + 1) as f64),
        }
    }
    out as f64
}

/// P(deck | the cards seen), every deck as likely before: the ways each list has to show those cards.
pub fn likely(seen: &Map<Sym, i64>, decks: &[Rc<DeckList>]) -> Vec<(f64, Rc<DeckList>)> {
    let drawn: i64 = seen.values().sum();
    let mut weights: Vec<(f64, Rc<DeckList>)> = vec![];
    for deck in decks {
        let mut fronts: Map<Sym, i64> = Map::default();
        deck.copies
            .iter()
            .for_each(|(name, n)| *fronts.entry(Sym::new(front(name))).or_insert(0) += n);
        let size: i64 = fronts.values().sum();
        let mut p = 1.0;
        for (name, n) in seen {
            let held = fronts.get(name).copied().unwrap_or(0);
            p *= if held >= *n { comb(held, *n) } else { UNSEEN };
        }
        weights.push((
            if size != 0 {
                p / comb(size, drawn.min(size))
            } else {
                0.0
            },
            deck.clone(),
        ));
    }
    let total: f64 = weights.iter().fold(0.0, |sum, (w, _)| sum + w);
    if total == 0.0 {
        return vec![];
    }
    let mut out: Vec<(f64, Rc<DeckList>)> = weights
        .into_iter()
        .filter(|(w, _)| *w > 0.0)
        .map(|(w, d)| (w / total, d))
        .collect();
    out.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .expect("a chance")
            .then_with(|| a.1.id.cmp(&b.1.id))
    });
    out
}

/// What sets a permanent apart from another copy of its card.
pub fn state_of(card: &Ir, raw: &Ir) -> String {
    let mut parts = vec![
        if card.get("tapped").truthy() {
            "tapped"
        } else {
            "untapped"
        }
        .to_owned(),
    ];
    if card.get("summoningSick").truthy() {
        parts.push("summoning sick".into());
    }
    let mut counters: Vec<&(Sym, Ir)> = card.get("counters").entries().iter().collect();
    counters.sort_by_key(|(name, _)| *name);
    parts.extend(
        counters
            .into_iter()
            .filter(|(_, n)| n.truthy())
            .map(|(name, n)| format!("{} {name}", n.py_str())),
    );
    if card.get("damageMarked").truthy() {
        parts.push(format!("{} damage", card.get("damageMarked").py_str()));
    }
    for c in raw
        .get("players")
        .items()
        .iter()
        .flat_map(|p| p.get("battlefield").items())
    {
        if c.get("attachedTo").truthy() && c.get("attachedTo") == card.get("instanceId") {
            parts.push(format!(
                "with {}",
                front(&c.get("name").or(definition(c).get("name")).py_str())
            ));
        }
    }
    let turn = raw.get("turnNumber").py_str();
    if ONCE_PER_TURN_FLAGS.iter().any(|kind| {
        card.get("flags")
            .items()
            .iter()
            .any(|f| *f == *format!("{kind}:turn:{turn}").as_str())
    }) {
        parts.push("used this turn".into());
    }
    parts.join(", ")
}

/// A turn of mine played to its end.
#[derive(Clone)]
pub struct Played {
    /// The hidden cards of its deal.
    pub dealt: Marking,
    /// Each of its moves: the position it was made at, its transition, and the steps before it.
    pub path: Vec<(MarkingKey, Sym, usize)>,
    /// Where it ended, and where nothing more came (the last spells still in hand), if it did.
    pub ends: Vec<Marking>,
    pub won: bool,
    /// The way to play it followed.
    pub way: Rc<Bras>,
    /// All it did, when nothing in it was drawn: the same for any library.
    pub steps: Option<Vec<Step>>,
}

/// By way to play them, the score of each game and whether it was won.
#[derive(Clone, Default)]
pub struct Ways(Vec<(Rc<Bras>, Vec<(f64, bool)>)>);

impl Ways {
    fn add(&mut self, way: &Rc<Bras>, game: (f64, bool)) {
        match self.0.iter_mut().find(|(held, _)| Rc::ptr_eq(held, way)) {
            Some((_, games)) => games.push(game),
            None => self.0.push((way.clone(), vec![game])),
        }
    }
    fn games(&self) -> impl Iterator<Item = (f64, bool)> + '_ {
        self.0.iter().flat_map(|(_, games)| games.iter().copied())
    }
}

/// Turns of mine played to their end (`TreeAgent::all_in`), this one and my next. A first move is worth its best way: the ways
/// tried are not a sample of what will be played.
pub struct AllIn {
    pub now: Map<Sym, Ways>,
    pub later: Ways,
    pub firsts: Map<Sym, (Vec<Step>, Marking)>,
    /// A game won with nothing drawn, whose steps can be read as a line.
    pub sure: Option<Played>,
}

impl AllIn {
    /// (score, odds, games) of its best way. `value`: what the move is worth otherwise.
    pub fn this_turn(&self, first: Sym, value: f64) -> (f64, f64, usize) {
        Self::best(
            &self.now[&first],
            &self.now.values().flat_map(Ways::games).collect::<Vec<_>>(),
            value,
        )
    }
    pub fn next_turn(&self, value: f64) -> (f64, f64, usize) {
        if self.later.0.is_empty() {
            return (0.0, 0.0, 0);
        }
        Self::best(&self.later, &self.later.games().collect::<Vec<_>>(), value)
    }
    /// A way with few games is read with the games of the others, and those with `value`: `ALL_IN_PRIOR` games each.
    fn best(ways: &Ways, every: &[(f64, bool)], value: f64) -> (f64, f64, usize) {
        let sum = |games: &[(f64, bool)]| games.iter().fold(0.0, |sum, (s, _)| sum + s);
        let mean = (sum(every) + ALL_IN_PRIOR * value) / (every.len() as f64 + ALL_IN_PRIOR);
        let scored = ways.0.iter().map(|(_, games)| {
            let n = games.len() as f64;
            (
                (sum(games) + ALL_IN_PRIOR * mean) / (n + ALL_IN_PRIOR),
                games.iter().filter(|(_, w)| *w).count() as f64 / n,
                games.len(),
            )
        });
        first_max(scored, |x| *x).expect("a way was played")
    }
}

/// `s[:at]` of a list that long.
fn cut(len: usize, at: i64) -> usize {
    if at < 0 {
        len.saturating_sub(at.unsigned_abs() as usize)
    } else {
        len.min(at as usize)
    }
}

/// The n-th deal: the opponent's hidden hand and both libraries' order, among the cards not seen.
pub struct Deals {
    hidden: i64,
    size: i64,
    mine: Vec<Sym>,
    pools: Vec<Vec<Sym>>,
    weights: Vec<f64>,
    rng: RefCell<Random>,
    dealt: RefCell<Vec<Rc<Tirage>>>,
}

impl Deals {
    pub fn get(&self, n: usize) -> Rc<Tirage> {
        while self.dealt.borrow().len() <= n {
            let mut rng = self.rng.borrow_mut();
            let mut pool = if self.pools.is_empty() {
                vec![]
            } else {
                self.pools[rng.weighted(&self.weights)].clone()
            };
            rng.shuffle(&mut pool);
            let mut own = self.mine.clone();
            rng.shuffle(&mut own);
            let hand = cut(pool.len(), self.hidden);
            let rest = cut(pool.len(), self.hidden + self.size).max(hand);
            let library = pool[hand..rest].to_vec();
            let mut cards = Marking::new();
            pool[..hand]
                .iter()
                .for_each(|c| cards.add(sym!("hand:opponent:{c}"), 1.0));
            library
                .iter()
                .for_each(|c| cards.add(sym!("lib:opponent:{c}"), 1.0));
            let order: Ordre = [(me(), own), (Sym::new("opponent"), library)]
                .into_iter()
                .collect();
            self.dealt.borrow_mut().push(Rc::new((cards, order)));
        }
        self.dealt.borrow()[n].clone()
    }
}

/// A position to go on from, the most promising first.
struct Next {
    hope: f64,
    order: usize,
    line: Line,
    worth: f64,
}

impl PartialEq for Next {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Next {}
impl PartialOrd for Next {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Next {
    fn cmp(&self, other: &Self) -> Ordering {
        self.hope
            .partial_cmp(&other.hope)
            .expect("a hope")
            .then_with(|| other.order.cmp(&self.order))
    }
}

/// The turn is played to its end no more.
struct Hurried<'a>(&'a TurnTree);

impl Drop for Hurried<'_> {
    fn drop(&mut self) {
        self.0.fonce.set(false);
        self.0.presse.set(false);
    }
}

fn is_line(a: &Line, b: &Line) -> bool {
    a.steps == b.steps
        && a.label == b.label
        && a.value == b.value
        && a.weighed == b.weighed
        && a.plays == b.plays
        && a.settled == b.settled
}

/// Where `best` is among `lines` (it is a copy of one).
fn index_of(lines: &[Line], best: Option<&Line>) -> Option<usize> {
    best.and_then(|best| lines.iter().position(|line| is_line(line, best)))
}

fn weigh_key(line: &Line) -> (bool, (f64, f64)) {
    (line.weighed, Choice::rank(line))
}

/// `line.position or root`
fn or_root<'a>(position: &'a Marking, root: &'a Marking) -> &'a Marking {
    if position.is_empty() { root } else { position }
}

/// `sorted(found, key=lambda k: -found[k])`
fn ranked(found: &Map<Sym, f64>) -> Vec<(Sym, f64)> {
    let mut out: Vec<(Sym, f64)> = found.iter().map(|(k, v)| (*k, *v)).collect();
    out.sort_by(|a, b| b.1.partial_cmp(&a.1).expect("a score"));
    out
}

fn py_name(value: Option<Sym>) -> Sym {
    value.unwrap_or_else(|| Sym::new("None"))
}

fn zeros(keys: impl IntoIterator<Item = Sym>) -> Map<Sym, f64> {
    keys.into_iter().map(|k| (k, 0.0)).collect()
}

impl Planner {
    /// `_TreePlanner._holdings`: the copies the decks it is taken to play have left.
    pub fn holdings_assumed(
        &self,
        decision: &Decision,
        net: &PetriNet,
        marking: &Marking,
    ) -> Option<Holdings> {
        let mut holdings = self.holdings(decision, net, marking)?;
        let assumed = self.assumed.borrow();
        let lists: Vec<&Map<Sym, i64>> = assumed
            .iter()
            .filter(|d| !d.partial)
            .map(|d| &d.copies)
            .collect();
        if lists.is_empty() {
            return Some(holdings); // (how many copies the deck has of the cards seen earlier is not known)
        }
        let seen = cards_seen(&decision.game.raw, decision.player_id);
        for (name, n) in &mut holdings.copies {
            let sum: i64 = lists
                .iter()
                .map(|c| c.get(name).copied().unwrap_or(0))
                .sum();
            let mean = deepdeck_net::pynum::round_int(sum as f64 / lists.len() as f64);
            *n = (mean - seen.get(&Sym::new(front(name))).copied().unwrap_or(0)).max(0) as f64;
        }
        Some(holdings)
    }
}

impl TreeAgent {
    pub fn holdings(
        &self,
        decision: &Decision,
        net: &PetriNet,
        marking: &Marking,
    ) -> Option<Holdings> {
        self.planner.holdings_assumed(decision, net, marking)
    }

    // -- the game

    /// The lists at the table, before a game, and the decks to guess from. In "discover" the list at the table is never read;
    /// what the last game showed is kept when it was against the same deck (`again`: the next game of a series).
    pub fn face(&self, decks: &Map<Sym, Vec<Ir>>, library: Vec<Rc<DeckList>>, again: bool) {
        *self.ids.borrow_mut() = decks
            .iter()
            .map(|(p, cards)| {
                (
                    *p,
                    cards
                        .iter()
                        .map(|c| Sym::from(c.get("id").py_str()))
                        .collect(),
                )
            })
            .collect();
        *self.decks.borrow_mut() = if self.knows == *"known" {
            decks
                .iter()
                .map(|(p, cards)| (*p, Rc::new(DeckList::of(*p, cards, false, true))))
                .collect()
        } else {
            Map::default()
        };
        *self.library.borrow_mut() = if self.knows == *"discover" {
            library
        } else {
            vec![]
        };
        if again {
            self.game_over();
            return;
        }
        self.game.borrow_mut().clear();
        self.earlier.borrow_mut().clear();
        self.guess.borrow_mut().clear();
        self.assume(vec![]);
    }

    /// The cards this game showed are known in the next ones.
    fn game_over(&self) {
        let mut earlier = self.earlier.borrow_mut();
        for (name, (n, card)) in self.game.take() {
            let most = n.max(earlier.get(&name).map_or(0, |held| held.0));
            earlier.insert(name, (most, card));
        }
    }

    /// The cards of the earlier games, for a deck that looks like none of the library's.
    fn seen_earlier(&self) -> Vec<Rc<DeckList>> {
        let earlier = self.earlier.borrow();
        if earlier.is_empty() {
            return vec![];
        }
        let mut names: Vec<&str> = earlier.keys().map(|k| k.as_str()).collect();
        names.sort_unstable();
        let id = sym!("seen:{}", names.join("|"));
        let held = self
            .planner
            .assumed
            .borrow()
            .iter()
            .find(|d| d.id == id)
            .cloned();
        vec![held.unwrap_or_else(|| {
            let copies = earlier
                .values()
                .map(|(n, card)| (Sym::from(card.get("name").py_str()), *n))
                .collect();
            let cards = Rc::new(earlier.values().map(|(_, card)| card.clone()).collect());
            Rc::new(DeckList {
                id,
                copies,
                cards: RefCell::new(Some(cards)),
                partial: true,
            })
        })]
    }

    fn assume(&self, decks: Vec<Rc<DeckList>>) {
        let same = decks.iter().map(|d| d.id).eq(self.planner.deck_ids());
        if !same {
            *self.planner.assumed.borrow_mut() = decks;
        }
    }

    /// What the opponent plays, as far as I may know.
    fn learn(&self, raw: &Ir, player_id: Sym) {
        if self.knows == *"known" {
            let other = self
                .decks
                .borrow()
                .iter()
                .find(|(p, _)| **p != player_id)
                .map(|(_, d)| d.clone());
            if let Some(other) = other.filter(|d| d.ready(&*self.ahead, true)) {
                *self.guess.borrow_mut() = vec![(1.0, other.clone())];
                self.assume(vec![other]);
            }
            return;
        }
        let shown: Map<Sym, Ir> = definitions_seen(raw, player_id)
            .into_iter()
            .map(|c| (front_of(&c), c))
            .collect();
        let mut seen = cards_seen(raw, player_id);
        for (name, n) in &seen {
            let mut game = self.game.borrow_mut();
            let most = (*n).max(game.get(name).map_or(0, |held| held.0));
            game.insert(*name, (most, shown[name].clone()));
        }
        if seen.is_empty() && !self.guess.borrow().is_empty() {
            return; // (the next game of a match: it faces the deck it saw in the last one)
        }
        for (name, (n, _)) in self.earlier.borrow().iter() {
            let held = seen.entry(*name).or_insert(0);
            *held = (*held).max(*n);
        }
        let found = if seen.is_empty() {
            vec![]
        } else {
            likely(&seen, &self.library.borrow())
        };
        let mut best: Vec<(f64, Rc<DeckList>)> = found.iter().take(GUESSES).cloned().collect();
        let sure = best.first().is_some_and(|(_, first)| {
            found
                .iter()
                .filter(|(_, d)| same_list(d, first))
                .fold(0.0, |sum, (w, _)| sum + w)
                >= SURE
        });
        if !sure {
            best.clear();
        }
        if let Some(least) = best.first().map(|(w, _)| w / 5.0) {
            best.retain(|(w, _)| *w >= least);
        }
        let ready: Vec<bool> = best
            .iter()
            .map(|(_, d)| d.ready(&*self.ahead, false))
            .collect(); // (every one asked for)
        if ready.into_iter().all(|r| r) {
            let total = best.iter().fold(0.0, |sum, (w, _)| sum + w);
            *self.guess.borrow_mut() = best.iter().map(|(w, d)| (w / total, d.clone())).collect();
            let decks: Vec<Rc<DeckList>> = best.into_iter().map(|(_, d)| d).collect();
            self.assume(if decks.is_empty() {
                self.seen_earlier()
            } else {
                decks
            });
        }
    }

    /// `analyze_starting_situation`: the net of both decks, made before the game, and what a mulligan of my deck is worth.
    /// Playbook v2 is told by the caller.
    pub fn prepare(&self, observation: &Ir, known_deck: &[Ir]) {
        if known_deck.iter().any(|c| c.get("rules").truthy()) {
            let deck = self.planner.my_deck();
            self.planner.set_deck(known_deck);
            if !Rc::ptr_eq(&self.planner.my_deck(), &deck) {
                self.forget_ahead();
            }
            self.find_lines();
        }
        let ids: Set<Sym> = known_deck
            .iter()
            .map(|c| Sym::from(c.get("id").py_str()))
            .collect();
        let mine = self
            .ids
            .borrow()
            .iter()
            .find(|(_, cards)| !ids.is_empty() && ids.iter().all(|id| cards.contains(id)))
            .map_or_else(|| Sym::new(""), |(p, _)| *p);
        self.learn(observation, mine);
        if let Some(job) = self.asked(observation, mine) {
            self.ahead.wait(job, PREPARE_SECONDS);
        }
        self.collect();
        if let Err(error) = attempt(|| self.open_hands()) {
            self.note(error); // (the hands are kept then, and counted)
        }
    }

    /// `on_game_start`
    pub fn game_starts(&self, raw: &Ir, player_id: Sym, known_deck: &[Ir]) {
        self.trees.borrow_mut().clear();
        *self.tried.borrow_mut() = None;
        self.game_over();
        self.learn(raw, player_id);
        self.starts(raw, player_id, known_deck);
    }

    /// What a mulligan of my deck is worth, once per deck.
    fn open_hands(&self) {
        let cards = self.planner.my_deck();
        // (a commander is in the command zone from the start: no card to draw)
        let (chiefs, drawn): (Vec<Ir>, Vec<Ir>) = cards.iter().cloned().partition(is_commander);
        let deck = names_of(&drawn);
        let size: i64 = deck.values().sum();
        if same_counts(&deck, &self.hands_of.borrow()) || size < 2 * HAND as i64 {
            return;
        }
        *self.hands.borrow_mut() = None;
        *self.hands_first.borrow_mut() = None;
        *self.hands_of.borrow_mut() = deck.clone();
        let rules: Map<Sym, Ir> = cards
            .iter()
            .map(|c| (Sym::from(c.get("name").py_str()), c.clone()))
            .collect();
        let hidden = |id: String| ir!({"name": "Hidden card", "typeLine": "", "instanceId": id});
        let first: Vec<Sym> = deck
            .iter()
            .flat_map(|(name, n)| (0..*n).map(|_| *name))
            .take(HAND)
            .collect();
        let mine = first.iter().enumerate()
            .map(|(i, n)| ir!({"instanceId": format!("h{i}"), "owner": "me", "controller": "me", "definition": rules[n].clone()}));
        let nothing = || Ir::list(Vec::<Ir>::new());
        let life = if chiefs.is_empty() {
            LIFE
        } else {
            COMMANDER_LIFE
        } as i64;
        let led = chiefs.iter().enumerate()
            .map(|(i, c)| ir!({"instanceId": format!("c{i}"), "owner": "me", "controller": "me", "definition": c.clone()}));
        let led = Ir::list(led.collect::<Vec<Ir>>());
        let left = size - HAND as i64;
        let player = |id: &str, hand: Vec<Ir>| {
            ir!({"id": id, "life": life, "commandZone": if id == "me" { led.clone() } else { nothing() }, "hand": Ir::list(hand), "handCount": HAND as i64, "libraryCount": left,
                 "library": Ir::list((0..left).map(|i| hidden(format!("{id}{i}"))).collect::<Vec<Ir>>()),
                 "battlefield": nothing(), "graveyard": nothing(), "exile": nothing(), "manaPool": Ir::empty(), "landPlaysRemaining": 1_i64})
        };
        let seats = vec![
            player("me", mine.collect()),
            player("them", (0..HAND).map(|i| hidden(format!("o{i}"))).collect()),
        ];
        let raw = ir!({"turnNumber": 1_i64, "activePlayer": 0_i64, "step": "untap", "stack": nothing(), "players": Ir::list(seats),
                       "combat": ir!({"attackers": nothing(), "blockers": nothing()})});
        let question =
            ir!({"id": "opening", "kind": "priority", "playerId": "me", "options": nothing()});
        *self.hand_net.borrow_mut() = None;
        *self.opening_raw.borrow_mut() = raw.clone();
        let asked = Decision::new(Sym::new("opening"), me(), question, raw, None);
        self.started.set(self.now());
        self.budget.set(1000.0 * MULLIGAN_SECONDS);
        let assumed = self.planner.assumed.take(); // (the net of my deck alone)
        let read = attempt(|| {
            let _parts = Back(&self.parts, true);
            self.parts.set(false); // (and all of it: the draws are weighed)
            self.ahead.hold(true);
            let Ok(seat) = self.seat(&asked) else {
                self.count("mulligan.noNet");
                let ways = [false, true].map(|starts| HandsAtHand::new(&deck, 11, starts));
                let most = self.counted.map_or(100, |c| c.hands.max(0) as usize);
                let done = prepare_at_hand(
                    &ways,
                    2.0 * MULLIGAN_SECONDS,
                    most,
                    &|| self.now(),
                    &|hand| self.hand_tree(hand),
                );
                if done > 0 {
                    self.count("mulligan.handsWithoutNet");
                }
                let [second, starter] = ways.map(|way| Some(Rc::new(Hands::AtHand(way))));
                (*self.hands.borrow_mut(), *self.hands_first.borrow_mut()) = (second, starter);
                return;
            };
            let mine: Vec<Ir> = cards
                .iter()
                .filter(|c| c.get("name").truthy())
                .cloned()
                .collect();
            let tree = TurnTree::new(&self.search(&seat.net, &seat.andor).e, &mine, &[]);
            tree.combats.set(0);
            let [second, starter] = [false, true].map(|starts| {
                let hands = OpeningHands::new(tree.clone(), &seat.marking, &deck, 11, starts);
                if let Some(counted) = self.counted {
                    hands.most.set(counted.hands.max(0) as usize);
                }
                hands
            });
            for weighed in [&second, &starter] {
                weighed.prepare(MULLIGAN_SECONDS / 2.0, &|| self.now());
            }
            *self.hands.borrow_mut() = Some(Rc::new(Hands::Whole(second)));
            *self.hands_first.borrow_mut() = Some(Rc::new(Hands::Whole(starter)));
        });
        self.ahead.hold(false);
        *self.planner.assumed.borrow_mut() = assumed;
        if let Err(error) = read {
            self.note(error);
            // (each hand on a net of its own then, and no mulligan weighed beside it)
            let [second, starter] = [false, true]
                .map(|starts| Some(Rc::new(Hands::AtHand(HandsAtHand::new(&deck, 11, starts)))));
            (*self.hands.borrow_mut(), *self.hands_first.borrow_mut()) = (second, starter);
        }
    }

    /// By the cards of a hand, the playouts on a net of what it can reach (`HandsAtHand`), and the first turn on that net. The last
    /// one is kept.
    fn hand_tree(&self, hand: &Set<Sym>) -> Found<(Rc<TurnTree>, Marking)> {
        let same =
            |held: &Set<Sym>| held.len() == hand.len() && hand.iter().all(|c| held.contains(c));
        if let Some((_, tree, marking)) = self
            .hand_net
            .borrow()
            .as_ref()
            .filter(|(held, ..)| same(held))
        {
            return Ok((tree.clone(), marking.clone()));
        }
        let name = |c: &Ir| Sym::from(c.get("name").py_str());
        let cards: Vec<Ir> = self
            .planner
            .my_deck()
            .iter()
            .filter(|c| c.get("name").truthy())
            .cloned()
            .collect();
        let held = || cards.iter().filter(|c| hand.contains(&name(c)));
        let mut reach = hand.clone();
        held().for_each(|c| reach.extend(cards_it_finds(c, &cards)));
        let lands: Set<Sym> = cards
            .iter()
            .filter(|c| text(c.get("typeLine")).contains("Land"))
            .map(name)
            .collect();
        let mana = 1 + hand.iter().filter(|c| lands.contains(*c)).count();
        let soon: Set<Sym> = held()
            .filter(|c| mana_value(c) <= mana as f64)
            .map(name)
            .collect();
        let with = |some: &Set<Sym>, more: &Set<Sym>| {
            some.iter().chain(more).copied().collect::<Set<Sym>>()
        };
        let in_hand: Set<Sym> = hand
            .iter()
            .filter(|c| lands.contains(*c))
            .copied()
            .collect();
        // (the first small enough)
        let sizes = [
            with(&reach, &lands),
            with(hand, &lands),
            with(&soon, &lands),
            with(&soon, &in_hand),
        ];
        let made = sizes.iter().enumerate().find_map(|(i, there)| {
            let part: Vec<Ir> = cards
                .iter()
                .filter(|c| there.contains(&name(c)) || is_commander(c))
                .cloned()
                .collect();
            let most = (i + 1 < sizes.len()).then_some(HAND_LARGE);
            let want = self.planner.want(
                Sym::new("hand"),
                &part,
                &[],
                &[],
                self.planner.known_depth.get() as i64,
                true,
                most,
            );
            self.ahead.make_now(&want, None).ok()
        });
        let Tables { net, seats } = made.ok_or(NoNet)?.0.open();
        if let Some((_, before, _)) = self.hand_net.borrow_mut().take() {
            let id = net_id(&before.net);
            self.searches.borrow_mut().shift_remove(&id);
            self.planner.andor.borrow_mut().shift_remove(&id);
            self.planner.across.borrow_mut().shift_remove(&id);
        }
        let andor = seats[0].clone();
        self.planner.seats_made(&net, seats);
        let read = ir!({"playerId": me(), "observation": self.opening_raw.borrow().clone()});
        let marking = marking_from_decision(
            &net,
            &read,
            Some(&[(me(), cards.clone())].into_iter().collect()),
        );
        let tree = TurnTree::new(&self.search(&net, &andor).e, &cards, &[]);
        tree.combats.set(0);
        *self.hand_net.borrow_mut() = Some((hand.clone(), tree.clone(), marking.clone()));
        self.count("mulligan.atHand");
        Ok((tree, marking))
    }

    // -- a decision

    /// `TurnTreeAgent.make_decision`
    pub fn make_decision(&self, decision: &Decision) -> Ir {
        self.comes();
        *self.tree.borrow_mut() = None;
        *self.at.borrow_mut() = None;
        self.after.borrow_mut().clear();
        let turn = decision.game.turn();
        if self.present.replace(turn) != turn {
            self.turned();
        }
        self.meter.borrow_mut().observe(decision);
        self.remember_stack(decision);
        if let Err(error) = attempt(|| self.learn(&decision.game.raw, decision.player_id)) {
            self.note(error); // the cards seen are enough to play
        }
        let mine = seat_names(decision)
            .contains(&Sym::from(decision.game.raw.get("activePlayer").py_str()));
        let main = decision.is("priority") && decision.game.step().contains("Main");
        let long = decision.is("mulligan")
            || decision.is("priority") && (mine && main || decision.game.raw.get("stack").truthy());
        self.max_ms.set(if long {
            self.full_ms
        } else {
            self.full_ms.min(ELSEWHERE_MS)
        });
        self.begins();
        // (a pass leaves the move under it to resolve: its line still answers. Any other move has its own)
        let priority = decision.is("priority");
        let held = priority.then(|| self.carried.take()).flatten();
        self.worth_now.set(None);
        let response = self.decide_in_time(decision);
        self.checks_value(decision);
        if priority {
            let id = action_id(&response);
            let actions = decision.actions();
            let passes = actions
                .iter()
                .any(|a| Some(a.id()) == id && a.is("passPriority"));
            if passes && decision.game.raw.get("stack").truthy() {
                *self.carried.borrow_mut() = held;
            }
            *self.playing.borrow_mut() = actions.into_iter().find(|a| Some(a.id()) == id);
        }
        let rest = action_id(&response).and_then(|id| self.after.borrow_mut().shift_remove(&id));
        *self.owed.borrow_mut() = rest.map(|rest| (spot(decision), rest));
        if let Some(tree) = self.tree.borrow().clone() {
            let base = self.explanation.borrow().clone().unwrap_or_else(Ir::empty);
            let plan = if base.get("netPlan").is_map() {
                base.get("netPlan").clone()
            } else {
                Ir::empty()
            };
            let base = match tree.find("payments") {
                Some(paid) => {
                    let number = |key: &str| paid.get(key).num().unwrap_or(0.0);
                    let reason = format!(
                        "{} Payments in the turns played out: {} sets of objects looked at, {} played on.",
                        base.get("reason").text(),
                        number("looked"),
                        number("played")
                    );
                    base.with("reason", reason)
                }
                None => base,
            };
            *self.explanation.borrow_mut() = Some(base.with("netPlan", plan.with("tree", tree)));
        }
        self.forget();
        self.tell_time(decision);
        response
    }

    /// How long the answer took, from the question on, and how much of it the Engine took to say what cards offer.
    fn tell_time(&self, decision: &Decision) {
        if self.counted.is_some() {
            return; // (the same on any PC)
        }
        let Some(told) = self.explanation.borrow().clone() else {
            return;
        };
        let plan = mapping(told.get("netPlan")).clone();
        let plan = if plan.is_map() { plan } else { Ir::empty() };
        let (waited, opened) = decision.asked_for();
        let time = ir!({"ms": round_to(1000.0 * (self.now() - self.came.get()), 1),
                        "engineMs": round_to(1000.0 * waited, 1), "opened": opened as i64});
        *self.explanation.borrow_mut() = Some(told.with("netPlan", plan.with("time", time)));
    }

    /// `TurnTreeAgent._answer`
    pub fn answer(&self, decision: &Decision) -> Ir {
        self.planner.asked.set(false);
        let response = self.answer_or_ask(decision);
        if self.planner.asked.get() {
            self.count(&format!("v2.{}", decision.asks()));
        }
        response
    }

    fn answer_or_ask(&self, decision: &Decision) -> Ir {
        if let Some(allowed) = repeats_allowed(decision) {
            self.count("loop.repeatsAllowed");
            return allowed;
        }
        if let Some(step) = asked_each_time(decision) {
            self.count("loop.askedEachTime");
            return step;
        }
        if *decision.choice().get("decisionId") == LOOP_SHORTCUT_ITERATIONS {
            if let Some(counted) =
                loop_shortcut_response(decision, Some(&mut *self.meter.borrow_mut()))
            {
                return counted;
            }
        }
        if let Some(own) = self.script_goes_on(decision) {
            return own;
        }
        if let Some(own) = self.given_up(decision) {
            return own;
        }
        if let Some(own) = self.discards(decision) {
            return own;
        }
        if decision.is("replacementChoice")
            && let Some(own) = self.draw_replaced(decision)
        {
            return own;
        }
        if let Some(own) = self
            .replaced(decision)
            .or_else(|| self.commander_zone(decision))
        {
            return own;
        }
        if decision.is("resolutionChoice") {
            // (never Playbook v2's: what is not read is answered by a stated rule, and counted)
            if let Some(own) = self
                .paid_or_lost(decision)
                .or_else(|| self.toll(decision))
                .or_else(|| self.entry_discarded(decision))
                .or_else(|| self.unless_paid(decision))
                .or_else(|| self.trigger_targets(decision))
                .or_else(|| self.copy_target(decision))
                .or_else(|| self.offered_casts(decision))
                .or_else(|| self.optional(decision))
                .or_else(|| self.looked(decision))
                .or_else(|| self.trigger_order(decision))
                .or_else(|| self.exiled_for_a_cost(decision))
            {
                return own;
            }
        }
        if decision.is("mulligan") || decision.is("mulliganBottom") {
            return self.opening_hand(decision);
        }
        // Playbook v2's choice stands when one of these cannot be read; it is asked only then, but for what follows the games
        let entering = decision.is("replacementChoice");
        let early =
            (!entering && !decision.is("resolutionChoice")).then(|| self.answer_planned(decision));
        let or_v2 = |own: Option<Ir>| {
            own.inspect(|_| self.planner.asked.set(false))
                .or_else(|| early.clone())
                .unwrap_or_else(|| self.answer_planned(decision))
        };
        let or_note = |work: &dyn Fn() -> Found<Option<Ir>>| match attempt(work) {
            Ok(Ok(found)) => found,
            Ok(Err(NoNet)) => {
                self.note("_NoNet".into());
                None
            }
            Err(error) => {
                self.note(error);
                None
            }
        };
        if decision.choice().kind() == "cardSelection" {
            return or_v2(or_note(&|| self.dug(decision)).or_else(|| self.picked(decision)));
        }
        if entering || decision.is("resolutionChoice") {
            let named = or_note(&|| match self.legend_kept(decision)? {
                Some(kept) => Ok(Some(kept)),
                None => self.name_chosen(decision),
            });
            if named.is_some() {
                return or_v2(named);
            }
            if !entering {
                return or_v2(
                    or_note(&|| self.mana_chosen(decision))
                        .or_else(|| or_note(&|| self.mana_shared(decision)))
                        .or_else(|| self.picked(decision)),
                );
            }
            return or_v2(
                self.entered(decision)
                    .or_else(|| self.entry_paid(decision))
                    .or_else(|| self.type_by_count(decision)),
            );
        }
        or_v2(None)
    }

    /// A creature type nothing here reads the use of: the one of the most creatures of my deck (the stated rule), and counted.
    fn type_by_count(&self, decision: &Decision) -> Option<Ir> {
        let actions = decision.actions();
        let named = |action: &Action| action.decisions().get("chosenCreatureType").sym();
        if actions.is_empty() || !actions.iter().all(|action| named(action).is_some()) {
            return None;
        }
        let deck = self.planner.my_deck();
        let taken = first_max(actions.iter(), |action| {
            named(action).map_or(0.0, |kind| listed_of_type(&deck, &kind))
        })?;
        let card = decision.raw().get("sourceCard").get("definition").clone();
        let name = Sym::from(card.get("name").py_str());
        self.count(&format!("type.unread.{name}"));
        self.say(
            decision,
            taken.label(),
            format!(
                "{}: what {name} does with it is not read; it is the type of the most creatures of my deck.",
                taken.label()
            ),
            ir!({"model": V5, "unread": name}),
        );
        Some(decision.choose(taken))
    }

    /// Keep or not, and the cards for the bottom: never Playbook v2's. What the net cannot weigh is answered by a stated rule
    /// (the hand is kept, the first card goes down), and counted.
    fn opening_hand(&self, decision: &Decision) -> Ir {
        let hands = self.hands.borrow().clone();
        let read = hands.map(|hands| {
            attempt(|| {
                if decision.is("mulligan") {
                    self.opening(decision, &hands)
                } else {
                    self.sent_down(decision, &hands)
                }
            })
        });
        match read {
            Some(Ok(Ok(Some(answer)))) => return answer,
            Some(Ok(Err(NoNet))) => self.note("_NoNet".into()),
            Some(Err(error)) => self.note(error),
            Some(Ok(Ok(None))) | None => {}
        }
        self.count(&format!("unread.{}", decision.kind()));
        let actions = decision.actions();
        let taken = decision
            .first("keepHand")
            .or_else(|| actions.first().cloned())
            .expect("a question has an answer");
        self.say(
            decision,
            taken.name(),
            "The net could not weigh this hand: it is kept, and the first card goes to the bottom."
                .to_owned(),
            ir!({"model": V5, "unread": true}),
        );
        decision.choose(&taken)
    }

    /// The cards of my hand, as my deck names them.
    fn opening_cards(decision: &Decision, hands: &Hands) -> Vec<Sym> {
        let hand = decision.game.my_zone("hand");
        hand.iter().map(|c| hands.named(c.name())).collect()
    }

    /// "You may pay 2 life. If you don't, it enters tapped": as the line that put the land into play has it.
    fn entered(&self, decision: &Decision) -> Option<Ir> {
        let (land, pays) = self.planner.planned.borrow().entry?;
        let actions = decision.actions();
        let pay = actions.iter().find(|a| a.is("payLife"))?;
        let keep = actions.iter().find(|a| !a.is("payLife"))?;
        let name = card_name(
            decision,
            pay.card_instance_id().unwrap_or_else(|| Sym::new("None")),
        );
        if front(&py_name(name)) != front(&land) {
            return None;
        }
        self.planner.planned.borrow_mut().entry = None;
        self.count(if pays { "entry.paid" } else { "entry.tapped" });
        let how = if pays {
            "untapped, its life paid"
        } else {
            "tapped"
        };
        self.say(
            decision,
            if pays { "pay" } else { "tapped" },
            format!("{land} enters {how}: the line played has it so."),
            ir!({"model": V5}),
        );
        Some(decision.choose(if pays { pay } else { keep }))
    }

    /// Keep, or take a mulligan; None when keeping is not offered.
    fn opening(&self, decision: &Decision, hands: &Rc<Hands>) -> Found<Option<Ir>> {
        let first = self.hands_first.borrow().clone().filter(|_| {
            seat_names(decision)
                .contains(&Sym::from(decision.game.raw.get("activePlayer").py_str()))
        });
        let hands = first.as_ref().unwrap_or(hands);
        self.bottom.borrow_mut().clear();
        let cards = Self::opening_cards(decision, hands);
        let taken: usize = decision
            .request_id
            .as_str()
            .rsplit(':')
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
        let (keep, again) = (decision.first("keepHand"), decision.first("takeMulligan"));
        let Some(keep) = keep else { return Ok(None) };
        let mode = decision
            .game
            .raw
            .find("gameMode")
            .map_or_else(String::new, Ir::py_str)
            .to_lowercase();
        // the cards I keep after so many mulligans
        let free = usize::from(mode == FREE_MULLIGAN);
        let kept_after = |taken: usize| cards.len().saturating_sub(taken.saturating_sub(free));
        let (size, next) = (kept_after(taken), kept_after(taken + 1));
        self.begins();
        let playouts = self.counted.map_or(PLAYOUTS, |c| c.hands.max(0) as usize);
        let made: &dyn Fn(&Set<Sym>) -> Found<(Rc<TurnTree>, Marking)> =
            &|hand| self.hand_tree(hand);
        let Some((worth, bottom)) =
            hands.weigh(&cards, size, self.left(), playouts, &|| self.now(), made)?
        else {
            // (no time to play it out: kept, the cards for the bottom as the net reads them)
            self.count("mulligan.short");
            *self.bottom.borrow_mut() = hands.bottom(&cards, size, made)?;
            let plan = ir!({"model": V5, "bottom": Ir::list(self.bottom.borrow().iter().copied())});
            self.say(
                decision,
                "keepHand",
                "Keep: there was no time to play this hand out.".to_owned(),
                plan,
            );
            return Ok(Some(decision.choose(&keep)));
        };
        // (a free mulligan is worth no less than one to a card fewer)
        let other = hands
            .after(next)
            .or_else(|| hands.after(next.saturating_sub(1)));
        let other = other.as_ref();
        let kept = again.is_none()
            || size <= SMALLEST
            || other.is_none_or(|other| !clearly_worse(&worth, other));
        self.count(if kept {
            "mulligan.kept"
        } else {
            "mulligan.taken"
        });
        *self.bottom.borrow_mut() = if kept { bottom } else { vec![] };
        let against = other.map_or_else(String::new, |o| {
            format!(
                "; a mulligan to {next} is worth {} (±{})",
                signed(o.mean),
                percent(o.error)
            )
        });
        let told = format!(
            "{}: these cards are worth {} (±{}, {} playouts){against}.",
            if kept { "Keep" } else { "Mulligan" },
            signed(worth.mean),
            percent(worth.error),
            worth.playouts
        );
        let mulligan: Ir = other.map_or(Ir::Null, |o| round_to(o.mean, 3).into());
        let plan = ir!({"model": V5, "hand": round_to(worth.mean, 3), "playouts": worth.playouts as i64, "mulligan": mulligan,
                        "bottom": Ir::list(self.bottom.borrow().iter().copied())});
        self.say(
            decision,
            if kept { "keepHand" } else { "takeMulligan" },
            told,
            plan,
        );
        Ok(Some(decision.choose(if kept {
            &keep
        } else {
            again.as_ref().unwrap_or(&keep)
        })))
    }

    /// A game of `turns` turns that opens so.
    fn game_of(
        &self,
        tree: &Rc<TurnTree>,
        root: &Rc<Marking>,
        opens: impl Fn() -> (Marking, Ordre) + 'static,
    ) -> Rc<Partie> {
        let opens: Ouvre = Rc::new(opens);
        Rc::new(Partie::new(tree, root.clone(), opens, self.turns, false))
    }

    /// The mana a spell of mine adds, in the colours its controller chooses as it resolves: each choice played out from the
    /// position with that mana.
    fn mana_chosen(&self, decision: &Decision) -> Found<Option<Ir>> {
        let actions = decision.actions();
        let offered: Map<Sym, Action> = actions
            .iter()
            .filter(|a| a.decisions().get("manaChoice").is_list())
            .map(|a| {
                (
                    Sym::from(
                        a.decisions()
                            .get("manaChoice")
                            .items()
                            .iter()
                            .map(Ir::py_str)
                            .collect::<String>(),
                    ),
                    a.clone(),
                )
            })
            .collect();
        if offered.len() < 2 || offered.len() != actions.len() {
            return Ok(None);
        }
        let every = offered.keys().copied().collect();
        let (best, told, _) = self.mana_weighed(decision, every, None)?;
        self.say(
            decision,
            offered[&best].label(),
            format!("Add {best}: {told}."),
            ir!({"model": V5}),
        );
        Ok(Some(decision.choose(&offered[&best])))
    }

    /// How many of one colour, of the mana to share between the colours left: the share of the best combination, each one
    /// played out as `mana_chosen` does. The next colours are asked in their turn, with what was taken before.
    fn mana_shared(&self, decision: &Decision) -> Found<Option<Ir>> {
        let choice = decision.choice();
        let actions = decision.actions();
        let [action] = actions.as_slice() else {
            return Ok(None);
        };
        let asked = action.decisions().get("manaDistribution").clone();
        if choice.kind() != "numberSelection" || !asked.get("types").is_list() {
            return Ok(None);
        }
        let texts =
            |key: &str| -> Vec<String> { asked.get(key).items().iter().map(Ir::py_str).collect() };
        let (types, taken) = (texts("types"), texts("chosen").concat());
        let Some(left) = choice
            .find("maximum")
            .and_then(whole)
            .and_then(|n| usize::try_from(n).ok())
        else {
            return Ok(None);
        };
        let Some(first) = types.first() else {
            return Ok(None);
        };
        let hand = decision.game.my_zone("hand");
        let costs: Vec<Ir> = hand.iter().map(|card| card.definition().clone()).collect();
        let mut shares = shares::in_order(&costs, &taken, &types, left);
        let mut shared: Map<Sym, Vec<String>> = Map::default();
        let mut next = || {
            let share = shares.next()?;
            let made = sym!("{taken}{}", share.concat());
            shared.insert(made, share);
            Some(made)
        };
        // (two to begin with, to compare them; the others follow as long as there is time)
        let begun = std::iter::from_fn(&mut next).take(2).collect();
        let (best, told, tried) = self.mana_weighed(decision, begun, Some(&mut next))?;
        let untried = (shares::ways(types.len(), left) - tried as f64).max(0.0);
        self.untried("mana", untried);
        let share = &shared[&best];
        let count = share.iter().filter(|unit| *unit == first).count() as i64;
        self.say(
            decision,
            format!("{count} of {first}"),
            format!(
                "Add {best}: {told}; {tried} tried, {} not.",
                sets::told(untried)
            ),
            ir!({"model": V5, "tried": tried as i64, "untried": untried}),
        );
        Ok(Some(decision.choose_number(count)))
    }

    /// The best of these lots of mana, and of those `more` gives while there is time; what is said of them; how many were
    /// played out.
    fn mana_weighed(
        &self,
        decision: &Decision,
        offered: Vec<Sym>,
        more: Option<&mut dyn FnMut() -> Option<Sym>>,
    ) -> Found<(Sym, String, usize)> {
        self.begins();
        let bare = decision.bare();
        let seat = self.seat(&bare)?;
        let (tree, root) = (
            self.turn_tree(&seat, decision),
            Rc::new(seat.marking.clone()),
        );
        fn holding(made: Sym, m: &Marking) -> Marking {
            let mut out = m.clone();
            out.set(
                Sym::new("mana:me"),
                m.of("mana:me") + made.chars().count() as f64,
            );
            made.chars()
                .for_each(|colour| out.add(sym!("mana:me:{colour}"), 1.0));
            out
        }
        let play = |made: Sym, deal: &Rc<Tirage>| {
            let (t, r, d) = (tree.clone(), root.clone(), deal.clone());
            self.game_of(&tree, &root, move || {
                let (m, order) = t.melange(&r, &d);
                (t.net.settle(&holding(made, &m)), order)
            })
        };
        let first = |made: Sym| tree.note(&root, &holding(made, &root), me());
        let prior = self.in_time(offered.iter().copied(), first);
        let prior: Map<Sym, f64> = prior.into_iter().collect();
        self.count("mana.weighed");
        let named = |made: Sym| sym!("Add {made}");
        let names = offered.iter().map(|k| (*k, named(*k))).collect();
        let mut opens = more.map(|more| {
            let (first, named) = (&first, &named);
            move || more().map(|made| (made, first(made), named(made)))
        });
        let opens = opens.as_mut().map(|opens| opens as More);
        let played = self.explore_on(
            &tree, &prior, &play, &bare, &root, &names, None, None, opens,
        );
        let tried = played.as_ref().map_or(0, Map::len);
        let found = played.unwrap_or(prior);
        let best = *first_max(found.keys(), |k| found[*k]).expect("something is offered");
        let shown: Vec<String> = ranked(&found)
            .iter()
            .take(4)
            .map(|(k, v)| format!("{v:+.3} ({k})"))
            .collect();
        Ok((best, shown.join(", "), tried))
    }

    /// Counts what was left when the time ended, of a question whose answers are tried one after the other.
    fn untried(&self, what: &str, left: f64) {
        // (a sum of these still fits)
        let left = left.min(1e12) as i64;
        tally(&self.value_counters, &format!("{what}.untried"), left);
    }

    /// The copy of a legendary permanent to keep (CR 704.5j): each one played out over the next turns, the others in their
    /// owners' graveyards. None for another choice.
    fn legend_kept(&self, decision: &Decision) -> Found<Option<Ir>> {
        let offered: Map<Sym, Action> = decision
            .actions()
            .into_iter()
            .filter(|a| !a.decisions().get("legendRuleKeep").is_null())
            .map(|a| (Sym::from(a.decisions().get("legendRuleKeep").py_str()), a))
            .collect();
        if offered.len() < 2 {
            return Ok(None);
        }
        self.max_ms.set(self.full_ms); // (as much as a play: what stays may be the reason of the play)
        self.begins();
        let raw = &decision.game.raw;
        let (mut left, mut told): (Map<Sym, Decision>, Map<Sym, String>) = Default::default();
        let id_of = |c: &Ir| Sym::from(c.get("instanceId").py_str());
        for kept in offered.keys() {
            let mut players: Vec<(Ir, Vec<Ir>, Vec<Ir>)> = raw
                .get("players")
                .items()
                .iter()
                .map(|p| {
                    (
                        p.clone(),
                        p.get("battlefield").items().to_vec(),
                        p.get("graveyard").items().to_vec(),
                    )
                })
                .collect();
            for at in 0..players.len() {
                let there: Vec<Ir> = players[at]
                    .1
                    .iter()
                    .filter(|c| offered.contains_key(&id_of(c)))
                    .cloned()
                    .collect();
                for card in there {
                    if id_of(&card) == *kept {
                        told.insert(*kept, state_of(&card, raw));
                        continue;
                    }
                    let place = players[at]
                        .1
                        .iter()
                        .position(|c| *c == card)
                        .expect("the card is there");
                    players[at].1.remove(place);
                    if !definition(&card).get("isToken").truthy() {
                        let owner = card.get("owner").or(card.get("ownerId")).py_str();
                        let to = players
                            .iter()
                            .rposition(|(p, ..)| p.get("id").py_str() == owner)
                            .unwrap_or(at);
                        players[to].2.push(card);
                    }
                }
            }
            let players: Vec<Ir> = players
                .into_iter()
                .map(|(p, there, buried)| {
                    p.with("battlefield", Ir::list(there))
                        .with("graveyard", Ir::list(buried))
                })
                .collect();
            left.insert(
                *kept,
                decision.at(raw
                    .with("players", Ir::list(players))
                    .with("stack", Ir::list(Vec::<Ir>::new()))),
            );
        }
        let alike: Map<String, Sym> = told
            .iter()
            .rev()
            .map(|(kept, state)| (state.clone(), *kept))
            .collect(); // (one of each state)
        if alike.len() < 2 {
            return Ok(None);
        }
        let first = alike[0];
        let seat = self.seat(&left[&first])?;
        let (tree, root) = (
            self.turn_tree(&seat, &left[&first]),
            Rc::new(seat.marking.clone()),
        );
        let roots: Map<Sym, Rc<Marking>> = alike
            .values()
            .map(|kept| {
                (
                    *kept,
                    if *kept == first {
                        root.clone()
                    } else {
                        Rc::new(self.planner.marking(&seat.net, &left[kept]))
                    },
                )
            })
            .collect();
        if let Some(kept) = self.legend_planned(&seat, &roots) {
            self.count("legend.planned");
            self.say(
                decision,
                kept,
                format!(
                    "Keep the copy that is {}: the plan goes on with it.",
                    told[&kept]
                ),
                ir!({"model": V5}),
            );
            return Ok(Some(decision.choose(&offered[&kept])));
        }
        let play = |key: Sym, deal: &Rc<Tirage>| {
            let (t, r, d) = (tree.clone(), roots[&key].clone(), deal.clone());
            self.game_of(&tree, &root, move || t.melange(&r, &d))
        };
        self.count("legend.weighed");
        let names = told
            .iter()
            .map(|(k, state)| (*k, Sym::from(state.clone())))
            .collect();
        let Some(means) = self.explore(
            &tree,
            &zeros(roots.keys().copied()),
            &play,
            &left[&first],
            &root,
            &names,
            None,
            None,
        ) else {
            return Ok(None);
        };
        // (alike so far: the one ready to act)
        let best = *first_max(means.keys(), |k| {
            (round_to(means[*k], 6), !told[*k].starts_with("tapped"))
        })
        .expect("a copy is kept");
        let shown: Vec<String> = ranked(&means)
            .iter()
            .map(|(k, v)| format!("{v:+.2} ({})", told[k]))
            .collect();
        self.say(
            decision,
            best,
            format!(
                "Keep the copy that is {}: {} over the next turns.",
                told[&best],
                shown.join(", ")
            ),
            ir!({"model": V5}),
        );
        Ok(Some(decision.choose(&offered[&best])))
    }

    /// The copy the plan goes on with: with it alone, what the choice changes is as in the next position the plan expects.
    fn legend_planned(&self, seat: &Seat, roots: &Map<Sym, Rc<Marking>>) -> Option<Sym> {
        let plan = self.plan.borrow().clone()?;
        if !Rc::ptr_eq(&plan.net, &seat.net) {
            return None;
        }
        let points = plan.points.borrow();
        let next = view(&seat.net, &points.get(plan.index.get())?.marking);
        let left: Vec<_> = roots
            .iter()
            .map(|(kept, root)| (*kept, view(&seat.net, &seat.net.settle(root))))
            .collect();
        // (which lands the Engine tapped, and the life one of them cost, is the same whichever copy stays)
        let changed: Set<Sym> = left
            .iter()
            .flat_map(|(_, there)| compare(&left[0].1, there, None, &seat.skip))
            .map(|d| d.quantity)
            .collect();
        let mut fits = left.iter().filter(|(_, there)| {
            compare(&next, there, None, &seat.skip)
                .iter()
                .all(|d| !changed.contains(&d.quantity) || d.quantity.starts_with("manaLeft:"))
        });
        let (kept, _) = fits.next()?;
        fits.next().is_none().then_some(*kept)
    }

    /// The card name (or the creature type) a card of mine asks for: the one that adds the most to the net's score
    /// (`naming`). None for another choice.
    fn name_chosen(&self, decision: &Decision) -> Found<Option<Ir>> {
        let ids = ["chosenCreatureType", "chosenCardName", "resolutionCardName"];
        let mut offered: Map<Sym, Action> = Map::default();
        for action in decision.actions() {
            let named = ids
                .iter()
                .map(|i| action.decisions().get(i))
                .find(|v| !v.is_null())
                .filter(|v| v.truthy());
            if let Some(named) = named {
                let name = if named.is_list() {
                    named.items()[0].py_str()
                } else {
                    named.py_str()
                };
                offered.insert(Sym::from(name), action.clone());
            }
        }
        let raw = decision.raw();
        let card = mapping(raw.get("sourceCard"));
        let source = definition(card).clone();
        let Some(does) = (!offered.is_empty())
            .then(|| what_it_does(&source))
            .flatten()
        else {
            return Ok(None);
        };
        self.max_ms.set(self.full_ms); // (as much as a play: it lasts as long as the card)
        self.begins();
        let bare = decision.bare();
        let seat = self.seat(&bare)?;
        let (tree, name) = (
            self.turn_tree(&seat, decision),
            Sym::from(source.get("name").py_str()),
        );
        tree.noms.borrow_mut().clear();
        let mut answers: Map<Sym, Ir> = offered
            .iter()
            .map(|(k, a)| (*k, decision.choose(a)))
            .collect();
        if matches!(raw.get("statedCardNames"), Ir::Bool(true))
            && !["shrinks", "pays"].contains(&does)
        {
            // any other card I know they may have (or, of my library, I): the Engine offers the names in sight only
            let mut cards = tree.cartes[&me()].clone();
            cards.extend(
                tree.cartes[&Sym::new("opponent")]
                    .iter()
                    .map(|(k, c)| (*k, c.clone())),
            );
            for k in nameable(&source, &cards) {
                let k = stated_as(k, &cards[&k], does);
                answers
                    .entry(k)
                    .or_insert_with(|| played(sym!("{STATED}{k}")));
            }
        }
        let root = Rc::new(if decision.is("replacementChoice") {
            entering(&seat.net, name, &seat.marking)
        } else {
            seat.marking.clone()
        });
        let target = target_of(
            &decision.game.raw,
            decision.player_id,
            Sym::from(card.get("instanceId").py_str()),
        );
        let deals = self.deals(&bare, &root);
        let play = |key: Sym, deal: &Rc<Tirage>| {
            let (t, r, d, source) = (tree.clone(), root.clone(), deal.clone(), source.clone());
            self.game_of(&tree, &root, move || {
                let (m, order) = t.melange(&r, &d);
                let (m, order) = applied(&t, &m, &order, does, name, &key, target, &source);
                (t.net.settle(&m), order)
            })
        };
        let met = |key: Sym, deal: &Rc<Tirage>| {
            meets(&tree, &root, does, name, &key, target, deal, self.turns)
        };
        let names: Vec<Sym> = answers.keys().copied().collect();
        let found = self.gains(
            &tree,
            &root,
            &names,
            &deals,
            &play,
            &met,
            &bare,
            (does == "keeps").then_some(name),
        );
        let planned = self.naming.borrow_mut().take();
        let theirs: Set<Sym> = self
            .guess
            .borrow()
            .iter()
            .flat_map(|(_, deck)| deck.copies.keys().copied().collect::<Vec<Sym>>())
            .flat_map(|c| {
                naming::faces(c.as_str())
                    .into_iter()
                    .map(Sym::new)
                    .collect::<Vec<Sym>>()
            })
            .collect();
        let score = |k: &Sym| found.get(k).copied().unwrap_or(0.0);
        // what each name reaches: the opponent's cards whose spells or abilities it changes, over the deals looked at
        let reach = (does == "keeps").then(|| Reach::of(&tree.net, name));
        let held: Map<Sym, f64> = answers
            .keys()
            .map(|k| {
                let n = match &reach {
                    Some(reach) => self.reached(reach, *k, &root, &deals),
                    None if does == "pays" => left_to_cast(&tree, &root, k),
                    None => (0..LOOKED).filter(|i| met(*k, &deals.get(*i))).count() as f64,
                };
                (*k, n)
            })
            .collect();
        let alike = answers
            .keys()
            .all(|k| round_to(score(k), 6) == round_to(score(&names[0]), 6));
        let (best, told) = match planned
            .filter(|(card, held)| found.is_empty() && *card == name && answers.contains_key(held))
        {
            Some((_, held)) => (
                held,
                format!("{held}: the name the play of {name} was made for."),
            ),
            None => {
                // between names the score does not tell apart, the one that changes the most cards of the opponent's
                let best = *first_max(answers.keys(), |k| {
                    let whose = theirs.contains(*k) || ["shrinks", "pays"].contains(&does);
                    (
                        round_to(score(k), 6),
                        planned == Some((name, **k)),
                        reach.as_ref().map_or(whose, |reach| reach.changes(**k)),
                        held[*k],
                        whose,
                        **k,
                    )
                })
                .expect("a name is offered");
                let shown: Vec<String> = ranked(&found)
                    .iter()
                    .take(4)
                    .map(|(k, v)| format!("{k} {v:+.3}"))
                    .collect();
                let told = if !alike {
                    format!(
                        "{best}: {:+.3} against no name. {}",
                        score(&best),
                        shown.join(", ")
                    )
                } else if planned == Some((name, best)) {
                    format!(
                        "{best}: every name has the same score here; it is the one the play of {name} was made for."
                    )
                } else if does == "pays" {
                    format!(
                        "{best}: every type has the same score here; it is the one of the most creatures left to cast."
                    )
                } else if does != "keeps" {
                    format!(
                        "{best}: every name has the same score here; it is the one met the most often."
                    )
                } else if held[&best] > 0.0 {
                    let mut most: Vec<(Sym, f64)> = ranked(&held);
                    most.retain(|(k, n)| *k != best && *n > 0.0);
                    let others: Vec<String> = most
                        .iter()
                        .take(3)
                        .map(|(k, n)| format!("{k} {n:.1}"))
                        .collect();
                    format!(
                        "{best}: every name has the same score here; it reaches the most cards they have or draw soon, {:.1}. {}",
                        held[&best],
                        others.join(", ")
                    )
                } else {
                    format!(
                        "{best}: every name has the same score here, and none reaches a card they have or draw soon."
                    )
                };
                (best, told)
            }
        };
        self.count("name.weighed");
        self.say(decision, best, told, ir!({"model": V5}));
        Ok(Some(answers[&best].clone()))
    }

    /// What each name adds to the net's score, over what no name leaves, on the same deals; nothing when the time was too
    /// short to play them. In a deal with no card a name reaches, its game is the one with no name. `kept`: the card of mine
    /// that keeps the name, which then changes nothing until the card it names is played (`Partie::suivie`).
    #[expect(clippy::too_many_arguments)]
    fn gains(
        &self,
        tree: &Rc<TurnTree>,
        root: &Rc<Marking>,
        names: &[Sym],
        deals: &Rc<Deals>,
        play: Play,
        met: &dyn Fn(Sym, &Rc<Tirage>) -> bool,
        decision: &Decision,
        kept: Option<Sym>,
    ) -> Map<Sym, f64> {
        let none = Sym::new(NONE);
        let plain: RefCell<Map<usize, Rc<Partie>>> = RefCell::default();
        let game = |key: Sym, deal: &Rc<Tirage>| {
            let id = Rc::as_ptr(deal) as usize;
            let held = plain.borrow().get(&id).cloned();
            let simple = held.unwrap_or_else(|| {
                let made = play(none, deal);
                plain.borrow_mut().insert(id, made.clone());
                made
            });
            if key == none || !met(key, deal) {
                return simple;
            }
            let Some(card) = kept else {
                return play(key, deal);
            };
            let net = tree.net.clone();
            Rc::new(Partie::suivie(
                &simple,
                Rc::new(move |cards| among(&key, cards)),
                Rc::new(move |m| with_name(&net, card, &key, m)),
                play(key, deal).ouvre.clone(),
            ))
        };
        let reached: Vec<Sym> = names
            .iter()
            .copied()
            .filter(|n| (0..LOOKED).any(|i| met(*n, &deals.get(i))))
            .collect();
        if reached.is_empty() {
            return zeros(names.iter().copied());
        }
        let prior = zeros([none].into_iter().chain(reached));
        let said = [(none, Sym::new("no name"))].into_iter().collect();
        let Some(means) = self.explore(
            tree,
            &prior,
            &game,
            decision,
            root,
            &said,
            None,
            Some(deals),
        ) else {
            return Map::default();
        };
        names
            .iter()
            .map(|n| {
                (
                    *n,
                    means.get(n).copied().unwrap_or(means[&none]) - means[&none],
                )
            })
            .collect()
    }

    /// The opponent's cards a name changes something for, less mine, on average over the deals looked at.
    fn reached(&self, reach: &Reach, name: Sym, root: &Marking, deals: &Rc<Deals>) -> f64 {
        let each = (0..LOOKED).map(|i| reach.cards(name, root, &deals.get(i), self.turns));
        each.sum::<f64>() / LOOKED as f64
    }

    /// The moves, a card of mine that chooses a name as it enters choosing its best one: the card is worth what that name makes
    /// it worth, played now or later (`TurnTree::noms`).
    fn best_naming(
        &self,
        tree: &Rc<TurnTree>,
        seat: &Seat,
        decision: &Decision,
        root: &Rc<Marking>,
        mut moves: Map<Sym, Line>,
    ) -> Map<Sym, Line> {
        let net = &seat.net;
        tree.noms.borrow_mut().clear();
        let places_of = |id: Sym| -> Vec<(Sym, Sym)> {
            // `dict(names)`: pairs, the last place of a name at the name's first rank
            let mut out: Map<Sym, Sym> = Map::default();
            for pair in net.transitions.need(id).told("names").items() {
                let [name, place] = pair.items() else {
                    panic!("a name and its place")
                };
                out.insert(name.py_str().into(), place.py_str().into());
            }
            out.into_iter().collect()
        };
        let naming = |line: &Line, card: Sym, name: Sym| -> Line {
            let steps: Vec<Step> = line
                .steps
                .iter()
                .map(|x| {
                    let named = net.transitions.need(x.transition).card == Some(card)
                        && places_of(x.transition).iter().any(|(n, _)| *n == name);
                    if named {
                        Step {
                            transition: sym!("{}{NAMING}{name}", x.transition),
                            ..*x
                        }
                    } else {
                        *x
                    }
                })
                .collect();
            if steps == line.steps {
                return line.clone();
            }
            let place = sym!("named:me:{card}:{name}");
            Line {
                steps,
                position: line.position.with(place, line.position.at(place) + 1.0),
                ..line.clone()
            }
        };
        let mut asked: Map<Sym, (Line, Vec<(Sym, Sym)>)> = Map::default();
        for line in moves.values().rev() {
            for x in &line.steps {
                let places = places_of(x.transition);
                if !places.is_empty() {
                    asked.insert(
                        py_name(net.transitions.need(x.transition).card),
                        (line.clone(), places),
                    );
                }
            }
        }
        let stated = matches!(decision.raw().get("statedCardNames"), Ir::Bool(true));
        for (card, (line, places)) in asked {
            let names: Vec<Sym> = places
                .iter()
                .map(|(n, _)| *n)
                .filter(|n| stated || in_sight(root, *n))
                .collect();
            let followed = |name: Sym, deal: &Rc<Tirage>| {
                let line = if name.is_empty() {
                    line.clone()
                } else {
                    naming(&line, card, name)
                };
                Rc::new(tree.suite(&line, root, deal, self.turns, false))
            };
            let met = |name: Sym, deal: &Rc<Tirage>| {
                meets(
                    tree,
                    root,
                    "keeps",
                    card,
                    &name,
                    Sym::new("opponent"),
                    deal,
                    self.turns,
                )
            };
            let deals = self.deals(decision, root);
            let found = {
                let _budget = Back(&self.budget, self.budget.get());
                self.budget
                    .set(self.budget.get() - 1000.0 * (1.0 - NAMING_SHARE) * self.left().max(0.0));
                self.gains(
                    tree,
                    root,
                    &names,
                    &deals,
                    &followed,
                    &met,
                    decision,
                    Some(card),
                )
            };
            let reach = Reach::of(net, card);
            let Some((best, _)) = first_max(found.iter(), |(k, v)| {
                (
                    round_to(**v, 6),
                    self.reached(&reach, **k, root, &deals),
                    **k,
                )
            })
            .filter(|(_, v)| **v > 0.0) else {
                continue;
            };
            *self.naming.borrow_mut() = Some((card, *best));
            let place = places
                .iter()
                .rfind(|(n, _)| n == best)
                .expect("a name has its place")
                .1;
            tree.noms.borrow_mut().insert((me(), card), place);
            moves = moves
                .iter()
                .map(|(k, li)| (*k, naming(li, card, *best)))
                .collect();
        }
        moves
    }

    /// The cards to take among those a dig shows ("look at the top five cards, put two of them into your hand"): each choice
    /// played out over the next turns, the others gone from the top of my library. None for another choice.
    fn dug(&self, decision: &Decision) -> Found<Option<Ir>> {
        let (choice, raw) = (decision.choice(), decision.raw());
        let source = mapping(mapping(raw.get("sourceCard")).get("definition")).clone();
        let asked = text(choice.get("decisionId"));
        let found = source
            .get("rules")
            .items()
            .iter()
            .enumerate()
            .find_map(|(index, rule)| {
                let takes = dig(rule)?.takes;
                let j = takes.iter().position(|take| {
                    asked == take.id || asked.ends_with(&format!(":{}", take.id))
                })?;
                Some((index, j as i64))
            });
        let shown: Vec<Sym> = choice
            .get("candidateCardInstanceIds")
            .items()
            .iter()
            .map(|i| Sym::from(i.py_str()))
            .collect();
        let Some((index, j)) =
            found.filter(|_| decision.is("resolutionChoice") && !shown.is_empty())
        else {
            return Ok(None);
        };
        self.max_ms.set(self.full_ms); // (as much as a play: what is taken is the play)
        self.begins();
        let bare = decision.bare();
        let seat = self.seat(&bare)?;
        let (tree, root) = (
            self.turn_tree(&seat, decision),
            Rc::new(seat.marking.clone()),
        );
        let dug = sym!("me:{}:{index}", source.get("name").py_str());
        let named: Map<Sym, Sym> = shown
            .iter()
            .map(|i| (*i, Sym::new(front(&py_name(card_name(decision, *i))))))
            .collect();
        let most = choice
            .find("maximum")
            .map_or(1, |n| whole(n).expect("a count"));
        let count = most.min(shown.len() as i64);
        let least = choice.find("minimum").and_then(whole).unwrap_or(count);
        let known = tree.fouilles.get(&dug).and_then(|by| by.get(&j));
        let Some(moves) = known.filter(|moves| {
            count >= 1 && shown.iter().all(|i| moves.contains_key(&Some(named[i])))
        }) else {
            return Ok(None);
        };
        let moves: Rc<Map<Sym, Move>> = Rc::new(
            named
                .values()
                .map(|n| (*n, moves[&Some(*n)].clone()))
                .collect(),
        );
        let mut options: Map<Sym, Vec<Sym>> = Map::default();
        // ("up to": taking fewer, or none, is a choice as well)
        let sets = (least.min(count)..=count).rev().flat_map(|n| {
            if n == 0 {
                vec![vec![]]
            } else {
                combinations(shown.len(), n as usize)
            }
        });
        for at in sets {
            let ids: Vec<Sym> = at.iter().map(|i| shown[*i]).collect();
            if admits(&choice, &ids) {
                let mut names: Vec<&str> = ids.iter().map(|i| named[i].as_str()).collect();
                names.sort_unstable();
                let key = if names.is_empty() {
                    Sym::new("nothing")
                } else {
                    Sym::from(names.join(" + "))
                };
                options.insert(key, ids);
            }
        }
        if options.len() < 2 {
            return Ok(None);
        }
        let all: Rc<Vec<Sym>> = Rc::new(named.values().copied().collect());
        let play = |key: Sym, deal: &Rc<Tirage>| {
            let (t, r, d, moves, all) = (
                tree.clone(),
                root.clone(),
                deal.clone(),
                moves.clone(),
                all.clone(),
            );
            let took: Vec<Sym> = options[&key].iter().map(|i| named[i]).collect();
            self.game_of(&tree, &root, move || {
                let (m, mut order) = t.melange(&r, &d);
                // the cards shown are no longer the top ones: taken, or put away
                let mut m: Marking = m
                    .iter()
                    .filter(|(p, _)| *p != *"known:me" && !p.starts_with("top:me:"))
                    .collect();
                m.set(sym!("digReq:{dug}:{j}"), took.len() as f64);
                m.set(sym!("digLeft:{dug}"), took.len() as f64);
                if took
                    .first()
                    .is_some_and(|n| moves[n].told("milled").truthy())
                {
                    // milled already: the net takes them from the library as it mills
                    for name in &took {
                        for (place, step) in [
                            (sym!("lib:me:{name}"), 1.0),
                            (Sym::new("lib:me"), 1.0),
                            (sym!("gy:me:{name}"), -1.0),
                            (Sym::new("gy:me"), -1.0),
                        ] {
                            m.set(place, pymax(0.0, m.at(place) + step));
                        }
                    }
                }
                for name in &took {
                    m = t.net.fire(&m, &moves[name]);
                }
                if moves.values().any(|t| t.told("milled").truthy()) {
                    return (t.net.settle(&m), order); // (they had left the library already)
                }
                let mine = &mut order[&me()];
                for name in all.iter() {
                    if let Some(at) = mine.iter().position(|c| c == name) {
                        mine.remove(at);
                    }
                }
                let mut left: Map<Sym, i64> = Map::default();
                all.iter().for_each(|n| *left.entry(*n).or_insert(0) += 1);
                took.iter().for_each(|n| *left.entry(*n).or_insert(0) -= 1);
                mine.extend(left.iter().flat_map(|(n, k)| (0..*k).map(|_| *n)));
                (t.net.settle(&m), order)
            })
        };
        self.count("dig.weighed");
        let names = options.keys().map(|k| (*k, sym!("Take {k}"))).collect();
        let Some(means) = self.explore(
            &tree,
            &zeros(options.keys().copied()),
            &play,
            &bare,
            &root,
            &names,
            None,
            None,
        ) else {
            return Ok(None);
        };
        let best = *first_max(means.keys(), |k| means[*k]).expect("there are options");
        let shown: Vec<String> = ranked(&means)
            .iter()
            .map(|(k, v)| format!("{v:+.2} ({k})"))
            .collect();
        self.say(
            decision,
            best,
            format!("Take {best}: {} over the next turns.", shown.join(", ")),
            ir!({"model": V5}),
        );
        Ok(Some(decision.choose_cards(&options[&best])))
    }

    /// The next card the hand was kept without.
    fn sent_down(&self, decision: &Decision, hands: &Hands) -> Found<Option<Ir>> {
        let named = |a: &Action| decision.name_for(a).map(|name| hands.named(name));
        let mut bottom = self.bottom.borrow().clone();
        if bottom.is_empty() {
            // (the hand was kept without weighing it: the card it is best without)
            let cards = Self::opening_cards(decision, hands);
            let made: &dyn Fn(&Set<Sym>) -> Found<(Rc<TurnTree>, Marking)> =
                &|hand| self.hand_tree(hand);
            self.begins();
            bottom = hands.bottom(&cards, cards.len().saturating_sub(1), made)?;
            *self.bottom.borrow_mut() = bottom.clone();
        }
        for (at, name) in bottom.iter().enumerate() {
            let action = decision
                .actions_of("bottomCard")
                .into_iter()
                .find(|a| named(a) == Some(*name));
            if let Some(action) = action {
                self.bottom.borrow_mut().remove(at);
                self.say(
                    decision,
                    action.name(),
                    format!("{name} goes to the bottom: the hand was kept without it."),
                    ir!({"model": V5}),
                );
                return Ok(Some(decision.choose(&action)));
            }
        }
        Ok(None)
    }

    /// Drops the nets of the cards seen earlier, and their tables: each new card seen makes a net, and a long game kept them
    /// all, gigabytes. The last ones stay, and the one the decision was read on.
    fn forget(&self) {
        let used = self.at.borrow().clone();
        let mut size = 0;
        let nets: Vec<_> = self
            .planner
            .nets
            .borrow()
            .iter()
            .rev()
            .map(|(k, net)| (k.clone(), net.clone()))
            .collect();
        let (small, whole): (Vec<_>, Vec<_>) = nets
            .into_iter()
            .partition(|(k, _)| k.contains(&Sym::new(AT_HAND)));
        // (a net of the cards at hand never takes the place of a whole one: the last is enough beside it)
        let alone = whole.is_empty();
        let ranked = whole.into_iter().enumerate().chain(
            small
                .into_iter()
                .enumerate()
                .map(|(i, held)| (if alone || i == 0 { i } else { KEPT_NETS }, held)),
        );
        for (back, (key, net)) in ranked {
            size += net.transitions.len();
            if back == 0
                || back < KEPT_NETS && size <= KEPT_TRANSITIONS
                || used.as_ref().is_some_and(|used| Rc::ptr_eq(used, &net))
            {
                continue;
            }
            self.planner.nets.borrow_mut().shift_remove(&key);
            if self
                .tried
                .borrow()
                .as_ref()
                .is_some_and(|tried| Rc::ptr_eq(&tried.net, &net))
            {
                later::drops(self.tried.take());
            }
            let id = net_id(&net);
            for held in [&self.planner.andor, &self.planner.across] {
                if let Some(seat) = held.borrow_mut().shift_remove(&id) {
                    seat.turned();
                    later::drops([seat]);
                }
            }
            if let Some((_, search)) = self.searches.borrow_mut().shift_remove(&id) {
                search.e.turned();
                later::drops([search]);
            }
            if let Some((_, tree)) = self.trees.borrow_mut().shift_remove(&id) {
                tree.e.turned();
                tree.turned();
                later::drops([tree]);
            }
        }
    }

    // -- the Engine checks what is stated (`Decision::deferred`)

    /// The Engine's actions for a line's first move, or for the mana to make first: the Engine pays with what taps, or
    /// sacrifices itself, for mana. The mana the line makes any other way (a card exiled from the hand) is made first, on its
    /// own; what it is for is played with it floating. A card the Engine lets me play, but not with these targets or modes,
    /// lacks no mana: nothing is given up for it.
    pub fn offered(
        &self,
        decision: &Decision,
        net: &Rc<Live>,
        steps: &[Step],
    ) -> Option<Vec<Action>> {
        self.floated.set(None);
        let actions = self
            .asked_for(decision, net, steps)
            .filter(|a| !a.is_empty());
        self.refused.set(decision.refusal());
        if actions.is_some() {
            return actions;
        }
        let step = Planner::action_step(net, steps)?;
        let given = given_mana(net, steps);
        let move_ = net.transitions.need(steps[step].transition);
        if given.is_empty() || !short_of_mana(decision, net, &move_) {
            return None;
        }
        if !self.covered(decision, net, &move_, &given) {
            self.refused.set(Some(Sym::new("lessMana")));
            self.count("mana.less");
            return None;
        }
        for made in &given {
            let t = net.transitions.need(made.transition);
            if decision.deferred() {
                sources(decision, net, &t)
                    .iter()
                    .any(|card| decision.open(card.id(), None));
            }
            if let Some(first) = self
                .planner
                .match_actions(decision, net, &t)
                .into_iter()
                .next()
            {
                self.floated.set(Some(made.transition));
                let at = steps
                    .iter()
                    .position(|s| s.transition == made.transition)
                    .expect("it is one of the line's");
                self.after
                    .borrow_mut()
                    .insert(first.id(), (net.clone(), once_less(steps, at)));
                self.count("mana.first");
                return Some(vec![first]);
            }
        }
        None
    }

    /// Whether the mana the Engine offers pays for the move: my pool, what each untapped permanent makes, and what the line gives
    /// up (`given`). What the net read wrong (a land that lost its abilities) would leave the move unpaid, and a card given up
    /// for nothing. An ability that costs mana is one the Engine may not offer yet: the net's is read.
    fn covered(&self, decision: &Decision, net: &Rc<Live>, move_: &Move, given: &[Step]) -> bool {
        let offered = |card: &Card| {
            // (the Engine's id is that of the turn's first priority again at each step)
            let here = Some(sym!("{}:{}", decision.request_id, spot(decision)));
            if self.makes.borrow().0 != here {
                *self.makes.borrow_mut() = (here, Map::default());
            }
            let known = self.makes.borrow().1.get(&card.id()).cloned();
            let made = known.unwrap_or_else(|| {
                // (opened once a decision: the Engine counts the rounds)
                if decision.deferred() {
                    decision.open(card.id(), None);
                }
                let made: Vec<Action> = decision
                    .actions()
                    .into_iter()
                    .filter(|a| a.card_instance_id() == Some(card.id()) && !mana_made(a).is_empty())
                    .collect();
                self.makes.borrow_mut().1.insert(card.id(), made.clone());
                made
            });
            decision.narrowed(&made)
        };
        let free = |a: &Action| ManaMade {
            symbols: mana_made(a),
            cost: vec![],
            generic: 0,
        };
        let marking = if self.at.borrow().is_some() {
            self.at_marking.borrow().clone()
        } else {
            Marking::new()
        };
        let player = decision
            .game
            .player(decision.player_id)
            .cloned()
            .unwrap_or(Ir::Null);
        let mut sources: Vec<Vec<ManaMade>> = player
            .get("manaPool")
            .items()
            .iter()
            .map(|m| if m.is_map() { m.get("symbol") } else { m })
            .map(|symbol| {
                vec![ManaMade {
                    symbols: vec![Sym::from(symbol.py_str())],
                    cost: vec![],
                    generic: 0,
                }]
            })
            .collect();
        let mut taken: Set<Sym> = Set::default();
        for step in given {
            let t = net.transitions.need(step.transition);
            let wanted = names(acting_card(net, &t));
            let copies: Vec<Card> = ["hand", "battlefield"]
                .iter()
                .flat_map(|zone| decision.game.my_zone(zone))
                .filter(|c| meet(&names(Some(c.name())), &wanted) && !taken.contains(&c.id()))
                .collect();
            if (copies.len() as i64) < step.times {
                return false;
            }
            for card in &copies[..step.times.max(0) as usize] {
                taken.insert(card.id());
                sources.push(
                    self.planner
                        .match_actions(&offered(card), net, &t)
                        .iter()
                        .map(free)
                        .collect(),
                );
            }
        }
        let abilities: Vec<Move> = net
            .transitions
            .values()
            .filter(|t| t.is("mana") && t.side == move_.side && !t.told("convoke").truthy())
            .cloned()
            .collect();
        let side = py_name(move_.side);
        let mut rich = marking.clone();
        rich.set(sym!("mana:{side}"), 99.0);
        for colour in ["W", "U", "B", "R", "G", "C"] {
            rich.set(sym!("mana:{side}:{colour}"), 99.0);
        }
        for card in decision.game.my_zone("battlefield") {
            if card.tapped() || taken.contains(&card.id()) {
                continue;
            }
            let (shown, called) = (offered(&card), names(Some(card.name())));
            // each ability of its own: what it costs, and whether it gives something else up
            let own: Vec<(&Move, ManaMade, bool)> = abilities
                .iter()
                .filter(|t| meet(&names(acting_card(net, t)), &called))
                .map(|t| {
                    let (cost, generic) = mana_cost(t, &marking);
                    (
                        t,
                        ManaMade {
                            symbols: symbols(t),
                            cost,
                            generic,
                        },
                        !given_mana(net, &[Step::new(t.id)]).is_empty(),
                    )
                })
                .collect();
            let costs = |made: &ManaMade| !made.cost.is_empty() || made.generic != 0;
            let apart: Set<Sym> = own
                .iter()
                .filter(|(_, made, gives)| costs(made) || *gives)
                .flat_map(|(t, ..)| self.planner.match_actions(&shown, net, t))
                .map(|a| a.id())
                .collect();
            let mut makes: Vec<ManaMade> = shown
                .actions()
                .iter()
                .filter(|a| !apart.contains(&a.id()))
                .map(free)
                .collect();
            makes.extend(
                own.into_iter()
                    .filter(|(t, made, gives)| costs(made) && !gives && net.enabled(&rich, t))
                    .map(|(_, made, _)| made),
            );
            sources.push(makes);
        }
        let (cost, generic) = mana_cost(move_, &marking);
        pays(&cost, generic, sources)
    }

    /// The Engine's actions for a line's first move: its card is opened first when nothing is listed.
    fn asked_for(
        &self,
        decision: &Decision,
        net: &Rc<Live>,
        steps: &[Step],
    ) -> Option<Vec<Action>> {
        let listed = || self.planner.action_for(decision, net, steps);
        let step = if decision.deferred() {
            Planner::action_step(net, steps)
        } else {
            None
        };
        let Some(move_) = step
            .map(|i| net.transitions.need(steps[i].transition))
            .filter(|t| !PASSES.iter().any(|k| t.is(k)))
        else {
            return listed();
        };
        for card in sources(decision, net, &move_) {
            self.count("stated");
            if decision.open(card.id(), Some(&stated(&move_, card.raw()))) {
                if let Some(actions) = listed().filter(|a| !a.is_empty()) {
                    return Some(actions);
                }
                self.count("stated.otherwise");
            } else {
                self.count(&format!("stated.{}", py_name(decision.refusal())));
            }
            if !decision.deferred() {
                return listed();
            }
        }
        None
    }

    /// What the line's first move is to the Engine (a key: lines with the same one are one move) and its name; None when the
    /// Engine does not offer it. With nothing listed, the net's own move.
    fn move_of(&self, decision: &Decision, net: &Rc<Live>, line: &Line) -> Option<(Sym, Sym)> {
        let Some(at) = Planner::action_step(net, &line.steps) else {
            return Some((Sym::new("pass"), Sym::new("Pass")));
        };
        let key = || {
            let t = net.transitions.need(line.steps[at].transition);
            let base = Sym::new(t.id.as_str().split('~').next().unwrap_or(""));
            // (an Equipment moved to another creature is another move)
            let aim = line.steps[at + 1..]
                .iter()
                .map(|s| net.transitions.need(s.transition))
                .take_while(|u| u.is("attach"))
                .fold(base, |key, u| sym!("{key}>{}", u.id));
            (aim, if t.label.is_empty() { t.id } else { t.label })
        };
        if decision.deferred() {
            return Some(key());
        }
        let first = self
            .planner
            .action_for(decision, net, &line.steps)
            .and_then(|actions| actions.first().map(|a| (a.id(), a.name())));
        let made = |s: &Step| {
            !self
                .planner
                .match_actions(decision, net, &net.transitions.need(s.transition))
                .is_empty()
        };
        first.or_else(|| given_mana(net, &line.steps).iter().any(made).then(key)) // (its mana is made first)
    }

    /// The cards of my hand that stay in play (with their kind) and that no line starts with, each name once; a card with an X
    /// the net pays is left to its lines.
    fn unlined(&self, decision: &Decision, seat: &Seat, lines: &[Line]) -> Vec<(Card, Sym)> {
        let net = &seat.net;
        let mut known: Set<Sym> = Set::default();
        for line in lines {
            if let Some(at) = Planner::action_step(net, &line.steps) {
                known.extend(names(acting_card(
                    net,
                    &net.transitions.need(line.steps[at].transition),
                )));
            }
        }
        for t in net
            .transitions
            .values()
            .filter(|t| t.of("me") && t.provenance.has("x"))
        {
            known.extend(names(acting_card(net, t)));
        }
        let mut out: Map<Sym, (Card, Sym)> = Map::default();
        for card in decision.game.my_zone("hand") {
            let name = card.name();
            if let Some(kind) = kind_of(net, &name).filter(|_| !meet(&names(Some(name)), &known)) {
                out.entry(name).or_insert((card, kind));
            }
        }
        out.into_values().collect()
    }

    /// `unread` when nothing is listed: only the cards that may be worth more than `floor` are opened.
    fn unread_offered(
        &self,
        decision: &Decision,
        seat: &Seat,
        marking: &Marking,
        lines: &[Line],
        idle: f64,
        floor: f64,
    ) -> Option<(f64, Vec<Action>)> {
        let mut bounds: Vec<(f64, Card)> = self
            .unlined(decision, seat, lines)
            .into_iter()
            .map(|(card, kind)| (idle + self.worth(seat, marking, kind), card))
            .collect();
        bounds.sort_by(|a, b| b.0.partial_cmp(&a.0).expect("a value"));
        let mut best: Option<(f64, Sym, Sym)> = None;
        let least = |best: &Option<(f64, Sym, Sym)>| best.map_or(floor, |b| b.0);
        for (bound, card) in bounds {
            if bound <= least(&best) || !decision.deferred() {
                break;
            }
            if !decision.open(card.id(), None) {
                continue;
            }
            for action in decision
                .actions()
                .iter()
                .filter(|a| a.is("castSpell") || a.is("playLand"))
            {
                let value = bound - self.paid_loss(decision, seat, action, marking);
                if value > least(&best) {
                    best = Some((value, card.id(), action.name()));
                }
            }
        }
        let (value, card, label) = best?;
        decision.open(card, None);
        Some((
            value,
            decision
                .actions()
                .into_iter()
                .filter(|a| a.name() == label)
                .collect(),
        ))
    }

    // -- my moves

    /// `_found`: the plan's point, but in a main phase of mine that was not weighed yet: a plan made at upkeep, at the draw or
    /// in their turn was read before the card drawn and in little time, so it does not choose what I play. Nor does it choose
    /// who attacks and who blocks.
    pub fn found(&self, decision: &Decision, seat: &Seat) -> Option<Rc<Point>> {
        let here = (decision.game.turn(), decision.game.step());
        if decision.is("attackers") || decision.is("blockers") {
            if self.has_plan() {
                self.lost("combat");
            }
            return None;
        }
        if decision.is("priority")
            && here.1.contains("Main")
            && decision.game.is_my_turn()
            && *self.looked.borrow() != Some(here)
        {
            if self.has_plan() {
                self.lost("main");
            }
            return None;
        }
        self.found_planned(decision, seat)
    }

    /// `_read_on`: `read` weighs the lines for so many seconds.
    pub fn read_on(
        &self,
        read: &dyn Fn(f64) -> Choice,
        seconds: f64,
        decision: &Decision,
        seat: &Seat,
    ) -> Choice {
        let marking = &seat.marking;
        if decision.is("attackers") || decision.is("blockers") {
            let holdings = self.holdings(decision, &seat.net, marking);
            let search = self.search(&seat.net, &seat.andor);
            let _timed = self.counting(&search.e);
            return CombatSearch::new(search.clone()).choose(
                marking,
                holdings.as_ref(),
                decision.is("blockers"),
                seconds,
            );
        }
        let main = decision.game.step().contains("Main");
        if main {
            *self.looked.borrow_mut() = Some((decision.game.turn(), decision.game.step()));
        }
        let search = self.search(&seat.net, &seat.andor);
        // (what a card asks for later is told by the turns to come, whatever the step: they are played out)
        let owes = search.e.has_debts()
            && decision.is("priority")
            && self.offers_debt(&search.e, &seat.net, marking);
        if !decision.is("priority") || !owes && (self.max_ms.get() < self.full_ms || !main) {
            let choice = self.perished(read(seconds), decision, seat, marking);
            return at_once(&search.e, seat, choice);
        }
        let choice = self.perished(
            read((FIRST_SHARE * seconds).min(FIRST_SECONDS)),
            decision,
            seat,
            marking,
        );
        let choice = self.answerable(choice, decision, seat, marking);
        let choice = at_once(&search.e, seat, choice);
        if choice.best.as_ref().is_some_and(Line::unproved) {
            self.count("sure.refused"); // (all that was read of it wins, not all was read: it is weighed as any other)
        }
        if choice
            .best
            .as_ref()
            .is_some_and(|best| best.sure && best.value >= 1.0 - EPS)
        {
            self.count("sure.won");
            return choice; // (won this turn whatever they may hold: nothing is better)
        }
        let again = |left: f64| {
            if left > 0.0 {
                let more = read(left);
                if more.best.is_some() && more.passes >= choice.passes {
                    return more;
                }
            }
            choice.clone()
        };
        attempt(|| self.followed(&choice, decision, seat, marking, &again)).unwrap_or_else(
            |error| {
                self.note(error); // the two-turn values stand
                self.count("tree.error");
                choice.clone()
            },
        )
    }

    /// `choice` with no win called sure when the other player may counter a spell of it: the answers were read once the line was
    /// played, not on the way. It is weighed as any other.
    fn answerable(
        &self,
        mut choice: Choice,
        decision: &Decision,
        seat: &Seat,
        marking: &Marking,
    ) -> Choice {
        if !choice.lines.iter().any(|line| line.sure && line.plays > 0) {
            return choice;
        }
        let tree = self.turn_tree(seat, decision);
        let deal = self.deals(decision, marking).get(0);
        let (dealt, _) = tree.melange(marking, &deal);
        for line in choice.lines.iter_mut().chain(&mut choice.best) {
            if !line.sure || line.plays <= 0 {
                continue;
            }
            // (no time to read it: nothing says it is safe)
            let stopped = catching(|| tree.peut_etre_contree(&dealt, &line.steps));
            if stopped.unwrap_or_else(|stop| match stop {
                Stop::OutOfTime => true,
                stop => raise(stop),
            }) {
                self.count("sure.answerable");
                line.sure = false;
                line.unread = true;
            }
        }
        choice
    }

    /// A move that is there again once it has resolved, played until it wins: a line like another, longer than those the turn's
    /// search reads; its answers are read by the playouts.
    fn repeated(
        &self,
        decision: &Decision,
        tree: &TurnTree,
        root: &Marking,
        growing: &mut Vec<Growing>,
    ) -> Option<Line> {
        if !decision.is("priority") || decision.game.raw.get("stack").truthy() {
            return None;
        }
        let until = self.now() + REPEAT_SHARE * self.left();
        let more = || self.counted.is_some() || self.now() < until;
        let (found, grows) = repeated_or_growing(&tree.net, root, me(), Effort::default(), &more);
        *growing = grows;
        let found = found?;
        // (a first element with no move of mine is an answer to what waits: not here, the stack is empty)
        let steps: Vec<Step> = found
            .line
            .iter()
            .flatten()
            .map(|id| Step::new(*id))
            .collect();
        let mut end = root.clone();
        for step in &steps {
            let t = tree.net.transitions.need(step.transition);
            end = tree.net.settle(&tree.net.try_fire(&end, &t)?);
        }
        self.count("repeat.found");
        self.repeats.set(true);
        let first = found.line.first()?;
        let first = tree
            .net
            .transitions
            .need(first[move_at(&tree.net, first)?])
            .label;
        let label = sym!("{first}, {} times", found.line.len());
        let line = Line {
            value: 1.0,
            plays: found.line.len() as i64,
            weighed: true,
            ..Line::new(steps, end, label)
        };
        self.scripts
            .borrow_mut()
            .push(Script::repeated(decision, label, found.line));
        Some(line)
    }

    /// Whether a card in my hand asks its player for something later, or loses it the game.
    fn offers_debt(&self, e: &WinShare, net: &Live, marking: &Marking) -> bool {
        net.transitions.values().any(|t| {
            t.is("cast")
                && t.side == Some(me())
                && t.inputs
                    .iter()
                    .any(|(p, _)| p.starts_with("hand:me:") && marking.at(*p) >= 1.0)
                && e.makes_debt(t)
        })
    }

    /// `choice` with the moves that leave nothing but cards spent, once this step is over, valued as the pass they are otherwise
    /// the same as: what they would have paid for later is lost, what the graveyard gains counts. In a main phase of mine what
    /// they make may still be used: the turn's own search and the playouts tell.
    fn perished(
        &self,
        choice: Choice,
        decision: &Decision,
        seat: &Seat,
        marking: &Marking,
    ) -> Choice {
        let mine = decision.game.is_my_turn() && decision.game.step().contains("Main");
        if !decision.is("priority") || mine || choice.lines.is_empty() {
            return choice;
        }
        let read = catching(|| {
            let tree = self.turn_tree(seat, decision);
            tree.compte(marking);
            let held: Vec<&Line> = choice
                .lines
                .iter()
                .filter(|li| waits(&seat.net, li))
                .collect();
            let mut changed = false;
            let lines: Vec<Line> = choice
                .lines
                .iter()
                .map(|line| {
                    if waits(&seat.net, line) || attacks(&seat.net, line) {
                        return line.clone();
                    }
                    let lost = held.iter().find_map(|idle| {
                        tree.pour_rien(marking, &line.position, or_root(&idle.position, marking))
                            .map(|lost| (idle, lost))
                    });
                    let Some((idle, lost)) = lost else {
                        return line.clone();
                    };
                    self.count("perished");
                    let new = Line {
                        value: idle.value + lost,
                        weighed: idle.weighed,
                        sure: idle.sure,
                        unread: idle.unread,
                        ..line.clone()
                    };
                    changed |= new.value != line.value
                        || new.weighed != line.weighed
                        || new.sure != line.sure;
                    new
                })
                .collect();
            changed.then_some(lines)
        });
        match read {
            Ok(Some(lines)) => {
                let best = Some(first_line(
                    &lines,
                    marking,
                    &Set::default(),
                    &Set::default(),
                ));
                Choice {
                    lines,
                    best,
                    ..choice
                }
            }
            Ok(None) | Err(Stop::OutOfTime) => choice,
            Err(stop) => raise(stop),
        }
    }

    fn followed(
        &self,
        choice: &Choice,
        decision: &Decision,
        seat: &Seat,
        marking: &Marking,
        again: &dyn Fn(f64) -> Choice,
    ) -> Choice {
        let net = &seat.net;
        let tree = self.turn_tree(seat, decision);
        let root = Rc::new(marking.clone());
        self.stand(decision, &root);
        let given = choice;
        // (looked for first, with all the time there is: the win it finds is a fact, what follows is weighed)
        let mut growing = vec![];
        let repeated = self.repeated(decision, &tree, &root, &mut growing);
        let sought = self.win_sought(&tree, decision, &root);
        let all_in = self.all_in(&tree, decision, &root);
        let mut choice = if decision.game.step().contains("Main") {
            self.every_move(choice, &tree, seat, &root)
        } else {
            choice.clone()
        };
        if let Some(game) = all_in.as_ref().and_then(|a| a.sure.as_ref()) {
            // what wins with nothing drawn is a line like another, its answers read by the playouts
            let steps = game.steps.clone().unwrap_or_default();
            let end: Marking = game.ends[0]
                .iter()
                .map(|(p, v)| (p, v - game.dealt.at(p)))
                .filter(|(_, v)| *v > 0.0)
                .collect();
            let label = tree.e.label(&steps);
            choice.lines.push(Line {
                value: 1.0,
                plays: game.path.len() as i64,
                weighed: true,
                ..Line::new(steps, end, label)
            });
        }
        // (worth what it is if they counter as often as their cards allow, until its playouts say it)
        if tree.gain_trouve(&root)
            && let Some((steps, end, plays, value)) =
                tree.ligne_gagnante(&root, &self.deals(decision, &root).get(0).0)
        {
            let label = tree.e.label(&steps);
            choice.lines.push(Line {
                value,
                plays: plays as i64,
                weighed: true,
                ..Line::new(steps, end, label)
            });
        }
        choice.lines.extend(repeated);
        let dug = if self.scripts.borrow().is_empty() {
            self.dig_found(decision, &tree, &root)
        } else {
            None
        };
        let dug = self.repetition(dug, &tree, &root, decision);
        if dug.as_ref().is_some_and(|dug| dug.won >= 1.0) {
            // (it always wins: nothing is worth more, and nothing else is weighed)
            self.count("dig.certain");
            return self.dug_for(choice, dug.as_ref(), net);
        }
        if self.scripts.borrow().is_empty() && !growing.is_empty() {
            let waiting = choice
                .lines
                .iter()
                .filter(|li| waits(net, li))
                .map(|li| li.value);
            let idle = first_max(waiting, |v| *v).unwrap_or(choice.standing);
            choice
                .lines
                .extend(self.grown_lines(decision, &tree, &root, &growing, idle));
        }
        let mut moves: Map<Sym, Line> = Map::default();
        let mut called: Map<Sym, Sym> = Map::default();
        // v3.2 stops at the moves two turns cannot make better than its best one: over four turns they may be
        let at_best = index_of(&choice.lines, choice.best.as_ref());
        let mut ordered: Vec<(bool, (f64, f64), &Line)> = choice
            .lines
            .iter()
            .enumerate()
            .map(|(i, li)| (li.weighed || at_best == Some(i), Choice::rank(li), li))
            .collect();
        ordered.sort_by(|a, b| (b.0, b.1).partial_cmp(&(a.0, a.1)).expect("a value"));
        for (_, _, line) in ordered {
            let Some((key, name)) = self.move_of(decision, net, line) else {
                continue;
            }; // (the Engine does not offer it)
            let key = if self.grows(line) {
                sym!("{key}#{}", line.label)
            } else {
                key
            };
            moves.entry(key).or_insert_with(|| line.clone());
            called.entry(key).or_insert(name);
        }
        let moves = self.from_exile(decision, &tree, &root, moves, &mut called);
        let moves = self.best_naming(&tree, seat, decision, &root, moves);
        // of a move's numbers (an X), those that change nothing in kind come after every other move
        let held: Vec<Line> = moves.values().cloned().collect();
        let later = self.put_off(&tree, seat, &held, &root);
        let (first, last): (Vec<_>, Vec<_>) = moves
            .into_iter()
            .enumerate()
            .partition(|(i, _)| !later.contains(i));
        let moves: Rc<Map<Sym, Line>> = Rc::new(
            first
                .into_iter()
                .chain(last)
                .map(|(_, held)| held)
                .collect(),
        );
        let most = ((self.left() / self.cost.get() / LEAST as f64).trunc() as i64)
            .min(CANDIDATES as i64)
            .max(2) as usize;
        let kept: Vec<Sym> = moves.keys().copied().take(most).collect();
        if kept.len() < 2 {
            let choice = if choice.cut {
                again(self.left())
            } else {
                choice
            };
            return self.dug_for(choice, dug.as_ref(), net);
        }
        let idle: RefCell<Map<usize, Rc<Partie>>> = RefCell::default(); // by deal, the game where nothing is played this turn
        let pass = Sym::new("pass");
        let passes = kept.contains(&pass);
        let play = |key: Sym, deal: &Rc<Tirage>| {
            // (a pass is followed to the end of the turn: its cards are kept for a later one)
            if !passes {
                return Rc::new(tree.suite(&moves[&key], &root, deal, self.turns, false));
            }
            let id = Rc::as_ptr(deal) as usize;
            let held = idle.borrow().get(&id).cloned();
            let still = held.unwrap_or_else(|| {
                let made = Rc::new(tree.suite(&moves[&pass], &root, deal, self.turns, true));
                idle.borrow_mut().insert(id, made.clone());
                made
            });
            if key == pass {
                return still;
            }
            let game = tree.suite(&moves[&key], &root, deal, self.turns, false);
            Rc::new(Partie::depense(&still, game.ouvre.clone()))
        };
        let prior: Map<Sym, f64> = kept.iter().map(|k| (*k, moves[k].value)).collect();
        let steps: Map<Sym, Vec<Step>> =
            kept.iter().map(|k| (*k, moves[k].steps.clone())).collect();
        let means = self.explore(
            &tree,
            &prior,
            &play,
            decision,
            &root,
            &called,
            Some(&steps),
            None,
        );
        if sought == Etat::Ouvert && tree.gain_trouve(&root) {
            // (found while the moves were played out: its first move is weighed with it)
            self.count("win.late");
            return self.followed(given, decision, seat, marking, again);
        }
        let Some(means) = means else {
            self.count("tree.short");
            choice.lines = self.no_way_back(&tree, &root, choice.lines);
            let best = Some(first_line(
                &choice.lines,
                &root,
                &drops(net, &choice.lines),
                &wins_later(&tree.e, net, &root, &choice.lines),
            ));
            let lines = moves.values().cloned().collect();
            let choice = self.gone_for(
                Choice { best, ..choice },
                lines,
                all_in.as_ref(),
                &tree,
                &root,
                decision,
            ); // (the scores so far)
            return self.dug_for(choice, dug.as_ref(), net);
        };
        // a move that was not followed keeps its first score, on the playouts' scale
        let values = |of: Vec<f64>| exact::mean(&of);
        let moved =
            values(means.values().copied().collect()) - values(prior.values().copied().collect());
        let lines: Vec<Line> = moves
            .iter()
            .map(|(k, li)| match means.get(k) {
                Some(mean) => Line {
                    value: *mean,
                    weighed: true,
                    ..li.clone()
                },
                None => Line {
                    value: li.value + moved,
                    ..li.clone()
                },
            })
            .collect();
        let lines = self.no_way_back(&tree, &root, lines);
        let best = Some(first_line(
            &lines,
            &root,
            &drops(net, &lines),
            &wins_later(&tree.e, net, &root, &lines),
        ));
        let choice = self.gone_for(
            Choice {
                lines: lines.clone(),
                best,
                ..choice
            },
            lines,
            all_in.as_ref(),
            &tree,
            &root,
            decision,
        );
        self.dug_for(choice, dug.as_ref(), net)
    }

    /// The moves, and beside each one that casts a card from my hand the same with its copy in exile that I may play: that one
    /// is lost if it waits, the other is not. What follows is the same, so their playouts tell the copies apart, not how far
    /// each line was searched.
    fn from_exile(
        &self,
        decision: &Decision,
        tree: &Rc<TurnTree>,
        root: &Marking,
        moves: Map<Sym, Line>,
        called: &mut Map<Sym, Sym>,
    ) -> Map<Sym, Line> {
        let mut out: Map<Sym, Line> = Map::default();
        for (key, line) in &moves {
            if let Some(twin) = exiled_twin(tree, root, line)
                && let Some((other, name)) = self.move_of(decision, &tree.net, &twin)
                && other != *key
                && moves.get(&other).is_none_or(|own| twin.value > own.value)
            {
                called.entry(other).or_insert(name);
                out.entry(other).or_insert(twin);
            }
            out.entry(*key).or_insert_with(|| line.clone());
        }
        out
    }

    /// Notes the position of this decision among those of the turn.
    fn stand(&self, decision: &Decision, root: &Marking) {
        let mut stood = self.stood.borrow_mut();
        if stood.0 != decision.game.turn() {
            *stood = (decision.game.turn(), Set::default());
        }
        stood.1.insert(stood_at(root));
    }

    /// The lines, a first move that only leads back to a position this turn was already at being worth no more than waiting:
    /// all that can be done from there can be done without it. One that changes nothing before others that do is left out, the
    /// others keep their value. A move that changes anything (a card milled, a counter, a
    /// trigger) leads somewhere else and keeps its value.
    fn no_way_back(&self, tree: &TurnTree, root: &Marking, lines: Vec<Line>) -> Vec<Line> {
        let net = &tree.net;
        let idle = lines.iter().filter(|li| waits(net, li)).map(|li| li.value);
        let Some(idle) = first_max(idle, |v| *v) else {
            return lines;
        };
        // (as good as waiting is not enough when both win: a move that leads back would be made for ever)
        let sure = idle > OPEN + EPS;
        let back = if sure { idle - 2.0 * WAITED } else { idle };
        let stood = self.stood.borrow();
        let here = stood_at(root);
        lines
            .into_iter()
            .map(|mut li| {
                while (li.value > idle || sure && li.value >= idle)
                    && let Some((there, made)) = after_first(net, root, &li.steps)
                {
                    let there = stood_at(&there);
                    if !stood.1.contains(&there) {
                        break;
                    }
                    self.count("line.back");
                    let rest = li.steps[made..].to_vec();
                    if there != here || !rest.iter().any(|s| is_play(net, s.transition)) {
                        return Line { value: back, ..li };
                    }
                    // (what follows it is played from here as well)
                    li = Line {
                        label: tree.e.label(&rest),
                        steps: rest,
                        plays: li.plays - 1,
                        ..li
                    };
                }
                li
            })
            .collect()
    }

    /// `choice` with the moves worth more as the first of a turn played to its end (`all_in`) than for what they do: only that
    /// move is planned, the turn is weighed again after it. Passing is worth going for it next turn, when more.
    fn gone_for(
        &self,
        choice: Choice,
        mut lines: Vec<Line>,
        all_in: Option<&AllIn>,
        tree: &Rc<TurnTree>,
        root: &Marking,
        decision: &Decision,
    ) -> Choice {
        let Some(all_in) = all_in.filter(|_| !lines.is_empty()) else {
            return choice;
        };
        let net = &tree.net;
        let begins = |line: &Line| {
            line.steps
                .iter()
                .map(|s| s.transition)
                .find(|id| is_play(net, *id))
        };
        let begun: Set<Sym> = lines.iter().filter_map(begins).collect();
        let waiting = lines
            .iter()
            .find(|line| waits(net, line))
            .map(|line| line.value)
            .unwrap_or_else(|| {
                first_min(lines.iter().map(|line| line.value), |v| *v).expect("there are lines")
            });
        // (a first move no line starts with: worth no more than waiting, but for the turn it starts)
        for (first, (steps, after)) in &all_in.firsts {
            if !begun.contains(first) {
                let line = Line {
                    value: waiting,
                    plays: 1,
                    weighed: true,
                    ..Line::new(steps.clone(), after.clone(), tree.e.label(steps))
                };
                if self.move_of(decision, net, &line).is_some() {
                    lines.push(line);
                }
            }
        }
        let mut any = false;
        let new: Vec<Line> = lines
            .iter()
            .map(|line| {
                let first = begins(line);
                let ((value, odds, games), steps, position) = if waits(net, line) {
                    (all_in.next_turn(line.value), &line.steps, &line.position)
                } else if let Some((first, (steps, after))) =
                    first.and_then(|first| all_in.firsts.get_key_value(&first))
                {
                    (all_in.this_turn(*first, line.value), steps, after)
                } else {
                    return line.clone();
                };
                if games == 0 || value <= line.value {
                    return line.clone();
                }
                any = true;
                let (what, when) = if first.is_some() {
                    (tree.e.label(steps), "this")
                } else {
                    (Sym::new("nothing now"), "next")
                };
                let told = sym!(
                    "{what}, then everything {when} turn: won {} of {games} games",
                    percent(odds)
                );
                Line {
                    value,
                    plays: i64::from(first.is_some()),
                    weighed: true,
                    ..Line::new(steps.clone(), position.clone(), told)
                }
            })
            .collect();
        if !any {
            return choice;
        }
        self.count("allIn.scored");
        let new = self.no_way_back(tree, root, new);
        let best = Some(first_line(
            &new,
            root,
            &drops(net, &new),
            &wins_later(&tree.e, net, root, &new),
        ));
        Choice {
            lines: new,
            best,
            ..choice
        }
    }

    /// Looks for a line that wins this turn, with the first part of the time.
    fn win_sought(&self, tree: &Rc<TurnTree>, decision: &Decision, root: &Marking) -> Etat {
        let e = &*tree.e;
        tree.gains.active(self.seeks.get());
        if !self.seeks.get()
            || !decision.game.step().contains("Main")
            || !decision.game.is_my_turn()
            || e.where_(root).0 != Some(me())
        {
            return Etat::Ferme;
        }
        *tree.root.borrow_mut() = Rc::new(root.clone());
        tree.compte(root);
        tree.melange(root, &Tirage::default());
        self.sought.set(0);
        let timed = Timed(e);
        e.sides.begins(self.counted.is_none());
        e.deadline
            .set(Some(self.now() + self.left().max(0.0) * WIN_SHARE));
        let seat = e.seat(me());
        let read = catching(|| {
            if tree.hors_de_portee(root, true) {
                tree.gains.active(false); // (nor in the playouts: whatever they draw, this turn is not won)
                self.count("win.out_of_reach");
                return Etat::Ferme;
            }
            loop {
                let state = tree.cherche_gain(&seat, root, PAR_VISITE);
                if state != Etat::Ouvert || !self.may_seek() {
                    return state;
                }
            }
        });
        drop(timed);
        let state = match read {
            Ok(state) => state,
            Err(Stop::OutOfTime) => Etat::Ouvert,
            Err(stop) => raise(stop),
        };
        self.count(match state {
            Etat::Gagne => "win.found",
            Etat::Ferme => "win.none",
            Etat::Ouvert => "win.open",
        });
        state
    }

    /// Goes on with it, within the time of the playouts. False once it is found or there is no more work to do.
    fn win_goes_on(&self, tree: &Rc<TurnTree>, root: &Marking) -> bool {
        self.may_seek() && tree.cherche_gain(&tree.e.seat(me()), root, PAR_VISITE) == Etat::Ouvert
    }

    /// Whether the work of the decision leaves positions to read; by the clock, the deadline says it.
    fn may_seek(&self) -> bool {
        self.sought.set(self.sought.get() + PAR_VISITE as i64);
        self.counted.is_none_or(|c| self.sought.get() < c.readings)
    }

    /// This turn played to its end, everything played: the mana first, then what draws (`TurnTree::fougue`), each game on its own
    /// deal; and the same of my next turn, when nothing is played in this one. What a game won or lost teaches of the way to
    /// play it serves the next ones, and the next decisions of the turn. None when no game of this turn was won: the turn is
    /// worth what its moves are. A game of the last decision that came through this very position is one of this one's: only what
    /// it did from here counts.
    fn all_in(
        &self,
        tree: &Rc<TurnTree>,
        decision: &Decision,
        root: &Rc<Marking>,
    ) -> Option<AllIn> {
        if tree.e.where_(root).0 != Some(me()) || !decision.game.is_my_turn() {
            return None;
        }
        let turn = (Rc::as_ptr(tree) as usize, decision.game.turn());
        if self.gone.get() != turn {
            self.gone.set(turn);
            *tree.bras.borrow_mut() = Default::default();
            self.deal.set(0);
            self.went.borrow_mut().clear();
        }
        let deals = self.deals(decision, root);
        let mut now: Map<Sym, Ways> = Map::default();
        let mut later = Ways::default();
        let (began, left) = (self.now(), self.left().max(0.0));
        let before = self.deal.get(); // (other deals than those of the turn's last decisions)
        let mut spent = [0.0_f64, 0.0]; // (next turn's, this one's)
        tree.compte(root);
        let (mut played, mut won, mut near) = (0_usize, 0_i64, 0.0_f64);
        tree.presse.set(true);
        let _hurried = Hurried(tree);
        let mut went = self.through(root);
        // (a way to play is judged on what it did from here)
        for ways in tree.bras.borrow_mut().iter_mut() {
            for way in ways.iter() {
                let of = || went.iter().filter(|game| Rc::ptr_eq(&game.way, way));
                way.parties.set(of().count() as i64);
                way.gagnees.set(of().filter(|game| game.won).count() as i64);
            }
            ways.retain(|way| way.parties.get() != 0);
        }
        for game in &went {
            now.entry(game.path[0].1)
                .or_default()
                .add(&game.way, (ended(tree, root, game), game.won));
            won += i64::from(game.won);
            near = if game.won {
                1.0
            } else {
                pymax(near, tree.pres(&game.ends[0]))
            };
        }
        tally(&self.value_counters, "allIn.kept", went.len() as i64);
        let e = &*tree.e;
        let timed = Timed(e);
        e.sides.begins(self.counted.is_none());
        let read = catching(|| {
            while self.counted.is_none_or(|c| (played as i64) < c.all_in) {
                let here = won == 0 || spent[1] <= spent[0]; // (nothing to wait for as long as nothing wins)
                e.deadline.set(Some(
                    began + left * ALL_IN_SHARE * 2.0 * pymax(near, 1.0 / (went.len() + 2) as f64),
                ));
                let start = self.now();
                let deal = deals.get(before + played);
                let (t, r, d) = (tree.clone(), root.clone(), deal.clone());
                let opens: Ouvre = Rc::new(move || t.melange(&r, &d));
                let turns = Partie::new(tree, root.clone(), opens, if here { 1 } else { 3 }, !here);
                turns.fonce.set(Some(if here { 0 } else { 2 }));
                while turns.avance() {}
                played += 1;
                spent[usize::from(here)] += if self.counted.is_some() {
                    1.0
                } else {
                    self.now() - start
                };
                let end = turns
                    .bouts
                    .borrow()
                    .last()
                    .cloned()
                    .expect("a turn was played");
                let win = e.result(&end, me()) == Some(1.0);
                let game = Played {
                    dealt: deal.0.clone(),
                    path: tree.chemin.borrow().clone(),
                    ends: [Some(end.clone()), tree.arret.borrow().clone()]
                        .into_iter()
                        .flatten()
                        .collect(),
                    won: win,
                    way: tree.bras_joue.borrow().clone().unwrap_or_default(),
                    steps: (win && !tree.hasard.get()).then(|| tree.suite_jouee.borrow().clone()),
                };
                let score = ended(tree, root, &game);
                if !here {
                    later.add(&game.way, (score, win));
                } else if game.path.is_empty() {
                    break;
                } else {
                    now.entry(game.path[0].1)
                        .or_default()
                        .add(&game.way, (score, win));
                    went.push(game);
                    won += i64::from(win);
                    near = if win {
                        1.0
                    } else {
                        pymax(near, tree.pres(&end))
                    };
                }
            }
        });
        drop(timed);
        match read {
            Ok(()) | Err(Stop::OutOfTime) => {}
            Err(stop) => raise(stop),
        }
        self.deal.set(before + played);
        tally(&self.value_counters, "allIn.played", played as i64);
        tally(&self.value_counters, "allIn.won", won);
        let sure = first_min(
            went.iter().filter_map(|game| {
                game.steps
                    .as_ref()
                    .filter(|s| !s.is_empty())
                    .map(|s| (s.len(), game))
            }),
            |x| x.0,
        )
        .map(|(_, game)| game.clone());
        *self.went.borrow_mut() = went;
        if won == 0 {
            return None;
        }
        drop(_hurried); // (what follows is read as the rest of the turn is)
        let firsts = tree
            .elans(&e.seat(me()), root, me())
            .iter()
            .filter(|elan| now.contains_key(&elan.id))
            .map(|elan| (elan.id, (elan.etapes.clone(), elan.apres.clone())))
            .collect();
        Some(AllIn {
            now,
            later,
            firsts,
            sure,
        })
    }

    /// The last decision's turns that came through this position, from here on.
    fn through(&self, root: &Marking) -> Vec<Played> {
        let mut out = vec![];
        for game in self.went.borrow().iter() {
            let here = with(root, &game.dealt).key();
            if let Some(at) = game.path.iter().position(|(key, ..)| *key == here) {
                let skip = game.path[at].2;
                out.push(Played {
                    path: game.path[at..]
                        .iter()
                        .map(|(key, id, n)| (key.clone(), *id, n - skip))
                        .collect(),
                    steps: game
                        .steps
                        .as_ref()
                        .filter(|s| !s.is_empty())
                        .map(|s| s[skip.min(s.len())..].to_vec()),
                    ..game.clone()
                });
            }
        }
        out
    }

    /// `_postponed`: the lines whose chosen number only sits between two that matter (`relevant`).
    fn put_off(
        &self,
        tree: &Rc<TurnTree>,
        seat: &Seat,
        lines: &[Line],
        root: &Marking,
    ) -> Set<usize> {
        let mine = tree.e.seat(me());
        let taxes = tree.demandes(&mine, root);
        let plays: Vec<(Vec<Sym>, Marking)> = lines
            .iter()
            .map(|li| (plays_of(&seat.net, &li.steps), li.position.clone()))
            .collect();
        let values: Vec<f64> = lines.iter().map(|li| li.value).collect();
        let found = postponed(&mine.all_my_moves, &plays, &taxes, Some(&values));
        tally(&self.value_counters, "tree.postponed", found.len() as i64);
        found
    }

    /// `choice` with the best way found to go on from each of my first moves: the turn is searched as a whole (a land, then the
    /// creature it pays for), the most promising position first, until its share of the clock is spent. A position is worth what
    /// it is once my turn is over: a land kept in hand and mana not spent are lost. The moves are scored one by one, so whatever
    /// is read when the time is up counts: one way to play each card first, however little time is left, then the others. The
    /// playouts refine the scores.
    fn every_move(
        &self,
        choice: &Choice,
        tree: &Rc<TurnTree>,
        seat: &Seat,
        root: &Marking,
    ) -> Choice {
        let (net, e) = (&seat.net, &*tree.e);
        let held = choice
            .lines
            .iter()
            .filter(|li| waits(net, li))
            .map(|li| li.value);
        let until = self.now() + self.left() * TURN_SHARE;
        tree.compte(root);
        let over = on_scale(tree.acquis(root, root, me()));
        let idle = first_max(held, |v| *v);
        // a line of plays read already keeps its value; a longer one is worth it, and what its other moves add
        let mut known: Vec<&Line> = choice.lines.iter().collect();
        known.sort_by(|a, b| {
            (a.weighed, a.value)
                .partial_cmp(&(b.weighed, b.value))
                .expect("a value")
        });
        let read: Map<Vec<Sym>, &Line> = known
            .into_iter()
            .filter(|li| li.plays != 0 && !attacks(net, li))
            .map(|li| (aimed_plays(net, &li.steps), li))
            .collect();
        let mut found: Map<Sym, Line> = Map::default(); // by first move
        let mut seen: Set<MarkingKey> = [root.key()].into_iter().collect();
        let mut count = 1;
        let start = Line {
            value: idle.unwrap_or(over),
            ..Line::new(vec![], root.clone(), Sym::new(""))
        };
        let mut ahead = BinaryHeap::from([Next {
            hope: 0.0,
            order: 0,
            line: start,
            worth: over,
        }]);
        let mine = e.seat(me());
        let timed = Timed(e);
        e.sides.begins(self.counted.is_none());
        let searched = catching(|| {
            let mut positions = 0;
            while let Some(Next { line, worth, .. }) = ahead.pop() {
                if self.counted.is_some_and(|c| positions >= c.positions) {
                    break;
                }
                positions += 1;
                for (reached, new) in tree.au_fur(&mine, &line.position, me(), root, false) {
                    e.deadline
                        .set((!new || !line.steps.is_empty()).then_some(until));
                    for coup in reached {
                        let acquired = on_scale(coup.acquise);
                        let grown = if coup.acquise < -1.0 {
                            acquired // (it will lose to what it owes, whatever it does first)
                        } else {
                            line.value + acquired - worth
                        };
                        let moves: Vec<Step> =
                            line.steps.iter().chain(&coup.etapes).copied().collect();
                        let names = aimed_plays(net, &moves);
                        let known = read.get(&names);
                        let longer = Line {
                            value: known.map_or(grown, |k| k.value),
                            plays: line.plays + 1,
                            weighed: known.map_or(line.weighed, |k| k.weighed),
                            ..Line::new(moves.clone(), coup.apres.clone(), e.label(&moves))
                        };
                        let best = found
                            .get(&names[0])
                            .or_else(|| read.get(&names[..1]).copied());
                        if known.is_none()
                            && best.is_none_or(|best| longer.value > best.value + EPS)
                        {
                            found.insert(names[0], longer.clone());
                        }
                        // (else what follows depends on the draw)
                        if coup.apres.of("drawReq:me") < 1.0 && seen.insert(coup.apres.key()) {
                            ahead.push(Next {
                                hope: coup.note,
                                order: count,
                                line: longer,
                                worth: acquired,
                            });
                            count += 1;
                        }
                    }
                    e.check();
                }
                e.deadline.set(Some(until));
            }
        });
        drop(timed);
        match searched {
            Ok(()) | Err(Stop::OutOfTime) => {} // (what is read stands)
            Err(stop) => raise(stop),
        }
        if found.is_empty() {
            return choice.clone();
        }
        tally(&self.value_counters, "turn.searched", seen.len() as i64);
        let mut lines: Vec<Line> = choice
            .lines
            .iter()
            .cloned()
            .chain(found.into_values())
            .collect();
        if idle.is_none() {
            lines.push(Line {
                value: over,
                settled: true,
                ..Line::new(vec![], root.clone(), Sym::new("no attack"))
            });
        }
        let best = first_max(lines.iter(), |li| Choice::rank(li)).cloned();
        Choice {
            lines,
            best,
            ..choice.clone()
        }
    }

    /// Each move's score, refined by its playouts until the clock stops them (`playouts::scores`); None when fewer than two moves
    /// were played at all. The moves go through the same deals, a turn each in turn, until each has `LEAST` whole playouts; then
    /// the most promising has the next one. `lines`: the moves' steps, for the playouts to count at the next decision too.
    #[expect(clippy::too_many_arguments)]
    fn explore(
        &self,
        tree: &Rc<TurnTree>,
        prior: &Map<Sym, f64>,
        play: Play,
        decision: &Decision,
        root: &Rc<Marking>,
        names: &Map<Sym, Sym>,
        lines: Option<&Map<Sym, Vec<Step>>>,
        deals: Option<&Rc<Deals>>,
    ) -> Option<Map<Sym, f64>> {
        self.explore_on(tree, prior, play, decision, root, names, lines, deals, None)
    }

    /// The same, for more moves than are known to fit in the time: once those of `prior` have their `LEAST` playouts, half of the
    /// turns played go to the next move `more` gives, until it has as many, the other half to the most promising ones. One the
    /// time ends on before that is not scored.
    #[expect(clippy::too_many_arguments)]
    fn explore_on(
        &self,
        tree: &Rc<TurnTree>,
        prior: &Map<Sym, f64>,
        play: Play,
        decision: &Decision,
        root: &Rc<Marking>,
        names: &Map<Sym, Sym>,
        lines: Option<&Map<Sym, Vec<Step>>>,
        deals: Option<&Rc<Deals>>,
        mut more: Option<More>,
    ) -> Option<Map<Sym, f64>> {
        let (mut prior, mut names) = (prior.clone(), names.clone());
        let asked: Set<Sym> = prior.keys().copied().collect();
        let (mut opening, mut deepening) = (0_i64, 0_i64);
        let began = self.now();
        let deals = deals.cloned().unwrap_or_else(|| self.deals(decision, root));
        tree.compte(root);
        tree.c.borrow_mut().clear();
        let mut on = lines
            .map(|lines| self.followed_on(tree, root, lines, &deals))
            .unwrap_or_default();
        let mut games: Map<Sym, Games> = prior
            .keys()
            .map(|k| (*k, on.shift_remove(k).unwrap_or_default()))
            .collect();
        let again: usize = games.values().map(Map::len).sum();
        tally(&self.value_counters, "tree.reused", again as i64);
        let mut centre = exact::mean(&prior.values().copied().collect::<Vec<f64>>());
        let turns = self.turns as i64;
        let mut played = 0_i64;
        let mut ends: Map<Sym, Map<i64, Vec<f64>>> =
            prior.keys().map(|k| (*k, Map::default())).collect();
        let mut over: Map<Sym, Set<i64>> = prior.keys().map(|k| (*k, Set::default())).collect();
        let mut got: Map<Sym, Vec<f64>> = prior.keys().map(|k| (*k, vec![])).collect();
        let mut far: Map<Sym, i64> = prior.keys().map(|k| (*k, 0)).collect();
        let mut ask = 0;
        let stake = if stacked_spells(&decision.game.raw, decision.player_id).is_empty() {
            0.0
        } else {
            self.stake
        };
        let least = if stake != 0.0 {
            LEAST.max(STAKE_PLAYOUTS)
        } else {
            LEAST
        };
        let timed = Timed(&*tree.e);
        tree.e.sides.begins(self.counted.is_none());
        tree.e.deadline.set(Some(began + self.left().max(0.0)));
        let read = catching(|| {
            let read = |key: Sym,
                        n: usize,
                        game: &Partie,
                        ends: &mut Map<Sym, Map<i64, Vec<f64>>>,
                        over: &mut Map<Sym, Set<i64>>,
                        got: &mut Map<Sym, Vec<f64>>,
                        far: &mut Map<Sym, i64>| {
                let (ends, values) = (&mut ends[&key], game.valeurs());
                let had = ends.get(&(n as i64)).map_or(0, |v| v.len() as i64);
                let has = values.len() as i64;
                far[&key] += has - had;
                if game.finie.get() {
                    far[&key] += turns - has; // (over before the last turn: as good as played)
                    over[&key].insert(n as i64);
                    got[&key].push(*values.last().expect("a game that is over was played"));
                }
                ends.insert(n as i64, values);
            };
            for (key, held) in &games {
                for (n, (_, game)) in held {
                    read(*key, *n, game, &mut ends, &mut over, &mut got, &mut far);
                }
            }
            while self.counted.is_none_or(|c| played < c.turns) {
                let every: Vec<f64> = got.values().flatten().copied().collect();
                let about = if every.is_empty() {
                    centre
                } else {
                    exact::mean(&every)
                };
                let n = (every.len() + 1) as f64;
                let interest = |k: &Sym| {
                    let tried = got[k].len() as f64;
                    let sum = got[k].iter().fold(0.0, |sum, x| sum + x);
                    (sum + PRIOR * (prior[k] - centre + about)) / (tried + PRIOR)
                        + 0.35 * ((n + 1.0).ln() / (tried + 1.0)).sqrt()
                };
                let behind =
                    *first_min(far.keys(), |k| (far[*k], -prior[*k])).expect("there are moves");
                let short = far[&behind] < least * turns;
                let key = if short {
                    behind
                } else {
                    *first_max(got.keys(), |k| interest(k)).expect("there are moves")
                };
                let done = got[&key].len() >= DEALS || settled(&got);
                if (!short && opening <= deepening || done)
                    && let Some((key, first, name)) = more.as_mut().and_then(|more| more())
                {
                    prior.insert(key, first);
                    names.insert(key, name);
                    centre = exact::mean(&prior.values().copied().collect::<Vec<f64>>());
                    games.insert(key, Games::default());
                    ends.insert(key, Map::default());
                    over.insert(key, Set::default());
                    got.insert(key, vec![]);
                    far.insert(key, 0);
                    continue;
                }
                if done {
                    // (the playouts say how much luck changes, not what was not looked at)
                    let looks = got[&key].len() < DEALS
                        && lines.is_some()
                        && tree.gain_ouvert(root)
                        && self.win_goes_on(tree, root);
                    if looks {
                        continue;
                    }
                    break;
                }
                let n = (0..)
                    .find(|i| !over[&key].contains(&(*i as i64)))
                    .expect("there is a next one");
                if !games[&key].contains_key(&n) {
                    let deal = deals.get(n);
                    let game = play(key, &deal);
                    games[&key].insert(n, (deal, game));
                }
                let game = games[&key][&n].1.clone();
                game.avance();
                played += 1;
                if !short {
                    deepening += 1;
                } else if !asked.contains(&key) {
                    opening += 1;
                }
                read(key, n, &game, &mut ends, &mut over, &mut got, &mut far);
                let done: i64 = over.values().map(|held| held.len() as i64).sum();
                if stake != 0.0
                    && done >= ask
                    && over
                        .values()
                        .all(|held| held.len() as i64 >= STAKE_PLAYOUTS)
                {
                    ask = (done + 1).max((done as f64 * 1.1).ceil() as i64); // (reading them all takes longer the more there are)
                    let fit = fitted(&ends, &over, &prior, turns);
                    // (nothing is clear while there are others to try)
                    if more.is_none()
                        && fit.is_some_and(|fit| fit.varied && fit.at_stake() / 2.0 < stake)
                    {
                        self.count("tree.clear"); // (values go from -1 to 1)
                        break;
                    }
                }
            }
        });
        drop(timed);
        match read {
            Ok(()) | Err(Stop::OutOfTime) => {}
            Err(stop) => raise(stop),
        }
        let count: usize = ends.values().map(Map::len).sum();
        let whole: usize = over.values().map(Set::len).sum();
        let seconds = self.now() - began;
        let mut told = ir!({
            "playouts": count as i64, "cut": count as i64 - whole as i64, "kept": again as i64,
            "turns": ends.values().flat_map(|held| held.values()).map(Vec::len).max().unwrap_or(0) as i64,
            "ms": round_to(1000.0 * seconds, 0) as i64,
            "opponent": Ir::list(self.guess.borrow().iter().map(|(w, d)| Ir::list([Ir::Str(d.id), round_to(*w, 2).into()])).collect::<Vec<Ir>>()),
            "counts": Ir::map(tree.c.borrow().clone())
        });
        let sides = &tree.e.sides;
        if sides.looked.get() > 0 {
            told = told.with(
                "payments",
                ir!({"looked": sides.looked.get(), "played": sides.played.get()}),
            );
        }
        tally(&self.value_counters, "tree.playouts", count as i64);
        if played != 0 && self.counted.is_none() {
            self.cost
                .set(pymax(0.01, seconds * self.turns as f64 / played as f64));
        }
        if let Some(lines) = lines {
            let moves = prior
                .keys()
                .filter_map(|k| Some((*k, (lines.get(k)?.clone(), games.shift_remove(k)?))))
                .collect();
            *self.tried.borrow_mut() = Some(Tried {
                net: tree.net.clone(),
                root: (**root).clone(),
                moves,
            });
        }
        let Some(found) = scores(&ends, &over, &prior, turns) else {
            *self.tree.borrow_mut() = Some(told);
            return None;
        };
        self.count("tree.weighed");
        let means: Map<Sym, f64> = found
            .iter()
            .filter(|(k, _)| asked.contains(*k) || far[*k] >= least * turns)
            .map(|(k, x)| (*k, x.mean))
            .collect();
        let order = ranked(&means);
        let shown = order.iter().map(|(k, mean)| {
            Ir::list([
                Ir::Str(names.get(k).copied().unwrap_or(*k)),
                round_to(*mean, 3).into(),
                (found[k].playouts as i64).into(),
            ])
        });
        told = told.with("moves", Ir::list(shown.collect::<Vec<Ir>>()));
        told = told.with(
            "errors",
            Ir::list(
                order
                    .iter()
                    .map(|(k, _)| round_to(found[k].error, 3))
                    .collect::<Vec<f64>>(),
            ),
        );
        *self.tree.borrow_mut() = Some(told);
        self.worth_now
            .set(first_max(means.values().copied(), |v| *v));
        Some(means)
    }

    /// The last decision's playouts that are playouts of this one's moves: from this very position, or from one before it that
    /// they led to by the moves that were made, on the same deal of the cards not seen; what is left of their line is the move.
    /// Their values are counted from here.
    fn followed_on(
        &self,
        tree: &Rc<TurnTree>,
        root: &Rc<Marking>,
        lines: &Map<Sym, Vec<Step>>,
        deals: &Rc<Deals>,
    ) -> Map<Sym, Games> {
        let mut out: Map<Sym, Games> = Map::default();
        let Some(before) = self
            .tried
            .borrow_mut()
            .take()
            .filter(|before| Rc::ptr_eq(&before.net, &tree.net))
        else {
            return out;
        };
        let same = before.root.key() == root.key();
        let pass = Sym::new("pass");
        for (steps, played) in before.moves.values() {
            let acts: Vec<usize> = (0..steps.len())
                .filter(|i| {
                    let t = tree.net.transitions.need(steps[*i].transition);
                    !["draw", "trigger", "mana"].iter().any(|k| t.is(k))
                })
                .collect();
            // (a line that goes on: where each of its moves left the game, `Partie::etapes`)
            for done in 0..=acts.len() {
                let rest = if done > 0 {
                    &steps[acts[done - 1] + 1..]
                } else {
                    &steps[..]
                };
                let Some(key) = lines
                    .iter()
                    .rfind(|(_, line)| line.as_slice() == rest)
                    .map(|(key, _)| *key)
                else {
                    continue;
                };
                if done == 0 && !same || done > 0 && key == pass {
                    continue; // (a pass keeps my cards for later, which those playouts did not)
                }
                let kept = out.entry(key).or_default();
                for (deal, game) in played.values() {
                    let n = kept.len();
                    if *deals.get(n) != **deal {
                        break;
                    }
                    if done > 0 {
                        let stood = game.etapes.borrow().get(done - 1).map(Marking::key);
                        if stood.is_none_or(|stood| stood != with(root, &deal.0).key()) {
                            break;
                        }
                        *game.root.borrow_mut() = root.clone();
                        game.etapes.borrow_mut().drain(..done);
                    }
                    if game.bouts.borrow().is_empty() {
                        break;
                    }
                    kept.insert(n, (deal.clone(), game.clone()));
                }
            }
        }
        out
    }

    /// `_tree`: the tree of a position's net.
    pub fn turn_tree(&self, seat: &Seat, decision: &Decision) -> Rc<TurnTree> {
        // (a spell cast for the first time is in no zone: the tree plays it all the same, a counterspell above all)
        let answering = decision
            .game
            .raw
            .get("stack")
            .truthy()
            .then(|| decision.answering(true));
        let raw = &answering.as_ref().unwrap_or(decision).game.raw;
        let stacked = stacked_spells(raw, decision.player_id);
        let id = net_id(&seat.net);
        if let Some((net, tree)) = self.trees.borrow().get(&id) {
            if Rc::ptr_eq(net, &seat.net) && stacked.iter().all(|c| tree.knows(c)) {
                return tree.clone();
            }
        }
        let seen = self.planner.listed(raw, decision.player_id).seen;
        let theirs: Map<Sym, Ir> = seen
            .into_iter()
            .map(|c| (Sym::from(c.get("name").py_str()), c))
            .collect();
        let mine: Vec<Ir> = self
            .planner
            .my_deck()
            .iter()
            .filter(|c| c.get("name").truthy())
            .cloned()
            .collect();
        if self.trees.borrow().len() > 8 {
            self.trees.borrow_mut().clear();
        }
        let tree = TurnTree::new(
            &self.search(&seat.net, &seat.andor).e,
            &mine,
            &theirs.into_values().collect::<Vec<Ir>>(),
        );
        tree.combats.set(0);
        self.trees
            .borrow_mut()
            .insert(id, (seat.net.clone(), tree.clone()));
        tree
    }

    pub fn deals(&self, decision: &Decision, marking: &Marking) -> Rc<Deals> {
        let seen = cards_seen(&decision.game.raw, decision.player_id);
        let named = marking
            .iter()
            .filter(|(p, _)| p.starts_with("hand:opponent:"))
            .fold(0.0, |sum, (_, v)| sum + v);
        let mine = marking
            .iter()
            .filter_map(|(p, v)| Some((p.as_str().strip_prefix("lib:me:")?, v)))
            .flat_map(|(name, v)| (0..v as i64).map(move |_| Sym::new(name)))
            .collect();
        let mut pools = vec![];
        for (_, deck) in self.guess.borrow().iter() {
            let mut left = seen.clone();
            let mut pool = vec![];
            for (name, n) in &deck.copies {
                let held = left.entry(Sym::new(front(name))).or_insert(0);
                let out = (*n).min(*held);
                *held -= out;
                pool.extend((0..n - out).map(|_| *name));
            }
            pools.push(pool);
        }
        Rc::new(Deals {
            hidden: (marking.of("hand:opponent") - named) as i64,
            size: marking.of("lib:opponent") as i64,
            mine,
            pools,
            weights: self.guess.borrow().iter().map(|(w, _)| *w).collect(),
            rng: RefCell::new(Random::new(5)),
            dealt: RefCell::default(),
        })
    }

    // -- an opponent's spell on the stack

    /// `TurnTreeAgent._priority`
    pub fn priority(&self, decision: &Decision) -> Found<Ir> {
        let stack = decision.game.raw.get("stack");
        let items = stack.items();
        let offer = decision
            .first(PROPOSE_LOOP_SHORTCUT)
            .filter(|_| items.is_empty());
        if let Some((offer, cycles)) =
            offer.and_then(|o| Some((o, self.meter.borrow().lethal(decision).filter(|n| *n != 0)?)))
        {
            // the cycles just played, played on, take their last life: nothing is left to search
            *self.plan.borrow_mut() = None;
            self.count("loop.lethal");
            self.say(
                decision,
                offer.label(),
                format!("{}: {cycles} more cycles win.", offer.label()),
                ir!({"model": V5}),
            );
            return Ok(decision.choose(&offer));
        }
        if let Some(paid) = self.paid_for(decision) {
            return Ok(paid);
        }
        if !items.is_empty()
            && let Some(own) = self.won_over_the_stack(decision)?
        {
            return Ok(own);
        }
        let mine = |o: &Ir| o.get("controller").py_str() == decision.player_id.as_str();
        if items.last().is_some_and(|top| !mine(top)) {
            if let Some(answer) = self.answered(decision, items)? {
                *self.plan.borrow_mut() = None;
                return Ok(answer);
            }
        }
        if let Some(passing) = decision.first("passPriority").filter(|_| !items.is_empty()) {
            if let Some(answer) = self.resolving(decision, &passing)? {
                return Ok(answer);
            }
            if !(self.has_plan() && items.iter().all(mine)) {
                if self.has_plan() {
                    self.lost("stack");
                }
                self.count("stack.resolves");
                self.say(
                    decision,
                    passing.label(),
                    format!(
                        "{}: nothing is worth more before the stack resolves.",
                        passing.label()
                    ),
                    ir!({"model": V5, "resolving": true}),
                );
                return Ok(decision.choose(&passing));
            }
        }
        self.priority_planned(decision)
    }

    /// The move the mana I just made is for. A card was given up for it and nobody could act since (CR 605.3), so there is nothing
    /// to weigh again: not when its plan could not be kept in time, nor when a larger net has come since. None when there is
    /// none, when something else happened, or when the Engine does not offer it.
    fn paid_for(&self, decision: &Decision) -> Option<Ir> {
        let (_, (net, steps)) = self
            .owed
            .borrow_mut()
            .take()
            .filter(|(at, _)| *at == spot(decision))?;
        let Some(actions) = self.offered(decision, &net, &steps) else {
            self.count("mana.stranded");
            return None;
        };
        self.count("mana.used");
        if let Some(plan) = self.plan.borrow().as_ref() {
            plan.played(self.floated.get());
        }
        let played = if actions.len() == 1 {
            decision.choose(&actions[0])
        } else {
            self.planner.one_of(decision, &actions)
        };
        let id = action_id(&played);
        let label = py_name(
            actions
                .iter()
                .find(|a| Some(a.id()) == id)
                .map(Action::label)
                .filter(|l| !l.is_empty())
                .or(id),
        );
        self.say(
            decision,
            label,
            format!("{label}: what the mana just made is for."),
            ir!({"model": V5, "premoved": true}),
        );
        Some(played)
    }

    /// The move with the best score when the time is up.
    pub fn decide(
        &self,
        decision: &Decision,
        seat: &Seat,
        going_on: Option<&Plan>,
        point: Option<&Point>,
    ) -> Ir {
        let net = &seat.net;
        let marking = point.map_or(&seat.marking, |p| &p.marking);
        self.repeats.set(false);
        self.scripts.borrow_mut().clear();
        let choice = self
            .weigh(decision, seat, going_on, point.map(|p| &p.marking))
            .or_else(|| self.choice.borrow().clone());
        if choice.is_none() {
            return self.without(decision, "late");
        }
        let best = choice.as_ref().and_then(|c| c.best.clone());
        let mut lines: Vec<&Line> = choice.iter().flat_map(|c| c.lines.iter()).collect();
        let at_best = choice
            .as_ref()
            .and_then(|c| index_of(&c.lines, best.as_ref()))
            .map(|i| &choice.as_ref().expect("it is there").lines[i]);
        lines.sort_by(|a, b| weigh_key(b).partial_cmp(&weigh_key(a)).expect("a value"));
        let ranked: Vec<&Line> = best
            .iter()
            .chain(
                lines
                    .iter()
                    .copied()
                    .filter(|li| !at_best.is_some_and(|b| std::ptr::eq(*li, b))),
            )
            .collect();
        let passing = decision.first("passPriority");
        let idle = first_max(
            lines.iter().filter(|li| waits(net, li)).map(|li| li.value),
            |v| *v,
        )
        .unwrap_or_else(|| choice.as_ref().map_or(0.0, |c| c.standing));
        let own: Vec<Line> = lines.iter().map(|li| (*li).clone()).collect();
        let mut unread = if decision.deferred() {
            vec![]
        } else {
            self.unread(decision, seat, marking, &own, idle)
        };
        let mut actions: Vec<Action> = vec![];
        let mut played: Option<&Line> = None;
        let mut missed: Vec<Ir> = vec![];
        for line in ranked {
            if best.is_none() && line.value < idle {
                break; // (one line read alone: it is only better than nothing done)
            }
            let found = if acts(net, line) {
                self.offered(decision, net, &line.steps)
            } else {
                passing.clone().map(|p| vec![p])
            };
            if let Some(found) = found.filter(|f| !f.is_empty()) {
                (played, actions) = (Some(line), found);
                break;
            }
            self.count("score.unmapped");
            missed.push(ir!({"line": line.label, "value": round_to(line.value, 4), "why": Ir::from(self.refused.get())}));
        }
        let floor = |played: Option<&Line>| played.map_or(idle, |line| line.value);
        // a line that wins for sure, with no move of the Engine's for it, and nothing as good played: a fault to look for
        let wins = |value: f64| value > OPEN + 1e-6;
        let lost_win = missed
            .iter()
            .find(|lost| lost.get("value").num().is_some_and(wins))
            .filter(|_| !played.is_some_and(|line| wins(line.value)))
            .cloned();
        if let Some(lost) = &lost_win {
            self.count("score.winUnmapped");
            self.note(format!(
                "a winning line was not offered: {} ({})",
                lost.get("line").py_str(),
                lost.get("why").py_str()
            ));
        }
        if decision.deferred() {
            let opened = decision.replaced();
            let other = self
                .unread_offered(decision, seat, marking, &own, idle, floor(played))
                .filter(|(_, a)| !a.is_empty());
            if let Some(other) = other {
                unread = vec![other];
            } else if let Some(line) =
                played.filter(|line| decision.replaced() != opened && acts(net, line))
            {
                actions = self.offered(decision, net, &line.steps).unwrap_or_default(); // (another card was opened since)
            }
        }
        let mut top = first_max(unread.iter(), |u| u.0);
        if let Some((_, theirs)) = top.filter(|top| top.0 > floor(played)) {
            (played, actions) = (None, theirs.clone());
            self.count("score.unread");
        }
        if !actions.is_empty() || played.is_some() {
            let now = decision.still_offered(&actions);
            if now.is_empty() {
                // what was chosen is not offered any more: its plan is dropped, and it is told
                self.count("offer.gone");
                let name = actions.first().map(Action::name);
                missed.push(ir!({"line": Ir::from(name), "why": "gone"}));
                (played, top) = (None, None);
            }
            actions = now;
        }
        if actions.is_empty() {
            let Some(passing) = passing else {
                return self.without(decision, "noScore");
            };
            actions = vec![passing];
            top = None;
        }
        // beside a repetition that wins, what follows a line's last play is weighed again: its reading over two turns, which
        // passes there, does not hold the repetition its playouts went on with
        let cut = played
            .filter(|line| self.repeats.get() && line.plays > 0)
            .map(|line| Line {
                scenarios: vec![],
                ..line.clone()
            });
        match (played, &choice) {
            (Some(line), Some(choice)) => self.keep(
                seat,
                choice,
                cut.as_ref().unwrap_or(line),
                going_on.map(|plan| &plan.origin),
                going_on.map(|plan| plan.refused.borrow().clone()),
            ),
            _ => *self.plan.borrow_mut() = None,
        }
        self.begins_script(&seat.net, played);
        self.carries(decision, &seat.net, played);
        self.worth_now.set(played.map(|line| line.value));
        let out = if actions.len() == 1 {
            decision.choose(&actions[0])
        } else {
            self.planner.one_of(decision, &actions)
        };
        let id = action_id(&out);
        let label = py_name(
            actions
                .iter()
                .find(|a| Some(a.id()) == id)
                .map(Action::label)
                .or(id),
        );
        let why = match (played, top) {
            (Some(line), _) => format!("the best score is {}. {}", said(line), scenarios(line)),
            (None, Some(top)) => format!(
                "no line of the net plays it; worth {} for what it adds in play",
                signed(top.0)
            ),
            (None, None) => "nothing has a better score".to_owned(),
        };
        let mut plan = ir!({"model": V5});
        if let Some(choice) = &choice {
            plan = plan.with("winShare", choice.explain(6));
        }
        let shown: Vec<Ir> = unread
            .iter()
            .map(|(v, a)| Ir::list([round_to(*v, 4).into(), Ir::Str(a[0].label())]))
            .collect();
        plan = plan.with("unread", Ir::list(shown));
        if !missed.is_empty() {
            plan = plan.with("notOffered", Ir::list(missed));
        }
        if let Some(lost) = lost_win {
            plan = plan.with("winNotOffered", lost);
        }
        self.say(decision, label, format!("{label}: {why}"), plan);
        out
    }

    /// The Engine's moves no line starts with, scored: what my position is worth once the card is in play, less the permanents it
    /// pays. An ability, or a spell that stays nowhere, adds nothing the net can say.
    fn unread(
        &self,
        decision: &Decision,
        seat: &Seat,
        marking: &Marking,
        lines: &[Line],
        idle: f64,
    ) -> Vec<(f64, Vec<Action>)> {
        let net = &seat.net;
        let mut out: Map<Sym, (f64, Vec<Action>)> = Map::default();
        for action in decision
            .actions()
            .into_iter()
            .filter(|a| a.is("castSpell") || a.is("playLand"))
        {
            if lines
                .iter()
                .any(|li| acts(net, li) && self.planner.same(net, &li.steps, decision, &action))
            {
                continue;
            }
            let kind = kind_of(
                net,
                &decision.name_for(&action).unwrap_or_else(|| Sym::new("")),
            );
            let Some(kind) = kind.filter(|_| self.on.line_values) else {
                self.count("score.unknownCard");
                continue;
            };
            let value = idle + self.worth(seat, marking, kind)
                - self.paid_loss(decision, seat, &action, marking);
            out.entry(action.name())
                .or_insert((value, vec![]))
                .1
                .push(action);
        }
        out.into_values().collect()
    }

    /// What one more permanent of this kind adds to my position.
    fn worth(&self, seat: &Seat, marking: &Marking, kind: Sym) -> f64 {
        let search = self.search(&seat.net, &seat.andor);
        let Some(potential) = &search.e.potential else {
            return f64::NEG_INFINITY;
        };
        let place = sym!("new:me:{kind}");
        let added = marking.with(place, marking.at(place) + 1.0);
        potential.share(&added, marking, potential.player)
            - potential.share(marking, marking, potential.player)
    }

    /// What to do while the stack waits: pass, and be where its objects leave the game one by one, or act before that
    /// (`stack::weigh`). None when nothing is worth more than passing, and nothing is to be said of it.
    fn resolving(&self, decision: &Decision, passing: &Action) -> Found<Option<Ir>> {
        if others(decision).is_empty() && !decision.deferred() {
            return Ok(None);
        }
        let bare = decision.answering(may_answer(decision));
        let seat = self.seat(&bare)?;
        let tree = self.turn_tree(&seat, decision);
        let root = Rc::new(seat.marking.clone());
        let raw = &decision.game.raw;
        let Some(top) = raw.get("stack").items().last() else {
            return Ok(None);
        };
        let turn = tree.e.where_(&root).0;
        tree.compte(&root);
        tree.c.borrow_mut().clear();
        let read = attempt(|| {
            catching(|| {
                let _timed = Timed(&*tree.e);
                tree.e.sides.begins(self.counted.is_none());
                tree.e
                    .deadline
                    .set(Some(self.now() + self.left().max(0.0) / 2.0));
                let Some(objects) = read_stack(&tree, &root, raw, decision.player_id, &|what| {
                    self.count(what)
                }) else {
                    self.count("stack.unread");
                    return None;
                };
                let mut found: Vec<Act> = tree
                    .coups_rapides(me(), &root)
                    .iter()
                    .map(|(steps, _)| {
                        let last = steps.last().expect("a move has steps").transition;
                        Act {
                            key: last,
                            name: seat.net.transitions.need(last).label,
                            steps: steps.clone(),
                            counter: None,
                            times: 1,
                        }
                    })
                    .collect();
                if !decision.deferred() {
                    found.retain(|a| {
                        self.offered(decision, &seat.net, &a.steps)
                            .is_some_and(|f| !f.is_empty())
                    });
                }
                if objects[0].side != me() && !top.get("cantBeCountered").truthy() {
                    let counters = tree.contres[&me()].keys().filter(|c| {
                        tree.vise(&root, me(), **c, objects[0].obj.coup())
                            && tree.facon(&root, me(), **c, turn).is_some()
                    });
                    found.extend(counters.map(|c| Act {
                        key: sym!("counter:{c}"),
                        name: sym!("Counter it with {c}"),
                        steps: vec![],
                        counter: Some(*c),
                        times: 1,
                    }));
                }
                if found.is_empty() {
                    return None;
                }
                let deals = self.deals(decision, &seat.marking);
                let dealt: Vec<Rc<Tirage>> = (0..STACK_DEALS).map(|n| deals.get(n)).collect();
                Some((weigh(&tree, &root, &objects, &found, &dealt), objects))
            })
        });
        let (found, objects) = match read {
            Ok(Ok(Some(found))) => found,
            Ok(Ok(None)) => return Ok(None),
            Ok(Err(_)) => {
                self.count("stack.late");
                return Ok(None);
            }
            Err(_) => {
                self.count("stack.failed");
                return Ok(None);
            }
        };
        self.count("stack.read");
        let what = seen_on(&objects);
        if found.wins || found.acts.is_empty() {
            if self.has_plan() && !found.wins {
                return Ok(None); // (the plan's own words)
            }
            let why = if found.wins {
                format!("the stack wins as it resolves ({what})")
            } else {
                format!(
                    "nothing is worth more than what resolves ({what}, {})",
                    signed(found.passing)
                )
            };
            self.count(if found.wins {
                "stack.wins"
            } else {
                "stack.resolves"
            });
            self.say(
                decision,
                passing.label(),
                format!("{}: {why}.", passing.label()),
                ir!({"model": V5, "resolving": true}),
            );
            let whole = if found.wins || found.after.is_none() && nothing_new(&objects) {
                until_resolved(decision)
            } else {
                None
            };
            return Ok(Some(decision.choose(whole.as_ref().unwrap_or(passing))));
        }
        let choices: Map<Sym, Act> = found
            .acts
            .iter()
            .take(3)
            .map(|(_, a)| (a.key, a.clone()))
            .collect();
        let pass = Sym::new("pass");
        let both: Vec<Rc<Vec<Pending>>> = ends(&objects).into_iter().map(Rc::new).collect();
        let unsure = both.len() > 1;
        let play = |key: Sym, deal: &Rc<Tirage>| {
            let (key, objects) = match key.as_str().strip_suffix(OTHER_END) {
                Some(key) => (Sym::new(key), &both[1]),
                None => (key, &both[0]),
            };
            let (act, later) = if key != pass {
                (Some(choices[&key].clone()), 0)
            } else {
                found
                    .after
                    .clone()
                    .map_or((None, 0), |(act, later)| (Some(act), later))
            };
            let (t, r, d, objects) = (tree.clone(), root.clone(), deal.clone(), objects.clone());
            self.game_of(&tree, &root, move || {
                play_out(&t, &r, &d, &objects, act.as_ref(), later)
                    .or_else(|| play_out(&t, &r, &d, &objects, None, 0))
                    .expect("passing is always possible")
            })
        };
        let prior: Map<Sym, f64> = [(pass, found.passing)]
            .into_iter()
            .chain(found.acts.iter().take(3).map(|(v, a)| (a.key, *v)))
            .collect();
        let called: Map<Sym, Sym> = [(pass, sym!("Let {what} resolve"))]
            .into_iter()
            .chain(choices.iter().map(|(k, a)| (*k, a.name)))
            .collect();
        let (asked, names) = (
            at_ends(prior.clone(), unsure),
            at_ends(called.clone(), unsure),
        );
        let means = self
            .explore(&tree, &asked, &play, &bare, &root, &names, None, None)
            .unwrap_or(prior);
        let (means, range) = between_ends(&means, pass);
        let worth = |k: &Sym| means.get(k).copied().unwrap_or(-2.0);
        let mut order: Vec<Sym> = choices.keys().copied().collect();
        order.sort_by(|a, b| worth(b).partial_cmp(&worth(a)).expect("a score"));
        for key in order {
            let act = &choices[&key];
            if worth(&key) <= means[&pass] + LEAST_GAIN {
                break;
            }
            let actions = match act.counter {
                Some(card) => self.counters(decision, &tree, &root, turn, card, top),
                None => self
                    .offered(decision, &seat.net, &act.steps)
                    .unwrap_or_default(),
            };
            if actions.is_empty() {
                self.count("stack.unmapped");
                continue;
            }
            *self.plan.borrow_mut() = None;
            self.count("stack.acted");
            let often = if act.times > 1 {
                format!(", {} times in a row,", act.times)
            } else {
                String::new()
            };
            self.say(
                decision,
                called[&key],
                format!(
                    "{}{often} before {what} resolves: {:+.2} against {:+.2}.{}",
                    called[&key],
                    means[&key],
                    means[&pass],
                    unsure_of(range)
                ),
                ir!({"model": V5}),
            );
            return Ok(Some(self.planner.one_of(decision, &actions)));
        }
        Ok(None)
    }

    /// The Engine's casts of this counterspell on the stack's top object, for the X the search announces.
    fn counters(
        &self,
        decision: &Decision,
        tree: &TurnTree,
        root: &Marking,
        turn: Option<Sym>,
        card: Sym,
        top: &Ir,
    ) -> Vec<Action> {
        let (paid, _, cast) = tree.contrer(root, me(), card, turn);
        let said = cast.map(|cast| announced(&cast)).unwrap_or_default();
        if decision.deferred() {
            let held = decision
                .game
                .my_zone("hand")
                .into_iter()
                .find(|c| front(&c.name()) == front(&card))
                .filter(|_| paid.is_some());
            let Some(held) = held else { return vec![] };
            let mut choices = ir!({"targetIds": Ir::list([top.get("id").py_str()])});
            if !said.is_empty() {
                choices = choices.with("decisions", Ir::map(said.clone()));
            }
            if !decision.open(held.id(), Some(&choices)) {
                return vec![];
            }
        }
        let begins = format!("Cast {} from hand", front(&card));
        let found: Vec<Action> = decision
            .actions()
            .into_iter()
            .filter(|a| a.is("castSpell") && a.label().starts_with(&begins) && aims(a, top))
            .collect();
        if said.is_empty() {
            return found;
        }
        or_all(found, |a| {
            said.iter().all(|(k, n)| {
                a.decisions()
                    .find(k)
                    .map_or(*n == 0, |v| v.num() == Some(*n as f64))
            })
        })
    }

    /// Counter the spell on top, or not, by playouts; None when that is not the question.
    fn answered(&self, decision: &Decision, stack: &[Ir]) -> Found<Option<Ir>> {
        let top = stack.last().expect("something waits");
        let below = stack.len().checked_sub(2).map(|i| &stack[i]);
        let Some(passing) = decision.first("passPriority") else {
            return Ok(None);
        };
        if stack.len() > 2
            || top.get("abilityKind").truthy()
            || !OPEN_STEPS.contains(&decision.game.step().as_str())
            || below.is_some_and(|b| {
                b.get("controller").py_str() != decision.player_id.as_str()
                    || b.get("abilityKind").truthy()
            })
        {
            return Ok(None);
        }
        let bare = decision.answering(may_answer(decision));
        let seat = self.seat(&bare)?;
        let tree = self.turn_tree(&seat, decision);
        let root = Rc::new(seat.marking.clone());
        let turn = tree.e.where_(&root).0;
        let (mine_, theirs) = (me(), Sym::new("opponent"));
        let mut options: Map<Sym, Vec<Action>> = tree.contres[&mine_]
            .keys()
            .map(|card| {
                (
                    *card,
                    self.counters(decision, &tree, &root, turn, *card, top),
                )
            })
            .filter(|(_, a)| !a.is_empty())
            .collect();
        let own = |u: &Uncounterable| u.side == mine_ && u.place.is_some();
        let saving = below.is_some() && tree.net.uncounterable.iter().any(own);
        if options.is_empty() && !saving {
            return Ok(None);
        }
        let count = |what: &str| self.count(what);
        let Some(spell) = spell_of(&tree, &root, decision, top, theirs, &count) else {
            return Ok(None);
        };
        let mine = below.map(|below| spell_of(&tree, &root, decision, below, mine_, &count));
        if matches!(mine, Some(None)) {
            return Ok(None);
        }
        let mine = mine.flatten();
        let unsure = spell.1.is_some() || mine.as_ref().is_some_and(|m| m.1.is_some());
        // (the worst for me, then the best)
        let other = (
            spell.1.clone().unwrap_or_else(|| spell.0.clone()),
            mine.as_ref().map(|m| m.0.clone()),
        );
        let (spell, mine) = (spell.0, mine.map(|(most, least)| least.unwrap_or(most)));
        options.retain(|c, _| {
            tree.vise(&root, mine_, *c, spell.coup())
                && tree.facon(&root, mine_, *c, turn).is_some()
        });
        // what keeps my spell from being countered (Veil of Summer)
        let mut saves: Map<Sym, Vec<Step>> = Map::default();
        if let Some(mine) = mine.as_ref().filter(|_| saving) {
            for (steps, _) in tree.coups_rapides(mine_, &root).iter() {
                if tree.protege(&root, steps, spell.coup(), mine).is_none() {
                    continue;
                }
                let actions = self.offered(decision, &seat.net, steps).unwrap_or_default();
                if decision.deferred() || !actions.is_empty() {
                    let last = steps.last().expect("a move has steps").transition;
                    options.insert(last, actions);
                    saves.insert(last, steps.clone());
                }
            }
        }
        if options.is_empty() {
            return Ok(None);
        }
        let pass = Sym::new("pass");
        let play = |key: Sym, deal: &Rc<Tirage>| {
            let (key, spell, mine) = match key.as_str().strip_suffix(OTHER_END) {
                Some(key) => (Sym::new(key), &other.0, &other.1),
                None => (key, &spell, &mine),
            };
            let (t, r, d, mine, spell) = (
                tree.clone(),
                root.clone(),
                deal.clone(),
                mine.clone(),
                spell.clone(),
            );
            let save = saves.get(&key).cloned();
            self.game_of(&tree, &root, move || {
                let (m, mut order) = t.melange(&r, &d);
                let goes_on = |m: &Marking| {
                    mine.as_ref().map_or_else(
                        || t.resout(m, &spell),
                        |mine| t.apres_contre(m, spell.coup(), mine),
                    )
                };
                if key == pass {
                    return (goes_on(&m), order);
                }
                if let (Some(steps), Some(mine)) = (&save, &mine) {
                    let after = t.sauve_par(mine_, &m, steps, spell.coup(), mine, &r, 1);
                    let after = after.unwrap_or_else(|| goes_on(&m));
                    return (t.pioche(after, &mut order), order);
                }
                let (paid, tax, _) = t.contrer(&m, mine_, key, turn);
                let paid = paid.expect("the counterspell is paid for");
                let payer = tax.and_then(|tax| t.taxe(&paid, theirs, tax));
                let m = match (payer, &mine) {
                    (Some(payer), _) => goes_on(&payer),
                    (None, Some(mine)) => {
                        let paid = t.cimetiere(&paid, spell.coup());
                        t.replique(mine_, &paid, key, mine, &r, 1)
                    }
                    (None, None) => {
                        t.parole_contre(theirs, &paid, &t.lance[&(mine_, key)], &spell, &r, 1)
                    }
                };
                (m, order)
            })
        };
        let prior = zeros([pass].into_iter().chain(options.keys().copied()));
        let prior = at_ends(prior, unsure);
        let name = top.get("card").get("definition").get("name").py_str();
        let names: Map<Sym, Sym> = [(pass, sym!("Let {name} resolve"))]
            .into_iter()
            .chain(options.keys().map(|c| {
                let called = if saves.contains_key(c) {
                    seat.net.transitions.need(*c).label
                } else {
                    sym!("Counter it with {c}")
                };
                (*c, called)
            }))
            .collect();
        let names = at_ends(names, unsure);
        self.count("stack.weighed");
        let Some(means) = self.explore(&tree, &prior, &play, &bare, &root, &names, None, None)
        else {
            return Ok(None);
        };
        let (means, range) = between_ends(&means, pass);
        let best = *first_max(means.keys(), |k| means[*k]).expect("there are answers");
        let rest: Vec<String> = means
            .iter()
            .filter(|(k, _)| **k != best)
            .map(|(k, v)| format!("{v:+.2} ({})", names[k]))
            .collect();
        let told = format!(
            "{}: {:+.2} over the next turns, against {}.{}",
            names[&best],
            means[&best],
            rest.join(", "),
            unsure_of(range)
        );
        let response = if best == pass {
            let countering = |a: &Action| options.values().any(|own| own.contains(a));
            if !decision.deferred() && !others(decision).iter().all(countering) {
                return Ok(None); // (another answer than a counterspell may be better: `resolving`)
            }
            decision.choose(&passing)
        } else {
            if decision.deferred() {
                let again = match saves.get(&best) {
                    Some(steps) => self.offered(decision, &seat.net, steps).unwrap_or_default(),
                    None => self.counters(decision, &tree, &root, turn, best, top),
                };
                if !again.is_empty() {
                    options.insert(best, again);
                }
            }
            if options[&best].is_empty() {
                self.count("stack.unmapped");
                return Ok(None);
            }
            self.planner.one_of(decision, &options[&best])
        };
        if saves.contains_key(&best) {
            self.count("stack.saved");
        } else if best != pass {
            self.count("stack.countered");
        }
        self.say(decision, names[&best], told, ir!({"model": V5}));
        Ok(Some(response))
    }
}

/// The other end of a move's worth, when what an object of the stack is on is not read (`stack::ends`): a move of its own for
/// the search, which gives both the same place.
const OTHER_END: &str = "~otherEnd";

/// Each move at each end.
fn at_ends<T: Clone>(of: Map<Sym, T>, unsure: bool) -> Map<Sym, T> {
    let mut out = of.clone();
    if unsure {
        let other = of.into_iter().map(|(k, v)| (sym!("{k}{OTHER_END}"), v));
        out.extend(other);
    }
    out
}

/// What each move is worth, half way between its two ends; and the two ends of passing, when there are two.
fn between_ends(means: &Map<Sym, f64>, pass: Sym) -> (Map<Sym, f64>, Option<(f64, f64)>) {
    let other = |k: Sym| means.get(&sym!("{k}{OTHER_END}")).copied();
    let own = means.iter().filter(|(k, _)| !k.ends_with(OTHER_END));
    let worth = own.map(|(k, v)| (*k, other(*k).map_or(*v, |o| (v + o) / 2.0)));
    let range = means.get(&pass).copied().zip(other(pass));
    (worth.collect(), range.map(|(a, b)| (a.min(b), a.max(b))))
}

/// The range, in words.
fn unsure_of(range: Option<(f64, f64)>) -> String {
    range.map_or_else(String::new, |(low, high)| {
        format!(
            " Its target is not read: letting it resolve is worth between {low:+.2} and {high:+.2}."
        )
    })
}

/// The spell of a stack item, as what is left to do when it resolves; the way its controller likes best. And the way it likes
/// least, when the net has none on its real target (`stack::between`).
fn spell_of(
    tree: &TurnTree,
    root: &Rc<Marking>,
    decision: &Decision,
    item: &Ir,
    side: Sym,
    count: &dyn Fn(&str),
) -> Option<(Rc<Objet>, Option<Rc<Objet>>)> {
    *tree.root.borrow_mut() = root.clone();
    let cards = seen(&decision.game.raw, decision.player_id);
    let moves = ways(tree, root, item, side).moves;
    let Some(found) = on_targets(tree, root, moves.clone(), item, &cards) else {
        let name = item.get("card").get("definition").get("name");
        count(&target_unread(text(name)));
        let ends = between(tree, root, moves, item, &cards, side);
        if ends.is_none() {
            count(&target_unweighed(text(name)));
        }
        return ends.map(|(most, least)| (most, Some(least)));
    };
    let found = found.into_iter().filter_map(|(way, effect)| {
        let id = way.id;
        let obj = Objet::Effet(way, effect);
        let after = tree.resout_si(root, &obj)?;
        Some((tree.note(root, &after, side), id, Rc::new(obj)))
    });
    first_max(found, |x| (x.0, x.1)).map(|x| (x.2, None))
}

fn seat_names(decision: &Decision) -> Set<Sym> {
    let players = decision.game.raw.get("players").items();
    let at = players
        .iter()
        .position(|p| p.get("id").py_str() == decision.player_id.as_str())
        .unwrap_or(0);
    [sym!("{at}"), decision.player_id].into_iter().collect()
}

fn is_play(net: &PetriNet, id: Sym) -> bool {
    PLAYS.contains(&net.transitions.need(id).kind.as_str())
}

/// The plays of these steps.
fn plays_of(net: &PetriNet, steps: &[Step]) -> Vec<Sym> {
    steps
        .iter()
        .map(|s| s.transition)
        .filter(|id| is_play(net, *id))
        .collect()
}

/// The plays of these steps, and where the Equipment they move goes.
fn aimed_plays(net: &PetriNet, steps: &[Step]) -> Vec<Sym> {
    steps
        .iter()
        .map(|s| s.transition)
        .filter(|id| is_play(net, *id) || net.transitions.need(*id).is("attach"))
        .collect()
}

fn attacks(net: &PetriNet, line: &Line) -> bool {
    line.steps
        .iter()
        .any(|s| net.transitions.need(s.transition).is("attack"))
}

/// Whether the line plays nothing and does not attack.
pub fn waits(net: &PetriNet, line: &Line) -> bool {
    !attacks(net, line) && !line.steps.iter().any(|s| is_play(net, s.transition))
}

/// Whether the line passes before its first play, and does not attack.
fn passes_first(net: &PetriNet, line: &Line) -> bool {
    let mut kinds = line
        .steps
        .iter()
        .map(|s| net.transitions.need(s.transition).kind);
    let now = kinds.find(|kind| kind.as_str() == "pass" || PLAYS.contains(&kind.as_str()));
    !attacks(net, line) && now.is_none_or(|kind| kind.as_str() == "pass")
}

/// What a position is told apart by from another of the same turn: not by the marks a move leaves for the search alone, which
/// no reading of the game gives back.
fn stood_at(m: &Marking) -> MarkingKey {
    let mut out = m.clone();
    for (place, _) in m.iter() {
        if place.starts_with("equipped:") || place.starts_with("paid:") {
            out.set(place, 0.0);
        }
    }
    out.compact().key()
}

/// The position once the first play of these steps has resolved, and how many of them it took; None when there is none, or when it cannot be told.
fn after_first(net: &Rc<Live>, root: &Marking, steps: &[Step]) -> Option<(Marking, usize)> {
    let at = steps.iter().position(|s| is_play(net, s.transition))?;
    let aims = steps[at + 1..]
        .iter()
        .take_while(|s| net.transitions.need(s.transition).is("attach"))
        .count();
    let mut m = root.clone();
    for (i, step) in steps[..=at + aims].iter().enumerate() {
        let t = net.transitions.need(step.transition);
        if i < at && !t.is("mana") && !t.is("offer") {
            return None; // (a later step's play)
        }
        for _ in 0..step.times.max(1) {
            m = net.settle(&net.try_fire(&m, &t)?);
        }
    }
    if !net.waiting(&m).is_empty() {
        m = net.resolve_held(&m);
    }
    Some((m, at + aims + 1))
}

/// The line whose first play casts, from exile, the copy of the card it casts from my hand. None when there is no such copy.
fn exiled_twin(tree: &TurnTree, root: &Marking, line: &Line) -> Option<Line> {
    let net = &tree.net;
    let at = line.steps.iter().position(|s| is_play(net, s.transition))?;
    let t = net.transitions.need(line.steps[at].transition);
    let card = t.card.filter(|_| t.is("cast"))?;
    let [held, playable, next] =
        ["hand", "playable", "playableNext"].map(|zone| sym!("{zone}:me:{card}"));
    if !t.takes(held) || root.at(playable) < 1.0 {
        return None;
    }
    let way = t.id.as_str().strip_prefix(&format!("cast:me:{card}"))?;
    let twin = net
        .transitions
        .get(sym!("cast:me:{card}@exiled{way}"))
        .filter(|twin| twin.takes(playable))?;
    let mut steps = line.steps.clone();
    steps[at].transition = twin.id;
    let mut position = line.position.clone();
    for (place, n) in [
        (held, 1.0),
        (sym!("hand:me"), 1.0),
        (playable, -1.0),
        (sym!("exile:me"), -1.0),
    ] {
        position.set(place, pymax(position.at(place) + n, 0.0));
    }
    if position.at(next) > position.at(playable) {
        position.set(next, position.at(playable));
    }
    Some(Line {
        label: tree.e.label(&steps),
        steps,
        position,
        ..line.clone()
    })
}

/// `_first`: the line with the best score. Between equal ones the land is played: its drop is lost with the turn. And a card that
/// changes nothing is kept: it may still be of use later. Then the one that plays less: a play worth nothing is not made.
/// A win by waiting (`later`) comes after a win by a move made now: the other player may act before the next one.
fn first_line(lines: &[Line], root: &Marking, drops: &Set<usize>, later: &Set<usize>) -> Line {
    let key = |(i, li): &(usize, &Line)| {
        let drop = if drops.contains(i) { LAND_DROP } else { 0.0 };
        let late = if later.contains(i) { WAITED } else { 0.0 };
        (
            round_to(li.value + drop - late, 9),
            Choice::rank(li),
            or_root(&li.position, root).of("hand:me"),
            -li.plays,
        )
    };
    first_max(lines.iter().enumerate(), key)
        .expect("there are lines")
        .1
        .clone()
}

/// `choice` with a sure win made now in place of the same one made by a later move: the other player may act before it.
fn at_once(e: &WinShare, seat: &Seat, choice: Choice) -> Choice {
    let sure = |line: &Line| line.sure || line.unproved(); // (as good, as far as it was read)
    let Some(at) = index_of(&choice.lines, choice.best.as_ref()) else {
        return choice;
    };
    let later = wins_later(e, &seat.net, &seat.marking, &choice.lines);
    if !later.contains(&at) || !sure(&choice.lines[at]) {
        return choice;
    }
    let mut now = choice.lines.iter().enumerate();
    let best = now.find(|(i, line)| !later.contains(i) && sure(line));
    match best.map(|(_, line)| line.clone()) {
        Some(line) => Choice {
            best: Some(line),
            ..choice
        },
        None => choice,
    }
}

/// The lines that pass now and still win for sure: a play made later does it, for no attack is under way that would.
fn wins_later(e: &WinShare, net: &PetriNet, root: &Marking, lines: &[Line]) -> Set<usize> {
    let step = usize::try_from(e.where_(root).1).ok();
    let fights = step.and_then(|i| STEPS.get(i)).is_some_and(|step| {
        [
            "declareAttackers",
            "declareBlockers",
            "firstStrikeDamage",
            "combatDamage",
        ]
        .contains(step)
    });
    let waiting = lines
        .iter()
        .enumerate()
        .filter(|(_, li)| !fights && li.value > OPEN + EPS && passes_first(net, li));
    waiting.map(|(i, _)| i).collect()
}

/// The lines that play a land.
fn drops(net: &PetriNet, lines: &[Line]) -> Set<usize> {
    lines
        .iter()
        .enumerate()
        .filter(|(_, li)| {
            li.steps
                .iter()
                .any(|x| net.transitions.need(x.transition).is("land"))
        })
        .map(|(i, _)| i)
        .collect()
}

fn ended(tree: &TurnTree, root: &Marking, game: &Played) -> f64 {
    if game.won {
        return 1.0;
    }
    first_max(
        game.ends
            .iter()
            .map(|m| on_scale(tree.acquis(root, m, me()))),
        |v| *v,
    )
    .expect("the turn ended somewhere")
}

/// `_kind`: the kind of permanent a card of mine is in the net.
fn kind_of(net: &PetriNet, name: &str) -> Option<Sym> {
    net.kinds
        .iter()
        .find(|((side, k), info)| {
            *side == *"me"
                && !k.contains("+")
                && front(info.card.filter(|c| !c.is_empty()).unwrap_or(*k).as_str()) == front(name)
        })
        .map(|((_, k), _)| *k)
}

/// Where the game is: a mana ability changes none of it.
fn spot(decision: &Decision) -> String {
    let raw = &decision.game.raw;
    let stack = raw.get("stack").items().iter().map(|o| {
        if o.get("id").truthy() {
            o.get("id")
        } else {
            o.get("instanceId")
        }
        .py_str()
    });
    let at = [
        raw.get("turnNumber").py_str(),
        raw.get("step").py_str(),
        raw.get("activePlayer").py_str(),
    ];
    at.into_iter()
        .chain(stack)
        .collect::<Vec<String>>()
        .join("\n")
}

/// The mana an ability makes, and what it costs: its colours, and any mana.
#[derive(Clone, Debug, PartialEq)]
pub struct ManaMade {
    pub symbols: Vec<Sym>,
    pub cost: Vec<(Sym, i64)>,
    pub generic: i64,
}

/// The mana a move of the net costs from here: its colours, and any mana.
fn mana_cost(t: &Transition, marking: &Marking) -> (Vec<(Sym, i64)>, i64) {
    let side = format!("mana:{}:", py_name(t.side));
    let mut cost: Map<Sym, i64> = Map::default();
    for (p, w) in &t.inputs {
        let n = round_int(w.value(marking));
        if let Some(colour) = p.as_str().strip_prefix(&side).filter(|_| n > 0) {
            cost.insert(Sym::new(colour), n);
        }
    }
    (
        cost.into_iter().collect(),
        t.generic
            .map_or(0, |(_, w)| round_int(w.value(marking)).max(0)),
    )
}

/// The mana a move of the net makes, one symbol each.
fn symbols(t: &Transition) -> Vec<Sym> {
    let side = format!("mana:{}:", py_name(t.side));
    let made = t.outputs.iter().filter_map(|(p, w)| {
        Some((
            Sym::new(p.as_str().strip_prefix(&side)?),
            round_int(w.constant().unwrap_or(0.0)),
        ))
    });
    made.flat_map(|(colour, n)| (0..n).map(move |_| colour))
        .collect()
}

/// Whether sources, each used once at most for one of the mana it lists, pay for a cost: its colours, then any mana for the rest
/// (below zero: mana to spare). What a source costs in turn is owed with the rest: those that cost some come first, so that the
/// others' colours pay for theirs.
pub fn pays(cost: &[(Sym, i64)], generic: i64, mut sources: Vec<Vec<ManaMade>>) -> bool {
    type Owed = (Vec<(Sym, i64)>, i64);
    let listed = |colours: Map<Sym, i64>| {
        let mut owed: Vec<(Sym, i64)> = colours.into_iter().filter(|(_, n)| *n > 0).collect();
        owed.sort_unstable();
        owed
    };
    let mut left: Set<Owed> = Set::default();
    left.insert((listed(cost.iter().copied().collect()), generic.max(0)));
    sources.sort_by_key(|source| {
        !source
            .iter()
            .any(|made| !made.cost.is_empty() || made.generic != 0)
    });
    for source in &sources {
        let mut reached = left.clone();
        for (owed, rest) in &left {
            for made in source {
                let (mut colours, mut extra): (Map<Sym, i64>, i64) =
                    (owed.iter().copied().collect(), 0);
                for symbol in &made.symbols {
                    match colours.get_mut(symbol) {
                        Some(n) if *n > 0 => *n -= 1,
                        _ => extra += 1,
                    }
                }
                made.cost
                    .iter()
                    .for_each(|(colour, n)| *colours.entry(*colour).or_insert(0) += n);
                reached.insert((listed(colours), rest - extra + made.generic));
            }
        }
        left = reached;
    }
    left.iter()
        .any(|(owed, rest)| owed.is_empty() && *rest <= 0)
}

/// Whether the lack of mana may be why the Engine does not offer this move. A card it offers for something else (a land on its
/// other face, an ability) may still lack the mana for this.
fn short_of_mana(decision: &Decision, net: &PetriNet, move_: &Transition) -> bool {
    if let Some(refusal) = decision.refusal().filter(|_| decision.deferred()) {
        return refusal == *"noLegalAction" || refusal == *"illegalNumber";
    }
    let cards: Set<Sym> = sources(decision, net, move_).iter().map(Card::id).collect();
    !decision
        .actions_of(if move_.is("cast") {
            "castSpell"
        } else {
            "activateAbility"
        })
        .iter()
        .any(|a| {
            mana_made(a).is_empty() && a.card_instance_id().is_some_and(|id| cards.contains(&id))
        })
}

/// The mana a line makes before its first move with something else than the source itself: a card of the hand, other permanents
/// tapped or given up, a counter put on the source. The Engine does not pay with it by itself. What a sacrifice names no place
/// for (which creature goes) is not told by the net: it is left out.
pub fn given_mana(net: &PetriNet, steps: &[Step]) -> Vec<Step> {
    let mut out = vec![];
    for step in steps {
        let t = net.transitions.need(step.transition);
        if !t.is("mana") {
            break;
        }
        let (mut took, mut own) = (0, true);
        for (p, w) in &t.inputs {
            let parts: Vec<&str> = p.as_str().splitn(3, ':').collect();
            let [zone, side, kind] = parts[..] else {
                continue;
            };
            let there = ON_BATTLEFIELD.contains(&zone);
            if there || zone == "hand" {
                took += 1;
                own &= there
                    && w.constant() == Some(1.0)
                    && meet(
                        &names(t.card),
                        &names(Some(kind_name(net, Sym::new(side), Sym::new(kind)))),
                    );
            }
        }
        let counted = t.outputs.iter().any(|(p, _)| p.starts_with("pctr:"));
        if took > 1 || took == 1 && (!own || counted) {
            out.push(step.clone());
        }
    }
    out
}

/// Whether I may have something to answer a spell with; with nothing, it is not worth a net. A card of my hand at instant speed,
/// with an untapped source of mana or another cost to pay, or an ability of a permanent (a land's answers no spell). Generous:
/// what is really legal is asked later.
fn may_answer(decision: &Decision) -> bool {
    if !decision.deferred() {
        return decision
            .actions()
            .iter()
            .any(|a| !a.is("passPriority") && !a.decisions().get("manaAbility").truthy());
    }
    let none = Ir::Null;
    let mine = decision.game.player(decision.player_id).unwrap_or(&none);
    let mut mana = false;
    for held in mine.get("battlefield").items() {
        let (card, has) = (definition(held), |kind: &str| {
            definition(held)
                .get("rules")
                .items()
                .iter()
                .any(|r| *r.get("kind") == *kind)
        });
        let line = text(card.get("typeLine"));
        if has("activatedAbility") && !line.contains("Land") && !line.contains("Planeswalker") {
            return true;
        }
        mana |= !held.get("tapped").truthy() && (line.contains("Land") || has("manaAbility"));
    }
    mine.get("hand").items().iter().any(|held| {
        let card = definition(held);
        let has = |kind: &str| {
            card.get("rules")
                .items()
                .iter()
                .any(|r| *r.get("ability").get("kind") == *kind)
        };
        let cost = card.get("manaCost");
        (text(card.get("typeLine")).contains("Instant") || has("flash"))
            && (mana || has("alternativeCost") || !cost.truthy() || *cost == *"{0}")
    })
}

/// `_sources`: my objects that may be what this move is played from, the likeliest first: in the zone the net takes the card from
/// (else the battlefield for an ability, the hand for the rest), one in the state the move takes it in first, then an untapped one
/// before a tapped one. Copies in another zone than
/// the battlefield are one, but for those an effect lets me play.
fn sources(decision: &Decision, net: &PetriNet, move_: &Transition) -> Vec<Card> {
    let wanted = names(acting_card(net, move_));
    let taken = played_from(net, move_).into_iter();
    let first = if move_.is("activate") || move_.is("mana") {
        "battlefield"
    } else {
        "hand"
    };
    let zones: Set<&str> = taken
        .chain([
            first,
            "hand",
            "battlefield",
            "graveyard",
            "exile",
            "commandZone",
        ])
        .collect();
    // those an effect lets me play go first, the soonest lost first, and are each their own
    let allowed: Map<Sym, i64> = decision
        .game
        .raw
        .get("permissions")
        .items()
        .iter()
        .filter(|p| p.is_map() && matches!(p.get("action").py_str().as_str(), "play" | "cast"))
        .filter(|p| {
            // (mine, begun, and not over)
            let turn = decision.game.turn();
            p.get("playerId").py_str() == decision.player_id.as_str()
                && whole(p.get("expiresAfterTurn")).is_none_or(|last| last >= turn)
                && whole(p.get("startsOnTurn")).is_none_or(|first| first <= turn)
        })
        .map(|p| {
            (
                Sym::from(p.get("cardInstanceId").py_str()),
                whole(p.get("expiresAfterTurn")).unwrap_or(0),
            )
        })
        .collect();
    let state = source_state(net, move_);
    let mut found: Map<Sym, Card> = Map::default();
    for zone in zones {
        let mut cards = decision.game.my_zone(zone);
        let until = |c: &Card| {
            allowed
                .get(&c.id())
                .copied()
                .filter(|n| *n != 0)
                .unwrap_or(1_000_000_000)
        };
        let other =
            |c: &Card| state.is_some_and(|state| permanent_state(decision, c.id()) != Some(state));
        cards.sort_by_key(|c| {
            (
                other(c),
                c.tapped(),
                !allowed.contains_key(&c.id()),
                until(c),
            )
        });
        for card in cards
            .into_iter()
            .filter(|c| meet(&names(Some(c.name())), &wanted))
        {
            found
                .entry(
                    if zone == "battlefield" || allowed.contains_key(&card.id()) {
                        card.id()
                    } else {
                        Sym::new(zone)
                    },
                )
                .or_insert(card);
        }
    }
    found.into_values().collect()
}

/// `_stated`: what the net chose for this move, as the Engine names it: the X it pays and the modes.
fn stated(move_: &Transition, card: &Ir) -> Ir {
    let (definition, x, modes) = (definition(card), move_.told("x"), move_.told("modes"));
    let index = if let Ir::Int(n) = move_.told("ability") {
        Some(*n)
    } else {
        None
    };
    let rules = definition.get("rules").items();
    // (Python's negative index counts from the end)
    let rule = index.and_then(|n| {
        rules.get(if n < 0 {
            rules.len().checked_sub(n.unsigned_abs() as usize)?
        } else {
            n as usize
        })
    });
    let paid = if move_.is("cast") {
        definition.get("manaCost")
    } else {
        rule.map_or(&Ir::Null, |r| r.get("costs"))
    }
    .py_str();
    let mut out = Ir::empty();
    if let Some(n) = x
        .num()
        .filter(|n| n.fract() == 0.0 && (paid.contains("{X}") || paid.contains("xValue")))
    {
        out = out.with("decisions", ir!({"xValue": n as i64}));
    }
    if move_.is("cast") && modes.is_list() && modes.truthy() {
        out = out.with(
            "modes",
            Ir::list(
                modes
                    .items()
                    .iter()
                    .map(Ir::py_str)
                    .collect::<Vec<String>>(),
            ),
        );
    }
    out
}

/// `_announced`: the numbers this cast of a counterspell was read with, as the Engine names them: X, the copies replicate pays for.
fn announced(cast: &Transition) -> Map<Sym, i64> {
    [
        ("xValue", cast.told("x")),
        ("replicateCount:0", cast.told("replicate")),
    ]
    .into_iter()
    .filter_map(|(name, n)| Some((Sym::new(name), n.num()? as i64)))
    .collect()
}

/// Whether a card of the position bears this name (a card with two faces, that of its front): an Engine without
/// `statedCardNames` takes no other name.
fn in_sight(marking: &Marking, name: Sym) -> bool {
    let (end, front) = (format!(":{name}"), format!(":{name} // "));
    marking.iter().any(|(p, v)| {
        v > 0.0
            && (p.ends_with(&end) || p.contains(&front))
            && !p.starts_with("lib:")
            && !p.starts_with("named:")
    })
}

/// The position with the hidden cards of a deal.
fn with(marking: &Marking, cards: &Marking) -> Marking {
    let mut out = marking.clone();
    cards.iter().for_each(|(place, n)| out.add(place, n));
    out
}

/// Whether the option targets that stack item, when it names one.
fn aims(action: &Action, item: &Ir) -> bool {
    let said = |value: &Ir| {
        if value.truthy() {
            value.py_str()
        } else {
            String::new()
        }
    };
    let said = said(action.targets()) + &said(action.decisions());
    !said.contains("stackId") || said.contains(&format!("'{}'", item.get("id").py_str()))
}

/// `_same`: three quarters of the smaller list in common, 45 cards at most (a draft deck has 40 in all).
fn same_list(a: &DeckList, b: &DeckList) -> bool {
    let size = a.copies.values().sum::<i64>().min(b.copies.values().sum());
    let shared: i64 = a
        .copies
        .iter()
        .filter_map(|(c, n)| b.copies.get(c).map(|m| *n.min(m)))
        .filter(|n| *n > 0)
        .sum();
    size > 0 && shared as f64 >= (0.75 * size as f64).min(45.0)
}

/// `_settled`: one move is ahead of each other by three standard errors, with eight playouts each at least.
fn settled(got: &Map<Sym, Vec<f64>>) -> bool {
    if got.values().any(|v| v.len() < 8) {
        return false;
    }
    let mut stats: Vec<(f64, f64)> = got
        .values()
        .map(|v| (exact::mean(v), exact::variance(v) / v.len() as f64))
        .collect();
    stats.sort_by(|a, b| b.partial_cmp(a).expect("a score"));
    let (best, spread) = stats[0];
    stats[1..]
        .iter()
        .all(|(mean, other)| best - mean > 3.0 * (spread + other).sqrt() + 1e-6)
}

// Not used by v5, not ported: `_plan_passes` (always None), `prefer` (the live `_decide` gives none), `submits`, `store` and `_trace`
// (the caller's), `_named`

#[cfg(test)]
mod tests {
    use super::*;

    fn made(symbols: &str, generic: i64) -> ManaMade {
        ManaMade {
            symbols: symbols.chars().map(|c| Sym::from(c.to_string())).collect(),
            cost: vec![],
            generic,
        }
    }
    fn cost(colours: &str) -> Vec<(Sym, i64)> {
        colours
            .chars()
            .map(|c| (Sym::from(c.to_string()), 1))
            .collect()
    }

    #[test]
    fn what_pays_for_a_cost() {
        let cases: [(&str, i64, &[&[&str]], bool); 7] = [
            ("R", 2, &[&["CC"], &["R"]], true),
            ("R", 2, &[&["R"], &["R"]], false), // (the first land makes one mana only)
            ("R", 2, &[&["R"], &["W", "U"], &["R"]], true),
            ("RG", 0, &[&["R", "G"], &["R"]], true),
            ("RG", 0, &[&["R", "G"], &["U"]], false),
            ("U", 2, &[&["WWW", "UUU"]], true),
            ("", 0, &[], true),
        ];
        for (colours, generic, sources, paid) in cases {
            let sources = sources
                .iter()
                .map(|source| source.iter().map(|symbols| made(symbols, 0)).collect())
                .collect();
            assert_eq!(
                pays(&cost(colours), generic, sources),
                paid,
                "{colours} {generic}"
            );
        }
    }

    #[test]
    fn what_a_source_costs_is_owed_too() {
        let star = || vec![made("U", 1), made("R", 1)]; // ({1}: one mana of any colour)
        let red = || vec![made("R", 0)];
        assert!(
            pays(&cost("U"), 0, vec![star(), red()]) && pays(&cost("U"), 0, vec![red(), star()])
        );
        assert!(!pays(&cost("U"), 0, vec![star()]) && !pays(&cost("U"), 1, vec![star(), red()]));
        assert!(!pays(&cost("U"), 0, vec![star(), star()]));
    }
}
