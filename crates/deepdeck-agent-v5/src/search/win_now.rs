//! The lines of my main phase that win this turn, whatever their length: the positions my moves lead to are read one by one, the
//! ones that look the closest to a win and the oldest ones in turn, until one wins or none is left. What the library would have
//! to give by luck never counts: a card drawn unknown stays unknown.
//!
//! The answers of the other player are not read here. A line found is a line to play: its playouts say how often it goes through.

use crate::search::mover::move_id;
use crate::search::seat::Seat;
use crate::search::step::Step;
use crate::search::turn_tree::{Elan, Ordre, REQUESTS, Tenu, TurnTree};
use deepdeck_net::build::turn::set_phase;
use deepdeck_net::relax::{Reach, Relaxation};
use deepdeck_net::zones::{STEPS, phase_place};
use deepdeck_net::{Marking, MarkingKey, Sym, Transition, marking_key, sym};
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::{Cell, OnceCell, RefCell};
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::rc::Rc;

/// The positions read each time a playout comes through one that is not settled. The next visit goes on from there.
pub const PAR_VISITE: usize = 8;
/// The part of the work since `Gains::commence` that the playouts may spend on it.
const PART: f64 = 0.25;
/// What one mana left is worth beside the part of their life my strongest spell takes.
const PAR_MANA: f64 = 0.02;
/// More cards than a turn can draw.
const PIGEES: f64 = 1e6;

struct Noeud {
    m: Marking,
    depuis: Option<(usize, Rc<Elan>)>,
}

struct Espoir {
    note: f64,
    rang: usize,
}
impl PartialEq for Espoir {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Espoir {}
impl PartialOrd for Espoir {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Espoir {
    fn cmp(&self, other: &Self) -> Ordering {
        self.note
            .total_cmp(&other.note)
            .then_with(|| other.rang.cmp(&self.rang))
    }
}

/// Whether it puts cards of a library into a graveyard without saying which ones.
fn mills(t: &Transition) -> bool {
    let inputs = || t.inputs.iter().map(|(p, _)| p.as_str());
    let named = |library: &str| {
        inputs().any(|p| {
            p.strip_prefix(library)
                .is_some_and(|rest| rest.starts_with(':'))
        })
    };
    inputs().any(|p| p.starts_with("lib:") && p.matches(':').count() == 1 && !named(p))
        && t.outputs.iter().any(|(p, _)| p.starts_with("gy:"))
}

/// A search from one position. It can be left at any time and gone on with.
#[derive(Default)]
struct Quete {
    noeuds: Vec<Noeud>,
    espoirs: BinaryHeap<Espoir>,
    ancien: usize,
    lus: FxHashSet<usize>,
    vus: FxHashSet<MarkingKey>,
    large: bool,
    fermee: bool,
}

impl Quete {
    fn ajoute(&mut self, m: Marking, note: f64, depuis: Option<(usize, Rc<Elan>)>) {
        if self.vus.insert(marking_key(&m)) {
            let rang = self.noeuds.len();
            self.espoirs.push(Espoir { note, rang });
            self.noeuds.push(Noeud { m, depuis });
        }
    }

    /// The next position to read: the closest to a win, then the oldest, in turn. None: all are read.
    fn prochain(&mut self) -> Option<usize> {
        self.large = !self.large;
        if self.large {
            while self.lus.contains(&self.ancien) {
                self.ancien += 1;
            }
            return (self.ancien < self.noeuds.len()).then_some(self.ancien);
        }
        while let Some(rang) = self.espoirs.peek().map(|x| x.rang) {
            if !self.lus.contains(&rang) {
                return Some(rang);
            }
            self.espoirs.pop();
        }
        None
    }
}

/// What the searches of a turn found, by position as I see it.
#[derive(Default)]
pub struct Gains {
    quetes: RefCell<FxHashMap<MarkingKey, Rc<RefCell<Quete>>>>,
    /// The next move of a line that wins.
    suites: RefCell<FxHashMap<MarkingKey, Rc<Elan>>>,
    debut: Cell<f64>,
    depense: Cell<f64>,
    eteint: Cell<bool>,
    /// A draw is weighed: the lines read for it do not weigh theirs so.
    pesee: Cell<bool>,
    /// What can be reached with nothing ever taken away: with the cards drawn unknown, then with any of them.
    portees: [OnceCell<Relaxation>; 2],
}

impl Gains {
    pub fn clear(&self) {
        crate::later::drops(self.quetes.take());
        crate::later::drops(self.suites.take());
    }
    /// Off, the playouts do not look for one.
    pub fn active(&self, active: bool) {
        self.eteint.set(!active);
    }
    /// The work is counted from here.
    pub fn commence(&self, travail: f64) {
        self.debut.set(travail);
        self.depense.set(0.0);
    }
}

/// Takes the mark of `Gains::pesee` back.
struct Pesee<'a>(&'a Cell<bool>);
impl Drop for Pesee<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

/// How far the search from a position is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Etat {
    Gagne,
    /// Every line is read, and none wins.
    Ferme,
    Ouvert,
}

