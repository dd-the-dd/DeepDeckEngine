//! What a matchup says of a position: which of the other player's cards an answer is to be kept for, what a creature grows to
//! unless it is answered, and when it is out of reach of the answers still to come. Read from the two lists and the net's own
//! moves; every chance is a hypergeometric sum. `Switches::plan_values`, off by default.

use crate::deck::deck_lines::{DeckLines, Seen, card_of_kind};
use crate::deck::line_odds::{comb, true_div};
use crate::deck::resources::CARD;
use crate::deck::win::{CLOCK_HITS, Push, WinTargets, combat_push, impact};
use crate::search::turn_tree::{Contresort, contresort, filtre};
use deepdeck_net::marking::Tokens;
use deepdeck_net::pynum::{pymax, pymin};
use deepdeck_net::zones::IN_PLAY_ZONES;
use deepdeck_net::{Family, Guard, Ir, Live, Map, Marking, Set, Sym, Transition, sym};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::rc::Rc;

/// The turns read ahead, the one being played included.
const TURNS: i64 = 4;
/// A hand before the first turn.
const HAND: i64 = 7;
const MEMO: usize = 50_000;

/// A card of a list, whatever the game.
#[derive(Debug)]
struct Card {
    copies: i64,
    ir: Ir,
    land: bool,
    /// The power of its strongest face.
    power: f64,
    /// By line of its deck: the odds lost without this copy.
    drops: Vec<(usize, f64)>,
    /// It does something in play the sheet has no figure for (`unread`, and no line of its deck needs it), and something as
    /// it arrives.
    lasting: bool,
    arriving: bool,
}

/// The keywords that are no more than the body they are on.
const PLAIN: [&str; 26] = [
    "flying",
    "firstStrike",
    "doubleStrike",
    "deathtouch",
    "haste",
    "hexproof",
    "indestructible",
    "lifelink",
    "menace",
    "reach",
    "trample",
    "vigilance",
    "ward",
    "defender",
    "flash",
    "shroud",
    "protection",
    "devoid",
    "convoke",
    "delve",
    "alternativeCost",
    "kicker",
    "warp",
    "infect",
    "toxic",
    "cycling",
];

/// Whether a permanent does more than its body and the growth the sheet reads: in play, and as it arrives. What is not
/// recognised is unread.
fn unread(card: &Ir) -> (bool, bool) {
    let itself = |object: &Ir| object.kind() == "self";
    let plain = |k: &Ir| PLAIN.contains(&k.kind());
    let all = |list: &Ir, of: &dyn Fn(&Ir) -> bool| list.is_list() && list.items().iter().all(of);
    let rules = card.get("rules").items();
    let made = card.get("typeLine").py_str();
    if rules.is_empty() {
        let none = !card.get("oracleText").truthy() && !card.get("faces").truthy();
        return (!none, !none);
    }
    let (mut lasting, mut arriving) = (made.contains("Land"), false);
    for rule in rules {
        let event = rule.get("event");
        match rule.kind() {
            "keywordAbility" => lasting |= !plain(rule.get("ability")),
            "keywordAbilityGroup" => lasting |= !all(rule.get("abilities"), &plain),
            "replacementEffect"
                if event.kind() == "wouldEnterBattlefield" && itself(event.get("object")) => {}
            "staticAbility" => {
                let zone = rule.get("activeWhile").get("zone");
                let size = |m: &Ir| m.kind() == "modifyPowerToughness" && itself(m.get("objects"));
                lasting |=
                    matches!(zone.kind(), "battlefield" | "") && !all(rule.get("modifiers"), &size);
            }
            "triggeredAbility" => {
                let once = |e: &Ir| {
                    matches!(e.kind(), "enterBattlefield" | "permanentDied")
                        && itself(e.get("object"))
                };
                let grows = |e: &Ir| e.kind() == "removeCounters";
                if once(event) || all(event.get("events"), &once) {
                    arriving = true;
                } else {
                    lasting |= !all(rule.get("effects"), &grows);
                }
            }
            _ => lasting = true,
        }
    }
    (lasting, arriving || lasting)
}

/// One list, read before the game.
pub struct ListSheet {
    cards: Map<Sym, Card>,
    lines: Rc<DeckLines>,
}

fn power(card: &Ir) -> f64 {
    let of = |c: &Ir| c.get("power").py_str().parse::<f64>().unwrap_or(0.0);
    let faces = card.get("faces");
    let faces = if faces.is_list() { faces.items() } else { &[] };
    faces.iter().map(of).fold(of(card), pymax)
}

