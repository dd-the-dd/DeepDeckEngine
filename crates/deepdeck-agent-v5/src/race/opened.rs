//! The race with no card drawn at random: each transition out of a library is taken with its own probability, the likeliest
//! first, and what is not looked at keeps its probability with proven bounds.
//!
//! A draw is a chance node with one branch per class of cards that do the same here; a hidden hand is one too, its copies of a
//! class at a time (hypergeometric). A search is no chance: the card asked for is there or not. Two ways to the same position
//! are one position. What is opened next is where the most is still unknown: its probability times how far apart its bounds are.

use super::duel::{
    Begins, Brake, Card, Chance, Cost, Duel, Game, Mana, Player, Race, Stance, Table, spread,
};
use rustc_hash::FxHashMap;
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::rc::Rc;

/// Where a position stands: a hand still to be dealt, class by class, or a turn to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Deal { side: usize, class: usize },
    Turn(usize),
}

struct Node {
    chance: f64,
    /// How much of it each side may win at the very most.
    most: [f64; 2],
    /// None once opened.
    players: Option<Rc<[Player; 2]>>,
    next: Next,
    /// The cards already drawn in this turn, which is played again up to the next draw.
    drawn: Vec<u8>,
    opened: bool,
}

/// The cards of `drawn` in order, then nothing: `asked` keeps the next draw that is not told yet, as a chance node of its own.
struct Told<'a> {
    pools: [Vec<u8>; 2],
    drawn: &'a [u8],
    asked: Option<Vec<(u8, f64)>>,
}
impl Chance for Told<'_> {
    fn draw(&mut self, side: usize) -> Option<u8> {
        if self.asked.is_some() {
            return None; // (the rest of this turn is not read)
        }
        let pool = &mut self.pools[side];
        if let Some((card, rest)) = self.drawn.split_first() {
            pool[usize::from(*card)] -= 1;
            self.drawn = rest;
            return Some(*card);
        }
        let all: f64 = pool.iter().map(|n| f64::from(*n)).sum();
        if all > 0.0 {
            let each = pool.iter().enumerate().filter(|(_, n)| **n > 0);
            let each = each.map(|(c, n)| (c as u8, f64::from(*n) / all));
            self.asked = Some(each.collect());
        }
        None
    }
    fn take(&mut self, side: usize, card: u8) -> bool {
        let there = self.pools[side].get_mut(usize::from(card));
        there.filter(|n| **n > 0).map(|n| *n -= 1).is_some()
    }
    fn back(&mut self, side: usize, card: u8) {
        self.pools[side][usize::from(card)] += 1;
    }
}

struct Waiting(f64, usize);
impl PartialEq for Waiting {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Waiting {}
impl PartialOrd for Waiting {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Waiting {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0).then(other.1.cmp(&self.1))
    }
}

/// By card, the one that stands for its class: the first that does the same and that no line tells apart.
fn classes(table: &Table) -> (Table, Vec<u8>) {
    let mut table = table.clone();
    let named: Vec<bool> = (0..table.cards.len())
        .map(|c| {
            let c = c as u8;
            table.lines.iter().flat_map(|l| &l.needs).any(|n| {
                n.binned.contains(&c) || n.ways.iter().any(|w| w.card == c || w.finds == Some(c))
            })
        })
        .collect();
    // (a card that does nothing here is one with the others of its kind, whatever it costs)
    let nothing = |c: &Card| {
        *c == Card {
            cost: c.cost,
            stays: c.stays,
            slow: c.slow,
            ..Card::default()
        }
    };
    for (card, named) in table.cards.iter_mut().zip(&named) {
        if !named && nothing(card) {
            *card = Card {
                cost: Cost {
                    mana: u8::MAX,
                    ..Cost::default()
                },
                ..Card::default()
            };
        }
    }
    let first = (0..table.cards.len())
        .map(|i| {
            let same = |j: &usize| !named[*j] && table.cards[*j] == table.cards[i];
            let found = if named[i] { None } else { (0..i).find(same) };
            found.unwrap_or(i) as u8
        })
        .collect();
    (table, first)
}

