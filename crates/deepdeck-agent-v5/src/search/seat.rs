//! Port of `search_state.py`: what one search holds about a net for one player, and how it reads a position.
//!
//! Only what v5's readers ask of it. The proof search's own state (its filtered mover, the indexes of the opponent's
//! answers, the table, the memory budget, the settings of `prove`) is not ported: no decision of v5 makes a proof.

use crate::search::block_answers::Declared;
use crate::search::mover::{ManaClasses, Mover};
use crate::search::step::MarkingKey;
use deepdeck_net::build::combat_moves::block_requirements;
use deepdeck_net::relax::{HResult, Relaxation};
use deepdeck_net::zones::{STEPS, phase_place};
use deepdeck_net::{Guard, Live, Map, Marking, Set, Sym, Transition, marking_key, sym};
use rustc_hash::FxHashMap;
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

pub const H_CACHE: usize = 20000;
pub const MAX_BLOCK_SETS: i64 = 256;
pub const VERIFY_BLOCK_SETS: i64 = 4096;

/// `search_state.py:104` and the classes above it, for v5's readers.
pub struct Seat {
    pub net: Rc<Live>,
    pub player: Sym,
    pub opponent: Sym,
    pub classes: ManaClasses,
    /// None: `Relaxation(net, player, compiled=False)`, a relaxation nobody asks anything of (Playbook v3.2 on).
    pub me: Option<Rc<Relaxation>>,
    pub them: Option<Rc<Relaxation>>,
    pub goal: Sym,
    pub their_goal: Sym,
    pub all_my_moves: Rc<Mover>,
    pub their_moves: Rc<Mover>,
    pub owed_places: Vec<Sym>,
    /// The defender's block transitions.
    pub blocks: Vec<Arc<Transition>>,
    pub must_block: Vec<Guard>,
    pub max_block_sets: Cell<i64>,
    pub verify_block_sets: Cell<i64>,
    pub blocks_complete: Cell<bool>,
    pub block_evaluator: RefCell<Option<Rc<dyn Fn(&Marking, &Marking) -> f64>>>,
    pub(crate) h: RefCell<FxHashMap<(bool, MarkingKey), Rc<HResult>>>,
    pub(crate) trades: RefCell<FxHashMap<Sym, i64>>,
    pub(crate) attacks: OnceCell<Vec<Arc<Transition>>>,
    pub(crate) attack_triggers: OnceCell<Vec<(Sym, Arc<Transition>)>>,
    pub(crate) block_needs: OnceCell<Map<Sym, Set<Sym>>>,
    pub(crate) block_places: OnceCell<Set<Sym>>,
    pub(crate) declared: RefCell<FxHashMap<(MarkingKey, i64), Option<Rc<Declared>>>>,
    pub(crate) declared_size: Cell<usize>,
    pub(crate) every_reply: OnceCell<Rc<Mover>>,
    pub(crate) reply_choices: OnceCell<Vec<Arc<Transition>>>,
    pub(crate) stops: RefCell<FxHashMap<Sym, Rc<(Vec<Arc<Transition>>, Vec<Arc<Transition>>)>>>,
}