impl ListSheet {
    /// `cards`: an entry per copy of the main deck, with their rules; `lines`: that deck's.
    pub fn new(cards: &[Ir], lines: Rc<DeckLines>) -> Self {
        let mut held: Map<Sym, Card> = Map::default();
        for ir in cards {
            let card = held
                .entry(Sym::from(ir.get("name").py_str()))
                .or_insert_with(|| {
                    let (lasting, arriving) = unread(ir);
                    Card {
                        copies: 0,
                        lasting,
                        arriving,
                        land: ir.get("typeLine").py_str().contains("Land"),
                        power: power(ir),
                        drops: vec![],
                        ir: ir.clone(),
                    }
                });
            card.copies += 1;
        }
        let size = cards.len() as i64;
        let library: Map<Sym, i64> = held.iter().map(|(name, c)| (*name, c.copies)).collect();
        let mean = |odds: &[f64]| odds.iter().sum::<f64>() / odds.len().max(1) as f64;
        for (name, card) in held.iter_mut().filter(|(_, c)| !c.land) {
            if !lines.pieces.contains(name) {
                continue;
            }
            let mut without = Seen {
                library: library.clone(),
                unseen: size - 1,
                unknown: (HAND - 1).min(size - 1),
                ..Seen::default()
            };
            without.library[name] -= 1;
            let mut with = without.clone();
            with.hand.insert(*name, 1);
            card.drops = (0..lines.lines.len())
                .map(|i| {
                    let lost =
                        mean(&lines.assembled(i, &with)) - mean(&lines.assembled(i, &without));
                    (i, lost)
                })
                .filter(|(_, lost)| *lost > 0.0)
                .collect();
            if !card.drops.is_empty() {
                (card.lasting, card.arriving) = (false, false); // (there is a figure for what it does)
            }
        }
        Self { cards: held, lines }
    }

    /// Each card with the share of the win its deck's lines lose without a copy, and whether it does something in play that
    /// has no figure.
    pub fn told(&self, targets: &WinTargets) -> Ir {
        let cards = self.cards.iter().filter(|(_, c)| !c.land);
        let of = |(name, card): (&Sym, &Card)| {
            let lost = (1e4 * self.in_lines(card, targets)).round() / 1e4;
            Ir::list([Ir::Str(*name), lost.into(), card.lasting.into()])
        };
        Ir::list(cards.map(of).collect::<Vec<Ir>>())
    }

    /// What its deck's lines lose without this copy, of the win.
    fn in_lines(&self, card: &Card, targets: &WinTargets) -> f64 {
        card.drops.iter().fold(0.0, |most, (i, lost)| {
            pymax(
                most,
                lost * self.lines.lines[*i].size(targets, CLOCK_HITS, 0.0, false),
            )
        })
    }
}

/// The two lists of a matchup: mine and the opponent's.
pub struct Sheet {
    pub mine: Rc<ListSheet>,
    pub theirs: Rc<ListSheet>,
    /// The milliseconds it took.
    pub ms: f64,
}

/// A way a card of the hand takes a permanent away.
struct Removal {
    kind: Sym,
    guards: Vec<Guard>,
}

/// A kind in play, as the sheet reads it.
#[derive(Clone, Copy, Debug)]
pub struct InPlay {
    /// The power it reaches unless it is answered.
    pub power: f64,
    /// What its deck's lines lose without it, of the win (the opponent's only).
    pub lines: f64,
    /// How much likelier it is to live through the other player's next draws than a creature every answer stops.
    pub safer: f64,
}

/// What a side's cards do on a net.
#[derive(Default)]
struct Side {
    removes: Map<Sym, Vec<Removal>>,
    counters: Map<Sym, Contresort>,
    /// The least mana each card is cast for.
    costs: Map<Sym, f64>,
    /// What a creature comes into play with (the counters it enters with).
    enters: Map<Sym, Vec<(Sym, f64)>>,
    /// The power one step of its own rules adds to a kind.
    steps: Map<Sym, f64>,
    /// The cards, tokens among them, with a move of their own once in play.
    acts: Set<Sym>,
    /// By kind that loses its -1/-1 counters: the cards of its side that take one off.
    feeds: Map<Sym, Set<Sym>>,
}

/// The sheet on one net.
pub struct PlanValues {
    net: Rc<Live>,
    sheet: Rc<Sheet>,
    player: Sym,
    sides: Map<Sym, Side>,
    kept: RefCell<FxHashMap<Vec<u64>, f64>>,
    /// An answer held is worth what it stops used on the first threat worth it, not on the best one still to come.
    low: bool,
    /// Each place cut in (zone, side, name).
    split: RefCell<FxHashMap<Sym, Option<(Sym, Sym, Sym)>>>,
    /// By (side, answer, card of the other side, its lands): whether it stops it, when nothing else of the position counts.
    settled: RefCell<FxHashMap<(Sym, Sym, Sym, i64), Option<bool>>>,
}

/// What a position shows of both sides.
pub struct Views(Map<Sym, View>);

/// `marking`, but for one creature as it comes into play.
struct Arriving<'a> {
    marking: &'a Marking,
    kind: String,
    with: &'a [(Sym, f64)],
}

