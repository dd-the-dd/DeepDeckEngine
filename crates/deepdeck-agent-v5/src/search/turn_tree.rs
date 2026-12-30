//! Port of `turn_tree.py`: the turns after a move, played out. A stack, priority to each player in turn,
//! counterspells on counterspells, and choices made without seeing the other hand. The names are the Python's (French).
//!
//! A spell of the net is cut in two (`TurnTree::coupe`): what is paid as it is announced, and what it does when it
//! resolves. In between, the other player may answer (`parole`), and so on until both pass.

use crate::search::debts::in_debt;
use crate::search::mover::{Mover, aimed_apart, move_id};
use crate::search::relevant_numbers::{Doubt, Watch, order};
use crate::search::scenarios::{Line, PLAYS};
use crate::search::seat::Seat;
use crate::search::step::Moved;
use crate::search::step::Step;
use crate::search::win_now::Gains;
use crate::search::win_share::{ATTACKS, OPEN, WinShare, no_landmarks, put_off};
use deepdeck_net::cards::cast_profile::{matches, parse_cost};
use deepdeck_net::cards::repeated_process::passes_again;
use deepdeck_net::expr::{constant, lin};
use deepdeck_net::net::{GENERIC_FIRST, Op, Uncounterable, bind_arcs, split_arcs};
use deepdeck_net::pynum::{crc32, first_max, first_min, float_repr, pymax, pymin};
use deepdeck_net::pyrandom::Random;
use deepdeck_net::zones::{BATTLEFIELD_ZONES, STEPS, phase_place};
use deepdeck_net::{
    Expr, Guard, Ir, Live, Map, Marking, MarkingKey, Set, Sym, Transition, marking_key, sym,
};
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

/// What waits for a card of the library, or for a choice the steps do not say.
pub const REQUESTS: [&str; 6] = [
    "drawReq:",
    "lookReq:",
    "digReq:",
    "exileReq:",
    "giveReq:",
    "againReq:",
];
const GIVEN: [&str; 5] = [
    "given:",
    "givenAway:",
    "givenKept:",
    "givenReady:",
    "copied:",
];
/// What the way of a trigger on the stack tells of the amount its event told (`TurnTree::autrement`).
pub const AMOUNT: &str = "eventAmount";
const INFINI: f64 = f64::INFINITY;
/// The share of the time left that one combat of a game played ahead may take for the less usual blocks (`blocs`).
const RIPOSTE: f64 = 0.01;
/// The mark on the end of a game won by an attack some blocks of which were not read: it is no sure win.
const NON_LUS: &str = "unreadBlocks";

type Move = Arc<Transition>;
/// Each library's order, by player (and `meulees:<player>`: the cards just milled).
pub type Ordre = Map<Sym, Vec<Sym>>;
/// A deal: the hidden cards, and both libraries' order.
pub type Tirage = (Marking, Ordre);
/// Opens a game: the position where my move is made, and the libraries' order.
pub type Ouvre = Rc<dyn Fn() -> (Marking, Ordre)>;

/// `p.split(":")[0]`.
fn zone(place: &str) -> &str {
    place.split(':').next().unwrap_or("")
}
/// `p.split(":")[1]`, or nothing.
fn joueur(place: &str) -> &str {
    place.split(':').nth(1).unwrap_or("")
}
/// `p.split(":", 2)[2]`, or nothing.
fn nom(place: &str) -> &str {
    place.splitn(3, ':').nth(2).unwrap_or("")
}
fn plain(place: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|x| place.starts_with(x))
}
/// `{p: v for p, v in m.items() if v and keep(p)}`.
fn garde_ce_qui(m: Marking, keep: impl Fn(Sym) -> bool) -> Marking {
    m.iter().filter(|(p, v)| *v != 0.0 && keep(*p)).collect()
}
fn carte(t: &Transition) -> Sym {
    t.card.filter(|c| !c.is_empty()).unwrap_or(t.id)
}
/// `math.comb`.
fn comb(n: i64, k: i64) -> u128 {
    if k > n {
        return 0;
    }
    let k = k.min(n - k);
    (0..k).fold(1u128, |c, i| c * (n - i) as u128 / (i + 1) as u128)
}

// -- chance: the two draws of `random.Random` that `pyrandom` does not have

/// `random.Random(0)`, for `gauss` and `betavariate`.
struct Sort {
    hasard: Random,
    suivant: Option<f64>,
}
impl Sort {
    fn gauss(&mut self, mu: f64, sigma: f64) -> f64 {
        let z = self.suivant.take().unwrap_or_else(|| {
            let angle = self.hasard.random() * (2.0 * std::f64::consts::PI);
            let rayon = (-2.0 * (1.0 - self.hasard.random()).ln()).sqrt();
            self.suivant = Some(angle.sin() * rayon);
            angle.cos() * rayon
        });
        mu + z * sigma
    }
    fn gamma(&mut self, alpha: f64) -> f64 {
        if alpha > 1.0 {
            let ainv = (2.0 * alpha - 1.0).sqrt();
            let bbb = alpha - 4.0_f64.ln();
            let ccc = alpha + ainv;
            loop {
                let u1 = self.hasard.random();
                if !(1e-7 < u1 && u1 < 0.9999999) {
                    continue;
                }
                let u2 = 1.0 - self.hasard.random();
                let v = (u1 / (1.0 - u1)).ln() / ainv;
                let x = alpha * v.exp();
                let z = u1 * u1 * u2;
                let r = bbb + ccc * v - x;
                if r + (1.0 + 4.5_f64.ln()) - 4.5 * z >= 0.0 || r >= z.ln() {
                    return x;
                }
            }
        } else if alpha == 1.0 {
            -(1.0 - self.hasard.random()).ln()
        } else {
            loop {
                let u = self.hasard.random();
                let b = (std::f64::consts::E + alpha) / std::f64::consts::E;
                let p = b * u;
                let x = if p <= 1.0 {
                    p.powf(1.0 / alpha)
                } else {
                    -((b - p) / alpha).ln()
                };
                let u1 = self.hasard.random();
                if p > 1.0 {
                    if u1 <= x.powf(alpha - 1.0) {
                        return x;
                    }
                } else if u1 <= (-x).exp() {
                    return x;
                }
            }
        }
    }
    fn beta(&mut self, alpha: f64, beta: f64) -> f64 {
        let y = self.gamma(alpha);
        if y != 0.0 {
            y / (y + self.gamma(beta))
        } else {
            0.0
        }
    }
}

// -- what a player may play

/// What a player may play at a position, read move by move: what is read stays when the time stops, and the rest
/// starts again from there. One way of each card first (`premiers` moves), then its other ways. Of a chosen number (an
/// X), those that change something here: the `utiles` first moves; the other numbers come after everything.
pub struct Possibles {
    net: Rc<Live>,
    mover: Rc<Mover>,
    m: Marking,
    watch: Rc<OnceCell<Watch>>,
    lus: Vec<Rc<Vec<Moved>>>,
    suite: Vec<Move>,
    pub premiers: usize,
    reste: Option<Vec<Move>>,
    taxes: Vec<i64>,
    pub utiles: usize,
    doutes: Map<Sym, Doubt>,
    avant: Vec<Move>,
}

impl Possibles {
    fn new(
        net: &Rc<Live>,
        mover: &Rc<Mover>,
        m: &Marking,
        taxes: Vec<i64>,
        watch: &Rc<OnceCell<Watch>>,
    ) -> Self {
        let (pool, ici) = mover.pool(m, None, true);
        let ids: Set<Sym> = pool.iter().map(|t| t.id).collect();
        let mut rang: Map<(Sym, Sym), Move> = Map::default();
        let mut reste: Vec<Move> = vec![];
        for t in &pool {
            if !PLAYS.contains(&t.kind.as_str())
                || net.aimless.contains(&t.id)
                || !mover.within(t, &ici)
            {
                continue;
            }
            if t.told("genericFirst").truthy() {
                let base =
                    t.id.rsplit_once(GENERIC_FIRST)
                        .map_or(t.id, |(base, _)| base.into());
                if ids.contains(&base) {
                    continue; // another payment of the same move
                }
            }
            reste.push(t.clone());
        }
        for t in &reste {
            rang.entry((t.kind, carte(t))).or_insert_with(|| t.clone());
        }
        let suite: Vec<Move> = rang.into_values().collect();
        let premiers = suite.len();
        Self {
            net: net.clone(),
            mover: mover.clone(),
            m: m.clone(),
            watch: watch.clone(),
            lus: vec![],
            suite,
            premiers,
            utiles: premiers + usize::from(reste.len() > premiers),
            reste: Some(reste),
            taxes,
            doutes: Map::default(),
            avant: vec![],
        }
    }

    pub fn len(&self) -> usize {
        self.suite.len() + usize::from(self.reste.is_some())
    }

    /// What follows the first moves: the numbers that count, none of them paid (`order`), then the others.
    pub fn ouvre(&mut self) {
        let Some(reste) = &self.reste else { return };
        let watch = self.watch.get_or_init(|| Watch::new(&self.net));
        let found = order(&self.mover, watch, &self.m, reste, &self.taxes);
        self.doutes = found.doubts;
        let vus: Set<Sym> = self.suite.iter().map(|t| t.id).collect();
        let mut rang: Map<(Sym, Sym), i64> = Map::default();
        let mut rangs: Vec<(i64, &Move)> = vec![];
        for t in &found.first {
            let k = rang
                .entry((t.kind, carte(t)))
                .and_modify(|n| *n += 1)
                .or_insert(0);
            rangs.push((*k, t));
        }
        rangs.sort_by_key(|(rang, _)| *rang);
        self.suite.extend(
            rangs
                .into_iter()
                .filter(|(_, t)| !vus.contains(&t.id))
                .map(|(_, t)| t.clone()),
        );
        self.utiles = self.suite.len();
        self.suite
            .extend(found.later.iter().filter(|t| !vus.contains(&t.id)).cloned());
        self.reste = None;
        self.avant = self.suite[..self.premiers]
            .iter()
            .filter(|t| self.doutes.contains_key(&t.id))
            .cloned()
            .collect();
    }

    /// Does the payment of the number `t` leave what pays for what it is kept for? Else the number that does, read
    /// right after it.
    fn verifie(&mut self, t: &Transition) {
        let Some(d) = self.doutes.get(&t.id) else {
            return;
        };
        let i = (self.lus.len() + 1).min(self.suite.len());
        let vus: Set<Sym> = self.suite[..self.utiles].iter().map(|x| x.id).collect();
        let plus: Vec<Move> = d
            .settle(&self.mover, &self.m)
            .into_iter()
            .filter(|x| !vus.contains(&x.id))
            .collect();
        let ids: Set<Sym> = plus.iter().map(|x| x.id).collect();
        let fin: Vec<Move> = self
            .suite
            .split_off(i)
            .into_iter()
            .filter(|x| !ids.contains(&x.id))
            .collect();
        self.utiles += plus.len();
        self.suite.extend(plus);
        self.suite.extend(fin);
        self.doutes.shift_remove(&t.id);
    }

    /// The moves of the i-th transition: (the steps, the position after them).
    pub fn lire(&mut self, i: usize) -> Rc<Vec<Moved>> {
        if i >= self.premiers && self.reste.is_some() {
            self.ouvre();
        }
        if i >= self.suite.len() {
            return Rc::default();
        }
        while self.lus.len() <= i {
            for t in self
                .avant
                .clone()
                .into_iter()
                .chain([self.suite[self.lus.len()].clone()])
            {
                self.verifie(&t);
            }
            self.avant = vec![];
            let choix = [self.suite[self.lus.len()].clone()];
            let lus = self
                .mover
                .moves(&self.m, Some(&choix), false, None, true, false)
                .into_iter()
                .map(|(mv, c)| {
                    if self.net.waiting(&c).is_empty() {
                        (mv, c)
                    } else {
                        (mv, self.net.resolve_held(&c))
                    }
                })
                .collect();
            self.lus.push(Rc::new(lus));
        }
        self.lus[i].clone()
    }
}

// -- the games

/// A way to play a turn to its end: its preferences (`TurnTree::envie`), and what its games won. One is another by
/// itself (`Rc::ptr_eq`).
#[derive(Debug, Default)]
pub struct Bras {
    pub apres: bool,
    pub vise: bool,
    pub gout: Rc<RefCell<FxHashMap<Sym, f64>>>,
    pub parties: Cell<i64>,
    pub gagnees: Cell<i64>,
}

/// Whether a card of these was played (`Suivie`).
pub type Touche = Rc<dyn Fn(&Set<Sym>) -> bool>;
pub type Gene = Rc<dyn Fn(&Marking) -> Marking>;

/// What sets a game apart from one played for real from its first turn.
enum Suite {
    Simple,
    /// The game `simple`, but where a card is hindered: the same, turn by turn, up to the first turn where the card is
    /// played in it, or changes the score of a position. From there it is played for real, the hindrance in place.
    Suivie {
        simple: Rc<Partie>,
        touche: Touche,
        gene: Gene,
    },
    /// The game of a move, compared with `garde`, the same deal where nothing is played this turn. When my finished turn
    /// leaves nothing but cards spent (the mana made is lost), nothing else sets the two games apart: it is the same,
    /// turn by turn, without these cards. It is played for real only from the turn where a card spent is missed, or
    /// where that graveyard changes what is played.
    Depense {
        garde: Rc<Partie>,
        ecart: RefCell<Option<Rc<Map<Sym, f64>>>>,
    },
}

/// A game played turn by turn. A turn the time cuts (`OutOfTime`) is played again from its start (the tables keep what
/// was read); the finished turns stay.
pub struct Partie {
    pub arbre: Rc<TurnTree>,
    pub root: RefCell<Rc<Marking>>,
    pub ouvre: Ouvre,
    pub tours: usize,
    pub tient: bool,
    suite: Suite,
    m: RefCell<Option<Marking>>,
    pub ordre: RefCell<Ordre>,
    base: RefCell<Rc<Anonymes>>,
    pub qui: RefCell<Vec<Option<Sym>>>,
    /// The position after each finished turn.
    pub bouts: RefCell<Vec<Marking>>,
    pub finie: Cell<bool>,
    /// The position after each transition of my move (`TurnTree::rejoue`).
    pub etapes: Rc<RefCell<Vec<Marking>>>,
    pub ordres: RefCell<Vec<Ordre>>,
    pub jouees: RefCell<Vec<Set<Sym>>>,
    depart: RefCell<Option<Marking>>,
    /// The turn where I play everything, to win in it.
    pub fonce: Cell<Option<usize>>,
}

impl Partie {
    fn faite(
        arbre: &Rc<TurnTree>,
        root: Rc<Marking>,
        ouvre: Ouvre,
        tours: usize,
        tient: bool,
        suite: Suite,
        etapes: Rc<RefCell<Vec<Marking>>>,
    ) -> Self {
        Self {
            arbre: arbre.clone(),
            root: RefCell::new(root),
            ouvre,
            tours,
            tient,
            suite,
            m: RefCell::default(),
            ordre: RefCell::default(),
            base: RefCell::default(),
            qui: RefCell::default(),
            bouts: RefCell::default(),
            finie: Cell::new(false),
            etapes,
            ordres: RefCell::default(),
            jouees: RefCell::default(),
            depart: RefCell::default(),
            fonce: Cell::new(None),
        }
    }
    pub fn new(
        arbre: &Rc<TurnTree>,
        root: Rc<Marking>,
        ouvre: Ouvre,
        tours: usize,
        tient: bool,
    ) -> Self {
        Self::faite(
            arbre,
            root,
            ouvre,
            tours,
            tient,
            Suite::Simple,
            Rc::default(),
        )
    }
    pub fn suivie(simple: &Rc<Partie>, touche: Touche, gene: Gene, ouvre: Ouvre) -> Self {
        let suite = Suite::Suivie {
            simple: simple.clone(),
            touche,
            gene,
        };
        Self::faite(
            &simple.arbre,
            simple.root.borrow().clone(),
            ouvre,
            simple.tours,
            simple.tient,
            suite,
            Rc::default(),
        )
    }
    pub fn depense(garde: &Rc<Partie>, ouvre: Ouvre) -> Self {
        let suite = Suite::Depense {
            garde: garde.clone(),
            ecart: RefCell::default(),
        };
        Self::faite(
            &garde.arbre,
            garde.root.borrow().clone(),
            ouvre,
            garde.tours,
            false,
            suite,
            Rc::default(),
        )
    }

    /// Plays one turn more. Whether the game goes on.
    pub fn avance(&self) -> bool {
        match &self.suite {
            Suite::Simple => self.joue(),
            Suite::Suivie {
                simple,
                touche,
                gene,
            } => self.avance_suivie(simple, touche, gene),
            Suite::Depense { garde, ecart } => self.avance_depense(garde, ecart),
        }
    }

    fn bout(&self, k: usize) -> Marking {
        self.bouts.borrow()[k].clone()
    }
    fn faits(&self) -> usize {
        self.bouts.borrow().len()
    }

    /// `Partie.avance`.
    fn joue(&self) -> bool {
        if self.finie.get() {
            return false;
        }
        let a = &self.arbre;
        let root = self.root.borrow().clone();
        *a.root.borrow_mut() = root.clone();
        a.tient.set(self.tient && self.faits() == 0);
        a.ce_tour.set(self.faits() == 0);
        a.fonce.set(self.fonce.get() == Some(self.faits()));
        if a.fonce.get() {
            a.tente(self.fonce.get().is_some_and(|k| k > 0));
            a.passees.borrow_mut().clear();
            *a.arret.borrow_mut() = None;
            a.chemin.borrow_mut().clear();
            a.suite_jouee.borrow_mut().clear();
            a.hasard.set(false);
        }
        a.jouees.borrow_mut().clear();
        if self.m.borrow().is_none() {
            *a.base.borrow_mut() = None;
            let (m, ordre) = (self.ouvre)();
            let held = a.base.borrow().clone().filter(|b| !b.is_empty());
            let base = held.unwrap_or_else(|| Rc::new(a.anonymes(&m)));
            *a.base.borrow_mut() = Some(base.clone());
            let (m, ordre) = a.entre(&m, &root, &ordre);
            *self.m.borrow_mut() = Some(m.clone());
            *self.ordre.borrow_mut() = ordre;
            *self.base.borrow_mut() = base;
            let q = a.e.where_(&m).0;
            *self.depart.borrow_mut() = Some(m);
            let r = Some(if q == Some(a.moi) { a.lui } else { a.moi });
            *self.qui.borrow_mut() = [q, r].repeat(6);
        }
        *a.base.borrow_mut() = Some(self.base.borrow().clone());
        let q = self.qui.borrow()[self.faits()];
        let m = self.m.borrow().clone().expect("a position to play from");
        if a.e.where_(&m).0 != q {
            self.finie.set(true);
            if self.faits() == 0 {
                self.bouts.borrow_mut().push(m);
            }
            return false;
        }
        let mut ordre = self.ordre.borrow().clone();
        let m = a.tour(q.expect("a player's turn"), &m, &root, &mut ordre);
        let m = a.nomme(m);
        if a.fonce.get() {
            a.fonce.set(false);
            a.apprend(a.e.result(&m, a.moi) == Some(1.0));
        }
        a.note(&root, &m, a.moi);
        let avant = std::mem::replace(&mut *self.ordre.borrow_mut(), ordre);
        self.ordres.borrow_mut().push(avant);
        self.jouees.borrow_mut().push(a.jouees.borrow().clone());
        *self.m.borrow_mut() = Some(m.clone());
        self.bouts.borrow_mut().push(m.clone());
        let k = self.faits();
        let qui = self.qui.borrow();
        self.finie.set(
            k >= self.tours
                || k >= qui.len()
                || a.e.result(&m, a.moi).is_some()
                || a.e.where_(&m).0 != qui[k],
        );
        !self.finie.get()
    }

    /// What the game is worth after each finished turn.
    pub fn valeurs(&self) -> Vec<f64> {
        let root = self.root.borrow().clone();
        self.bouts
            .borrow()
            .iter()
            .enumerate()
            .map(|(j, m)| {
                let (e, moi) = (&self.arbre.e, self.arbre.moi);
                let value = self.arbre.note(&root, m, moi);
                put_off(e.with_debt(value, m, moi, e.doomed(m)), j as i64)
            })
            .collect()
    }

    fn avance_suivie(&self, p: &Partie, touche: &Touche, gene: &Gene) -> bool {
        let k = self.faits();
        if self.finie.get() {
            return false;
        }
        if self.m.borrow().is_none() {
            while p.faits() <= k && !p.finie.get() {
                p.avance();
            }
            if p.faits() <= k {
                self.finie.set(true);
                return false;
            }
            let (a, root) = (&self.arbre, self.root.borrow().clone());
            let pareil = |m: &Marking| a.note(&root, &gene(m), a.moi) == a.note(&root, m, a.moi);
            let jouees = p.jouees.borrow().get(k).cloned().unwrap_or_default();
            let avant = if k > 0 {
                p.bout(k - 1)
            } else {
                p.depart.borrow().clone().expect("a game begun")
            };
            if !touche(&jouees) && pareil(&avant) && pareil(&p.bout(k)) {
                self.bouts.borrow_mut().push(p.bout(k));
                self.finie.set(p.finie.get() && p.faits() == k + 1);
                return !self.finie.get();
            }
            if k > 0 {
                *self.m.borrow_mut() = Some(gene(&p.bout(k - 1)));
                *self.ordre.borrow_mut() = p.ordres.borrow()[k].clone();
                *self.base.borrow_mut() = p.base.borrow().clone();
                *self.qui.borrow_mut() = p.qui.borrow().clone();
            }
        }
        self.joue()
    }

    /// What my turn changed more than playing nothing, if all it did was to spend cards.
    fn difference(&self, g: &Partie) -> Option<Map<Sym, f64>> {
        let same = match g.ordres.borrow().get(1) {
            Some(ordre) => *self.ordre.borrow() == *ordre,
            None => *self.ordre.borrow() == *g.ordre.borrow(),
        };
        if same {
            perdues(&self.bout(0), &g.bout(0))
        } else {
            None
        }
    }