fn ways(n: u64, k: u64) -> f64 {
    if k > n {
        return 0.0;
    }
    (0..k.min(n - k)).fold(1.0, |all, i| all * (n - i) as f64 / (i + 1) as f64)
}

/// Whether `q` can win at all in the `left` turns it still has, the other doing nothing: the most its cards could do, all paid
/// for and nothing blocked. False is a proof.
fn may_win(tables: [&Table; 2], players: &[Player; 2], q: usize, left: usize) -> bool {
    if left == 0 {
        return false;
    }
    let (table, me, it) = (tables[q], &players[q], &players[1 - q]);
    // (it may run out of cards, or pay its last life)
    let pays = |c: usize| {
        let card = &tables[1 - q].cards[c];
        card.cost.life > 0
            || card.gain < 0.0
            || card.makes.is_some_and(|m| m.life > 0)
            || card.mills > 0
    };
    let owns = |c: &usize| {
        let (seat, card) = (&it.seat, *c as u8);
        seat.pool.get(*c).is_some_and(|n| *n > 0)
            || seat.hand.contains(&card)
            || seat.top.contains(&card)
    };
    if it.seat.library <= left
        || it.seat.sources.iter().any(|s| s.life > 0)
        || (0..tables[1 - q].cards.len()).filter(owns).any(pays)
    {
        return true;
    }
    let pool = || {
        (0..table.cards.len()).filter(|c| {
            me.seat.pool.get(*c).is_some_and(|n| *n > 0) || me.seat.top.contains(&(*c as u8))
        })
    };
    let more = |c: &Card| c.draws > 0 || c.mills > 0;
    if me
        .seat
        .graveyard
        .iter()
        .any(|c| table.cards[usize::from(*c)].returns)
    {
        return true; // (not bounded here)
    }
    let held = || me.seat.hand.iter().map(|c| usize::from(*c));
    let there = me.seat.play.iter().map(|(c, _)| usize::from(*c));
    if there
        .chain(held())
        .chain(pool())
        .any(|c| table.cards[c].ability.is_some())
        || held().chain(pool()).any(|c| more(&table.cards[c]))
        || me.seat.hidden > 0
    {
        return true; // (not bounded here)
    }
    // the lines: more pieces missing than cards to come is a proof
    let line = table
        .lines
        .iter()
        .zip(&me.done)
        .enumerate()
        .any(|(i, (line, done))| {
            let closed = me.seat.locks.iter().any(|l| l.lines >> i & 1 == 1);
            !done && !closed && me.missing(line).len() <= left && {
                let found = |c: u8| me.seat.pool.get(usize::from(c)).is_some_and(|n| *n > 0);
                me.missing(line).iter().all(|n| {
                    let need = &line.needs[*n];
                    need.binned.iter().any(|c| found(*c))
                        || need.ways.iter().any(|w| {
                            found(w.card)
                                || me.seat.hand.contains(&w.card)
                                || me.seat.top.contains(&w.card)
                        })
                })
            }
        });
    if line {
        return true;
    }
    let turns = left as f64;
    let worth = |c: usize, turns: f64| {
        let card = &table.cards[c];
        card.burn + card.body.map_or(0.0, |b| b.power.max(0.0)) * turns
    };
    let board: f64 = me.seat.units.iter().map(|u| u.body.power.max(0.0)).sum();
    let hand: f64 = held().map(|c| worth(c, turns)).sum();
    let drawn: f64 = (0..left)
        .map(|t| {
            pool()
                .map(|c| worth(c, turns - t as f64))
                .fold(0.0, f64::max)
        })
        .sum();
    board * turns + hand + drawn >= it.seat.life
}