impl Tokens for Arriving<'_> {
    fn tokens(&self, place: Sym) -> f64 {
        if place.as_str().ends_with(&self.kind) {
            let held = self.with.iter().find(|(p, _)| *p == place);
            held.map_or(0.0, |(_, n)| *n)
        } else {
            self.marking.at(place)
        }
    }
}

/// (zone, side, kind) of a place on the battlefield.
fn there(place: Sym) -> Option<(Sym, Sym)> {
    let mut parts = place.as_str().splitn(3, ':');
    let (zone, side, kind) = (parts.next()?, parts.next()?, parts.next()?);
    IN_PLAY_ZONES
        .contains(&zone)
        .then(|| (side.into(), kind.into()))
}

/// P(at least `k` of `of` cards among `n` of `total`).
pub fn at_least(total: i64, of: i64, n: i64, k: i64) -> f64 {
    if k <= 0 {
        return 1.0;
    }
    let good = (k..=of.min(n)).map(|i| comb(of, i) * comb(total - of, n - i));
    true_div(good.sum(), comb(total, n).max(1))
}

/// P(exactly `k`).
fn exactly(total: i64, of: i64, n: i64, k: i64) -> f64 {
    true_div(comb(of, k) * comb(total - of, n - k), comb(total, n).max(1))
}

/// The worth of one more answer, in two limits: used on the best threat it will see, all of them known in advance; and used
/// on the first threat it sees among the strongest ones (the best such rule), nothing known in advance. `harms`: what each
/// card costs unanswered and its copies not seen, the strongest first; the other player has `hand` of its `unseen` cards.
/// `others` answers come before this one, and those drawn: by threat, how many of the `mine` unseen cards stop one at least as
/// strong; `unknown` of them are in hand. `ready`: by turn, whether I am still there and can pay for it.
#[allow(clippy::too_many_arguments)]
pub fn kept_for(
    harms: &[(f64, i64)],
    unseen: i64,
    hand: i64,
    others: &[i64],
    drawn: &[i64],
    mine: i64,
    unknown: i64,
    ready: &[bool],
) -> [f64; 2] {
    let (mut seen, mut all, mut out, mut low) = (0, 0.0, 0.0, 0.0);
    for (i, (harm, copies)) in harms.iter().enumerate() {
        seen += copies;
        all += harm * *copies as f64;
        let more = harm - harms.get(i + 1).map_or(0.0, |next| next.0);
        if more <= 0.0 {
            continue;
        }
        let of = seen.min(unseen);
        let mut chance = 0.0;
        for turn in (0..TURNS).filter(|t| ready[*t as usize]) {
            let (n, d) = ((hand + turn).min(unseen), (unknown + turn).min(mine));
            let also = drawn[i].min(mine);
            let left = (0..=also.min(d))
                .map(|j| exactly(mine, also, d, j) * at_least(unseen, of, n, 1 + others[i] + j));
            chance += left.sum::<f64>() / TURNS as f64;
        }
        out += more * chance;
        low = pymax(low, all / seen as f64 * chance); // (each of them is as likely to come first)
    }
    [out, pymin(low, out)]
}

/// The mean over the turns read of the fewer of `most` and the number of `of` cards seen.
pub fn expected(most: i64, unseen: i64, of: i64, hand: i64) -> f64 {
    let of = of.min(unseen);
    (0..TURNS)
        .map(|turn| {
            let n = (hand + turn).min(unseen);
            (1..=most.min(of))
                .map(|k| at_least(unseen, of, n, k))
                .sum::<f64>()
        })
        .sum::<f64>()
        / TURNS as f64
}

/// What a position shows of a side, by its list.
struct View {
    /// The copies of each card of the list not seen in play, in a graveyard or in exile.
    left: Map<Sym, i64>,
    /// The cards in hand that are named.
    hand: Map<Sym, i64>,
    held: i64,
    unseen: i64,
    lands: i64,
    /// What can be paid at once: the lands untapped and the mana in the pool.
    open: i64,
    /// The part of the cards seen that are in the list.
    listed: f64,
}

impl PlanValues {
    pub fn new(net: Rc<Live>, sheet: Rc<Sheet>, player: Sym, low: bool) -> Self {
        let mut sides: Map<Sym, Side> = net.players.iter().map(|q| (*q, Side::default())).collect();
        for q in net.players.clone() {
            let list = if q == player {
                &sheet.mine
            } else {
                &sheet.theirs
            };
            sides[&q].counters = list
                .cards
                .iter()
                .filter_map(|(name, card)| Some((*name, contresort(&card.ir)?)))
                .collect();
        }
        for t in net.transitions.values() {
            if let Some(side) = t.side.and_then(|q| sides.get_mut(&q)) {
                side.reads(t, &net);
            }
        }
        for t in net.transitions.values() {
            // (what puts a kind's own trigger on the stack, once the triggers that take a counter off are known)
            if let (Some(q), Some(card)) = (t.side, t.card)
                && matches!(t.kind.as_str(), "cast" | "activate" | "trigger" | "land")
                && let Some(side) = sides.get_mut(&q)
            {
                for (kind, feeds) in &mut side.feeds {
                    let trigger = format!("trig:{q}:{kind}:");
                    if card != *kind && t.outputs.iter().any(|(p, _)| p.starts_with(&trigger)) {
                        feeds.insert(card);
                    }
                }
            }
        }
        Self {
            net,
            sheet,
            player,
            sides,
            kept: RefCell::default(),
            low,
            split: RefCell::default(),
            settled: RefCell::default(),
        }
    }