impl TurnTree {
    /// A card of the other's hand or library, by its name.
    fn a_lui(&self, place: &str) -> bool {
        ["hand", "lib"].iter().any(|zone| {
            let mut parts = place.splitn(3, ':');
            parts.next() == Some(*zone)
                && parts.next() == Some(self.lui().as_str())
                && parts.next().is_some()
        })
    }

    /// The position without the names of the other's cards that are not in play: a deal put them there.
    fn vu_de_moi(&self, m: &Marking) -> Marking {
        m.iter().filter(|(p, _)| !self.a_lui(p)).collect()
    }

    /// `m` once what waits there is done. None when that needs a card or a choice that is not known.
    fn sans_hasard(&self, m: &Marking) -> Option<Marking> {
        let attend = |m: &Marking, connues: &[&str]| {
            m.iter().any(|(p, v)| {
                v >= 1.0
                    && REQUESTS
                        .iter()
                        .any(|r| p.starts_with(r) && !connues.contains(r))
            })
        };
        if attend(m, &["drawReq:", "giveReq:"]) {
            return None;
        }
        // (no order: the cards of the libraries are not known)
        let mut ordre: Ordre = [self.moi(), self.lui()]
            .into_iter()
            .map(|q| (q, vec![]))
            .collect();
        let _tenu = Tenu::new(&self.offre_tenue, true);
        let n = self.pioche(m.clone(), &mut ordre);
        (!attend(&n, &[])).then_some(n)
    }

    /// Reads up to so many positions more. Leaves what is read when the time is up (`OutOfTime`).
    pub fn cherche_gain(&self, seat: &Seat, m: &Marking, combien: usize) -> Etat {
        let nu = self.vu_de_moi(m);
        let k = marking_key(&nu);
        if self.gains.suites.borrow().contains_key(&k) {
            return Etat::Gagne;
        }
        let connue = self.gains.quetes.borrow().get(&k).cloned();
        let quete = match connue {
            Some(quete) => quete,
            None if combien == 0 => return Etat::Ouvert,
            None => {
                let mut quete = Quete {
                    fermee: self.hors_de_portee(&nu, false),
                    ..Quete::default()
                };
                quete.ajoute(nu, 0.0, None);
                let quete = Rc::new(RefCell::new(quete));
                self.gains.quetes.borrow_mut().insert(k, quete.clone());
                quete
            }
        };
        for _ in 0..combien {
            if quete.borrow().fermee {
                return Etat::Ferme;
            }
            let prochain = quete.borrow_mut().prochain();
            let Some(rang) = prochain else {
                quete.borrow_mut().fermee = true;
                return Etat::Ferme;
            };
            if self.lit(seat, &quete, rang) {
                return Etat::Gagne;
            }
        }
        if quete.borrow().fermee {
            Etat::Ferme
        } else {
            Etat::Ouvert
        }
    }

    /// Whether nothing wins from here in this step, whatever the order: proven with nothing ever taken away, and without a line
    /// read. `chance`: each card drawn may be any card of the library, so this holds in the playouts too, whatever they draw;
    /// without it a card drawn stays unknown, as for `cherche_gain`. What the net leaves to be told elsewhere (their draw from
    /// a library that may be empty, a payment of objects, cards given from a library or milled, a card named) counts as a win:
    /// no proof then.
    pub fn hors_de_portee(&self, m: &Marking, chance: bool) -> bool {
        let lui = self.lui();
        let portee = self.gains.portees[usize::from(chance)].get_or_init(|| {
            let (perdu, pige) = (sym!("Lost:{lui}"), sym!("drawReq:{lui}"));
            let made = |t: &Transition| !t.is("pass");
            let beyond = |t: &Transition| {
                t.told("names").truthy()
                    || mills(t)
                    || t.outputs
                        .iter()
                        .any(|(p, _)| *p == perdu || *p == pige || self.dit_ailleurs(*p))
            };
            // (`une_pioche` with no order takes the name of the card back)
            let withheld = |t: &Transition, p: Sym| {
                !chance
                    && t.is("draw")
                    && !t.told("knownTop").truthy()
                    && !["digs", "gives", "exiles"]
                        .iter()
                        .any(|k| t.provenance.has(k))
                    && matches!((t.side, t.card), (Some(q), Some(c)) if p == sym!("hand:{q}:{c}"))
            };
            let reach = Reach {
                made: &made,
                beyond: &beyond,
                withheld: &withheld,
            };
            Relaxation::reach(self.net.net().clone(), self.moi(), reach)
        });
        let mut depart = self.vu_de_moi(m);
        let ailleurs = depart
            .iter()
            .any(|(p, v)| v >= 1.0 && (p == sym!("drawReq:{lui}") || self.dit_ailleurs(p)));
        if ailleurs {
            return false;
        }
        // (the cards drawn are counted outside the net: any number of them)
        for q in [self.moi(), lui] {
            depart.set(sym!("drew:{q}"), PIGEES);
        }
        let lu = portee.evaluate(&depart, false);
        self.compter("portees lues", 1);
        lu.h.is_infinite() && lu.capped.is_none()
    }