impl Seat {
    pub fn new(
        net: Rc<Live>,
        player: Sym,
        relaxation: Option<Rc<Relaxation>>,
        opponent_relaxation: Option<Rc<Relaxation>>,
        classes: Option<ManaClasses>,
    ) -> Self {
        let opponent = net
            .players
            .iter()
            .copied()
            .find(|p| *p != player)
            .expect("a net has two players");
        let classes = classes.unwrap_or_default();
        let mut owed: Set<Sym> = Set::from_iter([sym!("edict:{opponent}")]);
        owed.extend(
            net.transitions
                .values()
                .filter(|t| t.side == Some(opponent) && t.told("owes").truthy())
                .map(|t| Sym::from(t.told("owes").py_str())),
        );
        owed.sort_unstable();
        let all_my_moves = Rc::new(Mover::new(
            net.clone(),
            player,
            None,
            true,
            true,
            Some(&classes),
        ));
        let their_moves = Rc::new(Mover::new(
            net.clone(),
            opponent,
            None,
            false,
            true,
            Some(&classes),
        ));
        let blocks = their_moves
            .choices
            .iter()
            .filter(|t| t.is("block"))
            .cloned()
            .collect();
        let must_block = net
            .transitions
            .get(sym!("pass:{player}:declareBlockers"))
            .map_or(vec![], |passing| {
                let required = block_requirements(net.net(), player);
                passing
                    .guards
                    .iter()
                    .filter(|g| required.contains(g))
                    .cloned()
                    .collect()
            });
        Self {
            player,
            opponent,
            classes,
            me: relaxation,
            them: opponent_relaxation,
            goal: sym!("Victory:{player}"),
            their_goal: sym!("Victory:{opponent}"),
            all_my_moves,
            their_moves,
            owed_places: owed.into_iter().collect(),
            blocks,
            must_block,
            max_block_sets: Cell::new(MAX_BLOCK_SETS),
            verify_block_sets: Cell::new(VERIFY_BLOCK_SETS),
            blocks_complete: Cell::new(true),
            block_evaluator: RefCell::default(),
            h: RefCell::default(),
            trades: RefCell::default(),
            attacks: OnceCell::new(),
            attack_triggers: OnceCell::new(),
            block_needs: OnceCell::new(),
            block_places: OnceCell::new(),
            declared: RefCell::default(),
            declared_size: Cell::new(0),
            every_reply: OnceCell::new(),
            reply_choices: OnceCell::new(),
            stops: RefCell::default(),
            net,
        }
    }

    /// The relaxed h, mine or `theirs`. No pump is ever learned here, so there is no `plain` one.
    pub fn h(&self, marking: &Marking, theirs: bool) -> Rc<HResult> {
        let key = (theirs, marking_key(marking));
        if let Some(cached) = self.h.borrow().get(&key) {
            return cached.clone();
        }
        let relaxation = if theirs { &self.them } else { &self.me };
        let relaxation = relaxation
            .as_ref()
            .expect("this search was given no relaxation");
        let result = Rc::new(relaxation.evaluate(marking, true));
        let mut held = self.h.borrow_mut();
        if held.len() >= H_CACHE {
            held.clear();
        }
        held.insert(key, result.clone());
        result
    }

    pub fn my_turn(&self, marking: &Marking) -> bool {
        STEPS
            .iter()
            .any(|s| marking.at(phase_place(&self.player, s)) >= 1.0)
    }

    pub fn terminal(&self, marking: &Marking, horizon: bool) -> Option<&'static str> {
        if marking.at(self.goal) >= 1.0 {
            return Some("win");
        }
        if marking.at(self.their_goal) >= 1.0 || marking.at(sym!("Lost:{}", self.player)) >= 1.0 {
            return Some("loss");
        }
        if self
            .net
            .players
            .iter()
            .all(|q| *q == self.player || marking.at(sym!("Lost:{q}")) >= 1.0)
        {
            return Some("win");
        }
        (horizon && !self.my_turn(marking)).then_some("horizon")
    }

    /// `ban`: the moves the Engine refused are left out.
    pub fn ban(&self, transitions: impl IntoIterator<Item = Sym>) {
        *self.all_my_moves.banned.borrow_mut() = transitions.into_iter().collect();
    }

    /// The opponent's moves with nothing left out.
    pub fn reply_mover(&self) -> &Rc<Mover> {
        self.every_reply.get_or_init(|| {
            Rc::new(Mover::new(
                self.net.clone(),
                self.opponent,
                None,
                false,
                false,
                Some(&self.classes),
            ))
        })
    }
}

impl Seat {
    pub fn weigh(&self, shed: bool, f: &mut dyn FnMut(&str, usize)) {
        { let n = self.h.borrow().len(); if shed { *self.h.borrow_mut() = Default::default(); } f("seat.h", n); }
        { let n = self.declared.borrow().len(); if shed { *self.declared.borrow_mut() = Default::default(); } f("seat.declared", n); }
        { let n = self.stops.borrow().len(); if shed { *self.stops.borrow_mut() = Default::default(); } f("seat.stops", n); }
        self.all_my_moves.weigh(shed, f);
        self.their_moves.weigh(shed, f);
        if let Some(m) = self.every_reply.get() { m.weigh(shed, f); }
    }
}

impl Seat {
    pub fn turned(&self) {
        self.all_my_moves.turned();
        self.their_moves.turned();
        if let Some(m) = self.every_reply.get() { m.turned(); }
    }
}