    /// `TreeAgent::turned`
    pub fn turned(&self) {
        crate::later::drops(self.kept.take());
    }

    fn list(&self, q: Sym) -> &ListSheet {
        if q == self.player {
            &self.sheet.mine
        } else {
            &self.sheet.theirs
        }
    }

    fn parts(&self, place: Sym) -> Option<(Sym, Sym, Sym)> {
        *self.split.borrow_mut().entry(place).or_insert_with(|| {
            let mut parts = place.as_str().splitn(3, ':');
            let (zone, side, name) = (parts.next()?, parts.next()?, parts.next()?);
            let counts = IN_PLAY_ZONES.contains(&zone) || matches!(zone, "hand" | "gy" | "exile");
            counts.then(|| (zone.into(), side.into(), name.into()))
        })
    }

    /// What `worths` reads once for all it asks of the sheet.
    pub fn views(&self, marking: &Marking) -> Views {
        let players = self.net.players.iter();
        Views(players.map(|q| (*q, self.view(marking, *q))).collect())
    }

    fn view(&self, marking: &Marking, q: Sym) -> View {
        let list = self.list(q);
        let mut shown: Map<Sym, i64> = Map::default();
        let mut hand: Map<Sym, i64> = Map::default();
        for (place, n) in marking.iter().filter(|(_, n)| *n >= 1.0) {
            let Some((zone, _, name)) = self.parts(place).filter(|parts| parts.1 == q) else {
                continue;
            };
            let n = n as i64;
            match zone.as_str() {
                "hand" => {
                    hand.insert(name, n);
                }
                "gy" | "exile" => *shown.entry(name).or_insert(0) += n,
                _ => {
                    if self.net.kinds.get(&(q, name)).is_none_or(|k| !k.token) {
                        *shown.entry(card_of_kind(&self.net, q, name)).or_insert(0) += n;
                    }
                }
            }
        }
        let (mut all, mut known) = (0, 0);
        for (name, n) in &shown {
            all += n;
            known += list.cards.get(name).map_or(0, |c| c.copies.min(*n));
        }
        let untapped = shown
            .keys()
            .filter(|name| list.cards.get(*name).is_some_and(|c| c.land))
            .map(|name| marking.at(sym!("bf:{q}:{name}")));
        let open = untapped.sum::<f64>() + marking.at(sym!("mana:{q}"));
        let held = marking.at(sym!("hand:{q}")) as i64;
        View {
            left: list
                .cards
                .iter()
                .map(|(name, c)| (*name, c.copies - shown.get(name).copied().unwrap_or(0)))
                .filter(|(_, n)| *n > 0)
                .collect(),
            hand,
            held,
            unseen: held + marking.at(sym!("lib:{q}")) as i64,
            lands: marking.at(sym!("lands:{q}")) as i64,
            open: open as i64,
            listed: if all == 0 {
                1.0
            } else {
                known as f64 / all as f64
            },
        }
    }

    /// The power a creature of `q`'s reaches from `power`, its printed one being `printed`, with `counters` -1/-1 counters.
    fn reached(&self, q: Sym, kind: Sym, power: f64, printed: f64, counters: f64, v: &View) -> f64 {
        let side = &self.sides[&q];
        let step = printed + side.steps.get(&kind).copied().unwrap_or(0.0);
        let grown = match side.feeds.get(&kind) {
            Some(feeds) if counters >= 1.0 => {
                let of = feeds.iter().filter_map(|c| v.left.get(c)).sum();
                expected(counters as i64, v.unseen, of, v.held)
            }
            _ => 0.0,
        };
        pymax(power, step) + grown
    }

    /// What a card of `q`'s costs the other player unless it is answered.
    fn harm(&self, q: Sym, name: Sym, card: &Card, targets: &WinTargets, v: &View) -> f64 {
        let side = &self.sides[&q];
        let mut out = self.list(q).in_lines(card, targets);
        if let Some(info) = self.net.kinds.get(&(q, name))
            && side.costs.get(&name).is_some_and(|c| *c <= TURNS as f64)
        {
            let enters = side.enters.get(&name).map_or(&[][..], Vec::as_slice);
            let counters = sym!("mctr:{q}:{name}");
            let counters = enters
                .iter()
                .find(|(p, _)| *p == counters)
                .map_or(0.0, |e| e.1);
            // (the printed power, unless it is less the counters it enters with)
            let own = if counters > 0.0 {
                info.power
            } else {
                pymax(card.power, info.power)
            };
            let power = self.reached(q, name, own, own, counters, v);
            let attack = combat_push(power, info.keywords.has("infect"), 0.0);
            out = pymax(out, impact(&Push::default(), &attack, targets, CLOCK_HITS));
        }
        out
    }