    /// The position after turn k of `garde`, without the cards spent; None: they count there.
    fn pareil(&self, g: &Partie, k: usize, ecart: &Map<Sym, f64>) -> Option<Marking> {
        let a = &self.arbre;
        let (avant, apres) = (g.bout(k - 1), g.bout(k));
        let mien = g.qui.borrow()[k] == Some(a.moi);
        let mut d = ecart.clone();
        if k > 1 || mien {
            d = degages(&d);
        } else if d != degages(&d)
            && avant
                .iter()
                .any(|(p, v)| plain(&p, &["hand:me", "tapped:me:", "bf:me:"]) && apres.at(p) != v)
        {
            return None;
        }
        if d.iter()
            .any(|(p, v)| *v < 0.0 && (avant.at(*p) + v < 0.0 || apres.at(*p) + v < 0.0))
        {
            return None;
        }
        if mien && apres.of("hand:me") >= 7.0 {
            return None; // a card discarded at the end of the turn
        }
        let plus: Vec<Sym> = d
            .keys()
            .copied()
            .filter(|p| plain(p, &["gy:", "perms:", "artifacts:"]))
            .collect();
        if [&avant, &apres]
            .into_iter()
            .any(|x| a.sert(x, &genee(x, &d), &plus))
        {
            return None;
        }
        Some(genee(&apres, &d))
    }

    fn avance_depense(&self, g: &Partie, ecart: &RefCell<Option<Rc<Map<Sym, f64>>>>) -> bool {
        let k = self.faits();
        if self.finie.get() {
            return false;
        }
        let held = ecart.borrow().clone().filter(|d| !d.is_empty());
        if let Some(d) = held.filter(|_| k > 0) {
            while g.faits() <= k && !g.finie.get() {
                g.avance();
            }
            if g.faits() > k
                && let Some(n) = self.pareil(g, k, &d)
            {
                self.bouts.borrow_mut().push(n);
                self.jouees.borrow_mut().push(g.jouees.borrow()[k].clone());
                self.finie.set(g.finie.get() && g.faits() == k + 1);
                return !self.finie.get();
            }
            *self.m.borrow_mut() = Some(self.bout(k - 1));
            *self.ordre.borrow_mut() = g
                .ordres
                .borrow()
                .get(k)
                .cloned()
                .unwrap_or_else(|| g.ordre.borrow().clone());
            *self.base.borrow_mut() = g.base.borrow().clone();
            *ecart.borrow_mut() = None;
        }
        let suite = self.joue();
        if k == 0 && suite {
            while g.faits() == 0 && !g.finie.get() {
                g.avance();
            }
            if g.faits() > 0 && *self.qui.borrow() == *g.qui.borrow() {
                *ecart.borrow_mut() = self.difference(g).map(Rc::new);
            }
        }
        suite
    }
}

/// `Depense.perdues`: what position `a` has more than `b`, if that is only my cards spent: fewer in hand or in play (a
/// permanent sacrificed for its mana), more in the graveyard, and the lands tapped for them.
pub fn perdues(a: &Marking, b: &Marking) -> Option<Map<Sym, f64>> {
    // set order: Python goes through `{*a, *b}`
    let mut d: Map<Sym, f64> = Map::default();
    for (p, _) in a.iter().chain(b.iter()) {
        let v = a.at(p) - b.at(p);
        if v != 0.0 {
            d.insert(p, v);
        }
    }
    let read = |p: Sym| d.get(&p).copied().unwrap_or(0.0);
    for (p, v) in &d {
        let (z, q, k) = (zone(p), joueur(p), nom(p));
        if z == "counted" {
            continue; // what the net counts for itself
        }
        if q != "me" {
            return None;
        }
        if z == "tapped" && *v > 0.0 && read(sym!("bf:me:{k}")) <= -v
            || matches!(z, "hand" | "bf" | "perms" | "artifacts") && *v < 0.0
            || z == "gy" && *v > 0.0
        {
            continue;
        }
        if z == "boost"
            && ![a, b].into_iter().any(|x| {
                ["hand"]
                    .iter()
                    .chain(&BATTLEFIELD_ZONES)
                    .any(|y| x.at(sym!("{y}:me:{k}")) != 0.0)
            })
        {
            continue;
        }
        return None;
    }
    (read("hand:me".into()) < 0.0).then_some(d)
}

/// `Depense.degages`: the difference once my lands are untapped.
fn degages(d: &Map<Sym, f64>) -> Map<Sym, f64> {
    let mut n = d.clone();
    for (p, v) in d {
        if p.starts_with("tapped:me:") {
            *n.entry(sym!("bf:me:{}", nom(p))).or_insert(0.0) += v;
            n.shift_remove(p);
        }
    }
    n.retain(|_, v| *v != 0.0);
    n
}

/// `Depense.gene`.
fn genee(m: &Marking, d: &Map<Sym, f64>) -> Marking {
    let mut n = m.clone();
    for (p, v) in d {
        n.add(*p, *v);
    }
    n.compact()
}

// -- the counterspells

/// The nodes of these kinds in `n`, itself included, each before what it holds.
pub fn noeuds<'a>(n: &'a Ir, kinds: &[&str]) -> Vec<&'a Ir> {
    fn walk<'a>(n: &'a Ir, kinds: &[&str], out: &mut Vec<&'a Ir>) {
        if n.is_map() {
            if kinds.contains(&n.kind()) {
                out.push(n);
            }
            for (_, v) in n.entries() {
                walk(v, kinds, out);
            }
        } else if n.is_list() {
            for v in n.items() {
                walk(v, kinds, out);
            }
        }
    }
    let mut out = vec![];
    walk(n, kinds, &mut out);
    out
}

/// What a counterspell may counter, its tax, its alternative costs.
#[derive(Clone, Debug)]
pub struct Contresort {
    pub ou: Ir,
    /// It may aim at any object of the stack, not only at spells.
    pub pile: bool,
    pub taxe: Option<i64>,
    pub alt: Vec<Ir>,
}

impl Contresort {
    fn exile(&self) -> bool {
        self.alt.iter().any(|a| {
            a.get("costs")
                .items()
                .iter()
                .any(|y| y.kind() == "exileCard")
        })
    }
}

/// Read from the card's rules. None: not a counterspell cast from the hand.
pub fn contresort(c: &Ir) -> Option<Contresort> {
    if !c.get("typeLine").py_str().contains("Instant") {
        return None;
    }
    for r in c.get("rules").items() {
        if r.kind() != "spellAbility"
            || noeuds(r.get("effects"), &["counterSpell", "counterStackObject"]).is_empty()
        {
            continue;
        }
        let w = noeuds(r, &["chooseTargets"])
            .into_iter()
            .map(|d| d.get("candidates"))
            .find(|c| matches!(c.kind(), "spells" | "stackItems"));
        let mut taxe = None;
        for p in noeuds(r, &["tryPayCost"]) {
            let q = p.get("cost").get("manaCost");
            let q = if q.truthy() {
                q.py_str()
            } else {
                String::new()
            };
            let q = q.trim_matches(|c| c == '{' || c == '}');
            taxe = Some(if !q.is_empty() && q.bytes().all(|b| b.is_ascii_digit()) {
                q.parse().unwrap_or(1)
            } else {
                1
            });
        }
        let alt = c
            .get("rules")
            .items()
            .iter()
            .map(|a| a.get("ability"))
            .filter(|a| a.kind() == "alternativeCost")
            .cloned()
            .collect();
        return Some(Contresort {
            ou: w.map_or(Ir::Null, |w| w.get("where").clone()),
            pile: w.is_some_and(|w| w.kind() == "stackItems"),
            taxe,
            alt,
        });
    }
    None
}

/// The project's `matches`, and the three tests of the stack these cards need.
pub fn filtre(card: &Ir, w: &Ir) -> bool {
    let k = w.kind();
    if !w.truthy() || k == "isSpell" {
        return true;
    }
    match k {
        "isColorless" => !card
            .get("manaCost")
            .py_str()
            .contains(['W', 'U', 'B', 'R', 'G']),
        "isTriggeredAbility" | "isActivatedAbility" => false,
        "or" => w.get("operands").items().iter().any(|x| filtre(card, x)),
        "and" => w.get("operands").items().iter().all(|x| filtre(card, x)),
        "not" => !filtre(card, w.get("operand")),
        _ => matches(card, w),
    }
}

/// Does this filter of stack objects let an ability of this kind ("trigger", "activate") be aimed at? A test that is
/// not read: no.
pub fn capacite(genre: &str, w: &Ir) -> bool {
    if !w.truthy() {
        return true;
    }
    match w.kind() {
        "isTriggeredAbility" => genre == "trigger",
        "isActivatedAbility" => genre == "activate",
        "or" => w.get("operands").items().iter().any(|x| capacite(genre, x)),
        "and" => w.get("operands").items().iter().all(|x| capacite(genre, x)),
        "not" => {
            matches!(
                w.get("operand").kind(),
                "isSpell" | "isTriggeredAbility" | "isActivatedAbility"
            ) && !capacite(genre, w.get("operand"))
        }
        _ => false,
    }
}

/// A mana cost: its pips by colour, its total.
struct Prix {
    pips: Vec<(Sym, i64)>,
    total: i64,
    generic: i64,
}
fn prix(cost: &Ir) -> Prix {
    let k = parse_cost(cost);
    let int = |x: &Ir| x.num().unwrap_or(0.0) as i64;
    Prix {
        pips: k
            .get("pips")
            .entries()
            .iter()
            .map(|(c, n)| (*c, int(n)))
            .collect(),
        total: int(k.get("total")),
        generic: int(k.get("generic")),
    }
}

/// The ways a counterspell with a chosen number is cast, the smallest first.
enum Lances {
    Fixes(Vec<Move>),
    /// `Repliques`: the casts by number of copies paid for, with no maximum: each is made when asked for. Its reader
    /// stops at the first the mana does not pay; each costs one mana more than the last at least, so there is one.
    Repliques {
        faits: RefCell<Vec<Move>>,
        prix: Prix,
    },
}
impl Lances {
    fn get(&self, n: usize) -> Option<Move> {
        match self {
            Self::Fixes(faits) => faits.get(n).cloned(),
            Self::Repliques { faits, prix } => {
                let mut faits = faits.borrow_mut();
                while faits.len() <= n {
                    let une = replique(&faits[0], prix, faits.len() as i64);
                    faits.push(Arc::new(une));
                }
                Some(faits[n].clone())
            }
        }
    }
}

/// `t`, its replicate cost paid n times (CR 702.56a): n copies, each asks for its payment.
fn replique(t: &Transition, prix: &Prix, n: i64) -> Transition {
    let q = t.side.expect("a cast has a player");
    let pips: i64 = prix.pips.iter().map(|(_, k)| k).sum();
    let mut couts: Map<Sym, i64> = prix
        .pips
        .iter()
        .map(|(x, k)| (sym!("mana:{q}:{x}"), k * n))
        .collect();
    couts.insert(sym!("mana:{q}"), pips * n);
    let mut inputs: Vec<(Sym, Expr)> = t
        .inputs
        .iter()
        .map(|(p, w)| {
            let more = w.as_lin().and_then(|l| {
                couts
                    .shift_remove(p)
                    .map(|c| lin(l.constant + c as f64, l.terms.iter().copied(), l.floor))
            });
            (*p, more.unwrap_or(*w))
        })
        .collect();
    inputs.extend(couts.into_iter().map(|(p, k)| (p, constant(k as f64))));
    let plus = prix.total - pips;
    let generic = if plus == 0 {
        t.generic
    } else {
        let more = (plus * n) as f64;
        match t.generic.and_then(|(_, w)| w.as_lin()) {
            Some(l) => Some((q, lin(l.constant + more, l.terms.iter().copied(), l.floor))),
            None => Some((q, constant(more))),
        }
    };
    Transition {
        id: sym!("{}~replique:{n}", t.id),
        inputs,
        generic,
        provenance: t.provenance.with("replicate", n),
        ..t.clone()
    }
}

/// What is left of a spell or an ability announced: the net keeps it on its own stack, or its effect alone.
#[derive(Clone, Debug)]
pub enum Objet {
    Attend(Move),
    Effet(Move, Move),
    /// Its player chooses as it resolves (the card a search finds): each way, and what it does.
    Choix(Vec<(Move, Move)>),
}
impl Objet {
    pub fn coup(&self) -> &Move {
        match self {
            Self::Attend(t) | Self::Effet(t, _) => t,
            Self::Choix(ways) => &ways[0].0,
        }
    }
}

// -- the tables

/// A move at a position: what it is worth if its player plays nothing more this turn, and if the turn goes on.
#[derive(Clone, Debug)]
pub struct Coup {
    pub acquise: f64,
    pub id: Sym,
    pub etapes: Vec<Step>,
    pub apres: Marking,
    pub note: f64,
}
/// A move of a turn played to its end: the mana it wins or loses, and whether it wins the game.
#[derive(Clone, Debug)]
pub struct Elan {
    pub id: Sym,
    pub etapes: Vec<Step>,
    pub apres: Marking,
    pub mana: f64,
    pub gagne: bool,
}
struct Liste {
    coups: RefCell<Vec<Rc<Coup>>>,
    lus: Cell<usize>,
    possibles: Rc<RefCell<Possibles>>,
}

/// `TurnTree.coups`: one table in Python, cleared as one.
#[derive(Default)]
pub struct Coups {
    listes: FxHashMap<MarkingKey, Rc<Liste>>,
    paires: FxHashMap<MarkingKey, Option<(f64, Rc<Coup>)>>,
    elans: FxHashMap<MarkingKey, Rc<Vec<Rc<Elan>>>>,
    esperes: FxHashMap<MarkingKey, f64>,
    rapides: FxHashMap<(Sym, MarkingKey), Rc<Vec<Moved>>>,
    rendements: Map<Sym, Rc<Map<Sym, f64>>>,
}
impl Coups {
    fn len(&self) -> usize {
        self.listes.len()
            + self.paires.len()
            + self.elans.len()
            + self.esperes.len()
            + self.rapides.len()
            + self.rendements.len()
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// By player: the cards gone from the library that the net does not name, and those of the graveyard without a name.
type Anonymes = Map<Sym, (f64, f64)>;
type Compte = (crate::search::win_share::RootKey, Vec<Vec<Sym>>);
/// A source of mana: its guards, and what it makes with what a mana of that colour is worth.
type Source = (Vec<Guard>, Vec<(Expr, f64)>);

pub struct TurnTree {
    pub e: Rc<WinShare>,
    pub net: Rc<Live>,
    moi: Sym,
    lui: Sym,
    /// What was counted since `c` was last emptied.
    pub c: RefCell<Map<Sym, i64>>,
    vus: RefCell<FxHashMap<MarkingKey, Rc<RefCell<Possibles>>>>,
    compte_de: RefCell<Option<Compte>>,
    /// I keep my cards until the end of this turn: nothing in a main phase before my next one.
    pub tient: Cell<bool>,
    /// The scores read, by position (`loin`'s under true).
    pub notes: RefCell<FxHashMap<(bool, MarkingKey), f64>>,
    /// The end of each combat met, by its attacker and its position (`blocs`).
    ripostes: RefCell<FxHashMap<(Sym, MarkingKey), Marking>>,
    pub coups: RefCell<Coups>,
    base: RefCell<Option<Rc<Anonymes>>>,
    dus: Vec<Move>,
    /// Where what is owed is asked for.
    attentes: FxHashSet<Sym>,
    tirs: Vec<Move>,
    /// The cards of each player's graveyard that may replace its draws.
    dragues: Map<Sym, Vec<Move>>,
    /// Off, every draw of the turns to come is a plain draw (to measure what the others cost).
    pub remplace: Cell<bool>,
    legendes: bool,
    exils: Map<Sym, Vec<Move>>,
    /// A process that may start again: its request -> (yes, no).
    encore: Map<Sym, (Move, Move)>,
    /// The digs of the net: key -> take -> card (None: none) -> transition.
    pub fouilles: Map<Sym, Map<i64, Map<Option<Sym>, Move>>>,
    dons: Map<Sym, Map<Sym, Move>>,
    /// The discards at random, by the place that asks for one.
    jets: Map<Sym, Vec<Move>>,
    offertes: Map<Sym, Vec<Move>>,
    /// My turn is played to its end (`fougue`).
    pub fonce: Cell<bool>,
    /// The cards played (spells, activated abilities) in the present turn (`Partie::jouees`).
    pub jouees: RefCell<Set<Sym>>,
    /// The position the shares count from.
    pub root: RefCell<Rc<Marking>>,
    /// (player, card) -> the place of the name that card chooses if it enters later.
    pub noms: RefCell<Map<(Sym, Sym), Sym>>,
    pub cartes: Map<Sym, Map<Sym, Ir>>,
    pub contres: Map<Sym, Map<Sym, Contresort>>,
    coupes: RefCell<FxHashMap<Sym, Rc<(Move, Move)>>>,
    rapides: Map<Sym, Vec<Move>>,
    lues: RefCell<FxHashMap<Sym, Rc<Vec<Move>>>>,
    sources: RefCell<Map<Sym, Rc<Map<Sym, Vec<Source>>>>>,
    valeurs: RefCell<Map<Sym, [f64; 6]>>,
    gout: RefCell<Rc<RefCell<FxHashMap<Sym, f64>>>>,
    /// The ways to play tried, this turn's and my next one's.
    pub bras: RefCell<[Vec<Rc<Bras>>; 2]>,
    pub bras_joue: RefCell<Option<Rc<Bras>>>,
    pub suite_jouee: RefCell<Vec<Step>>,
    pub hasard: Cell<bool>,
    pub presse: Cell<bool>,
    pub arret: RefCell<Option<Marking>>,
    pub chemin: RefCell<Vec<(MarkingKey, Sym, usize)>>,
    fins: OnceCell<Vec<Vec<Expr>>>,
    passees: RefCell<Set<MarkingKey>>,
    ecart: f64,
    sort: RefCell<Sort>,
    /// The cast of each counterspell, by (player, card).
    pub lance: Map<(Sym, Sym), Move>,
    lances: Map<(Sym, Sym), Lances>,
    pub actif: Cell<bool>,
    pub combats: Cell<i64>,
    pub paires: Cell<usize>,
    watch: Rc<OnceCell<Watch>>,
    /// The lines that win this turn (`win_now`).
    pub gains: Gains,
    /// The turn played is the one of the decision, not one to come.
    pub(super) ce_tour: Cell<bool>,
    /// A card given to me to cast waits for the move that casts it or leaves it: `pioche` does not choose.
    pub(super) offre_tenue: Cell<bool>,
}

/// A switch on until its holder ends, stopped or not.
pub(super) struct Tenu<'a>(&'a Cell<bool>, bool);
impl<'a> Tenu<'a> {
    pub(super) fn new(cell: &'a Cell<bool>, on: bool) -> Self {
        Self(cell, cell.replace(on))
    }
}
impl Drop for Tenu<'_> {
    fn drop(&mut self) {
        self.0.set(self.1);
    }
}

/// `block_sets` put back when its reader ends, stopped or not.
struct Largeur<'a>(&'a WinShare, i64);
impl Drop for Largeur<'_> {
    fn drop(&mut self) {
        self.0.block_sets.set(self.1);
    }
}