impl Player {
    fn write(&self, out: &mut Vec<u8>) {
        let seat = &self.seat;
        let number = |out: &mut Vec<u8>, x: f64| out.extend(x.to_bits().to_le_bytes());
        number(out, seat.life);
        let mut list = |cards: &[u8], order: bool| {
            let mut cards = cards.to_vec();
            if order {
                cards.sort_unstable();
            }
            out.push(cards.len() as u8);
            out.extend(cards);
        };
        list(&seat.hand, true);
        list(&seat.graveyard, true);
        list(&seat.top, false);
        list(&seat.pool, false);
        let mut play: Vec<(u8, usize)> = seat.play.clone();
        play.sort_unstable();
        out.push(play.len() as u8);
        out.extend(play.iter().flat_map(|(c, since)| [*c, *since as u8]));
        let mut units: Vec<Vec<u8>> = seat
            .units
            .iter()
            .map(|u| {
                let mut one = vec![
                    u.card.unwrap_or(u8::MAX),
                    u8::from(u.tapped),
                    u8::from(u.since >= self.turn),
                    u8::from(u.body.flies)
                        | u8::from(u.body.reaches) << 1
                        | u8::from(u.body.haste) << 2
                        | u8::from(u.body.apart) << 3,
                ];
                number(&mut one, u.body.power);
                number(&mut one, u.body.toughness);
                one
            })
            .collect();
        units.sort_unstable();
        out.push(units.len() as u8);
        out.extend(units.into_iter().flatten());
        let mut sources: Vec<[u8; 3]> = seat
            .sources
            .iter()
            .map(|s| [s.made, s.colours, s.life])
            .collect();
        sources.sort_unstable();
        out.push(sources.len() as u8);
        out.extend(sources.iter().flatten());
        // (what it left unspent pays for a counterspell in the other's turn)
        out.extend([self.mana.total, self.mana.free, self.mana.spent].map(|n| n.min(255) as u8));
        out.extend(self.mana.by);
        out.extend(self.mana.pips);
        out.extend([
            seat.library as u8,
            seat.hidden as u8,
            self.turn as u8,
            self.drops,
        ]);
        out.push(self.tied);
        out.extend(self.done.iter().map(|d| u8::from(*d)));
        out.extend(
            seat.locks
                .iter()
                .flat_map(|l| std::iter::once(u8::from(l.graveyard)).chain(l.lines.to_le_bytes())),
        );
    }
}

/// How a side that plays alone wins, turn by turn (`Duel::alone`).
#[derive(Clone, Debug, Default)]
pub struct Hazard {
    /// The chance to win on its turn t when it has not yet, over the draws looked at: an estimate as long as some are not.
    pub chances: Vec<f64>,
    /// The chance to win on its turn t, over the draws looked at: a lower bound.
    pub first: Vec<f64>,
    /// How much of the chance was looked at on each turn.
    pub reached: Vec<f64>,
    /// The chance not looked at that may still win: with it, `first` gives an upper bound.
    pub unseen: f64,
    pub plays: usize,
}

/// Two hazards told in turn, as if neither time depended on the other: (the leader first, the other first, neither). They add up
/// to 1.
pub fn in_turn(leads: &[f64], follows: &[f64]) -> (f64, f64, f64) {
    let (mut one, mut two, mut left) = (0.0, 0.0, 1.0);
    for t in 0..leads.len().max(follows.len()) {
        for (sum, h) in [(&mut one, leads), (&mut two, follows)] {
            let won = left * h.get(t).copied().unwrap_or(0.0);
            *sum += won;
            left -= won;
        }
    }
    (one, two, left)
}

/// The race of one pair of stances, `most` turns played at the most.
struct Opening<'a> {
    tables: [&'a Table; 2],
    /// By side, one card of each class that can be drawn, the most copies first.
    drawn: [Vec<u8>; 2],
    first: usize,
    begins: Begins,
    turns: usize,
    nodes: Vec<Node>,
    known: FxHashMap<Vec<u8>, usize>,
    /// By turn, the hands to deal first.
    queues: Vec<BinaryHeap<Waiting>>,
    race: Race,
    /// By side and turn: the life it took, and with what probability.
    taken: [Vec<Vec<(f64, f64)>>; 2],
    /// The only side that plays (`Duel::alone`).
    alone: Option<usize>,
    /// By turn of that side: how much of the chance was looked at there, nobody having won before.
    reached: Vec<f64>,
}