    /// Whether `q`'s answer stops this card of the other player's, as it comes.
    fn stops(
        &self,
        marking: &Marking,
        q: Sym,
        answer: Sym,
        other: Sym,
        name: Sym,
        card: &Card,
        lands: i64,
    ) -> bool {
        let key = (q, answer, name, lands);
        if let Some(Some(known)) = self.settled.borrow().get(&key) {
            return *known;
        }
        let side = &self.sides[&q];
        let own = format!(":{other}:{name}");
        let with = self.sides[&other].enters.get(&name);
        let arriving = Arriving {
            marking,
            kind: own.clone(),
            with: with.map_or(&[][..], Vec::as_slice),
        };
        let removals = side.removes.get(&answer).into_iter().flatten();
        let (mut alone, mut found) = (true, false);
        for g in removals.filter(|r| r.kind == name).map(|r| &r.guards) {
            found |= g.iter().all(|g| g.holds(&arriving));
            alone &= g.iter().all(|g| {
                let mut places = g.rhs.places().into_iter().chain([g.place]);
                places.all(|p| p.as_str().ends_with(&own))
            });
        }
        found = found || self.counters(q, answer, other, name, card, lands);
        let fixed = alone.then_some(found);
        self.settled.borrow_mut().entry(key).or_insert(fixed);
        found
    }

    /// Whether `q`'s counterspell stops this card, its tax not being paid with `lands`.
    fn counters(
        &self,
        q: Sym,
        answer: Sym,
        other: Sym,
        name: Sym,
        card: &Card,
        lands: i64,
    ) -> bool {
        self.sides[&q].counters.get(&answer).is_some_and(|counter| {
            let Some(cost) = self.sides[&other]
                .costs
                .get(&name)
                .filter(|c| **c <= TURNS as f64)
            else {
                return false; // (it is put into play, not cast)
            };
            let pays = counter
                .taxe
                .is_some_and(|tax| lands as f64 >= cost + tax as f64);
            let own = self
                .net
                .uncounterable
                .iter()
                .any(|u| u.side == other && u.card == Some(name));
            !pays && !own && filtre(&card.ir, &counter.ou)
        })
    }

    /// The spells of `q`'s that left for a graveyard or for exile since `root`, stay nowhere, and have no figure. Less one for each answer of the other player spent since: with the spell countered, its
    /// counterspell is gone too, and no other answer is taken out of the count for it.
    fn unread_spells(&self, marking: &Marking, root: &Marking, q: Sym) -> Vec<Sym> {
        let list = self.list(q);
        let other = self
            .net
            .players
            .iter()
            .copied()
            .find(|p| *p != q)
            .expect("two players");
        let answers = &self.sides[&other];
        let spell = |types: &str| types.contains("Instant") || types.contains("Sorcery");
        let (mut left, mut exiled) = (vec![], vec![]);
        let (mut counters, mut removals) = (0, 0);
        for (place, n) in marking.iter() {
            let Some((zone, side, name)) = self.parts(place) else {
                continue;
            };
            let new = (n - root.at(place)) as i64;
            if !matches!(zone.as_str(), "gy" | "exile") || new < 1 {
                continue;
            }
            if q != side {
                counters += if answers.counters.contains_key(&name) {
                    new
                } else {
                    0
                };
                removals += if answers.removes.contains_key(&name) {
                    new
                } else {
                    0
                };
                continue;
            }
            if list.cards.get(&name).is_some_and(|c| !c.drops.is_empty()) {
                continue;
            }
            let types = list.cards.get(&name).map(|c| c.ir.get("typeLine").py_str());
            let copies = std::iter::repeat_n(name, new as usize);
            match &types {
                Some(types) if !spell(types.split(" // ").next().unwrap_or("")) => {
                    // (a permanent card, exiled by its other half or by a removal)
                    if zone == *"exile" && spell(types) {
                        exiled.extend(copies);
                    }
                }
                _ => left.extend(copies),
            }
        }
        left.extend(exiled.into_iter().skip(removals as usize));
        left.into_iter().skip(counters as usize).collect()
    }