impl TurnTree {
    /// `mine`, `theirs`: the cards of each deck, with their rules.
    pub fn new(e: &Rc<WinShare>, mine: &[Ir], theirs: &[Ir]) -> Rc<Self> {
        let net = e.net.clone();
        let (moi, lui) = (Sym::new("me"), Sym::new("opponent"));
        let tous = net.transitions.all();
        let dus: Vec<Move> = tous
            .iter()
            .filter(|t| {
                (matches!(t.kind.as_str(), "delve" | "discard" | "putBack" | "attach")
                    || t.told("owes").truthy()
                    || t.told("edict").truthy()
                    || t.is("trigger") && t.told("request").truthy())
                    && !t.told("toll").truthy() // (`WinShare::toll_ends`)
                    && !t.told("chance").truthy() // (`jette`)
                    && !t.urgent
            })
            .cloned()
            .collect();
        let mut jets: Map<Sym, Vec<Move>> = Map::default();
        for t in tous
            .iter()
            .filter(|t| t.is("discard") && t.told("chance").truthy())
        {
            let demande = t.told("request").sym().expect("a discard asked for");
            jets.entry(demande).or_default().push(t.clone());
        }
        let attentes: FxHashSet<Sym> = dus
            .iter()
            .flat_map(|t| {
                let demande = [t.told("owes").sym(), t.told("request").sym()];
                t.inputs
                    .iter()
                    .map(|(p, _)| *p)
                    .filter(move |p| demande.contains(&Some(*p)) || p.starts_with("equipReq:"))
            })
            .collect();
        let tirs = tous
            .iter()
            .filter(|t| {
                t.is("draw")
                    && !["digs", "gives", "exiles"]
                        .iter()
                        .any(|k| t.provenance.has(k))
            })
            .cloned()
            .collect();
        let mut dragues: Map<Sym, Vec<Move>> = Map::default();
        for t in tous.iter().filter(|t| t.is("dredge")) {
            if let Some(q) = t.side {
                dragues.entry(q).or_default().push(t.clone());
            }
        }
        let mut exils: Map<Sym, Vec<Move>> = Map::default();
        let mut encore = Map::default();
        let mut fouilles: Map<Sym, Map<i64, Map<Option<Sym>, Move>>> = Map::default();
        let mut dons: Map<Sym, Map<Sym, Move>> = Map::default();
        let mut offertes: Map<Sym, Vec<Move>> = Map::default();
        for t in &tous {
            if let Some(r) = t
                .told("exiles")
                .sym()
                .filter(|r| t.is("draw") && !r.is_empty())
            {
                exils.entry(r).or_default().push(t.clone());
            }
            if t.told("passes").truthy() {
                let r = t
                    .told("again")
                    .get("request")
                    .sym()
                    .expect("a process asks at a place");
                encore.insert(
                    r,
                    (
                        t.clone(),
                        net.transitions.need(sym!("{}no", &t.id[..t.id.len() - 3])),
                    ),
                );
            }
            if t.is("draw") && t.told("digs").truthy() && !t.id.ends_with(":unknown") {
                let cle = t.told("digs").sym().expect("a dig has a name");
                let prise = t.told("take").num().unwrap_or(0.0) as i64;
                fouilles
                    .entry(cle)
                    .or_default()
                    .entry(prise)
                    .or_default()
                    .insert(t.told("takes").sym(), t.clone());
            }
            if t.is("draw") && t.told("gives").truthy() {
                let r = t
                    .told("gives")
                    .sym()
                    .expect("a gift is asked for at a place");
                dons.entry(r).or_default().insert(
                    t.told("given").sym().unwrap_or_else(|| Sym::new("")),
                    t.clone(),
                );
            } else if !net.aimless.contains(&t.id) {
                for (p, _) in &t.inputs {
                    if plain(p, &GIVEN) && p.matches(':').count() >= 2 {
                        offertes.entry(*p).or_default().push(t.clone());
                    }
                }
            }
        }
        let cartes: Map<Sym, Map<Sym, Ir>> = [(moi, mine), (lui, theirs)]
            .into_iter()
            .map(|(q, cards)| {
                (
                    q,
                    cards
                        .iter()
                        .map(|c| (Sym::from(c.get("name").py_str()), c.clone()))
                        .collect(),
                )
            })
            .collect();
        let contres: Map<Sym, Map<Sym, Contresort>> = cartes
            .iter()
            .map(|(q, cards)| {
                (
                    *q,
                    cards
                        .iter()
                        .filter_map(|(n, c)| contresort(c).map(|x| (*n, x)))
                        .collect(),
                )
            })
            .collect();
        let rapides = [moi, lui]
            .into_iter()
            .map(|q| {
                let fenetre = sym!("window:sorcery:{q}");
                (
                    q,
                    e.replies(q)
                        .choices
                        .iter()
                        .filter(|t| {
                            matches!(t.kind.as_str(), "cast" | "activate")
                                && !net.aimless.contains(&t.id)
                                && !t.inputs.iter().chain(&t.reads).any(|(p, _)| *p == fenetre)
                        })
                        .cloned()
                        .collect(),
                )
            })
            .collect();
        let mut lance: Map<(Sym, Sym), Move> = Map::default();
        for q in [moi, lui] {
            for c in contres[&q].keys() {
                let id = sym!("cast:{q}:{c}");
                let t = net.transitions.get(id).unwrap_or_else(|| {
                    // the net does not have this cast: its cost, then the graveyard
                    let k = prix(cartes[&q][c].get("manaCost"));
                    let mut inputs = vec![
                        (sym!("hand:{q}:{c}"), constant(1.0)),
                        (sym!("hand:{q}"), constant(1.0)),
                    ];
                    inputs.extend(
                        k.pips
                            .iter()
                            .map(|(x, n)| (sym!("mana:{q}:{x}"), constant(*n as f64))),
                    );
                    inputs.push((sym!("mana:{q}"), constant(k.total as f64)));
                    Arc::new(Transition {
                        inputs,
                        outputs: vec![
                            (sym!("gy:{q}:{c}"), constant(1.0)),
                            (sym!("gy:{q}"), constant(1.0)),
                        ],
                        ..Transition::new(sym!("{id}~ajoute"), "cast", Some(q), Some(*c), *c)
                    })
                });
                lance.insert((q, *c), t);
            }
        }
        // a counterspell with {X}: a cast per X, from the smallest to the largest
        let mut lances: Map<(Sym, Sym), Lances> = Map::default();
        for (q, c) in lance.keys() {
            let debut = format!("cast:{q}:{c}:n");
            let mut faits: Vec<Move> = tous
                .iter()
                .filter(|t| {
                    t.is("cast")
                        && t.side == Some(*q)
                        && t.card == Some(*c)
                        && t.provenance.has("x")
                        && net.asks.contains_key(&t.id)
                        && t.id.starts_with(&debut)
                })
                .cloned()
                .collect();
            faits.sort_by(|a, b| {
                a.told("x")
                    .num()
                    .partial_cmp(&b.told("x").num())
                    .expect("a number")
            });
            if !faits.is_empty() {
                lances.insert((*q, *c), Lances::Fixes(faits));
            }
        }
        for ((q, c), t) in &lance {
            // replicate: a cast per number of copies paid for
            let cout = cartes[q][c]
                .get("rules")
                .items()
                .iter()
                .map(|r| r.get("ability"))
                .find(|a| a.kind() == "replicate")
                .map(|a| prix(a.get("cost").get("manaCost")));
            if let Some(prix) = cout.filter(|p| p.total != 0)
                && net.asks.contains_key(&t.id)
                && !lances.contains_key(&(*q, *c))
            {
                lances.insert(
                    (*q, *c),
                    Lances::Repliques {
                        faits: RefCell::new(vec![t.clone()]),
                        prix,
                    },
                );
            }
        }
        for (k, faits) in &lances {
            lance.insert(*k, faits.get(0).expect("a first cast"));
        }
        Rc::new(Self {
            e: e.clone(),
            moi,
            lui,
            c: RefCell::default(),
            vus: RefCell::default(),
            compte_de: RefCell::default(),
            tient: Cell::new(false),
            notes: RefCell::default(),
            ripostes: RefCell::default(),
            coups: RefCell::default(),
            base: RefCell::default(),
            legendes: dus.iter().any(|t| t.told("legend").truthy()),
            dus,
            attentes,
            tirs,
            dragues,
            remplace: Cell::new(true),
            exils,
            encore,
            fouilles,
            dons,
            jets,
            offertes,
            fonce: Cell::new(false),
            jouees: RefCell::default(),
            root: RefCell::default(),
            noms: RefCell::default(),
            cartes,
            contres,
            coupes: RefCell::default(),
            rapides,
            lues: RefCell::default(),
            sources: RefCell::default(),
            valeurs: RefCell::default(),
            gout: RefCell::default(),
            bras: RefCell::default(),
            bras_joue: RefCell::default(),
            suite_jouee: RefCell::default(),
            hasard: Cell::new(false),
            presse: Cell::new(false),
            arret: RefCell::default(),
            chemin: RefCell::default(),
            fins: OnceCell::new(),
            passees: RefCell::default(),
            ecart: 0.3,
            sort: RefCell::new(Sort {
                hasard: Random::new(0),
                suivant: None,
            }),
            lance,
            lances,
            actif: Cell::new(true),
            combats: Cell::new(3),
            paires: Cell::new(4),
            watch: Rc::default(),
            gains: Gains::default(),
            ce_tour: Cell::new(false),
            offre_tenue: Cell::new(false),
            net,
        })
    }

    /// Whether this card is among the opponent's the tree was made with.
    pub fn knows(&self, card: &Ir) -> bool {
        let front = |name: &str| name.split(" // ").next().unwrap_or(name).to_string();
        let name = front(&card.get("name").py_str());
        self.cartes[&self.lui]
            .keys()
            .any(|known| front(known.as_str()) == name)
    }

    pub fn compter(&self, what: &str, n: i64) {
        *self.c.borrow_mut().entry(what.into()).or_insert(0) += n;
    }
    fn autre(&self, q: Sym) -> Sym {
        if q == self.moi { self.lui } else { self.moi }
    }
    #[track_caller]
    fn fire_settled(&self, m: &Marking, t: &Transition) -> Marking {
        self.net.settle(&self.net.fire(m, t))
    }
    fn regle(&self, m: Marking) -> Marking {
        if self.net.waiting(&m).is_empty() {
            m
        } else {
            self.net.resolve_held(&m)
        }
    }

    // -- `_Base`

    /// A card that entered this turn without a name takes the one it would have chosen (`noms`).
    pub fn nomme(&self, mut m: Marking) -> Marking {
        for ((q, c), place) in &*self.noms.borrow() {
            let mut n = 0.0;
            for z in BATTLEFIELD_ZONES {
                n += m.at(sym!("{z}:{q}:{c}"));
            }
            let debut = format!("named:{q}:{c}:");
            let mut dits = 0.0;
            for (_, v) in m.iter().filter(|(p, _)| p.starts_with(&debut)) {
                dits += v;
            }
            if n > dits {
                m.add(*place, 1.0);
            }
        }
        m
    }

    pub fn note(&self, root: &Marking, m: &Marking, q: Sym) -> f64 {
        let k = (false, marking_key(m));
        let known = self.notes.borrow().get(&k).copied();
        let v = known.unwrap_or_else(|| {
            let m = self.garde(root, m);
            let mut v = self.e.signed(&self.racine(root, &m), &m, self.moi);
            if m.at(Sym::new(NON_LUS)) > 0.0 {
                v = v.clamp(-OPEN, OPEN);
            }
            self.notes.borrow_mut().insert(k, v);
            v
        });
        if q == self.moi { v } else { -v }
    }

    /// The legend rule leaves a choice: who controls them keeps the copy worth the most to it. So does a sacrifice owed.
    fn garde(&self, root: &Marking, m: &Marking) -> Marking {
        let m = if self.legendes {
            self.e.legend_kept(root, m)
        } else {
            m.clone()
        };
        self.e.given_up(root, &m)
    }

    /// Where the shares count from: the life each paid and the cards it drew are its own doing, not a progress of the
    /// other (`WinShare::invested`); they weigh by what is left for it to lose.
    fn racine(&self, root: &Marking, m: &Marking) -> Marking {
        let mut r = root.clone();
        for q in [self.moi, self.lui] {
            let (vie, pige) = (m.at(sym!("paid:{q}")), m.at(sym!("drew:{q}")));
            if vie == 0.0 && pige == 0.0 {
                continue;
            }
            let perdue = sym!("lifeLost:{q}");
            for (p, b) in self.e.routes.get(&q).into_iter().flatten() {
                if *p == perdue {
                    r.add(*p, vie);
                } else if self.e.drawn[&q].contains(p) && WinShare::outlasts(m, *p, *b) {
                    r.add(*p, pige);
                }
            }
        }
        r
    }

    /// `apres`, where the life q just lost by its own move is noted as paid.
    fn sien(q: Sym, avant: &Marking, apres: Marking, plus: Option<f64>) -> Marking {
        let perdue = sym!("lifeLost:{q}");
        let mut v = apres.at(perdue) - avant.at(perdue);
        if let Some(plus) = plus {
            v = pymin(v, plus);
        }
        let mut apres = apres;
        if v > 0.0 {
            apres.add(sym!("paid:{q}"), v);
        }
        apres
    }

    /// The draw q was asked for made, or replaced by this card of its graveyard: the cards milled for it are the next ones of
    /// the order. None when the net has no such move here.
    pub fn pige_ou_drague(
        &self,
        m: &Marking,
        q: Sym,
        carte: Option<Sym>,
        ordre: &mut Ordre,
    ) -> Option<Marking> {
        let Some(carte) = carte else {
            return self.pige(m, q, ordre);
        };
        let voies = self.dragues.get(&q)?;
        let t = voies.iter().find(|t| t.card == Some(carte))?;
        let n = self.net.settle(&self.net.try_fire(m, t)?);
        Some(self.meule(n, ordre))
    }

    /// The card of its graveyard q would rather have back than a card of its library, if there is one. It does not know what it
    /// would mill: that is read on the last cards of the order, which say nothing of the next ones. For me, what wins this turn
    /// is worth a win, whatever the quick score says of it (`gagne_bientot`).
    fn drague(&self, m: &Marking, q: Sym, ordre: &Ordre) -> Option<Sym> {
        if !self.remplace.get() {
            return None;
        }
        let voies = self.dragues.get(&q)?;
        let mut voies = voies.iter().filter(|t| self.net.enabled(m, t)).peekable();
        voies.peek()?;
        let demande = sym!("drawReq:{q}");
        let fini = m.with(demande, m.at(demande) - 1.0);
        let root = self.root.borrow().clone();
        let vaut = |m: &Marking| {
            if self.gagne_bientot(m, q) {
                1.0
            } else {
                self.note(&root, m, q)
            }
        };
        let avec = |c: Sym| {
            let (main, place) = (sym!("hand:{q}"), sym!("hand:{q}:{c}"));
            let n = fini.with(main, fini.at(main) + 1.0);
            vaut(&n.with(place, fini.at(place) + 1.0))
        };
        let noms = Self::noms_en_bibliotheque(m, q);
        let dessus = self.dessus(m, q, ordre.get(&q)?);
        let pigee = if let Some(i) = dessus.filter(|_| m.at(sym!("known:{q}")) >= 1.0) {
            avec(ordre[&q][i])
        } else if noms.is_empty() {
            return None;
        } else {
            let somme = noms.iter().fold(0.0, |s, (c, k)| s + k * avec(*c));
            somme / noms.values().fold(0.0, |s, k| s + k)
        };
        let mut fin = ordre.clone();
        fin.get_mut(&q)?.reverse();
        let offres: Vec<(f64, Sym)> = voies
            .filter_map(|t| {
                let carte = t.card?;
                let n = self.pige_ou_drague(m, q, Some(carte), &mut fin.clone())?;
                Some((vaut(&n), carte))
            })
            .collect();
        let (mieux, carte) = first_max(offres, |(v, c)| (*v, *c))?;
        (mieux > pigee).then_some(carte)
    }

    /// The draw q was asked for, replaced when q has better.
    fn tire(&self, m: &Marking, q: Sym, ordre: &mut Ordre) -> Option<Marking> {
        if let Some(carte) = self.drague(m, q, ordre)
            && let Some(n) = self.pige_ou_drague(m, q, Some(carte), ordre)
        {
            self.compter("pioches remplacees", 1);
            return Some(n);
        }
        self.pige(m, q, ordre)
    }

    fn pige(&self, m: &Marking, q: Sym, ordre: &mut Ordre) -> Option<Marking> {
        let mut n = self.une_pioche(m, q, ordre)?;
        n.add(sym!("drew:{q}"), 1.0);
        Some(n)
    }

    /// The first card of this order that its library still has.
    fn dessus(&self, m: &Marking, q: Sym, cards: &[Sym]) -> Option<usize> {
        cards.iter().position(|c| m.at(sym!("lib:{q}:{c}")) >= 1.0)
    }

    /// One of `voies` fired, the ways a trigger takes the top card of a library: the one of the next card of the order (a card
    /// the net does not know when it has no way of its name).
    fn revele(&self, m: &Marking, voies: &[Move], ordre: &mut Ordre) -> Option<Marking> {
        let attend = |t: &Move| {
            let mut places = t.inputs.iter().map(|(p, _)| *p);
            places.find(|p| p.starts_with("trig:"))
        };
        let premier = attend(voies.first()?);
        let voies: Vec<&Move> = voies.iter().filter(|t| attend(t) == premier).collect();
        let pile = |t: &Move| {
            let mut places = t.inputs.iter().map(|(p, _)| *p);
            places.find(|p| p.starts_with("lib:"))
        };
        let q = voies
            .iter()
            .find_map(|t| pile(t))
            .map(|p| Sym::new(joueur(&p)));
        let mut carte = None;
        if let Some(q) = q
            && let Some(cartes) = ordre.get_mut(&q)
            && let Some(i) = self.dessus(m, q, cartes)
        {
            carte = Some((q, i, cartes[i]));
        }
        let dite = |t: &&&Move| t.told("picks").sym() == carte.map(|(_, _, c)| c);
        let t = voies.iter().find(dite).or_else(|| {
            let inconnue = voies.iter().find(|t| t.told("picks").sym().is_none());
            inconnue.or_else(|| voies.first())
        })?;
        let n = self.regle(self.fire_settled(m, t));
        if let Some((q, i, c)) = carte {
            let place = sym!("lib:{q}:{c}");
            if n.at(place) < m.at(place) {
                ordre.get_mut(&q)?.drain(..=i); // (one that stays on top is the next one still)
            }
        }
        Some(n)
    }

    /// The next card of the order drawn; with no draw of its name, a card the net does not know.
    fn une_pioche(&self, m: &Marking, q: Sym, ordre: &mut Ordre) -> Option<Marking> {
        let net = &self.net;
        let cartes = ordre.get_mut(&q).expect("a library's order");
        let i = self.dessus(m, q, cartes);
        let c = i.map(|i| cartes[i]);
        if let Some(c) = c
            && let Some(d) = net.transitions.get(sym!("draw:{q}:{c}"))
            && let Some(after) = net.try_fire(m, &d)
        {
            cartes.drain(..=i.expect("a card"));
            return Some(net.settle(&after));
        }
        let Some(d) = self
            .tirs
            .iter()
            .find(|d| d.side == Some(q) && net.enabled(m, d))
        else {
            if m.at(sym!("lib:{q}")) >= 1.0 {
                return None;
            }
            // a draw from an empty library: q has lost
            let out = sym!("libOut:{q}");
            let n = net.settle(&m.with(out, pymax(m.at(out), m.at(sym!("libSize:{q}")))));
            let demande = sym!("drawReq:{q}");
            return Some(n.iter().filter(|(p, _)| *p != demande).collect());
        };
        if d.told("knownTop").truthy() {
            return Some(self.fire_settled(m, d)); // the top one, which it knows
        }
        if let Some(i) = i {
            cartes.drain(..=i);
        }
        let mut x = net.fire(m, d);
        self.compter("pioches inconnues", 1);
        if let Some(prise) = d.card.filter(|c| !c.is_empty()) {
            x.add(sym!("hand:{q}:{prise}"), -1.0);
            x.add(sym!("lib:{q}:{prise}"), 1.0);
            if let Some(c) = c {
                x.add(sym!("lib:{q}:{c}"), -1.0);
            }
        }
        Some(net.settle(&x.compact()))
    }

    /// The score if q held c in hand.
    fn tenue(&self, m: &Marking, q: Sym, c: Sym) -> f64 {
        let (main, place) = (sym!("hand:{q}"), sym!("hand:{q}:{c}"));
        let n = m
            .with(main, m.at(main) + 1.0)
            .with(place, m.at(place) + 1.0);
        self.note(&self.root.borrow().clone(), &n, q)
    }

    /// The score after a card at random among `noms`, each by its copies.
    fn moyenne(&self, m: &Marking, q: Sym, noms: &Map<Sym, f64>) -> f64 {
        let (mut somme, mut n) = (0.0, 0.0);
        for (c, k) in noms {
            somme += k * self.tenue(m, q, *c);
        }
        for k in noms.values() {
            n += k;
        }
        somme / n
    }

    /// The places in `cartes` of the cards seen, `combien` with `vues` at most: as many copies as the library has.
    fn vues(&self, m: &Marking, q: Sym, cartes: &[Sym], combien: usize) -> Vec<usize> {
        let mut reste: Map<Sym, f64> = Map::default();
        let mut vues = vec![];
        for (i, c) in cartes.iter().enumerate() {
            if vues.len() >= combien {
                break;
            }
            let n = reste.entry(*c).or_insert_with(|| m.at(sym!("lib:{q}:{c}")));
            if *n >= 1.0 {
                *n -= 1.0;
                vues.push(i);
            }
        }
        vues
    }

    fn noms_en_bibliotheque(m: &Marking, q: Sym) -> Map<Sym, f64> {
        let debut = format!("lib:{q}:");
        m.iter()
            .filter(|(p, n)| *n >= 1.0 && p.starts_with(&debut))
            .map(|(p, n)| (nom(&p).into(), n))
            .collect()
    }