impl Opening<'_> {
    /// The turns a side still begins from this one on, counted by half turns.
    fn left(&self, half: usize, q: usize) -> usize {
        let all = 2 * self.turns;
        (half..all)
            .filter(|h| (h % 2 == 0) == (q == self.first))
            .count()
    }

    fn put(&mut self, chance: f64, players: [Player; 2], next: Next) {
        self.waits(chance, Rc::new(players), next, vec![]);
    }

    fn waits(&mut self, chance: f64, players: Rc<[Player; 2]>, next: Next, drawn: Vec<u8>) {
        let half = match next {
            Next::Turn(half) => half,
            Next::Deal { .. } => 0,
        };
        if half >= 2 * self.turns {
            self.race.open += chance;
            return;
        }
        let mut key = match next {
            Next::Turn(half) => vec![0, half as u8],
            Next::Deal { side, class } => vec![1, side as u8, class as u8],
        };
        players.iter().for_each(|p| p.write(&mut key));
        key.extend(&drawn);
        if let Some(at) = self.known.get(&key).copied()
            && !self.nodes[at].opened
        {
            self.nodes[at].chance += chance;
            self.wait(at);
            return;
        }
        let most = [0, 1].map(|q| {
            let left = self.left(half, q);
            let plays = self.alone.is_none_or(|one| one == q);
            f64::from(u8::from(plays && may_win(self.tables, &players, q, left)))
        });
        let at = self.nodes.len();
        self.nodes.push(Node {
            chance,
            most,
            players: Some(players),
            next,
            drawn,
            opened: false,
        });
        self.known.insert(key, at);
        if most == [0.0; 2] {
            self.nodes[at].opened = true;
            self.race.open += self.nodes[at].chance; // (nobody can: nothing to look at)
            self.passes(half, self.nodes[at].chance);
            self.nodes[at].chance = 0.0;
            // (another way to it comes back here as a new one)
            return;
        }
        self.wait(at);
    }

    /// The widest node of each turn in turn.
    fn next(&mut self, from: &mut usize) -> Option<Waiting> {
        let all = self.queues.len();
        for i in 0..all {
            let at = (*from + i) % all;
            if let Some(found) = self.queues[at].pop() {
                *from = at + 1;
                return Some(found);
            }
        }
        None
    }

    /// This much of the chance does not win from this half turn on.
    fn passes(&mut self, half: usize, chance: f64) {
        let Some(q) = self.alone else { return };
        for h in half..2 * self.turns {
            if (h % 2 == 0) == (q == self.first) {
                self.reached[h / 2] += chance;
            }
        }
    }

    fn wait(&mut self, at: usize) {
        let node = &self.nodes[at];
        let width = node.most[0] + node.most[1];
        // (one side alone is asked its chance turn by turn: each turn gets as much of the work as the others, or the later ones
        // would be read from nothing)
        let queue = match node.next {
            Next::Turn(half) if self.alone.is_some() => 1 + half / 2,
            _ => 0,
        };
        self.queues[queue].push(Waiting(node.chance * width, at));
    }

    /// One node opened: every branch out of it, with its probability.
    fn open(&mut self, at: usize) {
        self.nodes[at].opened = true;
        let (chance, next) = (self.nodes[at].chance, self.nodes[at].next);
        let players = self.nodes[at].players.take().expect("opened once");
        let drawn = std::mem::take(&mut self.nodes[at].drawn);
        match next {
            Next::Deal { side, class } => self.deal(chance, (*players).clone(), side, class),
            Next::Turn(half) => self.play(chance, players, half, &drawn),
        }
    }

    fn deal(&mut self, chance: f64, players: [Player; 2], side: usize, class: usize) {
        let seat = &players[side].seat;
        let hidden = seat.hidden as u64;
        let list = &self.drawn[side];
        if hidden == 0 || class >= list.len() {
            let mut players = players;
            players[side].seat.hidden = 0; // (cards nobody can name do nothing)
            let next = if side == 0 {
                Next::Deal { side: 1, class: 0 }
            } else {
                Next::Turn(0)
            };
            self.put(chance, players, next);
            return;
        }
        let card = list[class];
        let of = |c: &u8| u64::from(seat.pool[usize::from(*c)]);
        let copies = of(&card);
        // (the classes before this one are dealt)
        let rest: u64 = list[class + 1..].iter().map(of).sum();
        let all = ways(copies + rest, hidden);
        for k in 0..=copies.min(hidden) {
            let p = ways(copies, k) * ways(rest, hidden - k) / all;
            if p > 0.0 {
                let mut players = players.clone();
                let seat = &mut players[side].seat;
                seat.hidden -= k as usize;
                seat.pool[usize::from(card)] -= k as u8;
                seat.hand.extend((0..k).map(|_| card));
                self.put(
                    chance * p,
                    players,
                    Next::Deal {
                        side,
                        class: class + 1,
                    },
                );
            }
        }
    }

    fn play(&mut self, chance: f64, players: Rc<[Player; 2]>, half: usize, drawn: &[u8]) {
        let q = if half % 2 == 0 {
            self.first
        } else {
            1 - self.first
        };
        let begins = if half == 0 { self.begins } else { Begins::Turn };
        if self.alone.is_some_and(|one| one != q) {
            // (it untaps, blocks and counters)
            let mut players = (*players).clone();
            let it = &mut players[q];
            it.seat.units.iter_mut().for_each(|u| u.tapped = false);
            it.mana = Mana::of(&it.seat.sources);
            self.put(chance, players, Next::Turn(half + 1));
            return;
        }
        self.race.plays += 1;
        let mut game = Game {
            tables: self.tables,
            players: (*players).clone(),
            chance: Told {
                pools: [players[0].seat.pool.clone(), players[1].seat.pool.clone()],
                drawn,
                asked: None,
            },
            turns: self.turns,
            taken: [vec![], vec![]],
        };
        let won = game.turn(q, begins);
        let (mut after, told, taken) = (game.players, game.chance, game.taken);
        if let Some(asked) = told.asked {
            for (card, p) in asked {
                let mut more = drawn.to_vec();
                more.push(card);
                self.waits(chance * p, players.clone(), Next::Turn(half), more);
            }
            return;
        }
        if self.alone.is_some() {
            self.reached[half / 2] += chance;
        }
        self.taken[q][half / 2].push((taken[q].iter().sum(), chance));
        if let Some(winner) = won {
            self.race.first[winner][half / 2] += chance;
        } else {
            for (player, pool) in after.iter_mut().zip(told.pools) {
                player.seat.pool = pool;
            }
            self.put(chance, after, Next::Turn(half + 1));
        }
    }
}