    /// The permanents of `q`'s in play that do something the sheet does not read, one entry a copy: its kind, its card, and
    /// whether it arrived since `root`.
    fn unread_in_play(&self, marking: &Marking, root: &Marking, q: Sym) -> Vec<(Sym, Sym, bool)> {
        let list = self.list(q);
        let mut all: Map<Sym, (i64, i64)> = Map::default();
        for (at, first) in [(marking, true), (root, false)] {
            for (place, n) in at.iter().filter(|(_, n)| *n >= 1.0) {
                let apart = |zone: &str| matches!(zone, "hand" | "gy" | "exile");
                if let Some((_, _, kind)) = self.parts(place).filter(|p| p.1 == q && !apart(&p.0)) {
                    let count = all.entry(kind).or_insert((0, 0));
                    *(if first { &mut count.0 } else { &mut count.1 }) += n as i64;
                }
            }
        }
        let mut out = vec![];
        for (kind, (now, before)) in all {
            let name = card_of_kind(&self.net, q, kind);
            let (lasting, arriving) = match list.cards.get(&name) {
                Some(card) if card.land && !self.net.kinds.contains_key(&(q, kind)) => continue,
                Some(card) => (card.lasting, card.arriving),
                None => {
                    let token = self.net.kinds.get(&(q, kind)).is_some_and(|k| k.token);
                    let acts = !token || self.sides[&q].acts.contains(&name);
                    (acts, acts)
                }
            };
            for copy in 0..now {
                let new = copy >= before;
                if lasting || (new && arriving) {
                    out.push((kind, name, new));
                }
            }
        }
        out
    }