    /// My moves here. A card given to me is cast or left before anything else.
    fn coups_du_gain(&self, seat: &Seat, m: &Marking) -> Rc<Vec<Rc<Elan>>> {
        let Some(offres) = self.offres(m) else {
            return self.elans(seat, m, self.moi());
        };
        let coups = offres.iter().filter_map(|t| {
            let apres = self.net.settle(&self.net.try_fire(m, t)?);
            let etapes = vec![Step::new(t.id)];
            Some(Rc::new(Elan {
                id: move_id(&self.net, &etapes),
                gagne: self.e.result(&apres, self.moi()) == Some(1.0),
                etapes,
                mana: 0.0,
                apres,
            }))
        });
        Rc::new(coups.collect())
    }

    /// In a playout of this turn: what a line that wins does with the card given to me here.
    pub(super) fn gain_offert(&self, m: &Marking) -> Option<Rc<Elan>> {
        if !self.ce_tour.get() || self.gains.eteint.get() {
            return None;
        }
        let k = marking_key(&self.vu_de_moi(m));
        self.gains.suites.borrow().get(&k).cloned()
    }

    /// Whether a move of this position wins; else the positions they lead to are kept to be read.
    fn lit(&self, seat: &Seat, quete: &RefCell<Quete>, rang: usize) -> bool {
        let m = quete.borrow().noeuds[rang].m.clone();
        self.compter("positions du gain", 1);
        let mut suites = vec![];
        for x in self.coups_du_gain(seat, &m).iter() {
            self.e.check();
            let Some(apres) = self.sans_hasard(&x.apres) else {
                continue;
            };
            match self.e.result(&apres, self.moi()) {
                Some(1.0) => {
                    self.note_ligne(&quete.borrow(), rang, x);
                    return true;
                }
                Some(_) => continue,
                None => {}
            }
            if self.e.where_(&apres).0 == Some(self.moi()) {
                let note = self.pres(&apres) + PAR_MANA * self.reserve(&apres, self.moi());
                suites.push((apres, note, x.clone()));
            }
        }
        let mut quete = quete.borrow_mut();
        quete.lus.insert(rang);
        for (apres, note, x) in suites {
            quete.ajoute(apres, note, Some((rang, x)));
        }
        false
    }

    /// Each position of the line that ends with `x`, with its next move.
    fn note_ligne(&self, quete: &Quete, rang: usize, x: &Rc<Elan>) {
        let mut suites = self.gains.suites.borrow_mut();
        let (mut rang, mut x) = (rang, x.clone());
        loop {
            let noeud = &quete.noeuds[rang];
            suites.insert(marking_key(&noeud.m), x);
            let Some((avant, y)) = &noeud.depuis else {
                break;
            };
            (rang, x) = (*avant, y.clone());
        }
    }

    /// Whether a line that wins was found from this position.
    pub fn gain_trouve(&self, m: &Marking) -> bool {
        let k = marking_key(&self.vu_de_moi(m));
        self.gains.suites.borrow().contains_key(&k)
    }