    /// Surveil or scry: q sees the cards on top and keeps those worth, drawn, at least the average card of the rest (the
    /// effect of the card in the graveyard counts); the best one on top. None: nothing to look at now.
    fn regarde(&self, m: &Marking, ordre: &mut Ordre) -> Option<Marking> {
        let net = &self.net;
        let mut demandes: Vec<Sym> = m
            .iter()
            .filter(|(p, v)| p.starts_with("lookReq:") && *v >= 1.0)
            .map(|(p, _)| p)
            .collect();
        demandes.sort();
        for r in demandes {
            let parts: Vec<&str> = r.split(':').collect();
            let [_, q, sorte, quand] = parts[..] else {
                panic!("{r}: a request of four parts")
            };
            let base = format!("look:{q}:{sorte}:{quand}");
            let q = Sym::new(q);
            let garde = net.transitions.need(sym!("{base}:keep"));
            if !net.enabled(m, &garde) {
                continue;
            }
            let combien = m.at(r) as usize;
            if sorte.starts_with("order") {
                return Some(self.remet(m, &garde, q, combien, sorte != "order", ordre));
            }
            let loin = net.transitions.need(sym!("{base}:away"));
            self.compter("cartes regardees", 1);
            let root = self.root.borrow().clone();
            if m.at(sym!("known:{q}")) >= 1.0 || ordre[&q].is_empty() {
                return first_max([&garde, &loin].map(|t| self.fire_settled(m, t)), |x| {
                    self.note(&root, x, q)
                });
            }
            let cartes = ordre[&q].clone();
            let vues = self.vues(m, q, &cartes, combien);
            if vues.is_empty() {
                return Some(self.fire_settled(m, &garde));
            }
            let fini = m.with(r, 0.0);
            let noms = Self::noms_en_bibliotheque(m, q);
            let sec = if sorte == "scry" {
                self.moyenne(&fini, q, &noms)
            } else {
                0.0
            };
            let (mut bons, mut jetes): (Vec<(f64, usize)>, Vec<usize>) = (vec![], vec![]);
            let cimetiere = sym!("gy:{q}");
            for i in &vues {
                let c = cartes[*i];
                let v = self.tenue(&fini, q, c);
                let autre = if sorte == "scry" {
                    sec
                } else {
                    let place = sym!("gy:{q}:{c}");
                    self.moyenne(
                        &fini
                            .with(cimetiere, m.at(cimetiere) + 1.0)
                            .with(place, m.at(place) + 1.0),
                        q,
                        &noms,
                    )
                };
                if v >= autre {
                    bons.push((v, *i))
                } else {
                    jetes.push(*i)
                }
            }
            let mut n = m.clone();
            for i in &jetes {
                let c = cartes[*i];
                let place = sym!("gy:{q}:{c}");
                let avant = n.at(place);
                n = net.fire(&n, &loin);
                if sorte == "surveil" && n.at(place) <= avant {
                    n.set(place, avant + 1.0);
                    n.add(sym!("lib:{q}:{c}"), -1.0);
                }
            }
            bons.sort_by(|a, b| b.0.partial_cmp(&a.0).expect("a score").then(a.1.cmp(&b.1)));
            let mut suite: Vec<Sym> = bons.iter().map(|(_, i)| cartes[*i]).collect();
            suite.extend(
                cartes
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| !vues.contains(i))
                    .map(|(_, c)| *c),
            );
            if sorte == "scry" {
                suite.extend(jetes.iter().map(|i| cartes[*i]));
            }
            ordre.insert(q, suite);
            let mut n = n.compact();
            let after = if n.at(r) >= 1.0 {
                net.try_fire(&n, &garde)
            } else {
                None
            };
            return Some(net.settle(&after.unwrap_or_else(|| {
                n.take(r);
                n
            })));
        }
        None
    }

    /// Puts the cards seen back in any order, the best on top; if it is worth less than the average card and q may
    /// shuffle, it shuffles (the cards seen are no longer expected).
    fn remet(
        &self,
        m: &Marking,
        garde: &Transition,
        q: Sym,
        combien: usize,
        brasse: bool,
        ordre: &mut Ordre,
    ) -> Marking {
        let fini = self.fire_settled(m, garde);
        self.compter("cartes regardees", 1);
        let cartes = ordre[&q].clone();
        let vues = self.vues(m, q, &cartes, combien);
        if vues.is_empty() || m.at(sym!("known:{q}")) >= 1.0 {
            return fini;
        }
        let mut rang: Vec<(f64, usize)> = vues
            .iter()
            .map(|i| (self.tenue(&fini, q, cartes[*i]), *i))
            .collect();
        rang.sort_by(|a, b| b.0.partial_cmp(&a.0).expect("a score").then(a.1.cmp(&b.1)));
        let suite: Vec<Sym> = cartes
            .iter()
            .enumerate()
            .filter(|(i, _)| !vues.contains(i))
            .map(|(_, c)| *c)
            .collect();
        let vues: Vec<Sym> = rang.iter().map(|(_, i)| cartes[*i]).collect();
        let noms = Self::noms_en_bibliotheque(m, q);
        let dessous = brasse && self.tenue(&fini, q, vues[0]) < self.moyenne(&fini, q, &noms);
        ordre.insert(
            q,
            if dessous {
                [suite, vues].concat()
            } else {
                [vues, suite].concat()
            },
        );
        fini
    }

    /// Looks at N cards and takes some: the N on top of the order played (those it knows first), the best of each choice,
    /// the rest on the bottom or in the graveyard. None: nothing to dig.
    fn fouille(&self, m: &Marking, ordre: &mut Ordre) -> Option<Marking> {
        let net = &self.net;
        let demande = m
            .iter()
            .find(|(p, v)| *v >= 1.0 && p.starts_with("digReq:"))?
            .0;
        let cle = demande.split_once(':').expect("a prefix").1;
        let cle = cle.rsplit_once(':').map_or(cle, |(cle, _)| cle);
        let q = Sym::new(cle.split(':').next().unwrap_or(""));
        let prises = self
            .fouilles
            .get(&Sym::new(cle))
            .expect("the net's own dig");
        let une = prises
            .values()
            .flat_map(|j| j.values())
            .next()
            .expect("the net's own dig")
            .clone();
        self.compter("fouilles", 1);
        let cartes = ordre[&q].clone();
        let combien = m.at(sym!("digLeft:{cle}")) as i64;
        let mut reste: Map<Sym, f64> = Map::default();
        // (the known ones have no place in the order: two copies of a name are one, as in Python)
        let mut vues: Vec<(Option<usize>, Sym)> = vec![];
        for prof in 1..=combien {
            let debut = format!("top:{q}:{prof}:");
            let Some((p, _)) = m.iter().find(|(p, v)| *v >= 1.0 && p.starts_with(&debut)) else {
                break;
            };
            let c = Sym::new(p.splitn(4, ':').nth(3).unwrap_or(""));
            vues.push((None, c));
            *reste.entry(c).or_insert_with(|| m.at(sym!("lib:{q}:{c}"))) -= 1.0;
        }
        for (i, c) in cartes.iter().enumerate() {
            if vues.len() as i64 >= combien {
                break;
            }
            let n = reste.entry(*c).or_insert_with(|| m.at(sym!("lib:{q}:{c}")));
            if *n >= 1.0 {
                *n -= 1.0;
                vues.push((Some(i), *c));
            }
        }
        let root = self.root.borrow().clone();
        let mut n = m.clone();
        let mut prises_ici: Vec<(Option<usize>, Sym)> = vec![];
        let mut choix: Vec<i64> = prises.keys().copied().collect();
        choix.sort_unstable();
        for j in choix {
            let r = sym!("digReq:{cle}:{j}");
            while n.at(r) >= 1.0 {
                let mut offres = vec![];
                for v in &vues {
                    let Some(t) = prises[&j]
                        .get(&Some(v.1))
                        .filter(|_| !prises_ici.contains(v))
                    else {
                        continue;
                    };
                    let Some(x) = net.try_fire(&n, t) else {
                        continue;
                    };
                    let worth = if t.told("holds").truthy() {
                        self.tenue(&x, q, v.1)
                    } else {
                        let sans: Marking = x
                            .iter()
                            .filter(|(k, _)| !plain(k, &["digReq:", "digLeft:"]))
                            .collect();
                        self.note(&root, &sans, q)
                    };
                    // (`v[0] or -1`: the first place of the order is -1 too)
                    offres.push((
                        worth,
                        v.0.filter(|i| *i != 0).map_or(-1, |i| i as i64),
                        *v,
                        x,
                    ));
                }
                let Some((_, _, v, x)) = first_max(offres, |o| (o.0, o.2.1, o.1)) else {
                    n.set(r, 0.0);
                    break;
                };
                prises_ici.push(v);
                n = x;
            }
        }
        let autres: Vec<Sym> = vues
            .iter()
            .filter(|v| !prises_ici.contains(v))
            .map(|v| v.1)
            .collect();
        let fin = une.told("rest").text();
        if fin == "graveyard" {
            for c in &autres {
                for (p, d) in [
                    (sym!("lib:{q}"), -1.0),
                    (sym!("lib:{q}:{c}"), -1.0),
                    (sym!("gy:{q}"), 1.0),
                    (sym!("gy:{q}:{c}"), 1.0),
                    (sym!("libOut:{q}"), 1.0),
                ] {
                    n.add(p, d);
                }
            }
        }
        let reste_a_voir = format!("digLeft:{cle}");
        if fin == "top" {
            return Some(net.settle(&garde_ce_qui(n, |k| !k.starts_with(&reste_a_voir))));
        }
        let vus: Set<usize> = vues.iter().filter_map(|v| v.0).collect();
        let mut suite: Vec<Sym> = cartes
            .iter()
            .enumerate()
            .filter(|(i, _)| !vus.contains(i))
            .map(|(_, c)| *c)
            .collect();
        if fin == "bottom" {
            suite.extend(autres);
        }
        ordre.insert(q, suite);
        let (connues, dessus) = (sym!("known:{q}"), format!("top:{q}:"));
        Some(net.settle(&garde_ce_qui(n, |k| {
            k != connues && !k.starts_with(&reste_a_voir) && !k.starts_with(&dessus)
        })))
    }

    /// A card discarded at random: any card of the hand, the unnamed ones too. The order of the library is the draw, so that
    /// the same game discards the same card. None: no such discard waits.
    fn jette(&self, m: &Marking, ordre: &Ordre) -> Option<Marking> {
        let (r, jets) = self.jets.iter().find(|(r, _)| m.at(**r) >= 1.0)?;
        let q = jets.first()?.side?;
        let main = sym!("hand:{q}");
        let mut tas: Vec<(Sym, &Move)> = vec![];
        let mut inconnues = m.at(main) as i64;
        for t in jets {
            if let Some(c) = t.told("discards").sym() {
                let n = m.at(sym!("{main}:{c}")) as i64;
                inconnues -= n;
                tas.extend((0..n).map(|_| (c, t)));
            }
        }
        tas.sort_by_key(|(c, _)| *c);
        for t in jets.iter().filter(|t| t.told("discards").sym().is_none()) {
            tas.extend((0..inconnues).map(|_| (main, t)));
        }
        let combien = float_repr(m.at(*r));
        let dit: Vec<&str> = ordre[&q]
            .iter()
            .chain(tas.iter().map(|(c, _)| c))
            .map(|c| c.as_str())
            .chain([combien.as_str()])
            .collect();
        let tire = crc32(dit.join("|").as_bytes()) as usize % tas.len().max(1);
        Some(self.fire_settled(m, tas.get(tire)?.1))
    }

    /// A card given to cast without paying: the first of the order the filter accepts (cascade), or one of the graveyard
    /// at random; then cast or left, for the best. None: nothing of the kind waits.
    fn donne(&self, m: &Marking, ordre: &mut Ordre) -> Option<Marking> {
        let net = &self.net;
        let root = self.root.borrow().clone();
        let offerte = m
            .iter()
            .find(|(p, v)| *v >= 1.0 && plain(p, &GIVEN) && p.matches(':').count() >= 2);
        if let Some((r, _)) = offerte {
            let q = Sym::new(joueur(&r));
            if q == self.moi {
                if self.offre_tenue.get() {
                    return None; // (a move like another: who plays the line makes it)
                }
                if let Some(x) = self.gain_offert(m) {
                    // (a line that wins goes through it; the other player may answer)
                    let t = net.transitions.need(x.id);
                    let apres = if t.is("cast") {
                        self.annonce(q, m, &x.etapes, &root, 0)
                    } else {
                        self.fire_settled(m, &t)
                    };
                    return Some(Self::sien(q, m, apres, None));
                }
            }
            let mut choix = vec![];
            for t in self.offertes.get(&r).into_iter().flatten() {
                let Some(c) = net.try_fire(m, t) else {
                    continue;
                };
                let c = self.regle(net.settle(&c));
                let lance = t.is("cast");
                let worth = if self.fonce.get() {
                    (
                        f64::from(u8::from(lance)),
                        self.elan(m, &c, q, None) + self.envie(t.id),
                    )
                } else {
                    (self.note(&root, &c, q), 0.0)
                };
                choix.push((worth, lance, t.id, c));
            }
            self.compter("cartes donnees", 1);
            return first_max(choix, |x| (x.0, x.1, x.2)).map(|x| x.3);
        }
        let r = m
            .iter()
            .find(|(p, v)| *v >= 1.0 && self.dons.contains_key(p))?
            .0;
        let dons = &self.dons[&r];
        let une = dons.values().next().expect("a gift");
        let q = une.side.expect("a gift has its player");
        if *une.told("source") == "random" {
            let mut noms: Vec<Sym> = dons.keys().copied().collect();
            noms.sort();
            let tas: Vec<Sym> = noms
                .into_iter()
                .flat_map(|c| (0..m.at(sym!("gy:{q}:{c}")) as i64).map(move |_| c))
                .collect();
            if tas.is_empty() {
                return Some(net.settle(&m.with(r, 0.0)));
            }
            let combien = float_repr(m.at(r));
            let dit: Vec<&str> = ordre[&q]
                .iter()
                .map(|c| c.as_str())
                .chain([combien.as_str()])
                .chain(tas.iter().map(|c| c.as_str()))
                .collect();
            let choisie = tas[crc32(dit.join("|").as_bytes()) as usize % tas.len()];
            return Some(self.fire_settled(m, &dons[&choisie]));
        }
        let cartes = ordre[&q].clone();
        let fond = *une.told("rest") == "bottom";
        let mut suite: Vec<(Option<usize>, Sym)> = vec![];
        for k in 1..9 {
            let debut = format!("top:{q}:{k}:");
            suite.extend(
                m.iter()
                    .filter(|(p, v)| *v >= 1.0 && p.starts_with(&debut))
                    .map(|(p, _)| (None, Sym::new(p.splitn(4, ':').nth(3).unwrap_or("")))),
            );
        }
        suite.extend(cartes.iter().enumerate().map(|(i, c)| (Some(i), *c)));
        let mut reste: Map<Sym, f64> = Map::default();
        let mut vues: Vec<(Option<usize>, Sym)> = vec![];
        let mut trouve = None;
        for (i, c) in suite {
            let k = reste.entry(c).or_insert_with(|| m.at(sym!("lib:{q}:{c}")));
            if *k < 1.0 {
                continue;
            }
            *k -= 1.0;
            vues.push((i, c));
            if dons.contains_key(&c) {
                trouve = Some(c);
                break;
            }
        }
        let pris: Set<usize> = vues.iter().filter_map(|v| v.0).collect();
        let passees: Vec<Sym> = vues[..vues.len() - usize::from(trouve.is_some())]
            .iter()
            .map(|v| v.1)
            .collect();
        let mut n = match trouve {
            Some(c) => net.fire(m, &dons[&c]),
            None => m.with(r, 0.0),
        };
        if !fond {
            for c in &passees {
                for (p, d) in [
                    (sym!("lib:{q}"), -1.0),
                    (sym!("lib:{q}:{c}"), -1.0),
                    (sym!("exile:{q}"), 1.0),
                    (sym!("libOut:{q}"), 1.0),
                ] {
                    n.add(p, d);
                }
            }
        }
        let mut suite: Vec<Sym> = cartes
            .iter()
            .enumerate()
            .filter(|(i, _)| !pris.contains(i))
            .map(|(_, c)| *c)
            .collect();
        if fond {
            suite.extend(passees);
        }
        ordre.insert(q, suite);
        let (connues, dessus) = (sym!("known:{q}"), format!("top:{q}:"));
        Some(net.settle(&garde_ce_qui(n, |k| {
            k != connues && !k.starts_with(&dessus)
        })))
    }

    /// Whether what this place asks for is done outside the net: a payment of objects, or cards given from a library.
    pub(super) fn dit_ailleurs(&self, p: Sym) -> bool {
        self.dons.contains_key(&p) || self.e.is_toll(p)
    }

    /// The card on top exiled, playable from there. None: nothing of the kind is asked for.
    fn exile(&self, m: &Marking, ordre: &mut Ordre) -> Option<Marking> {
        let net = &self.net;
        let r = self.exils.keys().copied().find(|r| m.at(*r) >= 1.0)?;
        let q = Sym::new(joueur(&r));
        let ici: Vec<&Move> = self.exils[&r]
            .iter()
            .filter(|t| net.enabled(m, t))
            .collect();
        if let Some(d) = ici.iter().find(|t| t.told("knownTop").truthy()) {
            return Some(self.fire_settled(m, d));
        }
        let cartes = ordre.get_mut(&q).expect("a library's order");
        let Some(i) = self.dessus(m, q, cartes) else {
            return Some(net.settle(&m.with(r, 0.0)));
        };
        let c = cartes[i];
        cartes.drain(..=i);
        self.compter("cartes exilees", 1);
        Some(match ici.iter().find(|t| t.card == Some(c)) {
            Some(d) => self.fire_settled(m, d),
            None => net.settle(&m.with(r, m.at(r) - 1.0)),
        })
    }

    fn anonymes(&self, m: &Marking) -> Anonymes {
        let mut out: Anonymes = self.net.players.iter().map(|q| (*q, (0.0, 0.0))).collect();
        for (p, v) in m.iter() {
            let (lib, reste) = match p.split_once(':') {
                Some(("lib", reste)) => (true, reste),
                Some(("gy", reste)) => (false, reste),
                _ => continue,
            };
            let (q, c) = reste.split_once(':').unwrap_or((reste, ""));
            if let Some(held) = out
                .iter_mut()
                .find(|(k, _)| k.as_str() == q)
                .map(|(_, held)| held)
            {
                let v = if c.is_empty() { -v } else { v };
                if lib { held.0 += v } else { held.1 += v }
            }
        }
        for held in out.values_mut() {
            held.1 = -held.1;
        }
        out
    }

    /// The cards a mill just put into the graveyard: those on top of this order, by their name, and what their arrival
    /// triggers (`net.arrivals`).
    fn meule(&self, m: Marking, ordre: &mut Ordre) -> Marking {
        let Some(base) = self.base.borrow().clone() else {
            return m;
        };
        let mut m = m;
        for (q, (parties, tas)) in self.anonymes(&m) {
            let k = pymin(parties - base[&q].0, tas - base[&q].1) as i64;
            if k < 1 {
                continue;
            }
            let mut n = m.clone();
            for _ in 0..k {
                let cartes = ordre.get_mut(&q).expect("a library's order");
                let Some(i) = self.dessus(&n, q, cartes) else {
                    break;
                };
                let c = cartes[i];
                cartes.drain(..=i);
                self.compter("cartes meulees", 1);
                if !self.encore.is_empty() {
                    ordre.entry(sym!("meulees:{q}")).or_default().push(c);
                }
                n.add(sym!("lib:{q}:{c}"), -1.0);
                n.add(sym!("gy:{q}:{c}"), 1.0);
                for (p, w, zone) in self.net.arrivals.get(&(q, c)).into_iter().flatten() {
                    if !zone.is_some_and(|z| z == "battlefield") {
                        let v = w.value(&n);
                        n.add(*p, v);
                    }
                }
            }
            m = self.net.settle(&n.compact());
        }
        m
    }

    /// A process that may start again (`againReq:`): by the cards it just milled, by their name. A card the order does
    /// not name does not make it start again.
    fn recommence(&self, m: &Marking, ordre: &mut Ordre) -> Option<Marking> {
        for (r, (oui, non)) in &self.encore {
            if m.at(*r) < 1.0 || !self.net.enabled(m, non) {
                continue;
            }
            let a = oui.told("again");
            let cle = sym!("meulees:{}", a.get("of").py_str());
            let vues = ordre.insert(cle, vec![]).unwrap_or_default();
            // (`vues[-count:]`: all of them for a count of 0)
            let count = a.get("count").num().unwrap_or(0.0) as usize;
            let vues = if count == 0 {
                &vues[..]
            } else {
                &vues[vues.len().saturating_sub(count)..]
            };
            let encore = passes_again(vues, a, false) && self.net.enabled(m, oui);
            self.compter("procedes recommences", i64::from(encore));
            return Some(self.fire_settled(m, if encore { oui } else { non }));
        }
        None
    }

    /// The draws and the triggered abilities that wait. Each player chooses the way that raises its score the most.
    pub fn pioche(&self, m: Marking, ordre: &mut Ordre) -> Marking {
        let net = &self.net;
        let root = self.root.borrow().clone();
        let mut m = m;
        let (mut fois, mut demandes) = (0.0, 0.0);
        // the more is asked for at once (the copies of a storm), the more there is to do
        while fois < 40.0 + 6.0 * demandes {
            fois += 1.0;
            let mut ici = 0.0;
            for (_, v) in m
                .iter()
                .filter(|(p, _)| plain(p, &["giveReq:", "drawReq:", "exileReq:"]))
            {
                ici += v;
            }
            demandes = pymax(demandes, ici);
            m = self.garde(&root, &m);
            m = self.meule(m, ordre);
            if !self.encore.is_empty()
                && let Some(n) = self.recommence(&m, ordre)
            {
                m = n;
                fois -= 1.0; // a library always ends up empty
                continue;
            }
            if m.iter().any(|(p, v)| p.starts_with("lookReq:") && v >= 1.0)
                && let Some(n) = self.regarde(&m, ordre)
            {
                m = n;
                continue;
            }
            let qui_pige = |m: &Marking| {
                [self.moi, self.lui]
                    .into_iter()
                    .find(|q| m.at(sym!("drawReq:{q}")) >= 1.0)
            };
            let mut n = self.fouille(&m, ordre);
            // the cards a spell just asked for come before the next copy gives one to cast
            if n.is_none() && !self.exils.is_empty() {
                n = self.exile(&m, ordre);
            }
            if n.is_none() && !self.dons.is_empty() {
                n = qui_pige(&m).and_then(|q| self.tire(&m, q, ordre));
            }
            if n.is_none() && (!self.dons.is_empty() || !self.offertes.is_empty()) {
                n = self.donne(&m, ordre);
            }
            if n.is_none() {
                n = qui_pige(&m).and_then(|q| self.tire(&m, q, ordre));
            }
            if n.is_none() && !self.jets.is_empty() {
                n = self.jette(&m, ordre);
            }
            if let Some(n) = n {
                m = n;
                continue;
            }
            let mut fait = false;
            for q in [self.moi, self.lui] {
                let debut = format!("trig:{q}:");
                if !m.iter().any(|(p, v)| v >= 1.0 && p.starts_with(&debut)) {
                    continue;
                }
                let (mut choix, mut hasards) = (vec![], vec![]);
                for (mv, c) in self
                    .e
                    .seat(q)
                    .all_my_moves
                    .moves(&m, None, true, None, true, true)
                {
                    let id = mv[mv.len() - 1].transition;
                    let t = net.transitions.need(id);
                    if !t.is("trigger") && !t.told("countersTrigger").truthy() {
                        continue;
                    }
                    if t.told("chance").truthy() {
                        hasards.push(t);
                        continue;
                    }
                    let c = self.regle(c);
                    choix.push((self.note(&root, &c, q), id, c));
                }
                // (what the player may choose resolves first; then the library tells, not the player)
                if choix.is_empty()
                    && let Some(n) = self.revele(&m, &hasards, ordre)
                {
                    m = n;
                    fait = true;
                    self.compter("cartes revelees", 1);
                    break;
                }
                if let Some(b) = first_max(choix, |x| (x.0, x.1)) {
                    m = b.2;
                    fait = true;
                    self.compter("capacites", 1);
                    break;
                }
            }
            if !fait {
                let mut choix = vec![];
                if m.iter().any(|(p, v)| {
                    v >= 1.0
                        && (self.attentes.contains(&p)
                            || plain(
                                &p,
                                &[
                                    "delveReq",
                                    "discardReq",
                                    "putBackReq",
                                    "owed:",
                                    "untapOwed:",
                                ],
                            ))
                }) {
                    for t in &self.dus {
                        if let Some(c) = net.try_fire(&m, t) {
                            let c = net.settle(&c);
                            choix.push((self.note(&root, &c, t.side.unwrap_or(self.moi)), t.id, c));
                        }
                    }
                }
                match first_max(choix, |x| (x.0, x.1)) {
                    None => return m,
                    Some(b) => m = b.2,
                }
            }
        }
        m
    }

    pub fn passe(&self, m: &Marking) -> Option<Marking> {
        self.passage(m)
            .map(|t| self.e.hand_kept(m, &t, self.fire_settled(m, &t)))
    }

    fn passage(&self, m: &Marking) -> Option<Move> {
        let places = m
            .iter()
            .filter(|(_, v)| *v > 0.0)
            .filter_map(|(p, _)| self.e.in_step.get(&Some(p)));
        let ici: Vec<&(usize, Move)> = places
            .chain(self.e.in_step.get(&None))
            .flatten()
            .filter(|(_, t)| !t.is("draw") && self.net.enabled(m, t))
            .collect();
        first_min(ici, |(order, _)| *order).map(|(_, t)| t.clone())
    }

    /// The end of the combat with the blocks that cost the attacker the most, by the value of that end. The usual ones are
    /// tried first, then all the others, the most damage stopped first, while this combat's share of the time lasts. What
    /// is left out is counted, and an attack that wins against the rest is marked so (`NON_LUS`).
    pub fn blocs(&self, q: Sym, m: &Marking, root: &Marking) -> Marking {
        let seat = self.e.seat(q);
        let m = &self.e.blockers_ready(seat.opponent, m);
        let k = (q, marking_key(m));
        let connue = self.ripostes.borrow().get(&k).cloned();
        let fin = connue.unwrap_or_else(|| {
            let fin = self.riposte(&seat, q, m, root);
            self.ripostes.borrow_mut().insert(k, fin.clone());
            fin
        });
        if fin.at(Sym::new(NON_LUS)) > 0.0 {
            self.hasard.set(true); // (no sure win)
        }
        fin
    }

    fn riposte(&self, seat: &Seat, q: Sym, m: &Marking, root: &Marking) -> Marking {
        let e = &self.e;
        let fin = |x: &Marking| {
            let z = e.fight(q, x, &self.racine(root, x)).0;
            (self.note(root, &z, q), z)
        };
        let mut pire = fin(m);
        let debut = format!("atk:{q}:");
        if !m.iter().any(|(p, v)| v > 0.0 && p.starts_with(&debut)) {
            return pire.1;
        }
        let mut vus: Set<MarkingKey> = Set::default();
        // (false: the attacker has lost, nothing costs it more)
        let mut essaye = |x: &Marking, pire: &mut (f64, Marking)| {
            if vus.insert(marking_key(x)) {
                let y = fin(x);
                if y.0 < pire.0 {
                    *pire = y;
                }
            }
            pire.0 > -1.0
        };
        let usuels = seat.natural_block_sets(m, &no_landmarks(), &seat.blocks);
        if usuels.is_empty() || !usuels.iter().all(|(_, x)| essaye(x, &mut pire)) {
            return pire.1;
        }
        let ici = e.now();
        let bout = e.deadline.get().map(|d| ici + (d - ici) * RIPOSTE);
        let mut suite = seat.open_walk(m);
        while let Some((_, x)) = seat.next_best_block_set(&mut suite) {
            e.check();
            if bout.is_some_and(|t| e.now() > t) {
                self.compter("combats aux blocages non tous lus", 1);
                if e.result(&pire.1, q) == Some(1.0) {
                    pire.1.set(Sym::new(NON_LUS), 1.0);
                }
                break;
            }
            self.compter("blocages", 1);
            if !essaye(&x, &mut pire) {
                break;
            }
        }
        pire.1
    }

    // -- `TurnTree`

    /// The score after the next combats, each blocked for the best: what a threat will do, not only that it is there.
    pub fn loin(&self, root: &Marking, m: &Marking, q: Sym) -> f64 {
        if self.combats.get() == 0 {
            let v = self.note(root, m, q);
            return self.e.with_debt(v, m, q, self.e.doomed_yet(m));
        }
        let k = (true, marking_key(m));
        let known = self.notes.borrow().get(&k).copied();
        let v = known.unwrap_or_else(|| {
            let e = &self.e;
            let m = e.net.settle(m);
            let finie = e
                .result(&m, self.moi)
                .map(|_| self.note(root, &m, self.moi));
            let r = finie.unwrap_or_else(|| {
                let a = e.where_(&m).0.unwrap_or(self.moi);
                let _largeur = Largeur(e, e.block_sets.replace(2));
                self.compter("lectures", 1);
                let read = e
                    .turn(
                        a,
                        &m,
                        &self.racine(root, &m),
                        self.combats.get(),
                        &[],
                        false,
                    )
                    .0;
                if a == self.moi { read } else { -read }
            });
            self.notes.borrow_mut().insert(k, r);
            r
        });
        if q == self.moi { v } else { -v }
    }

    // -- a spell in two pieces

    /// What is paid as it is announced, and what it does as it resolves.
    pub fn coupe(&self, t: &Move) -> Rc<(Move, Move)> {
        if let Some(known) = self.coupes.borrow().get(&t.id) {
            return known.clone();
        }
        let q = t.side.expect("a spell has its player");
        // an activated ability says itself what its cost takes and gives; a card its effect takes from a graveyard, a hand
        // or exile is a target or a choice of its resolution, no part of its cost
        let (dit_i, dit_o) = t.paid.as_ref().map_or((vec![], vec![]), |paid| {
            (paid.inputs.clone(), paid.outputs.clone())
        });
        let mien = |p: Sym| {
            joueur(&p) == q.as_str()
                && !(t.paid.is_some() && matches!(zone(&p), "hand" | "gy" | "exile"))
                && matches!(
                    zone(&p),
                    "hand"
                        | "mana"
                        | "gy"
                        | "window"
                        | "storm"
                        | "once"
                        | "fired"
                        | "adventure"
                        | "exile"
                        | "landDrops"
                        | "given"
                        | "givenAway"
                        | "givenKept"
                        | "givenReady"
                        | "copied"
                        | "playable"
                        | "flash"
                        | "mayCast"
                        | "offered"
                )
        };
        let rend: Vec<Sym> = t
            .told("returns")
            .items()
            .iter()
            .map(|c| Sym::from(c.py_str()))
            .collect();
        let mut terre: Set<Sym> = Set::default();
        let mut mains: Set<Sym> = Set::default();
        if !rend.is_empty() {
            terre.extend([sym!("lands:{q}"), sym!("perms:{q}")]);
            mains.insert(sym!("hand:{q}"));
            for c in &rend {
                terre.extend([sym!("bf:{q}:{c}"), sym!("tapped:{q}:{c}")]);
                mains.insert(sym!("hand:{q}:{c}"));
            }
        }
        let (mut ci, suite) = split_arcs(&t.inputs, &dit_i);
        let (siens, mut ei): (Vec<_>, Vec<_>) = suite
            .into_iter()
            .partition(|(p, _)| mien(*p) || terre.contains(p));
        ci.extend(siens);
        // what the cost gives and the effect takes back, or the other way: in the whole move they cancel out
        let (absents_i, absents_o) = (
            split_arcs(&dit_i, &t.inputs).1,
            split_arcs(&dit_o, &t.outputs).1,
        );
        ci.extend(absents_i.iter().copied());
        ei.extend(absents_o.iter().copied());
        if t.told("entryPaid").truthy() {
            // the card discarded to enter: as it resolves, not as it is cast
            let main = sym!("hand:{q}");
            let jetee = sym!("hand:{q}:{}", t.told("discards").py_str());
            let mut rendus = vec![
                *ci.iter()
                    .rev()
                    .find(|a| a.0 == main)
                    .expect("a card discarded to enter"),
            ];
            rendus.extend(ci.iter().filter(|a| a.0 == jetee).copied());
            for x in rendus {
                let at = ci.iter().position(|a| *a == x).expect("an arc of the cost");
                ci.remove(at);
                ei.push(x);
            }
        }
        let (perdue, au_tour) = (sym!("lifeLost:{q}"), sym!("lostAtTurn:{q}"));
        let autrement = t.id.contains("@alt");
        let (mut tete, suite) = split_arcs(&t.outputs, &dit_o);
        let (siens, mut reste): (Vec<_>, Vec<_>) = suite.into_iter().partition(|(p, _)| {
            autrement && (*p == perdue || *p == au_tour)
                || p.starts_with("storm:")
                || p.starts_with("perCast:")
                || p.starts_with("giveReq:") && p.ends_with(":cascade")
                || mains.contains(p)
        });
        tete.extend(siens);
        tete.extend(absents_o);
        reste.extend(absents_i);
        let cout = Transition {
            id: sym!("{}~cout", t.id),
            inputs: ci,
            outputs: tete,
            resets: vec![],
            transfers: vec![],
            urgent: false,
            ..(**t).clone()
        };
        let effet = Transition {
            id: sym!("{}~effet", t.id),
            inputs: ei,
            outputs: reste,
            reads: vec![],
            guards: vec![],
            generic: None,
            max_fires: None,
            ..(**t).clone()
        };
        let made = Rc::new((Arc::new(cout), Arc::new(effet)));
        self.coupes.borrow_mut().insert(t.id, made.clone());
        made
    }

    /// (the position once the spell is announced and paid, what is left to do as it resolves).
    pub fn paye(&self, m: &Marking, mv: &[Step]) -> Option<(Marking, Objet)> {
        let net = &self.net;
        let (mv, _) = aimed_apart(net, mv);
        let (last, mana) = mv.split_last().expect("a move");
        let mut m = m.clone();
        for x in mana {
            m = net.fire(&m, &net.transitions.need(x.transition));
        }
        let t = net.transitions.need(last.transition);
        if t.told("special").truthy() {
            return None; // (a card suspended: nothing goes on the stack, nobody answers)
        }
        let plein = net.fire(&m, &t);
        if !net.waiting(&plein).is_empty() {
            return Some((plein, Objet::Attend(t))); // the net keeps it on the stack already
        }
        let coupe = self.coupe(&t);
        let n = net.try_fire(&m, &coupe.0)?;
        // the copies of a storm spell are those of the spells cast before it, counted as it is cast
        let avant: Map<Sym, Expr> = net
            .players
            .iter()
            .map(|q| sym!("storm:{q}"))
            .map(|p| (p, constant(m.at(p))))
            .collect();
        let b = &coupe.1;
        let lit = b
            .inputs
            .iter()
            .chain(&b.outputs)
            .any(|(_, w)| w.places().iter().any(|p| avant.contains_key(p)));
        let b = if lit {
            Arc::new(Transition {
                inputs: bind_arcs(&b.inputs, &avant),
                outputs: bind_arcs(&b.outputs, &avant),
                ..(**b).clone()
            })
        } else {
            b.clone()
        };
        Some((n, Objet::Effet(t, b)))
    }

    /// None where Python raises: the effect is not enabled.
    pub fn resout_si(&self, m: &Marking, obj: &Objet) -> Option<Marking> {
        if self.e.result(m, self.moi).is_some() {
            return Some(m.clone()); // the game is over: what is left on the stack does not resolve
        }
        let there = |b: &Move| {
            b.inputs.iter().all(|(p, w)| {
                let w = w.value(m);
                m.at(*p) >= w && w > 0.0 || w <= 0.0
            })
        };
        let (t, b) = match obj {
            Objet::Attend(_) => return Some(self.net.resolve_held(m)),
            Objet::Effet(t, b) => (t, b),
            Objet::Choix(ways) => {
                // (chosen here, where the library is known: read before that, a search finds nothing)
                let q = obj.coup().side.expect("an object has its player");
                let root = self.root.borrow().clone();
                let ends = ways.iter().filter(|(_, b)| there(b)).filter_map(|(t, b)| {
                    let after = self.net.settle(&self.net.try_fire(m, b)?);
                    Some((self.note(&root, &after, q), t.id, after))
                });
                return Some(match first_max(ends, |x| (x.0, x.1)) {
                    Some((_, _, after)) => after,
                    None => self.net.settle(&self.cimetiere(m, obj.coup())),
                });
            }
        };
        if there(b) {
            return self.net.try_fire(m, b).map(|n| self.net.settle(&n));
        }
        Some(self.net.settle(&self.cimetiere(m, t))) // no target any more: the spell does nothing
    }
    pub fn resout(&self, m: &Marking, obj: &Objet) -> Marking {
        self.resout_si(m, obj)
            .or_else(|| self.autrement(m, obj))
            .unwrap_or_else(|| {
                let id = if let Objet::Effet(_, b) = obj {
                    b.id
                } else {
                    obj.coup().id
                };
                panic!("{id} is not enabled")
            })
    }

    /// A trigger on the stack that no longer does what it did when it was read (what resolved before it changed the position):
    /// what the same trigger does now to the same target, or nothing (CR 608.2b). None for any other object.
    fn autrement(&self, m: &Marking, obj: &Objet) -> Option<Marking> {
        let Objet::Effet(t, _) = obj else {
            return None;
        };
        if !t.is("trigger") {
            return None;
        }
        let mut attend = t
            .inputs
            .iter()
            .map(|(p, _)| *p)
            .filter(|p| p.starts_with("trig:"));
        let waits = attend.next()?;
        let mut there = m.with(waits, m.at(waits) + 1.0);
        if let Some(amount) = t.told(AMOUNT).num() {
            there = there.with(sym!("{waits}:amount"), amount);
        }
        let same = |x: &Transition| {
            x.is("trigger")
                && x.takes(waits)
                && ["target", "mode"].iter().all(|k| x.told(k) == t.told(k))
        };
        let mut now: Vec<Arc<Transition>> = self
            .net
            .transitions
            .values()
            .filter(|x| same(x) && self.net.enabled(&there, x))
            .cloned()
            .collect();
        now.sort_by_key(|x| x.id);
        Some(match now.first() {
            Some(x) => self.net.settle(&self.net.fire(&there, x)),
            None => self.net.settle(m),
        })
    }

    pub fn cimetiere(&self, m: &Marking, t: &Transition) -> Marking {
        let mut m = m.clone();
        if let (Some(q), Some(c)) = (t.side, t.card)
            && t.is("cast")
            && t.takes(sym!("hand:{q}:{c}"))
        {
            m.add(sym!("gy:{q}:{c}"), 1.0);
            m.add(sym!("gy:{q}"), 1.0);
        }
        m
    }

    pub fn contre(&self, m: &Marking, obj: &Objet) -> Marking {
        let mut m = m.clone();
        if let Objet::Attend(_) = obj {
            for p in self.net.waiting(&m) {
                m.set(p, 0.0);
            }
        }
        self.net.settle(&self.cimetiere(&m, obj.coup()).compact())
    }

    // -- paying for a counterspell

    /// What this cast asks to be paid at this position, None if it asks for nothing (it always counters). An amount that
    /// is not read gives me nothing sure: the other pays mine, and I do not pay theirs.
    fn demande(&self, m: &Marking, q: Sym, nom: Sym, t: Option<&Transition>) -> Option<f64> {
        let fixe = self.contres[&q][&nom].taxe?;
        let t = t.unwrap_or(&self.lance[&(q, nom)]);
        let id = t.id.split("~replique").next().unwrap_or("");
        let Some(dit) = self
            .net
            .asks
            .get(&Sym::new(id))
            .filter(|dit| !dit.is_empty())
        else {
            return Some(fixe as f64);
        };
        let ici: Vec<_> = dit
            .iter()
            .filter(|ask| {
                ask.under.iter().all(|(a, op, b, vrai)| {
                    let (a, b) = (a.value(m), b.value(m));
                    (if *op == Op::Ge { a >= b } else { a <= b }) == *vrai
                })
            })
            .collect();
        if ici.is_empty() {
            return None;
        }
        let mut somme = 0.0;
        for ask in ici {
            let Some(n) = ask.amount else {
                return Some(if q == self.moi { 0.0 } else { INFINI });
            };
            somme += n.value(m) * ask.times.value(m);
        }
        Some((1.0 + t.told("replicate").num().unwrap_or(0.0)) * somme)
    }

    /// (the position once this counterspell is paid, what it asks of the other, its cast); no position: it cannot be cast.
    /// With {X}: the smallest X the other cannot pay (a larger one only costs more), else the largest q may announce.
    pub fn contrer(
        &self,
        m: &Marking,
        q: Sym,
        nom: Sym,
        tour: Option<Sym>,
    ) -> (Option<Marking>, Option<f64>, Option<Move>) {
        let mover = &self.e.seat(q).all_my_moves;
        let mut mieux = None;
        if let Some(lances) = self.lances.get(&(q, nom)) {
            let mut i = 0;
            while let Some(t) = lances.get(i) {
                i += 1;
                if m.at(sym!("hand:{q}:{nom}")) < 1.0 {
                    break;
                }
                let Some(v) = mover.with_mana(m, &t) else {
                    break;
                };
                let n = self.apres(m, &v, &t);
                let k = self.demande(m, q, nom, Some(&t));
                let assez = k.is_none_or(|k| self.taxe(&n, self.autre(q), k).is_none());
                mieux = Some((Some(n), k, Some(t)));
                if assez {
                    break;
                }
            }
        }
        mieux.unwrap_or_else(|| {
            (
                self.facon(m, q, nom, tour),
                self.demande(m, q, nom, None),
                None,
            )
        })
    }

    /// The position once the mana `v` is made and `t` fired.
    fn apres(&self, m: &Marking, v: &[Step], t: &Transition) -> Marking {
        let mut n = m.clone();
        for z in v {
            n = self.net.fire(&n, &self.net.transitions.need(z.transition));
        }
        self.net.fire(&n, t)
    }

    /// The position once this counterspell is paid (the cheapest way first: for no mana if it can), None if it cannot be.
    pub fn facon(&self, m: &Marking, q: Sym, nom_: Sym, tour: Option<Sym>) -> Option<Marking> {
        let x = &self.contres[&q][&nom_];
        let r = sym!("hand:{q}:{nom_}");
        if m.at(r) < 1.0 {
            return None;
        }
        let t = &self.lance[&(q, nom_)];
        if let Some(v) = self.e.seat(q).all_my_moves.with_mana(m, t) {
            return Some(self.apres(m, &v, t));
        }
        let main = sym!("hand:{q}");
        let carte_de = |p: Sym| {
            self.cartes[&q]
                .get(&Sym::new(nom(&p)))
                .cloned()
                .unwrap_or_else(Ir::empty)
        };
        'facons: for a in &x.alt {
            if a.get("condition").kind() == "notYourTurn" && tour == Some(q) {
                continue;
            }
            let mut n = m.clone();
            n.add(r, -1.0);
            n.add(main, -1.0);
            for c in a.get("costs").items() {
                match c.kind() {
                    "payLife" => {
                        n.add(sym!("lifeLost:{q}"), 1.0);
                        n.add(sym!("paid:{q}"), 1.0);
                    }
                    "exileCard" => {
                        let debut = format!("hand:{q}:");
                        let choix = n
                            .iter()
                            .filter(|(p, v)| {
                                *v >= 1.0
                                    && p.starts_with(&debut)
                                    && matches(&carte_de(*p), c.get("where"))
                            })
                            .map(|(p, _)| p);
                        let Some(p) = first_min(choix, |p| {
                            (self.contres[&q].contains_key(&Sym::new(nom(p))), *p)
                        }) else {
                            continue 'facons;
                        };
                        n.add(p, -1.0);
                        n.add(main, -1.0);
                        n.add(sym!("exile:{q}"), 1.0);
                    }
                    "returnPermanentToOwnersHand" => {
                        let choix = n
                            .iter()
                            .filter(|(p, v)| {
                                *v >= 1.0
                                    && matches!(zone(p), "bf" | "tapped")
                                    && joueur(p) == q.as_str()
                                    && matches(&carte_de(*p), c.get("where"))
                                    && self.net.transitions.contains(sym!("play:{q}:{}", nom(p)))
                            })
                            .map(|(p, _)| p);
                        let Some(p) = first_min(choix, |p| (zone(p) != "tapped", *p)) else {
                            continue 'facons;
                        };
                        n.add(p, -1.0);
                        for z in [sym!("lands:{q}"), sym!("perms:{q}")] {
                            n.set(z, pymax(0.0, n.at(z) - 1.0));
                        }
                        n.add(main, 1.0);
                        n.add(sym!("hand:{q}:{}", nom(&p)), 1.0);
                    }
                    _ => continue 'facons,
                }
            }
            n.add(sym!("gy:{q}:{nom_}"), 1.0);
            n.add(sym!("gy:{q}"), 1.0);
            return Some(n.compact());
        }
        None
    }

    /// The position if q pays {k}, None if it cannot.
    pub fn taxe(&self, m: &Marking, q: Sym, k: f64) -> Option<Marking> {
        if k <= 0.0 {
            return Some(m.clone());
        }
        if k == INFINI {
            return None;
        }
        let k = k.ceil();
        let mana = sym!("mana:{q}");
        let mut n = m.clone();
        for _ in 0..k as i64 {
            if n.at(mana) >= k {
                break;
            }
            let seat = self.e.seat(q);
            let a = seat
                .all_my_moves
                .mana
                .iter()
                .find(|x| self.net.enabled(&n, x))?;
            n = self.net.fire(&n, a);
        }
        if n.at(mana) < k {
            return None;
        }
        let debut = format!("mana:{q}:");
        let mut reste = k;
        let couleurs: Vec<Sym> = n
            .iter()
            .filter(|(p, v)| *v > 0.0 && p.starts_with(&debut))
            .map(|(p, _)| p)
            .collect();
        for c in couleurs {
            let d = pymin(reste, n.at(c));
            n.add(c, -d);
            reste -= d;
        }
        n.add(mana, -k);
        Some(n.compact())
    }

    /// What may be done with a card given to cast that waits at this place: its casts, and to leave it.
    pub fn offerts(&self, place: Sym) -> &[Move] {
        self.offertes.get(&place).map_or(&[], Vec::as_slice)
    }

    /// Can this spell of r's not be countered, at this position?
    fn incontrable(&self, m: &Marking, r: Sym, nom: Sym, card: &Ir) -> bool {
        self.net.uncounterable.iter().any(|u| {
            u.side == r
                && u.card.is_none_or(|own| own == nom)
                && u.place.is_none_or(|p| m.at(p) >= 1.0)
                && (u.card.is_some() || filtre(card, &u.where_))
        })
    }

    /// Does the counterspell `nom` of q counter this spell, or this ability, at this position?
    pub fn vise(&self, m: &Marking, q: Sym, nom: Sym, t: &Transition) -> bool {
        let x = &self.contres[&q][&nom];
        if t.is("trigger") || t.is("activate") {
            return x.pile && capacite(&t.kind, &x.ou);
        }
        let card = t
            .side
            .zip(t.card)
            .and_then(|(q, c)| self.cartes[&q].get(&c))
            .cloned()
            .unwrap_or_else(Ir::empty);
        let sauf = |(r, nom)| self.incontrable(m, r, nom, &card);
        t.is("cast") && filtre(&card, &x.ou) && !t.side.zip(t.card).is_some_and(sauf)
    }

    // -- what each believes of the other's hand

    /// As q sees it, who does not see the other hand: the chance that the other can counter t.
    pub(super) fn risque(&self, q: Sym, m: &Marking, t: &Transition) -> f64 {
        let o = self.autre(q);
        if self.contres[&o].is_empty() {
            return 0.0;
        }
        let main = sym!("hand:{o}");
        let n = m.at(main) as i64;
        let total = n + m.at(sym!("lib:{o}")) as i64;
        let tour = self.e.where_(m).0;
        let mut contres = 0;
        for (c, x) in &self.contres[&o] {
            let tenu = sym!("hand:{o}:{c}");
            let k = (m.at(tenu) + m.at(sym!("lib:{o}:{c}"))) as i64;
            if k == 0 || !self.vise(m, o, *c, t) {
                continue;
            }
            let mut avec = m.clone();
            if avec.at(tenu) < 1.0 {
                avec.set(tenu, 1.0);
                avec.add(main, 1.0);
            }
            if x.exile()
                && n < 2
                && self
                    .e
                    .seat(o)
                    .all_my_moves
                    .with_mana(&avec, &self.lance[&(o, *c)])
                    .is_none()
            {
                continue;
            }
            let (y, taxe, _) = self.contrer(&avec, o, *c, tour);
            if taxe.is_some_and(|taxe| self.taxe(m, q, taxe).is_some()) {
                continue;
            }
            if y.is_none() && !x.exile() {
                continue;
            }
            contres += k;
        }
        if contres == 0 || n == 0 {
            return 0.0;
        }
        let contres = contres.min(total);
        if n <= total - contres {
            1.0 - comb(total - contres, n) as f64 / comb(total, n) as f64
        } else {
            1.0
        }
    }

    // -- the stack and who may speak

    fn joue_carte(&self, card: Option<Sym>) {
        self.jouees.borrow_mut().extend(card);
    }

    /// q casts; the other may speak, then q, ... until two passes. The position when the stack is empty.
    fn annonce(&self, q: Sym, m: &Marking, mv: &[Step], root: &Marking, prof: i64) -> Marking {
        let (joue, vises) = aimed_apart(&self.net, mv);
        let mut n = self.annonce_seule(q, m, joue, root, prof);
        for x in vises {
            // (countered, it asks for nothing any more)
            let t = self.net.transitions.need(x.transition);
            if let Some(apres) = self.net.try_fire(&n, &t) {
                n = self.regle(self.net.settle(&apres));
            }
        }
        n
    }

    fn annonce_seule(
        &self,
        q: Sym,
        m: &Marking,
        mv: &[Step],
        root: &Marking,
        prof: i64,
    ) -> Marking {
        let t = self.net.transitions.need(mv[mv.len() - 1].transition);
        let paid = self.paye(m, mv);
        self.joue_carte(t.card);
        let Some((n, obj)) = paid else {
            self.compter("non coupes", 1);
            // (a card suspended: its mana is made first, then it is done at once)
            return self.regle(self.net.settle(&self.apres(m, &mv[..mv.len() - 1], &t)));
        };
        self.compter("annonces", 1);
        self.parole(self.autre(q), &n, &obj, root, prof)
    }

    /// r may answer the top object, which is the other's.
    pub fn parole(&self, r: Sym, m: &Marking, obj: &Objet, root: &Marking, prof: i64) -> Marking {
        enum Reponse {
            Contre(Marking),
            Rapide(Marking, Objet),
        }
        let t = obj.coup();
        let q = t.side.expect("an object has its player");
        let laisse = self.resout(m, obj);
        let en_main = |c: &Sym| m.at(sym!("hand:{r}:{c}")) >= 1.0;
        if prof >= 6
            || !self.actif.get()
            || self.presse.get() && !self.contres[&r].keys().any(en_main)
        {
            return laisse;
        }
        let v0 = self.loin(root, &laisse, r);
        let mut choix: Vec<(f64, Sym, Reponse)> = vec![];
        let tour = self.e.where_(m).0;
        for c in self.contres[&r].keys() {
            if !en_main(c) || !self.vise(m, r, *c, t) {
                continue;
            }
            let (Some(n), taxe, _) = self.contrer(m, r, *c, tour) else {
                continue;
            };
            let fin = taxe.and_then(|taxe| self.taxe(&n, q, taxe));
            let v = if fin.is_none() {
                self.loin(root, &self.contre(&n, obj), r)
            } else {
                -9.0
            };
            // it may counter my counterspell
            let p = if v > v0 {
                self.risque(r, &n, &self.lance[&(r, *c)])
            } else {
                0.0
            };
            let v = if p != 0.0 {
                (1.0 - p) * v + p * self.loin(root, &self.resout(&n, obj), r)
            } else {
                v
            };
            choix.push((v, *c, Reponse::Contre(n)));
        }
        if !self.presse.get() {
            // (`presse`: the counterspells alone are read)
            for (mv, _) in self.coups_rapides(r, m).iter() {
                let Some((x, ob)) = self.paye(m, mv) else {
                    continue;
                };
                let y = match ob {
                    Objet::Effet(..) | Objet::Choix(_) => self.resout(&self.resout(&x, &ob), obj),
                    Objet::Attend(_) => self.resout(&x, obj),
                };
                choix.push((
                    self.loin(root, &y, r),
                    mv[mv.len() - 1].transition,
                    Reponse::Rapide(x, ob),
                ));
            }
        }
        if choix.iter().any(|z| matches!(z.2, Reponse::Contre(_))) {
            self.compter("contresort possible", 1);
        }
        let Some(b) = first_max(choix, |z| (z.0, z.1)).filter(|b| !(b.0 <= v0 + 0.01)) else {
            return laisse;
        };
        self.compter("reponses", 1);
        match b.2 {
            Reponse::Contre(n) => {
                self.joue_carte(Some(b.1));
                self.compter("contresorts", 1);
                let sur_un_contre =
                    t.is("cast") && t.card.is_some_and(|c| self.contres[&q].contains_key(&c));
                self.compter("contre un contresort", i64::from(sur_un_contre));
                // the counterspell is a spell on the stack in its turn: q may speak
                self.parole_contre(q, &n, &self.lance[&(r, b.1)], obj, root, prof + 1)
            }
            Reponse::Rapide(x, ob) => {
                self.joue_carte(self.net.transitions.need(b.1).card);
                let n = self.parole(q, &x, &ob, root, prof + 1);
                self.resout(&n, obj)
            }
        }
    }

    /// q may answer the counterspell `ct` with what keeps its spell `obj` from being countered (Veil of Summer): the best
    /// position for it once both have resolved.
    fn sauve(
        &self,
        q: Sym,
        m: &Marking,
        ct: &Transition,
        obj: &Objet,
        root: &Marking,
        prof: i64,
    ) -> Option<(f64, Marking)> {
        let possible = |u: &Uncounterable| u.side == q && u.place.is_some();
        if prof >= 6 || self.presse.get() || !self.net.uncounterable.iter().any(possible) {
            return None;
        }
        let mut choix = vec![];
        for (mv, _) in self.coups_rapides(q, m).iter() {
            if let Some(fin) = self.sauve_par(q, m, mv, ct, obj, root, prof) {
                choix.push((self.loin(root, &fin, q), mv[mv.len() - 1].transition, fin));
            }
        }
        let (v, id, fin) = first_max(choix, |x| (x.0, x.1))?;
        self.joue_carte(self.net.transitions.need(id).card);
        Some((v, fin))
    }

    /// The same for one move of q's: None when it does not keep `obj` from being countered.
    #[expect(clippy::too_many_arguments)]
    pub fn sauve_par(
        &self,
        q: Sym,
        m: &Marking,
        mv: &[Step],
        ct: &Transition,
        obj: &Objet,
        root: &Marking,
        prof: i64,
    ) -> Option<Marking> {
        let (x, ob) = self.protege(m, mv, ct, obj)?;
        let r = self.autre(q);
        let n = self.parole(r, &x, &ob, root, prof + 1); // (r may answer that too)
        Some(self.apres_contre(&n, ct, obj))
    }

    /// The move announced and paid, and what it has left to do, when it keeps `obj` from being countered by `ct`.
    pub fn protege(
        &self,
        m: &Marking,
        mv: &[Step],
        ct: &Transition,
        obj: &Objet,
    ) -> Option<(Marking, Objet)> {
        let (r, nom) = self.contresort(ct)?;
        let (x, ob) = self.paye(m, mv)?;
        let seul = self.resout(&x, &ob);
        (self.vise(m, r, nom, obj.coup()) && !self.vise(&seul, r, nom, obj.coup()))
            .then_some((x, ob))
    }

    /// The player and the card of a counterspell that is cast.
    fn contresort(&self, ct: &Transition) -> Option<(Sym, Sym)> {
        ct.side
            .zip(ct.card)
            .filter(|(r, nom)| ct.is("cast") && self.contres[r].contains_key(nom))
    }

    /// The position once the counterspell `ct` has resolved, then `obj` when it still can.
    pub fn apres_contre(&self, m: &Marking, ct: &Transition, obj: &Objet) -> Marking {
        if self.contresort(ct).is_none() {
            return self.contre(m, obj);
        }
        let (n, perdu) = self.contree(m, ct, obj);
        if perdu { n } else { self.resout(&n, obj) }
    }

    /// The counterspell `ct` resolves on `obj`, which is still on the stack: the position, and whether `obj` is countered. It is
    /// not when it can't be, or when its player pays what is asked.
    fn contree(&self, m: &Marking, ct: &Transition, obj: &Objet) -> (Marking, bool) {
        let Some((r, nom)) = self.contresort(ct) else {
            return (m.clone(), false);
        };
        if !self.vise(m, r, nom, obj.coup()) {
            return (m.clone(), false);
        }
        let paye = self
            .demande(m, r, nom, Some(ct))
            .and_then(|k| self.taxe(m, self.autre(r), k));
        paye.map_or_else(|| (self.contre(m, obj), true), |n| (n, false))
    }

    /// The object each counterspell of the stack is on, the first one to resolve first: the other player's nearest one below
    /// (the copies of a counterspell are all on the same). `read_stack` reads no stack where that is not what it aims at.
    pub fn cibles(&self, objets: &[&Objet]) -> Vec<Option<usize>> {
        (0..objets.len())
            .map(|i| {
                let (r, _) = self.contresort(objets[i].coup())?;
                let autre = Some(self.autre(r));
                (i + 1..objets.len()).find(|j| objets[*j].coup().side == autre)
            })
            .collect()
    }

    /// Is this object of the stack a counterspell the tree reads?
    pub fn est_contresort(&self, obj: &Objet) -> bool {
        self.contresort(obj.coup()).is_some()
    }

    /// The first of these objects resolves, nobody answering: the position, and the one it counters.
    pub fn premier(&self, m: &Marking, objets: &[&Objet]) -> (Marking, Option<usize>) {
        let m = self.resout(m, objets[0]);
        let Some(j) = self.cibles(objets)[0] else {
            return (m, None);
        };
        let (n, perdu) = self.contree(&m, objets[0].coup(), objets[j]);
        (n, perdu.then_some(j))
    }

    /// They all resolve, nobody answering.
    pub fn tous(&self, m: &Marking, objets: &[&Objet]) -> Marking {
        let cibles = self.cibles(objets);
        let mut parti = vec![false; objets.len()];
        let mut m = m.clone();
        for (i, obj) in objets.iter().enumerate() {
            if parti[i] {
                continue;
            }
            m = self.resout(&m, obj);
            if let Some(j) = cibles[i].filter(|j| !parti[*j]) {
                let (n, perdu) = self.contree(&m, obj.coup(), objets[j]);
                parti[j] = perdu;
                m = n;
            }
        }
        m
    }

    /// q may counter the counterspell `ct` that aims at its spell `obj`.
    pub fn parole_contre(
        &self,
        q: Sym,
        m: &Marking,
        ct: &Transition,
        obj: &Objet,
        root: &Marking,
        prof: i64,
    ) -> Marking {
        let r = ct.side.expect("a counterspell has its player");
        let (perdu, touche) = self.contree(m, ct, obj);
        if !touche {
            return self.resout(&perdu, obj);
        }
        let v0 = self.loin(root, &perdu, q);
        let tour = self.e.where_(m).0;
        // the counterspells of `qui` that stop `cible`, each with what it is worth to it
        let contre = |qui: Sym,
                      face: Sym,
                      m: &Marking,
                      cible: &Transition,
                      fin: &dyn Fn(&Marking) -> Marking| {
            let mut choix = vec![];
            for c in self.contres[&qui].keys() {
                if m.at(sym!("hand:{qui}:{c}")) < 1.0 || !self.vise(m, qui, *c, cible) {
                    continue;
                }
                let (Some(n), taxe, _) = self.contrer(m, qui, *c, tour) else {
                    continue;
                };
                if taxe.is_some_and(|taxe| self.taxe(&n, face, taxe).is_some()) {
                    continue;
                }
                choix.push((self.loin(root, &fin(&n), qui), *c, n));
            }
            first_max(choix, |z| (z.0, z.1))
        };
        let b = if prof < 6 {
            contre(q, r, m, ct, &|n| self.resout(n, obj))
        } else {
            None
        };
        if let Some((v, fin)) = self.sauve(q, m, ct, obj, root, prof)
            && v > v0 + 0.01
            && b.as_ref().is_none_or(|b| v > b.0)
        {
            self.compter("reponses", 1);
            self.compter("sauve d'un contresort", 1);
            return fin;
        }
        let Some(b) = b.filter(|b| !(b.0 <= v0 + 0.01)) else {
            return perdu;
        };
        self.compter("reponses", 1);
        self.compter("contre un contresort", 1);
        self.joue_carte(Some(b.1));
        // r may still counter that counterspell: then `ct` resolves and `obj` is lost
        let n = b.2;
        let a = if prof + 1 < 6 {
            contre(r, q, &n, &self.lance[&(q, b.1)], &|x| self.contre(x, obj))
        } else {
            None
        };
        let g = self.resout(&n, obj);
        if let Some(a) = a
            && a.0 > self.loin(root, &g, r) + 0.01
        {
            self.compter("reponses", 1);
            self.joue_carte(Some(a.1));
            return self.parole_contre(q, &a.2, &self.lance[&(r, a.1)], obj, root, prof + 2);
        }
        g
    }

    /// The position when these objects have resolved one by one, the first one first: before each, the other player may
    /// answer. Stops as soon as somebody lost: what is left on the stack changes nothing to it.
    pub fn pile<'a>(
        &self,
        m: Marking,
        objets: impl IntoIterator<Item = &'a Objet>,
        root: &Marking,
        ordre: &mut Ordre,
    ) -> Marking {
        let mut m = m;
        let objets: Vec<&Objet> = objets.into_iter().collect();
        let cibles = self.cibles(&objets);
        let mut parti = vec![false; objets.len()];
        for (i, obj) in objets.iter().enumerate() {
            if parti[i] {
                continue; // (countered)
            }
            self.e.check();
            if self.e.result(&m, self.moi).is_some() {
                break;
            }
            let q = obj.coup().side.expect("an object has its player");
            let n = match cibles[i] {
                None => self.parole(self.autre(q), &m, obj, root, 0),
                Some(j) => {
                    let n = self.resout(&m, obj);
                    if parti[j] {
                        n // (what it was on is gone)
                    } else if (i + 1..j).all(|k| parti[k]) {
                        // its player may save it, or let it go: it is done either way
                        parti[j] = true;
                        self.parole_contre(self.autre(q), &n, obj.coup(), objets[j], root, 1)
                    } else {
                        let (n, perdu) = self.contree(&n, obj.coup(), objets[j]);
                        parti[j] = perdu;
                        n
                    }
                }
            };
            m = self.pioche(n, ordre);
        }
        m
    }

    pub fn coups_rapides(&self, r: Sym, m: &Marking) -> Rc<Vec<Moved>> {
        let k = (r, marking_key(m));
        if let Some(known) = self.coups.borrow().rapides.get(&k) {
            return known.clone();
        }
        let choix: Vec<Move> = self.rapides[&r]
            .iter()
            .filter(|t| {
                t.is("activate") || t.card.is_some_and(|c| m.at(sym!("hand:{r}:{c}")) >= 1.0)
            })
            .cloned()
            .collect();
        let found = Rc::new(if choix.is_empty() {
            vec![]
        } else {
            self.e
                .replies(r)
                .moves(m, Some(&choix), false, None, true, true)
        });
        self.coups.borrow_mut().rapides.insert(k, found.clone());
        found
    }

    /// At a step, the stack empty: r may speak. It casts a fast move if its score rises.
    fn fenetre(&self, r: Sym, m: Marking, root: &Marking) -> Marking {
        let mut m = m;
        for _ in 0..3 {
            let v0 = self.loin(root, &m, r);
            let coups = self.coups_rapides(r, &m);
            let choix: Vec<(f64, Sym, &Vec<Step>)> = coups
                .iter()
                .map(|(mv, c)| {
                    let c = self.regle(c.clone());
                    (self.loin(root, &c, r), mv[mv.len() - 1].transition, mv)
                })
                .collect();
            let Some(b) = first_max(choix, |z| (z.0, z.1)).filter(|b| !(b.0 <= v0 + 0.01)) else {
                return m;
            };
            self.compter("coups au tour de l'autre", 1);
            m = self.annonce(r, &m, b.2, root, 0);
        }
        m
    }

    // -- a turn

    /// `m` once q's turn is over: what it did not play stays in hand, its land drop and its mana are lost.
    fn ferme(&self, m: &Marking, q: Sym) -> Marking {
        let (o, i) = self.e.where_(m);
        let fin = STEPS.iter().position(|s| *s == "end").expect("an end step") as i64;
        let mut n = m.clone();
        if o == Some(q) && i < fin {
            n.take(phase_place(&q, STEPS[i as usize]));
            n.set(phase_place(&q, "end"), 1.0);
        }
        n
    }

    /// What `m` is worth more than `rien` (the same position, where I played nothing), when, once the step is over, all
    /// that is left of it is my cards spent: the mana is lost, what follows is the same. None: something else is left.
    pub fn pour_rien(&self, root: &Marking, m: &Marking, rien: &Marking) -> Option<f64> {
        let (mut a, b) = (self.passe(m)?, self.passe(rien)?);
        // this turn's counts: if a card held reads them
        let tour: Vec<Sym> = ["storm:me", "leftThisTurn:me"]
            .map(Sym::new)
            .into_iter()
            .filter(|p| a.at(*p) != b.at(*p))
            .collect();
        if !tour.is_empty() {
            let mut n = a.clone();
            for p in &tour {
                n.set(*p, b.at(*p));
            }
            if self.sert(&n, &a, &tour) {
                return None;
            }
            a = n.compact();
        }
        perdues(&a, &b)?;
        Some(self.note(root, &a, self.moi) - self.note(root, &b, self.moi))
    }

    /// q's score if it plays nothing more this turn. `note` counts what it may still play: the two do not compare, and
    /// doing nothing would be worth as much there as playing its land.
    pub fn acquis(&self, root: &Marking, m: &Marking, q: Sym) -> f64 {
        let closed = self.ferme(m, q);
        let v = self.note(root, &closed, q);
        if !self.e.has_debts() {
            return v;
        }
        match self.e.doomed(&closed) {
            Some(loser) if loser == q => in_debt(v),
            None if v <= -1.0 => in_debt(v),
            loser => self.e.with_debt(v, &closed, q, loser),
        }
    }

    /// The shares count from `root`: the scores read already hold only for a root that counts them alike. The moves a
    /// position allows (`vus`) depend on no root: they stay from one decision to the next of a turn.
    pub fn compte(&self, root: &Marking) {
        let refuses: Vec<Vec<Sym>> = self
            .net
            .players
            .iter()
            .map(|q| {
                let mut ids: Vec<Sym> = self
                    .e
                    .seat(*q)
                    .all_my_moves
                    .banned
                    .borrow()
                    .iter()
                    .copied()
                    .collect();
                ids.sort();
                ids
            })
            .collect();
        let mut held = self.compte_de.borrow_mut();
        if held.as_ref().is_none_or(|(_, before)| *before != refuses) {
            self.vus.borrow_mut().clear();
            self.coups.borrow_mut().clear();
            self.gains.clear();
        }
        self.gains.commence(self.e.work());
        let k = (self.e.root_key(root), refuses);
        if held.as_ref() != Some(&k) {
            self.notes.borrow_mut().clear();
            self.ripostes.borrow_mut().clear();
            self.coups.borrow_mut().clear();
            *held = Some(k);
        }
    }

    /// `TreeAgent::turned`
    pub fn turned(&self) {
        crate::later::drops(self.vus.take());
        self.gains.clear();
    }

    fn possibles(&self, seat: &Seat, m: &Marking, k: &MarkingKey) -> Rc<RefCell<Possibles>> {
        if let Some(known) = self.vus.borrow().get(k) {
            return known.clone();
        }
        if self.vus.borrow().len() > 10000 {
            self.vus.borrow_mut().clear();
        }
        let mover = &seat.all_my_moves;
        *mover.tick.borrow_mut() = Some(self.e.tick());
        let found = Rc::new(RefCell::new(Possibles::new(
            &self.net,
            mover,
            m,
            self.demandes(seat, m),
            &self.watch,
        )));
        self.vus.borrow_mut().insert(k.clone(), found.clone());
        found
    }

    /// The taxes the other may ask for (a spell countered, unless one pays): mana to keep.
    pub fn demandes(&self, seat: &Seat, m: &Marking) -> Vec<i64> {
        let q = self.autre(seat.player);
        let mover = &self.e.seat(q).all_my_moves;
        let mut out: Set<i64> = Set::default();
        let garde = |k: Option<f64>, out: &mut Set<i64>| {
            if let Some(k) = k.filter(|k| 0.0 < *k && *k < INFINI) {
                out.insert(k.ceil() as i64);
            }
        };
        for c in self.contres[&q].keys() {
            let Some(lances) = self.lances.get(&(q, *c)) else {
                garde(self.demande(m, q, *c, None), &mut out);
                continue;
            };
            // with {X}: each amount it could announce
            let main = sym!("hand:{q}");
            let avec = m
                .with(sym!("hand:{q}:{c}"), 1.0)
                .with(main, pymax(1.0, m.at(main)));
            let mut i = 0;
            while let Some(t) = lances.get(i) {
                i += 1;
                if mover.with_mana(&avec, &t).is_none() {
                    break;
                }
                garde(self.demande(m, q, *c, Some(&t)), &mut out);
            }
        }
        out.sort_unstable();
        out.into_iter().collect()
    }

    /// `liste`, move by move: each turn gives (what the next transition adds, whether some card has no score yet). It
    /// stops with the time (`OutOfTime`) and loses nothing: called again, it gives what is read, then goes on. Without
    /// `tout`: the useful moves only (`Possibles`).
    pub fn au_fur(
        self: &Rc<Self>,
        seat: &Seat,
        m: &Marking,
        q: Sym,
        root: &Marking,
        tout: bool,
    ) -> AuFur {
        AuFur {
            arbre: self.clone(),
            m: m.clone(),
            q,
            root: root.clone(),
            tout,
            begun: false,
            liste: self.liste_de(seat, m),
        }
    }

    fn liste_de(&self, seat: &Seat, m: &Marking) -> Rc<Liste> {
        let k = marking_key(m);
        if let Some(known) = self.coups.borrow().listes.get(&k) {
            return known.clone();
        }
        let found = Rc::new(Liste {
            coups: RefCell::default(),
            lus: Cell::new(0),
            possibles: self.possibles(seat, m, &k),
        });
        self.coups.borrow_mut().listes.insert(k, found.clone());
        self.compter("positions", 1);
        found
    }

    fn lis(&self, x: &Liste, m: &Marking, q: Sym, root: &Marking) -> Vec<Rc<Coup>> {
        let lus = x.possibles.borrow_mut().lire(x.lus.get());
        let mut plus = vec![];
        for (mv, c) in lus.iter() {
            let c = Self::sien(q, m, self.garde(root, c), None);
            plus.push(Rc::new(Coup {
                acquise: self.acquis(root, &c, q),
                id: move_id(&self.net, mv),
                etapes: mv.clone(),
                note: self.note(root, &c, q),
                apres: c,
            }));
        }
        x.coups.borrow_mut().extend(plus.iter().cloned());
        x.lus.set(x.lus.get() + 1);
        self.compter("coups", plus.len() as i64);
        plus
    }

    /// q's moves at this position.
    fn liste(&self, seat: &Seat, m: &Marking, q: Sym, root: &Marking) -> Vec<Rc<Coup>> {
        let x = self.liste_de(seat, m);
        while x.lus.get() < x.possibles.borrow().utiles {
            self.lis(&x, m, q, root);
        }
        x.coups.borrow().clone()
    }

    /// No move brings anything alone: the first of the best pair (discard, then reanimate), or None.
    fn deux_temps(
        &self,
        seat: &Seat,
        m: &Marking,
        q: Sym,
        root: &Marking,
        coups: &[Rc<Coup>],
        v0: f64,
    ) -> Option<(f64, Rc<Coup>)> {
        let k = marking_key(m);
        if let Some(known) = self.coups.borrow().paires.get(&k) {
            return known.clone();
        }
        let mut rang = coups.to_vec();
        rang.sort_by(|a, b| {
            b.note
                .partial_cmp(&a.note)
                .expect("a score")
                .then(a.id.cmp(&b.id))
        });
        let mut paires = vec![];
        for x in rang.into_iter().take(self.paires.get()) {
            if x.apres.at(sym!("drawReq:{q}")) >= 1.0 {
                continue; // what follows depends on the cards drawn
            }
            let y = self
                .liste(seat, &x.apres, q, root)
                .iter()
                .map(|y| y.acquise)
                .reduce(pymax);
            if let Some(y) = y.filter(|y| *y > v0 + 0.01) {
                paires.push((y, x));
            }
        }
        self.compter("deux temps", i64::from(!paires.is_empty()));
        let best = first_max(paires, |p| p.0);
        self.coups.borrow_mut().paires.insert(k, best.clone());
        best
    }

    /// What a mana of each colour ("WUBRGC") is worth in q's deck: the part of what its cards cost that it may pay.
    fn couleurs(&self, q: Sym) -> [f64; 6] {
        if let Some(known) = self.valeurs.borrow().get(&q) {
            return *known;
        }
        let prix: Vec<Prix> = self.cartes[&q]
            .values()
            .map(|c| prix(c.get("manaCost")))
            .collect();
        let tout: i64 = prix.iter().map(|x| x.total).sum();
        let libre: i64 = prix.iter().map(|x| x.generic).sum();
        let r = ["W", "U", "B", "R", "G", "C"].map(|k| {
            let dus: i64 = prix
                .iter()
                .flat_map(|x| &x.pips)
                .filter(|(c, _)| *c == *k)
                .map(|(_, n)| n)
                .sum();
            if tout != 0 {
                (libre + dus) as f64 / tout as f64
            } else {
                1.0
            }
        });
        self.valeurs.borrow_mut().insert(q, r);
        r
    }

    /// The mana q may still spend, that of its pool and that of its untapped sources, each by what its colour may pay in
    /// its deck.
    pub(super) fn reserve(&self, m: &Marking, q: Sym) -> f64 {
        let c = self.couleurs(q);
        let pre = format!("mana:{q}:");
        let known = self.sources.borrow().get(&q).cloned();
        let sources = known.unwrap_or_else(|| {
            let mut d: Map<Sym, Vec<Source>> = Map::default();
            let (bf, mana) = (format!("bf:{q}:"), format!("mana:{q}"));
            for t in self.net.transitions.values() {
                if !t.is("mana") || t.side != Some(q) || t.urgent {
                    continue;
                }
                let Some((pret, _)) = t.inputs.iter().find(|(p, _)| p.starts_with(&bf)) else {
                    continue;
                };
                if t.inputs.iter().any(|(p, _)| p.starts_with(&mana)) {
                    continue;
                }
                let faits = t
                    .outputs
                    .iter()
                    .filter(|(p, _)| p.starts_with(&pre))
                    .map(|(p, w)| (*w, couleur(&c, &p[pre.len()..]).unwrap_or(c[5])))
                    .collect();
                d.entry(*pret).or_default().push((t.guards.clone(), faits));
            }
            let d = Rc::new(d);
            self.sources.borrow_mut().insert(q, d.clone());
            d
        });
        let mut v = 0.0;
        for (k, w) in ["W", "U", "B", "R", "G", "C"].iter().zip(c) {
            v += m.at(sym!("{pre}{k}")) * w;
        }
        for (pret, ways) in &*sources {
            let n = m.at(*pret);
            if n >= 1.0 {
                let best = ways
                    .iter()
                    .filter(|(guards, _)| guards.iter().all(|g| g.holds(m)))
                    .map(|(_, faits)| faits.iter().fold(0.0, |s, (w, x)| s + w.value(m) * x))
                    .reduce(pymax);
                v += n * best.unwrap_or(0.0);
            }
        }
        v
    }

    /// The mana each card of q gives back more than it costs, read at the root (0 when it costs some).
    fn rendement(&self, q: Sym) -> Rc<Map<Sym, f64>> {
        if let Some(known) = self.coups.borrow().rendements.get(&q) {
            return known.clone();
        }
        let c = self.couleurs(q);
        let pre = format!("mana:{q}:");
        let m = self.root.borrow().clone();
        let somme = |arcs: &[(Sym, Expr)]| {
            arcs.iter()
                .filter(|(p, _)| p.starts_with(&pre))
                .fold(0.0, |s, (p, w)| {
                    s + w.value(&*m) * couleur(&c, &p[pre.len()..]).unwrap_or(0.0)
                })
        };
        let mut r: Map<Sym, f64> = Map::default();
        for t in self.net.transitions.values() {
            if !t.is("cast") || t.side != Some(q) || t.id.contains('@') {
                continue;
            }
            let v = somme(&t.outputs);
            if v != 0.0 {
                let generic = t
                    .generic
                    .map_or(0.0, |(_, w)| pymax(0.0, w.value(&*m)) * c[5]);
                let held = r
                    .entry(t.card.unwrap_or_else(|| Sym::new("")))
                    .or_insert(0.0);
                *held = pymax(*held, v - somme(&t.inputs) - generic);
            }
        }
        let r = Rc::new(r);
        self.coups.borrow_mut().rendements.insert(q, r.clone());
        r
    }

    /// The mana the cards this move gives q will give back: those it names, and the average of its library per card drawn.
    fn apport(&self, m: &Marking, c: &Marking, q: Sym) -> f64 {
        let r = self.rendement(q);
        let mut v = 0.0;
        for (x, g) in &*r {
            for z in ["hand", "playable"] {
                let p = sym!("{z}:{q}:{x}");
                let d = c.at(p) - m.at(p);
                v += if d > 0.0 { g * d } else { 0.0 };
            }
        }
        let mut n = 0.0;
        for p in [sym!("drawReq:{q}")].into_iter().chain(
            self.exils
                .keys()
                .copied()
                .filter(|p| joueur(p) == q.as_str()),
        ) {
            n += pymax(0.0, c.at(p) - m.at(p));
        }
        let somme = |z: &str| {
            r.iter()
                .fold(0.0, |s, (x, g)| s + g * c.at(sym!("{z}:{q}:{x}")))
        };
        if n != 0.0 {
            v += n * somme("lib") / pymax(1.0, c.at(sym!("lib:{q}")));
        }
        if self.dons.iter().any(|(p, dons)| {
            c.at(*p) > m.at(*p) && dons.values().next().is_some_and(|t| t.side == Some(q))
        }) {
            let tas = r.keys().fold(0.0, |s, x| s + c.at(sym!("gy:{q}:{x}")));
            v += somme("gy") / pymax(1.0, tas);
        }
        v
    }

    /// The mana a move brings q: what it has left more of, and what the cards it gives will give back. One from which
    /// nothing comes, no mana, card or permanent, waits for the end: it counts as if it took all that is left.
    fn elan(&self, m: &Marking, c: &Marking, q: Sym, v0: Option<f64>) -> f64 {
        let v0 = v0.unwrap_or_else(|| self.reserve(m, q));
        let v = self.reserve(c, q) - v0 + self.apport(m, c, q);
        let debuts = [
            format!("hand:{q}:"),
            format!("playable:{q}:"),
            format!("lookReq:{q}"),
        ];
        let recoit = v > 0.0
            || [sym!("perms:{q}"), sym!("playable:{q}"), sym!("drawReq:{q}")]
                .iter()
                .chain(self.exils.keys())
                .chain(self.dons.keys())
                .any(|p| c.at(*p) > m.at(*p))
            || c.iter()
                .any(|(p, v)| v > m.at(p) && debuts.iter().any(|d| p.starts_with(d)));
        if recoit { v } else { v - v0 } // nothing comes from this move: what makes the turn last goes first
    }

    /// This game's preference for a move, drawn the first time it comes up.
    fn envie(&self, x: Sym) -> f64 {
        let gout = self.gout.borrow().clone();
        let mut gout = gout.borrow_mut();
        *gout
            .entry(x)
            .or_insert_with(|| self.sort.borrow_mut().gauss(0.0, self.ecart))
    }

    /// q's moves at this position, not scored.
    pub fn elans(&self, seat: &Seat, m: &Marking, q: Sym) -> Rc<Vec<Rc<Elan>>> {
        let k = marking_key(m);
        if let Some(known) = self.coups.borrow().elans.get(&k) {
            return known.clone();
        }
        let possibles = self.possibles(seat, m, &k);
        let v0 = self.reserve(m, q);
        let signe = if q == self.moi { 1.0 } else { -1.0 };
        possibles.borrow_mut().ouvre();
        let mut out = vec![];
        let mut i = 0;
        while i < possibles.borrow().utiles {
            let lus = possibles.borrow_mut().lire(i);
            for (mv, c) in lus.iter() {
                let c = Self::sien(q, m, c.clone(), None);
                out.push(Rc::new(Elan {
                    id: move_id(&self.net, mv),
                    etapes: mv.clone(),
                    mana: self.elan(m, &c, q, Some(v0)),
                    gagne: self.e.result(&c, self.moi).unwrap_or(0.0) * signe > 0.0,
                    apres: c,
                }));
            }
            i += 1;
        }
        self.compter("elans", out.len() as i64);
        let out = Rc::new(out);
        self.coups.borrow_mut().elans.insert(k, out.clone());
        out
    }

    /// The moves `coups` that leave what pays for the spell this game aims at, among those it can pay for (`envie`): the
    /// cheapest first would never keep the mana of the largest. One way to play in two aims at none.
    fn reserve_pour(&self, coups: Vec<Rc<Elan>>, reste: f64) -> Vec<Rc<Elan>> {
        if !self.bras_joue.borrow().as_ref().is_some_and(|b| b.vise) {
            return coups;
        }
        let mut sorts: Map<Sym, f64> = Map::default();
        for x in &coups {
            let t = self.net.transitions.need(x.id);
            if t.is("cast") && x.mana < 0.0 {
                let held = sorts
                    .entry(t.card.unwrap_or_else(|| Sym::new("")))
                    .or_insert(-1e9);
                *held = pymax(*held, x.mana);
            }
        }
        let mut noms: Vec<Sym> = sorts.keys().copied().collect();
        noms.sort();
        let Some(but) = first_max(noms, |c| self.envie(sym!("vise {c}"))) else {
            return coups;
        };
        coups
            .into_iter()
            .filter(|x| {
                let t = self.net.transitions.need(x.id);
                x.gagne
                    || t.card == Some(but) && t.is("cast")
                    || reste + pymin(0.0, x.mana) + sorts[&but] >= -1e-6
            })
            .collect()
    }

    /// The next move of a turn played to its end: the one that wins, else the one that leaves the most mana for what
    /// follows, but for a chance (`gout`, one per move and game), without spending that of the spell the game aims at.
    /// None comes back to a position seen this turn.
    fn fougue(&self, seat: &Seat, m: &Marking, q: Sym) -> Option<Rc<Elan>> {
        self.passees.borrow_mut().insert(marking_key(m)); // (nor one that leaves this one as it is)
        let coups: Vec<Rc<Elan>> = self
            .elans(seat, m, q)
            .iter()
            .filter(|x| !self.passees.borrow().contains(&marking_key(&x.apres)))
            .cloned()
            .collect();
        if coups.is_empty() {
            return None;
        }
        let coups = self.reserve_pour(coups, self.reserve(m, q));
        let b = first_max(coups, |x| (x.gagne, x.mana + self.envie(x.id), x.id))
            .expect("turn_tree.py:1012: no move leaves the mana aimed at");
        self.passees.borrow_mut().insert(marking_key(&b.apres));
        if self.arret.borrow().is_none() && !b.gagne && b.mana <= -self.reserve(m, q) {
            *self.arret.borrow_mut() = Some(m.clone()); // nothing comes any more: there, it may still keep everything
        }
        Some(b)
    }

    /// The part of the life left to the other that my strongest spell would take here, 1 at most: whether this turn came
    /// close to winning.
    pub fn pres(&self, m: &Marking) -> f64 {
        let fins = self.fins.get_or_init(|| {
            self.net
                .transitions
                .values()
                .filter(|t| {
                    t.side == Some(self.moi) && matches!(t.kind.as_str(), "cast" | "activate")
                })
                .map(|t| {
                    t.outputs
                        .iter()
                        .filter(|(p, _)| *p == "lifeLost:opponent")
                        .map(|(_, w)| *w)
                        .collect::<Vec<_>>()
                })
                .filter(|w| !w.is_empty())
                .collect()
        });
        let depart: Sym = "startLife:opponent".into();
        let depart = if m.has(depart) { m.at(depart) } else { 20.0 };
        let vie = depart + m.of("lifeGained:opponent") - m.of("lifeLost:opponent");
        let best = fins
            .iter()
            .map(|w| w.iter().fold(0.0, |s, w| s + w.value(m)))
            .reduce(pymax)
            .unwrap_or(0.0);
        pymin(1.0, best / pymax(1.0, vie))
    }

    fn apprend(&self, gagne: bool) {
        let b = self.bras_joue.borrow().clone().expect("a way to play");
        b.gagnees.set(b.gagnees.get() + i64::from(gagne));
        b.parties.set(b.parties.get() + 1);
        if b.parties.get() == 1 {
            self.bras.borrow_mut()[usize::from(b.apres)].push(b.clone());
        }
    }

    /// The way to play (`Bras`) of the next game: one tried already, the more often as its chances to win are good, or a
    /// new one. Each draws its chances from what it won, and the highest is played. As long as none won, always a new
    /// one: playing again the one that lost teaches nothing more.
    fn tente(&self, apres: bool) {
        let bras = self.bras.borrow()[usize::from(apres)].clone();
        let neuve = Rc::new(Bras {
            apres,
            vise: bras.len() % 2 == 1,
            ..Bras::default()
        });
        let gagnees: i64 = bras.iter().map(|b| b.gagnees.get()).sum();
        let mut choisie = neuve;
        if gagnees != 0 {
            let n: i64 = bras.iter().map(|b| b.parties.get()).sum();
            let p = (1 + gagnees) as f64 / (2 + n) as f64;
            let mut sort = self.sort.borrow_mut();
            let tirages: Vec<(f64, usize)> = bras
                .iter()
                .enumerate()
                .map(|(i, b)| {
                    (
                        sort.beta(
                            2.0 * p + b.gagnees.get() as f64,
                            2.0 * (1.0 - p) + b.parties.get() as f64 - b.gagnees.get() as f64,
                        ),
                        i,
                    )
                })
                .collect();
            let x = first_max(tirages, |x| *x).expect("a way tried");
            if x.0 > sort.beta(2.0 * p, 2.0 * (1.0 - p)) {
                choisie = bras[x.1].clone();
            }
        }
        *self.gout.borrow_mut() = choisie.gout.clone();
        *self.bras_joue.borrow_mut() = Some(choisie);
    }

    /// Whether q has something to play that will be lost if it does not use it: mana in its pool, a card in exile to play.
    fn perissable(&self, m: &Marking, q: Sym) -> bool {
        let debut = format!("playable:{q}:");
        m.at(sym!("mana:{q}")) >= 1.0 || m.iter().any(|(p, v)| v >= 1.0 && p.starts_with(&debut))
    }

    /// What a move that draws (or exiles something to play) is worth on average: the best that follows for each card of
    /// the library, by the chance that it is the best of those that come. None: it draws nothing.
    fn espere(&self, seat: &Seat, m: &Marking, q: Sym, root: &Marking, x: &Coup) -> Option<f64> {
        let c = &x.apres;
        let pige = sym!("drawReq:{q}");
        let r = if c.at(pige) >= 1.0 {
            pige
        } else {
            self.exils
                .keys()
                .copied()
                .find(|r| joueur(r) == q.as_str() && c.at(*r) >= 1.0)?
        };
        let k = marking_key(c);
        if let Some(known) = self.coups.borrow().esperes.get(&k) {
            return Some(*known);
        }
        let prefixe = format!("lib:{q}:");
        let noms: Vec<(Sym, i64)> = c
            .iter()
            .filter(|(p, n)| *n >= 1.0 && p.starts_with(&prefixe))
            .map(|(p, n)| (Sym::new(&p[prefixe.len()..]), n as i64))
            .collect();
        let total: i64 = noms.iter().map(|(_, n)| n).sum();
        let n = pymin(c.at(r), total as f64) as i64;
        if n == 0 {
            return None;
        }
        let (remis, vus) = (format!("putBackReq:{q}"), format!("lookReq:{q}"));
        let mut rend = 0.0;
        for (_, v) in c.iter().filter(|(p, _)| p.starts_with(&remis)) {
            rend += v;
        }
        let mut base: Marking = c
            .iter()
            .filter(|(p, _)| *p != r && !p.starts_with(&vus) && !p.starts_with(&remis))
            .collect();
        base.add(sym!("lib:{q}"), -(n as f64));
        let de_main = r == pige;
        let zone = if de_main {
            sym!("hand:{q}")
        } else {
            sym!("exile:{q}")
        };
        base.set(zone, pymax(0.0, base.at(zone) + n as f64 - rend));
        let mover = &seat.all_my_moves;
        let mut valeurs: Vec<(f64, Sym, i64)> = vec![];
        for (nom, combien) in noms {
            self.e.check();
            let mut y = base.clone();
            y.add(sym!("{prefixe}{nom}"), -1.0);
            let ici = if de_main {
                sym!("hand:{q}:{nom}")
            } else {
                sym!("playable:{q}:{nom}")
            };
            y.add(ici, 1.0);
            if !de_main && r.ends_with(":next") {
                y.add(sym!("playableNext:{q}:{nom}"), 1.0);
            }
            let y = y.compact();
            let suites: Vec<Move> = mover
                .choices
                .iter()
                .filter(|t| {
                    PLAYS.contains(&t.kind.as_str())
                        && !self.net.aimless.contains(&t.id)
                        && t.takes(ici)
                })
                .cloned()
                .collect();
            let mut best = self.acquis(root, &y, q);
            if !suites.is_empty() {
                for (_, z) in mover.moves(&y, Some(&suites), false, None, true, false) {
                    best = pymax(best, self.acquis(root, &Self::sien(q, &y, z, None), q));
                }
            }
            valeurs.push((best, nom, combien));
        }
        valeurs.sort_by(|a, b| b.0.partial_cmp(&a.0).expect("a score").then(a.1.cmp(&b.1)));
        let (mut v, mut mieux) = (0.0, 0);
        for (note, _, combien) in valeurs {
            v += note * (comb(total - mieux, n) - comb(total - mieux - combien, n)) as f64
                / comb(total, n) as f64;
            mieux += combien;
        }
        self.coups.borrow_mut().esperes.insert(k, v);
        self.compter("pioches esperees", 1);
        Some(v)
    }

    /// Nothing in hand uses what is about to be lost: the move that draws something to use it, if its average is worth
    /// more than staying there. None otherwise.
    fn pari(
        &self,
        seat: &Seat,
        m: &Marking,
        q: Sym,
        root: &Marking,
        coups: &[Rc<Coup>],
        v0: f64,
    ) -> Option<(f64, Rc<Coup>)> {
        if !self.perissable(m, q) {
            return None;
        }
        let paris: Vec<(f64, Rc<Coup>)> = coups
            .iter()
            .filter_map(|x| {
                self.espere(seat, m, q, root, x)
                    .filter(|v| *v > v0 + 0.001)
                    .map(|v| (v, x.clone()))
            })
            .collect();
        first_max(paris, |p| (p.0, p.1.id))
    }

    /// Whether going on with a line that wins is worth more to q than staying here, seen without the other hand: the chance that
    /// this move is countered counts for what it then leaves.
    fn vaut_le_risque(&self, q: Sym, m: &Marking, root: &Marking, x: &Elan, v0: f64) -> bool {
        let t = self.net.transitions.need(x.id);
        if !self.actif.get() || !t.is("cast") {
            return true;
        }
        let Some((n, obj)) = self.paye(m, &x.etapes) else {
            return true;
        };
        let p = self.risque(q, &n, &t);
        p == 0.0 || (1.0 - p) + p * self.acquis(root, &self.contre(&n, &obj), q) > v0
    }

    /// The position after q makes this move, the answers of the other included.
    fn joue(
        &self,
        q: Sym,
        m: &Marking,
        id: Sym,
        etapes: &[Step],
        apres: &Marking,
        root: &Marking,
        ordre: &mut Ordre,
    ) -> Marking {
        let after = if self.net.transitions.need(id).is("land") {
            apres.clone()
        } else {
            let paid = sym!("paid:{q}");
            Self::sien(
                q,
                m,
                self.annonce(q, m, etapes, root, 0),
                Some(apres.at(paid) - m.at(paid)),
            )
        };
        self.pioche(after, ordre)
    }

    /// The end of `q`'s turn from `m`, its position read afresh.
    pub fn one_turn(&self, q: Sym, m: &Rc<Marking>, ordre: &mut Ordre) -> Marking {
        self.compte(m);
        *self.root.borrow_mut() = m.clone();
        *self.base.borrow_mut() = Some(Rc::new(self.anonymes(m)));
        self.tour(q, m, m, ordre)
    }

    fn tour(&self, q: Sym, m: &Marking, root: &Marking, ordre: &mut Ordre) -> Marking {
        let (e, net) = (&self.e, &self.net);
        let mut joue = !(self.tient.get() && q == self.moi);
        let seat = e.seat(q);
        let r = self.autre(q);
        let mien = q == self.moi;
        let mut m = m.clone();
        for _ in 0..400 {
            // (a guard: a turn ends by itself)
            e.check();
            if e.result(&m, self.moi).is_some() {
                return m;
            }
            let (o, i) = e.where_(&m);
            if o != Some(q) {
                return m;
            }
            m = self.pioche(m, ordre);
            if e.result(&m, self.moi).is_some() {
                return m;
            }
            let step = STEPS[i as usize];
            let principale = matches!(step, "main1" | "main2");
            if self.fonce.get() && mien && principale {
                match self.fougue(&seat, &m, q) {
                    None if self.presse.get() && step == "main2" => return m,
                    None => {}
                    Some(x) => {
                        // where each move was made
                        let faits = self.suite_jouee.borrow().len();
                        self.chemin
                            .borrow_mut()
                            .push((marking_key(&m), x.id, faits));
                        self.suite_jouee
                            .borrow_mut()
                            .extend(x.etapes.iter().cloned());
                        self.hasard.set(
                            self.hasard.get()
                                || x.apres
                                    .iter()
                                    .any(|(p, v)| v >= 1.0 && plain(&p, &REQUESTS)),
                        );
                        m = self.joue(q, &m, x.id, &x.etapes, &x.apres, root, ordre);
                        continue;
                    }
                }
            }
            if principale && joue {
                let seuil = |t: &Transition| if t.is("land") { 0.0 } else { 0.001 };
                let v0 = self.acquis(root, &m, q);
                if mien
                    && self.ce_tour.get()
                    && let Some(x) = self.va_gagner(&seat, &m)
                    && self.vaut_le_risque(q, &m, root, &x, v0)
                {
                    m = self.joue(q, &m, x.id, &x.etapes, &x.apres, root, ordre);
                    continue;
                }
                let coups = self.liste(&seat, &m, q, root);
                let mut rang: Vec<&Rc<Coup>> = coups
                    .iter()
                    .filter(|x| x.acquise > v0 + seuil(&net.transitions.need(x.id)))
                    .collect();
                rang.sort_by(|a, b| {
                    b.acquise
                        .partial_cmp(&a.acquise)
                        .expect("a score")
                        .then(a.id.cmp(&b.id))
                });
                let mut b: Option<(f64, Rc<Coup>)> = None;
                for x in rang {
                    // the risk to be countered, seen without the other hand
                    if b.as_ref().is_some_and(|b| x.acquise <= b.0) {
                        break; // (a counterspell adds nothing: the next ones are worth less)
                    }
                    let t = net.transitions.need(x.id);
                    let mut v = x.acquise;
                    if self.actif.get()
                        && t.is("cast")
                        && let Some((n, obj)) = self.paye(&m, &x.etapes)
                    {
                        let p = self.risque(q, &n, &t);
                        if p != 0.0 {
                            v = (1.0 - p) * v + p * self.acquis(root, &self.contre(&n, &obj), q);
                        }
                    }
                    if v > v0 + seuil(&t) && b.as_ref().is_none_or(|b| v > b.0) {
                        b = Some((v, x.clone()));
                    }
                }
                if b.is_none() && self.paires.get() != 0 {
                    b = self.deux_temps(&seat, &m, q, root, &coups, v0);
                }
                if b.is_none() {
                    b = self.pari(&seat, &m, q, root, &coups, v0);
                }
                if let Some((_, x)) = b {
                    m = self.joue(q, &m, x.id, &x.etapes, &x.apres, root, ordre);
                    continue;
                }
                if step == "main2" {
                    joue = false;
                }
            }
            if i == ATTACKS && seat.attack_goes_on(&m) {
                let x = self.declaree(&seat, q, m.clone(), ordre);
                if e.where_(&x) != (o, i) {
                    m = self.combat(q, x, root);
                    continue;
                }
            }
            if i == ATTACKS {
                let mut choix = vec![];
                if let Some(p) = net.transitions.get(sym!("pass:{q}:declareAttackers"))
                    && let Some(n) = net.try_fire(&m, &p)
                {
                    choix.push(net.settle(&n));
                }
                let tous = seat.all_out_attack(&m);
                let brute = tous.as_ref().map(|a| a.1.clone());
                choix.extend(
                    brute
                        .iter()
                        .map(|x| self.declaree(&seat, q, x.clone(), &mut ordre.clone())),
                );
                if let Some(last) = choix.last().cloned() {
                    // (to win this turn, all that attacks adds: no other split would do more)
                    let x = if choix.len() == 1 || self.fonce.get() && mien {
                        last
                    } else {
                        first_max(choix, |x| self.note(root, &self.blocs(q, x, root), q))
                            .expect("an attack")
                    };
                    if let Some(brute) = brute.filter(|b| e.where_(b) == (Some(q), ATTACKS))
                        && marking_key(&x)
                            == marking_key(&self.declaree(
                                &seat,
                                q,
                                brute.clone(),
                                &mut ordre.clone(),
                            ))
                    {
                        // (what its triggers draw leaves the library for good)
                        self.declaree(&seat, q, brute, ordre);
                    }
                    m = self.combat(q, x, root);
                    if let Some((steps, _)) = tous.filter(|_| self.fonce.get()) {
                        self.suite_jouee.borrow_mut().extend(steps);
                    }
                    continue;
                }
            } else if self.actif.get() && matches!(step, "upkeep" | "draw" | "end") {
                m = self.pioche(self.fenetre(r, m, root), ordre);
            }
            let Some(t) = self.passage(&m) else {
                self.compter(&format!("bloque {q} {step}"), 1);
                return m;
            };
            if self.fonce.get() && mien {
                self.suite_jouee.borrow_mut().push(Step::new(t.id));
            }
            m = self.e.hand_kept(&m, &t, self.fire_settled(&m, &t));
        }
        m
    }

    /// The attack of `q` in `x` once its triggers have resolved (`pioche`: each player chooses for its own) and the step
    /// has ended.
    fn declaree(&self, seat: &Seat, q: Sym, x: Marking, ordre: &mut Ordre) -> Marking {
        let mut m = self.net.settle(&x);
        for _ in 0..64 {
            if self.e.where_(&m) != (Some(q), ATTACKS) || self.e.result(&m, self.moi).is_some() {
                break;
            }
            m = self.pioche(m, ordre);
            let Some(n) = self.passe(&m).or_else(|| seat.without_idle_triggers(&m)) else {
                break;
            };
            m = n;
        }
        m
    }

    /// The attack is declared: the other may speak, then q, before the blocks.
    fn combat(&self, q: Sym, m: Marking, root: &Marking) -> Marking {
        let mut m = m;
        if self.actif.get() && self.e.where_(&m).0 == Some(q) {
            m = self.fenetre(self.autre(q), m, root);
            m = self.fenetre(q, m, root);
        }
        self.blocs(q, &m, root)
    }

    /// The transitions with a condition, a cost or a number that reads one of these places.
    fn liseuses(&self, places: &[Sym]) -> Vec<Move> {
        let mut out: Map<Sym, Move> = Map::default();
        for p in places {
            let known = self.lues.borrow().get(p).cloned();
            let lues = known.unwrap_or_else(|| {
                let lues: Rc<Vec<Move>> = Rc::new(
                    self.net
                        .transitions
                        .values()
                        .filter(|t| {
                            let arcs = || t.inputs.iter().chain(&t.reads);
                            arcs().any(|(a, _)| a == p)
                                || t.guards.iter().any(|g| g.place == *p)
                                || arcs()
                                    .chain(&t.outputs)
                                    .map(|(_, w)| *w)
                                    .chain(t.generic.map(|(_, w)| w))
                                    .chain(t.guards.iter().map(|g| g.rhs))
                                    .any(|w| w.places().contains(p))
                        })
                        .cloned()
                        .collect(),
                );
                self.lues.borrow_mut().insert(*p, lues.clone());
                lues
            });
            out.extend(lues.iter().map(|t| (t.id, t.clone())));
        }
        out.into_values().collect()
    }

    /// Whether what `n` has more than `m` in the places `plus` (the graveyard, the spells cast this turn) changes what a
    /// card held may do: a threshold, a cost, a target, a number.
    fn sert(&self, m: &Marking, n: &Marking, plus: &[Sym]) -> bool {
        for t in self.liseuses(plus) {
            if let Some(c) = t.card.filter(|c| !c.is_empty()) {
                let q = t.side.map_or("None", Sym::as_str);
                if !["hand", "playable", "gy", "bf", "tapped", "new"]
                    .iter()
                    .any(|z| m.at(sym!("{z}:{q}:{c}")) >= 1.0)
                    && n.at(sym!("gy:{q}:{c}")) == 0.0
                {
                    continue;
                }
            }
            if t.is("pass") {
                continue;
            }
            let [a, b] = [m, n].map(|x| {
                t.guards.iter().all(|g| g.holds(x))
                    && t.inputs
                        .iter()
                        .chain(&t.reads)
                        .filter(|(p, _)| p.starts_with("gy:"))
                        .all(|(p, w)| x.at(*p) >= w.value(x))
            });
            if a != b {
                return true;
            }
            let mut weights = t
                .inputs
                .iter()
                .chain(&t.reads)
                .chain(&t.outputs)
                .map(|(_, w)| *w)
                .chain(t.generic.map(|(_, w)| w));
            if a && weights.any(|w| w.value(m) != w.value(n)) {
                return true;
            }
        }
        false
    }

    /// The game where my move is played again from the root, with the answers there may be, then the next turns.
    pub fn suite(
        self: &Rc<Self>,
        line: &Line,
        root: &Rc<Marking>,
        tirage: &Rc<Tirage>,
        tours: usize,
        tient: bool,
    ) -> Partie {
        let etapes: Rc<RefCell<Vec<Marking>>> = Rc::default();
        // (the closure holds what the game changes, not the game)
        let ouvre: Ouvre = {
            let (arbre, root, tirage, etapes) = (
                Rc::downgrade(self),
                root.clone(),
                tirage.clone(),
                etapes.clone(),
            );
            let steps = line.steps.clone();
            Rc::new(move || {
                arbre
                    .upgrade()
                    .expect("the game's tree")
                    .rejoue(&steps, &root, &tirage, &etapes)
            })
        };
        Partie::faite(
            self,
            root.clone(),
            ouvre,
            tours,
            tient,
            Suite::Simple,
            etapes,
        )
    }

    /// My move from the root, the answers included. `etapes`: the position after each transition played.
    fn rejoue(
        &self,
        steps: &[Step],
        root: &Marking,
        tirage: &Tirage,
        etapes: &RefCell<Vec<Marking>>,
    ) -> (Marking, Ordre) {
        let net = &self.net;
        let (m, mut ordre) = self.melange(root, tirage);
        etapes.borrow_mut().clear();
        let mut m = self.pioche(m, &mut ordre);
        let mut mv: Vec<Step> = vec![];
        let mut vises = 0; // the targets chosen with the move just played
        'coup: for (i, x) in steps.iter().enumerate() {
            let t = net.transitions.need(x.transition);
            if vises > 0 {
                vises -= 1;
                continue;
            }
            if t.is("draw") || t.is("trigger") {
                mv.clear();
                continue; // done already, with the card drawn
            }
            if t.is("mana") {
                mv.push(x.clone());
                continue;
            }
            if t.is("cast") || t.is("activate") {
                let mut y = m.clone();
                for z in &mv {
                    match net.try_fire(&y, &net.transitions.need(z.transition)) {
                        Some(n) => y = n,
                        None => break 'coup,
                    }
                }
                if !net.enabled(&y, &t) {
                    break;
                }
                mv.push(x.clone());
                if t.is("activate") {
                    let suite = &steps[i + 1..];
                    vises = suite
                        .iter()
                        .take_while(|y| net.transitions.need(y.transition).is("attach"))
                        .count();
                    mv.extend(suite[..vises].iter().cloned());
                }
                let after = self.annonce(self.moi, &m, &mv, root, 0);
                let _tenu = Tenu::new(&self.offre_tenue, self.prend_une_offre(&steps[i + 1..]));
                m = self.pioche(Self::sien(self.moi, &m, after, None), &mut ordre);
                mv.clear();
                etapes.borrow_mut().push(m.clone());
                continue;
            }
            let fois = x.times.max(1) as usize;
            for z in mv.iter().chain(std::iter::repeat_n(x, fois)) {
                match net.try_fire(&m, &net.transitions.need(z.transition)) {
                    Some(n) => m = Self::sien(self.moi, &m, n, None),
                    None => break 'coup,
                }
            }
            mv.clear();
            if !t.is("attack") {
                m = self.pioche(net.settle(&m), &mut ordre);
            }
            etapes.borrow_mut().push(m.clone());
        }
        (m, ordre)
    }

    /// Whether the next move of these steps casts a card given to me.
    fn prend_une_offre(&self, steps: &[Step]) -> bool {
        let next = steps
            .iter()
            .map(|x| self.net.transitions.need(x.transition))
            .find(|t| {
                t.told("declined").truthy() || !["mana", "draw", "trigger"].iter().any(|k| t.is(k))
            });
        let next = next.filter(|t| !t.told("declined").truthy());
        next.is_some_and(|t| t.inputs.iter().any(|(p, _)| self.offertes.contains_key(p)))
    }

    /// The ways to answer the card given to me that waits here, if one does: cast it, or leave it.
    pub(super) fn offres(&self, m: &Marking) -> Option<&[Move]> {
        let (r, _) = m.iter().find(|(p, v)| {
            *v >= 1.0
                && plain(p, &GIVEN)
                && p.matches(':').count() >= 2
                && joueur(p) == self.moi.as_str()
        })?;
        Some(self.offerts(r))
    }

    /// The position with the hidden cards of this deal.
    pub fn melange(&self, m: &Marking, tirage: &Tirage) -> (Marking, Ordre) {
        let mut m = m.clone();
        for (p, n) in tirage.0.iter() {
            m.add(p, n);
        }
        *self.base.borrow_mut() = Some(Rc::new(self.anonymes(&m)));
        (m, tirage.1.clone())
    }

    /// The position the turns are played from: what waits is resolved, a combat declared goes to its end.
    fn entre(&self, m: &Marking, root: &Marking, ordre: &Ordre) -> (Marking, Ordre) {
        let mut ordre = ordre.clone();
        let mut m = self.pioche(self.net.settle(m), &mut ordre);
        let (o, i) = self.e.where_(&m);
        if self.notes.borrow().len() > 20000 {
            self.notes.borrow_mut().clear();
            self.ripostes.borrow_mut().clear();
        }
        if self.coups.borrow().len() > 10000 {
            self.coups.borrow_mut().clear();
        }
        if i > ATTACKS && i <= ATTACKS + 1 {
            m = self.combat(o.expect("a player's combat"), m, root);
        }
        (m, ordre)
    }

    /// Plays the end of this turn, then the next ones: `tours` in all.
    pub fn tours(
        self: &Rc<Self>,
        m: &Marking,
        root: &Rc<Marking>,
        ordre: &Ordre,
        tours: usize,
    ) -> (f64, usize) {
        let (m, ordre) = (m.clone(), ordre.clone());
        let partie = Partie::new(
            self,
            root.clone(),
            Rc::new(move || (m.clone(), ordre.clone())),
            tours,
            false,
        );
        while partie.avance() {}
        (
            *partie.valeurs().last().expect("a turn played"),
            partie.faits(),
        )
    }
}