    /// What `q`'s answers in hand are worth beyond any card, each in turn: kept for what the other player has not shown, over
    /// the turns `q` still has (`hits`, all of them at `CLOCK_HITS`). A permanent in play that does something the sheet does
    /// not read, and a spell that resolved since `root`, takes an answer that stops it out of the count, the one worth the most: spending it there then weighs
    /// what it does without the sheet.
    pub fn reserve(
        &self,
        marking: &Marking,
        root: &Marking,
        views: &Views,
        q: Sym,
        targets: &WinTargets,
        hits: i64,
    ) -> Vec<f64> {
        let side = &self.sides[&q];
        let other = self
            .net
            .players
            .iter()
            .copied()
            .find(|p| *p != q)
            .expect("two players");
        let is_answer = |c: &Sym| side.removes.contains_key(c) || side.counters.contains_key(c);
        let mine = &views.0[&q];
        let named: i64 = mine.hand.values().sum();
        let mut unknown = (mine.held - named).max(0);
        if unknown == 0 && !mine.hand.keys().any(is_answer) {
            return vec![];
        }
        let drawn_unknown = unknown;
        let turns = if hits < CLOCK_HITS { hits } else { TURNS };
        let theirs = &views.0[&other];
        let list = self.list(other);
        let mut harms: Vec<(f64, i64, Sym)> = theirs
            .left
            .iter()
            .filter(|(name, _)| !list.cards[*name].land)
            .map(|(name, n)| {
                (
                    self.harm(other, *name, &list.cards[name], targets, theirs),
                    *n,
                    *name,
                )
            })
            .filter(|(harm, ..)| *harm > 0.0)
            .collect();
        harms.sort_by(|a, b| b.0.partial_cmp(&a.0).expect("a harm").then(a.2.cmp(&b.2)));
        let listed = mine.listed * theirs.listed;
        // by answer: the threats it stops, by rank
        let mut stops: Map<Sym, Vec<bool>> = Map::default();
        for answer in mine
            .left
            .keys()
            .chain(mine.hand.keys())
            .filter(|c| is_answer(c))
        {
            stops.entry(*answer).or_insert_with(|| {
                let of = |(_, _, name): &(f64, i64, Sym)| {
                    self.stops(
                        marking,
                        q,
                        *answer,
                        other,
                        *name,
                        &list.cards[name],
                        theirs.lands,
                    )
                };
                harms.iter().map(of).collect()
            });
        }
        let in_library: Map<Sym, i64> = mine
            .left
            .iter()
            .map(|(c, n)| (*c, n - mine.hand.get(c).copied().unwrap_or(0)))
            .filter(|(c, n)| *n > 0 && stops.contains_key(c))
            .collect();
        let unseen = (mine.unseen - named).max(0);
        let worth = |answer: Sym, before: &[(Sym, i64)], unknown: i64| {
            let cost = side.costs.get(&answer).copied().unwrap_or(0.0);
            let ready: Vec<bool> = (0..TURNS)
                .map(|t| t < turns && cost <= (if t == 0 { mine.open } else { mine.lands }) as f64)
                .collect();
            let own = &stops[&answer];
            let ranks: Vec<usize> = (0..harms.len()).filter(|i| own[*i]).collect();
            if ranks.is_empty() {
                return 0.0;
            }
            // those that stop one of the threats down to each
            let down_to = |of: &mut dyn Iterator<Item = (Sym, i64)>| -> Vec<i64> {
                let all: Vec<(Sym, i64)> = of.collect();
                (0..ranks.len())
                    .map(|i| {
                        all.iter()
                            .filter(|(c, _)| ranks[..=i].iter().any(|r| stops[c][*r]))
                            .map(|(_, n)| n)
                            .sum()
                    })
                    .collect()
            };
            let others = down_to(&mut before.iter().copied());
            let drawn = down_to(&mut in_library.iter().map(|(c, n)| (*c, *n)));
            let threats: Vec<(f64, i64)> =
                ranks.iter().map(|r| (harms[*r].0, harms[*r].1)).collect();
            let mut key: Vec<u64> = vec![
                unseen as u64,
                unknown as u64,
                theirs.unseen as u64,
                theirs.held as u64,
            ];
            key.extend(threats.iter().flat_map(|(h, n)| [h.to_bits(), *n as u64]));
            key.push(ready.iter().fold(0, |bits, r| 2 * bits + u64::from(*r)));
            key.extend(others.iter().chain(&drawn).map(|n| *n as u64));
            if let Some(known) = self.kept.borrow().get(&key) {
                return *known;
            }
            let found = kept_for(
                &threats,
                theirs.unseen,
                theirs.held,
                &others,
                &drawn,
                unseen,
                unknown,
                &ready,
            );
            let found = found[usize::from(self.low)];
            let mut all = self.kept.borrow_mut();
            if all.len() >= MEMO {
                all.clear();
            }
            all.insert(key, found);
            found
        };
        let more = |r: f64| pymin(1.0, pymax(0.0, listed * r - CARD));
        let mut held: Map<Sym, i64> = mine
            .hand
            .iter()
            .filter(|(c, _)| stops.contains_key(*c))
            .map(|(c, n)| (*c, *n))
            .collect();
        for (kind, name, new) in self.unread_in_play(marking, root, other) {
            let hits_it = |answer: &Sym| {
                let now = side.removes.get(answer).is_some_and(|r| {
                    r.iter()
                        .any(|r| r.kind == kind && r.guards.iter().all(|g| g.holds(marking)))
                });
                now || new
                    && side.counters.contains_key(answer)
                    && list.cards.get(&name).is_none_or(|card| {
                        self.counters(q, *answer, other, name, card, theirs.lands)
                    })
            };
            let first = held
                .iter()
                .filter(|(c, n)| **n > 0 && hits_it(c))
                .map(|(c, _)| (worth(*c, &[], drawn_unknown), *c))
                .max_by(|a, b| a.partial_cmp(b).expect("a worth"));
            if let Some((_, card)) = first {
                held[&card] -= 1;
            } else if unknown > 0 && in_library.keys().any(hits_it) {
                unknown -= 1;
            }
        }
        for name in self.unread_spells(marking, root, other) {
            let stops_it = |answer: &Sym| {
                side.counters.get(answer).is_some_and(|counter| {
                    let card = list.cards.get(&name);
                    card.is_none_or(|card| filtre(&card.ir, &counter.ou))
                })
            };
            let first = held
                .iter()
                .filter(|(c, n)| **n > 0 && stops_it(c))
                .map(|(c, _)| (worth(*c, &[], drawn_unknown), *c))
                .max_by(|a, b| a.partial_cmp(b).expect("a worth"));
            if let Some((_, card)) = first {
                held[&card] -= 1;
            } else if unknown > 0 && in_library.keys().any(stops_it) {
                unknown -= 1;
            }
        }
        let mut answers: Vec<(usize, Sym, i64)> = held
            .iter()
            .map(|(c, n)| (stops[c].iter().filter(|s| **s).count(), *c, *n))
            .collect();
        answers.sort_unstable(); // (the one with the fewest targets has the first choice)
        let mut before: Vec<(Sym, i64)> = vec![];
        let mut out = vec![];
        for (_, card, copies) in answers {
            before.push((card, 0));
            for _ in 0..copies {
                out.push(more(worth(card, &before, drawn_unknown)));
                before.last_mut().expect("just put").1 += 1;
            }
        }
        if unknown > 0 && unseen > 0 {
            // a card of the hand nobody named, after all the others: what it is worth on average
            let mean: f64 = in_library
                .iter()
                .map(|(c, n)| {
                    *n as f64 / unseen as f64 * more(worth(*c, &before, drawn_unknown - 1))
                })
                .sum();
            out.extend((0..unknown).map(|_| mean));
        }
        out.retain(|r| *r > 0.0);
        out
    }