impl Duel<'_> {
    /// The race with every draw at its own probability, `most` turns played at the most for each pair of stances; `until`: the
    /// width of the interval that is narrow enough. What is left is in `Race::unseen` and `Race::more`.
    pub fn opened(&self, most: usize, until: f64) -> Race {
        self.each_way(None, most, until).0
    }

    /// The race of `q` alone: the other side draws, casts and attacks nothing; what it has in play blocks and closes, and the
    /// counterspells it holds, its hidden hand dealt with exact probabilities, are cast at the first threat they can meet. A piece
    /// countered is lost: the line waits for another. All the lines of `q` are played from the same draws and the same mana, so a
    /// turn is won once, however many of them would do.
    pub fn alone(&self, q: usize, most: usize) -> Hazard {
        let o = 1 - q;
        let counters = |c: &Card| matches!(c.brake, Some(Brake::Counter { .. }));
        let sleeps = Table {
            cards: self.tables[o]
                .cards
                .iter()
                .map(|c| Card {
                    cost: if counters(c) { c.cost } else { Cost::default() },
                    brake: c.brake.filter(|_| counters(c)),
                    ..Card::default()
                })
                .collect(),
            lines: vec![],
        };
        let mut tables = self.tables;
        tables[o] = &sleeps;
        let seats = self.seats;
        let (race, reached) = Duel {
            tables,
            seats,
            ..*self
        }
        .each_way(Some(q), most, 0.0);
        let turns = race.first[q].iter().zip(&reached);
        let chances = turns
            .map(|(won, there)| if *there > 1e-12 { won / there } else { 0.0 })
            .collect();
        Hazard {
            chances,
            first: race.first[q].clone(),
            reached,
            unseen: race.more[q],
            plays: race.plays,
        }
    }

    fn each_way(&self, alone: Option<usize>, most: usize, until: f64) -> (Race, Vec<f64>) {
        let [mine, theirs] = self.tables.map(classes);
        let tables = [&mine.0, &theirs.0];
        let first = [&mine.1, &theirs.1];
        let seats = [0, 1].map(|s| {
            let mut seat = self.seats[s].clone();
            let one = |c: &mut u8| *c = first[s][usize::from(*c)];
            seat.hand.iter_mut().for_each(one);
            seat.graveyard.iter_mut().for_each(one);
            seat.top.iter_mut().for_each(one);
            seat.play.iter_mut().for_each(|(c, _)| one(c));
            seat.units
                .iter_mut()
                .filter_map(|u| u.card.as_mut())
                .for_each(one);
            let mut pool = vec![0u8; tables[s].cards.len()];
            for (c, n) in seat.pool.iter().enumerate() {
                pool[usize::from(first[s][c])] += n;
            }
            seat.pool = pool;
            seat
        });
        let drawn = [0, 1].map(|s| {
            let mut list: Vec<u8> = (0..seats[s].pool.len() as u8)
                .filter(|c| seats[s].pool[usize::from(*c)] > 0)
                .collect();
            list.sort_by_key(|c| std::cmp::Reverse(seats[s].pool[usize::from(*c)]));
            list
        });
        let mut reached = vec![];
        let mut way = |stances: [Stance; 2]| {
            let players = [0, 1].map(|q| Player {
                seat: seats[q].clone(),
                mana: Mana::of(&seats[q].ready),
                stance: stances[q],
                turn: 0,
                drops: 0,
                done: vec![false; tables[q].lines.len()],
                tied: 0,
            });
            let mut all = Opening {
                tables,
                drawn: drawn.clone(),
                first: self.first,
                begins: self.begins,
                turns: self.turns,
                nodes: vec![],
                known: FxHashMap::default(),
                queues: (0..=self.turns).map(|_| BinaryHeap::new()).collect(),
                race: Race {
                    first: [vec![0.0; self.turns], vec![0.0; self.turns]],
                    ..Race::default()
                },
                taken: [vec![vec![]; self.turns], vec![vec![]; self.turns]],
                alone,
                reached: vec![0.0; self.turns],
            };
            all.put(1.0, players, Next::Deal { side: 0, class: 0 });
            let mut looked = 0;
            let mut next = 0;
            while let Some(Waiting(_, at)) = all.next(&mut next) {
                if all.nodes[at].opened {
                    continue; // (it was put twice as more ways led to it)
                }
                all.open(at);
                looked += 1;
                if all.race.plays >= most || looked >= 8 * most {
                    break;
                }
                if until > 0.0 && looked % 32 == 0 && all.width() <= until {
                    break;
                }
            }
            for node in all.nodes.iter().filter(|n| !n.opened) {
                all.race.unseen += node.chance;
                for q in 0..2 {
                    all.race.more[q] += node.chance * node.most[q];
                }
            }
            all.race.speed = all.taken.map(|turns| {
                let seen = turns.into_iter().take_while(|seen| !seen.is_empty());
                seen.map(spread).collect()
            });
            reached = all.reached;
            all.race
        };
        if alone.is_some() {
            let race = way([Stance::Race; 2]);
            return (race, reached);
        }
        let way = std::cell::RefCell::new(way);
        let race = self.chosen(|stances| Some((way.borrow_mut())(stances)));
        (race.unwrap_or_default(), vec![])
    }
}

impl Opening<'_> {
    fn width(&self) -> f64 {
        let waiting = self.nodes.iter().filter(|n| !n.opened);
        waiting.map(|n| n.chance * (n.most[0] + n.most[1])).sum()
    }
}