/// `C.get(letter)`.
fn couleur(values: &[f64; 6], letter: &str) -> Option<f64> {
    if letter.len() != 1 {
        return None;
    }
    "WUBRGC".find(letter).map(|i| values[i])
}

/// The moves of a position, given as they are read (`TurnTree::au_fur`).
pub struct AuFur {
    arbre: Rc<TurnTree>,
    m: Marking,
    q: Sym,
    root: Marking,
    tout: bool,
    begun: bool,
    liste: Rc<Liste>,
}
impl Iterator for AuFur {
    type Item = (Vec<Rc<Coup>>, bool);
    fn next(&mut self) -> Option<Self::Item> {
        let x = &self.liste;
        let premiers = x.possibles.borrow().premiers;
        if !self.begun {
            self.begun = true;
            let coups = x.coups.borrow().clone();
            if !coups.is_empty() {
                return Some((coups, x.lus.get() < premiers));
            }
        }
        let until = {
            let possibles = x.possibles.borrow();
            if self.tout {
                possibles.len()
            } else {
                possibles.utiles
            }
        };
        if x.lus.get() >= until {
            return None;
        }
        let plus = self.arbre.lis(x, &self.m, self.q, &self.root);
        Some((plus, x.lus.get() < premiers))
    }
}

// Not ported: `_Base.tour`, `_Base.suite`, `_Base.depart` and `TurnTree.depart` (the first two are overridden, nothing
// calls the last two), the `journal`, `trace` and `coince` of a study run (v5 sets none of them).