    /// For each kind `q` has in play: the power it reaches, what its deck's lines lose without it, and how much likelier it is
    /// than a creature every answer stops to live through the other player's next draws.
    pub fn in_play(
        &self,
        marking: &Marking,
        views: &Views,
        q: Sym,
        kinds: &[(Sym, f64)],
        targets: &WinTargets,
    ) -> Map<Sym, InPlay> {
        let v = &views.0[&q];
        let other = self
            .net
            .players
            .iter()
            .copied()
            .find(|p| *p != q)
            .expect("two players");
        let against = &views.0[&other];
        let removes = &self.sides[&other].removes;
        let draws = (against.unseen - against.held).max(0);
        let left = |of: &dyn Fn(&[Removal]) -> bool| -> i64 {
            against
                .left
                .iter()
                .filter(|(c, _)| removes.get(*c).is_some_and(|r| of(r)))
                .map(|(c, n)| (n - against.hand.get(c).copied().unwrap_or(0)).max(0))
                .sum()
        };
        let lives = |of: i64| {
            let of = of.min(draws);
            (1..TURNS)
                .map(|t| 1.0 - at_least(draws, of, t.min(draws), 1))
                .sum::<f64>()
                / (TURNS - 1) as f64
        };
        let any = lives(left(&|_| true));
        kinds
            .iter()
            .map(|(kind, power)| {
                let card = self.list(q).cards.get(&card_of_kind(&self.net, q, *kind));
                let printed = self.net.kinds.get(&(q, *kind)).map_or(0.0, |k| k.power);
                let counters = marking.at(sym!("mctr:{q}:{kind}"));
                let reached =
                    v.listed * (self.reached(q, *kind, *power, printed, counters, v) - power);
                let lines = card.filter(|_| q != self.player); // (mine are read at the position: `Potential::lines_ahead`)
                let lines = lines.map_or(0.0, |c| v.listed * self.list(q).in_lines(c, targets));
                let reach = lives(left(&|r| {
                    r.iter()
                        .any(|r| r.kind == *kind && r.guards.iter().all(|g| g.holds(marking)))
                }));
                let plan = InPlay {
                    power: power + reached,
                    lines,
                    safer: against.listed * (reach - any),
                };
                (*kind, plan)
            })
            .collect()
    }
}

impl Side {
    fn reads(&mut self, t: &Transition, net: &Live) {
        let q = t.side.expect("read for its side");
        if let Some(card) = t.card.filter(|_| t.is("cast")) {
            // (`mana:<q>` counts every colour, `cvk:<q>` only what has none)
            let (mana, convoked) = (sym!("mana:{q}"), format!("cvk:{q}"));
            let paid = t
                .inputs
                .iter()
                .filter(|(p, _)| *p == mana || p.starts_with(&convoked))
                .fold(0.0, |s, (_, w)| s + w.constant().unwrap_or(0.0));
            let cost = paid
                + t.generic
                    .as_ref()
                    .map_or(0.0, |(_, w)| w.constant().unwrap_or(0.0));
            let known = self.costs.entry(card).or_insert(cost);
            *known = pymin(*known, cost);
            let hand = sym!("hand:{q}:{card}");
            if t.inputs.iter().any(|(p, _)| *p == hand) {
                self.enters.entry(card).or_insert_with(|| {
                    let own = format!(":{q}:{card}");
                    let counted = |p: &Sym| {
                        ["mctr:", "tough:", "boost:"]
                            .iter()
                            .any(|z| p.starts_with(z))
                    };
                    t.outputs
                        .iter()
                        .filter(|(p, _)| counted(p) && p.as_str().ends_with(&own))
                        .filter_map(|(p, w)| Some((*p, w.constant()?)))
                        .collect()
                });
                for (place, _) in &t.inputs {
                    let Some((side, kind)) = there(*place).filter(|(side, _)| *side != q) else {
                        continue;
                    };
                    let card_of = card_of_kind(net, side, kind);
                    let stays = t.outputs.iter().filter_map(|(p, _)| there(*p));
                    if stays
                        .into_iter()
                        .any(|(s, k)| card_of_kind(net, s, k) == card_of)
                    {
                        continue; // (tapped, turned into another kind, or taken)
                    }
                    let guards: Vec<Guard> = t
                        .guards
                        .iter()
                        .filter(|g| g.family != Family::Order)
                        .cloned()
                        .collect();
                    let known = self.removes.entry(card).or_default();
                    if !known.iter().any(|r| r.kind == kind && r.guards == guards) {
                        known.push(Removal { kind, guards });
                    }
                }
            }
        }
        let Some(card) = t.card else { return };
        if matches!(t.kind.as_str(), "trigger" | "activate" | "mana") {
            self.acts.insert(card);
        }
        let grows = |p: &Sym| {
            p.as_str()
                .strip_prefix("boost:")
                .and_then(|r| r.strip_prefix(q.as_str()))
                .and_then(|r| r.strip_prefix(':'))
        };
        for (place, by) in &t.outputs {
            let Some(kind) = grows(place)
                .map(Sym::new)
                .filter(|k| card_of_kind(net, q, *k) == card)
            else {
                continue;
            };
            let counters = sym!("mctr:{q}:{kind}");
            if t.is("trigger") && t.inputs.iter().any(|(p, _)| *p == counters) {
                self.feeds.entry(kind).or_default();
            } else if matches!(t.kind.as_str(), "count" | "static") {
                let step = by.constant().unwrap_or(0.0);
                let known = self.steps.entry(kind).or_insert(0.0);
                *known = pymax(*known, step);
            }
        }
    }
}