    /// The line found from this position: its steps, where it ends, how many moves it has, and what it is worth before it is
    /// played out. `caches`: the cards a deal gives the other; each spell of the line may be countered, and what that leaves
    /// counts for as much.
    pub fn ligne_gagnante(
        &self,
        m: &Marking,
        caches: &Marking,
    ) -> Option<(Vec<Step>, Marking, usize, f64)> {
        let root = self.root.borrow().clone();
        // (with the cards of theirs that I know)
        let mut caches = caches.clone();
        for (p, n) in m.iter().filter(|(p, _)| self.a_lui(p)) {
            caches.add(p, n);
        }
        let mut m = self.vu_de_moi(m);
        let (mut etapes, mut coups) = (vec![], 0);
        let (mut passe, mut vaut) = (1.0, 0.0);
        while self.e.result(&m, self.moi()).is_none() {
            let x = self.gains.suites.borrow().get(&marking_key(&m)).cloned()?;
            let t = self.net.transitions.need(x.id);
            let mut avec = m.clone();
            for (p, n) in caches.iter() {
                avec.add(p, n);
            }
            if t.is("cast")
                && let Some((n, obj)) = self.paye(&avec, &x.etapes)
            {
                let p = self.risque(self.moi(), &n, &t);
                if p != 0.0 {
                    vaut += passe * p * self.acquis(&root, &self.contre(&n, &obj), self.moi());
                    passe *= 1.0 - p;
                }
            }
            etapes.extend(x.etapes.iter().cloned());
            m = self.sans_hasard(&x.apres)?;
            coups += 1;
        }
        (coups != 0).then_some((etapes, m, coups, vaut + passe))
    }

    /// Whether the other may counter a spell of this line, played from `m` with the cards a deal gives them.
    pub fn peut_etre_contree(&self, m: &Marking, etapes: &[Step]) -> bool {
        if self.contres[&self.lui()].is_empty() {
            return false;
        }
        let (mut m, mut debut, mut vues) = (m.clone(), m.clone(), vec![]);
        for x in etapes {
            let t = self.net.transitions.need(x.transition);
            vues.push(*x);
            if t.is("cast")
                && t.side == Some(self.moi())
                && let Some((n, _)) = self.paye(&debut, &vues)
                && self.risque(self.moi(), &n, &t) > 0.0
            {
                return true;
            }
            let Some(apres) = self.net.try_fire(&m, &t) else {
                return true; // (not read to its end: nothing says it is safe)
            };
            m = self.net.settle(&apres);
            if !t.is("mana") {
                debut = m.clone();
                vues.clear();
            }
        }
        false
    }

    /// Reads a few positions more, as long as that stays a small part of the work of the playouts.
    fn cherche_un_peu(&self, seat: &Seat, m: &Marking) -> Etat {
        let gains = &self.gains;
        let avant = self.e.work();
        let libre = gains.depense.get() <= PART * (avant - gains.debut.get());
        let etat = self.cherche_gain(seat, m, if libre { PAR_VISITE } else { 0 });
        gains
            .depense
            .set(gains.depense.get() + self.e.work() - avant);
        etat
    }

    /// Whether a line that wins is found from this position of my turn, once in its main phase. An attack is not read, nor the
    /// answers of the other player.
    pub(super) fn gagne_bientot(&self, m: &Marking, q: Sym) -> bool {
        let (tour, etape) = self.e.where_(m);
        if q != self.moi() || tour != Some(q) || self.gains.pesee.get() {
            return false;
        }
        let principale = STEPS.iter().position(|s| *s == "main1");
        let mut la = m.clone();
        if let Some(avant) = STEPS.get(etape as usize)
            && principale.is_some_and(|main| (etape as usize) < main)
        {
            la.take(phase_place(&q, avant));
            set_phase(&mut la, &self.net.players, q, Sym::new("main1"));
        }
        self.gains.pesee.set(true);
        // (`OutOfTime` leaves by a panic: the mark goes with it)
        let _fin = Pesee(&self.gains.pesee);
        self.cherche_un_peu(&self.e.seat(q), &la) == Etat::Gagne
    }

    /// In a playout: the next move of a line that wins from here, looked for as long as that stays a small part of the work.
    pub fn va_gagner(&self, seat: &Seat, m: &Marking) -> Option<Rc<Elan>> {
        let gains = &self.gains;
        if gains.eteint.get() || self.cherche_un_peu(seat, m) != Etat::Gagne {
            return None;
        }
        let k = marking_key(&self.vu_de_moi(m));
        let x = gains.suites.borrow().get(&k).cloned()?;
        // (the same move with what this deal hides)
        let ici = self.coups_du_gain(seat, m);
        ici.iter()
            .find(|y| y.id == x.id && y.etapes == x.etapes)
            .cloned()
    }

    /// Whether a line may still be found from this position.
    pub fn gain_ouvert(&self, m: &Marking) -> bool {
        let k = marking_key(&self.vu_de_moi(m));
        !self.gains.suites.borrow().contains_key(&k)
            && self
                .gains
                .quetes
                .borrow()
                .get(&k)
                .is_some_and(|quete| !quete.borrow().fermee)
    }

    fn moi(&self) -> Sym {
        self.e.player
    }
    fn lui(&self) -> Sym {
        self.e.other(self.e.player)
    }
}
