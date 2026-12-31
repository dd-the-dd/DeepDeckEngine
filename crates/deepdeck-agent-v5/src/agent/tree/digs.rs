//! A repetition played on without weighing each of its moves again: "this round trip until one of these cards has come", or a
//! line that wins. Each move and each answer is made through the Engine as any other. Before each of my moves the rest is
//! played in the net from the position the Engine shows: once it is not there any more (what they answered changes it, a piece
//! is gone), the repetition is over and the position is weighed as any other. Once a card looked for has come, what it wins
//! with is played the same way.

use super::optional::{Performed, pay_or_not, paying, resolving, yes_and_no};
use super::{Deals, REPEAT_SHARE, Timed, V5, may_answer, waits};
use crate::agent::adversary::{Fit, fits_targets};
use crate::agent::decision::{Action, Decision, attempt, text};
use crate::agent::planner::{meet, names};
use crate::agent::stack::read_stack;
use crate::agent::value::{TreeAgent, me};
use crate::search::debts::on_scale;
use crate::search::digs::{Found, dig, dig_round, played_through, wins_through, won_with};
use crate::search::repeats::{
    Effort, Growing, Played, grown, move_at, of_mana, played_as_is, plays_on, round as round_of,
    wins_on,
};
use crate::search::scenarios::{Choice, Line};
use crate::search::step::Step;
use crate::search::turn_tree::TurnTree;
use deepdeck_net::pynum::{first_max, round_to};
use deepdeck_net::stop::catching;
use deepdeck_net::{Ir, Live, Map, Marking, Set, Sym, Transition, ir, sym};
use std::rc::Rc;
use std::sync::Arc;

/// The part of a decision's time for what a round trip that draws may lead to, once there is one.
const DIG_SHARE: f64 = 0.25;
/// The part of a decision's time for the win a card that has come gives, when the line it was looked for with is not there.
const COME_SHARE: f64 = 0.5;
/// The moves of a repetition their answers are asked for: every later one is one of these again.
const ANSWERED: usize = 12;

/// A card looked for.
#[derive(Clone, Debug)]
struct Wanted {
    /// Its copies in my library as the repetition began, and the last round it may come in.
    there: f64,
    last: usize,
    /// What wins once it has come and the round is over.
    line: Vec<Played>,
}

/// How often their hidden cards hold an answer: counted over every hand they may have, none is drawn. `answers` says whether
/// they answer with these cards beside what is known of them. An answer that takes three hidden cards or more is not seen.
fn stopped(deals: &Deals, answers: &dyn Fn(&[Sym]) -> bool) -> f64 {
    if answers(&[]) {
        return 1.0;
    }
    let mut known: Map<Vec<Sym>, bool> = Map::default();
    let mut asked = |hand: Vec<Sym>| *known.entry(hand.clone()).or_insert_with(|| answers(&hand));
    let (mut all, mut held) = (0.0, 0.0);
    for (pool, weight) in deals.pools.iter().zip(&deals.weights) {
        let mut copies: Map<Sym, usize> = Map::default();
        for card in pool {
            *copies.entry(*card).or_default() += 1;
        }
        let mut quiet: Vec<(Sym, usize)> = vec![];
        for (card, n) in &copies {
            if !asked(vec![*card]) {
                quiet.push((*card, *n));
            }
        }
        quiet.sort_unstable();
        // two cards that answer together (one given up for the other)
        let every = quiet
            .iter()
            .flat_map(|(card, n)| vec![*card; (*n).min(2)])
            .collect::<Vec<Sym>>();
        let mut pairs: Vec<(usize, usize)> = vec![];
        if deals.hidden > 1 && asked(every) {
            for i in 0..quiet.len() {
                for j in i..quiet.len() {
                    if (i != j || quiet[i].1 > 1) && asked(vec![quiet[i].0, quiet[j].0]) {
                        pairs.push((i, j));
                    }
                }
            }
        }
        let size = usize::try_from(deals.hidden).unwrap_or(0).min(pool.len());
        let counts: Vec<usize> = quiet.iter().map(|(_, n)| *n).collect();
        let hands = |ways: &[f64]| ways.get(size).copied().unwrap_or(0.0);
        let none = hands(&without(&counts, &pairs)) / hands(&chosen(pool.len()));
        held += weight * (1.0 - none);
        all += weight;
    }
    if all > 0.0 { held / all } else { 0.0 }
}

/// The ways to take 0, 1, 2... cards among `n`.
fn chosen(n: usize) -> Vec<f64> {
    let mut ways = vec![1.0];
    for k in 0..n {
        ways.push(ways[k] * (n - k) as f64 / (k + 1) as f64);
    }
    ways
}

/// The ways to take 0, 1, 2... cards of these kinds, so many of each, none of these pairs taken together.
fn without(copies: &[usize], pairs: &[(usize, usize)]) -> Vec<f64> {
    let Some((first, _)) = pairs.first() else {
        return chosen(copies.iter().sum());
    };
    let first = *first;
    let gone = |pairs: &[(usize, usize)], card: usize| -> Vec<(usize, usize)> {
        let left = pairs.iter().filter(|(i, j)| *i != card && *j != card);
        left.copied().collect()
    };
    // none of the first card of the pair, or some of it and none of those it answers with
    let mut left = copies.to_vec();
    left[first] = 0;
    let mut ways = without(&left, &gone(pairs, first));
    let mut most = copies[first];
    let mut kept = gone(pairs, first);
    for (i, j) in pairs.iter().filter(|(i, j)| *i == first || *j == first) {
        if i == j {
            most = 1;
        } else {
            let other = if *i == first { *j } else { *i };
            left[other] = 0;
            kept = gone(&kept, other);
        }
    }
    let (rest, own) = (without(&left, &kept), chosen(copies[first]));
    for taken in 1..=most.min(copies[first]) {
        for (n, some) in rest.iter().enumerate() {
            if ways.len() <= n + taken {
                ways.resize(n + taken + 1, 0.0);
            }
            ways[n + taken] += own[taken] * some;
        }
    }
    ways
}

/// The first move of a line, the mana made for it apart.
fn first_move(net: &Live, line: &Line) -> Option<Sym> {
    let mut steps = line.steps.iter().map(|step| step.transition);
    steps.find(|id| !net.transitions.need(*id).is("mana"))
}

/// The position once a trigger of the move being made has resolved with the answer the repetition has for it. None when the
/// object is no such trigger.
fn answers_of(net: &Live, m: &Marking, on: &Transition, script: &Script) -> Option<Marking> {
    if !on.is("trigger") {
        return None;
    }
    let mut waits = on.inputs.iter().map(|(p, _)| *p);
    let waits = waits.find(|p| p.starts_with("trig:"))?;
    let ways = script.answers.iter().map(|id| net.transitions.need(*id));
    let ways: Vec<Arc<Transition>> = ways.collect();
    let at = (ways.iter()).position(|t| t.is("trigger") && t.takes(waits))?;
    // (with what it asks in its turn, up to the next trigger: the cards it draws)
    let rest = (ways[at + 1..].iter()).take_while(|t| !t.is("trigger") && !t.is("activate"));
    let said: Played = [&ways[at]].into_iter().chain(rest).map(|t| t.id).collect();
    let there = m.with(waits, m.at(waits) + 1.0);
    plays_on(net, &there, me(), &said)
}

/// What the moves of a repetition are for.
#[derive(Clone, Debug)]
enum Aim {
    /// The line wins once it is played to its end; with a card of my hand, the rest of it not looked at.
    Win { kept: Option<Sym> },
    /// The line is played to its end for what it leaves, so many times round.
    Gain { rounds: usize },
    /// The moves from `trip` on are made again until one of these cards has come.
    Card {
        trip: usize,
        drawn: usize,
        wanted: Map<Sym, Wanted>,
        chance: f64,
    },
}

/// A repetition: what is played, move after move, with the answers to what each asks.
#[derive(Clone, Debug)]
pub struct Script {
    label: Sym,
    turn: i64,
    moves: Vec<Played>,
    aim: Aim,
    /// The next move, the rounds begun, and the answers of the move being made.
    at: usize,
    round: usize,
    answers: Played,
}

/// A repetition, the line it begins with, and how often it wins.
pub(super) struct Repetition {
    pub won: f64,
    line: Line,
    script: Script,
}

impl Script {
    pub(super) fn repeated(decision: &Decision, label: Sym, moves: Vec<Played>) -> Self {
        Self::new(decision, label, moves, Aim::Win { kept: None })
    }

    fn new(decision: &Decision, label: Sym, moves: Vec<Played>, aim: Aim) -> Self {
        Self {
            label,
            turn: decision.game.turn(),
            moves,
            aim,
            at: 0,
            round: 1,
            answers: vec![],
        }
    }

    /// A line that wins once what is under way has resolved, with these answers.
    pub(super) fn under_way(
        decision: &Decision,
        label: Sym,
        moves: Vec<Played>,
        answers: Played,
    ) -> Self {
        let mut script = Self::repeated(decision, label, moves);
        script.answers = answers;
        script
    }

    /// The move of mine still to make while the triggers of the last one wait: it is made over them.
    fn over(&self, net: &Live) -> Option<usize> {
        let mut answers = self.answers.iter();
        answers.position(|id| net.transitions.need(*id).is("activate"))
    }

    /// The same, so many of its moves made.
    fn from(&self, net: &Live, at: usize) -> Self {
        let mut script = self.clone();
        for _ in 0..at {
            script.moves_on(net);
        }
        script
    }

    /// Its next move is made, or only the mana `floated` for it.
    fn goes_on(&mut self, net: &Live, floated: Option<Sym>) {
        let made = floated.and_then(|mana| {
            let next = self.moves.get(self.at)?;
            next.iter().position(|id| *id == mana)
        });
        match made {
            Some(at) => {
                self.moves[self.at].remove(at);
            }
            None => self.moves_on(net),
        }
    }

    /// Its next move is made: the one after it is next.
    fn moves_on(&mut self, net: &Live) {
        let made = &self.moves[self.at];
        let at = move_at(net, made).map_or(made.len(), |at| at + 1);
        self.answers = made[at..].to_vec();
        self.at += 1;
        if let Aim::Card { trip, .. } = self.aim
            && self.at == self.moves.len()
        {
            self.at = trip;
            self.round += 1;
        }
    }

    /// Whether the rest of it is there in this position.
    fn holds(&self, net: &Live, m: &Marking) -> bool {
        let round = &dig_round(net, me());
        match &self.aim {
            Aim::Win { kept } => {
                let rest = &self.moves[self.at..];
                wins_on(net, m, me(), rest) || wins_through(net, m, me(), rest, round, *kept)
            }
            Aim::Gain { .. } => {
                let whole = &round_of(net, me(), &of_mana);
                let rest = &self.moves[self.at..];
                played_as_is(net, m, me(), rest, whole).is_some()
            }
            Aim::Card { trip, wanted, .. } => {
                let last = wanted.values().map(|card| card.last).max();
                let rest = &self.moves[self.at..];
                last.is_some_and(|last| self.round <= last || self.at > *trip)
                    && played_through(net, m, me(), rest, round, None).is_some()
            }
        }
    }

    /// The card looked for that has come.
    fn come(&self, m: &Marking) -> Option<Sym> {
        let Aim::Card { wanted, .. } = &self.aim else {
            return None;
        };
        let gone = |card: &Sym, there: f64| m.at(sym!("lib:me:{card}")) < there;
        let mut come = wanted
            .iter()
            .filter(|(card, wanted)| gone(card, wanted.there));
        come.next().map(|(card, _)| *card)
    }

    /// What it is, for the record of the decision.
    fn told(&self, m: &Marking) -> Ir {
        match &self.aim {
            Aim::Win { kept } => ir!({
                "goal": "win", "with": Ir::from(*kept),
                "move": self.at as i64, "of": self.moves.len() as i64
            }),
            Aim::Gain { rounds } => ir!({
                "goal": "gain", "rounds": *rounds as i64,
                "move": self.at as i64, "of": self.moves.len() as i64
            }),
            Aim::Card {
                trip,
                drawn,
                wanted,
                chance,
            } => ir!({
                "goal": "find", "cards": Ir::list(wanted.keys().map(|card| Ir::Str(*card)).collect::<Vec<Ir>>()),
                "round": self.round as i64, "moves": (self.moves.len() - trip) as i64,
                "drawnEachRound": *drawn as i64, "library": m.at(Sym::new("lib:me")),
                "chance": round_to(*chance, 4)
            }),
        }
    }
}

impl TreeAgent {
    /// The round trips that leave something more each time, as lines like the others: each played as many times as it can be, and
    /// as few as leave as good a position. What they are worth is said by the playouts, from the position they lead to.
    pub(super) fn grown_lines(
        &self,
        decision: &Decision,
        tree: &TurnTree,
        root: &Marking,
        found: &[Growing],
        idle: f64,
    ) -> Vec<Line> {
        let mut out = vec![];
        let until = self.now() + REPEAT_SHARE * self.left().max(0.0);
        let more = || self.counted.is_some() || self.now() < until;
        tree.compte(root);
        let _timed = Timed(&*tree.e);
        tree.e.deadline.set(None);
        // (None: the position is not read)
        let read = |m: &Marking| catching(|| on_scale(tree.acquis(root, m, me()))).ok();
        let Some(here) = read(root) else {
            return out;
        };
        let worth = |m: &Marking| read(m).unwrap_or(f64::NEG_INFINITY);
        for growing in found {
            let most = Effort::default().moves / growing.trip.len().max(1);
            let ends = grown(&tree.net, root, me(), growing, most, &more);
            let Some(last) = ends.len().checked_sub(1) else {
                continue;
            };
            // (the times round looked at: each twice the one before, and the last)
            let mut looked: Vec<usize> = (0..)
                .map(|k| (1 << k) - 1)
                .take_while(|at| *at < last)
                .collect();
            looked.push(last);
            let values: Vec<f64> = looked.iter().map(|at| worth(&ends[*at])).collect();
            let best = first_max(values.iter().copied(), |v| *v).unwrap_or(here);
            let fewest = values.iter().position(|v| *v >= best).unwrap_or(0);
            let mut chosen = vec![(looked[fewest], values[fewest])];
            if looked[fewest] != last {
                chosen.push((last, *values.last().expect("the last one is looked at")));
            }
            for (at, value) in chosen.into_iter().filter(|(_, value)| value.is_finite()) {
                let trips = std::iter::repeat_n(&growing.trip, at + 1).flatten();
                let moves: Vec<Played> = growing.before.iter().chain(trips).cloned().collect();
                let steps: Vec<Step> = moves.iter().flatten().map(|id| Step::new(*id)).collect();
                let first = moves
                    .first()
                    .and_then(|first| first.get(move_at(&tree.net, first)?));
                let Some(first) = first else {
                    continue;
                };
                let rounds = at + 1;
                let label = sym!(
                    "{}, {rounds} times round",
                    tree.net.transitions.need(*first).label
                );
                let line = Line {
                    value: idle + value - here,
                    plays: moves.len() as i64,
                    ..Line::new(steps, ends[at].clone(), label)
                };
                self.count("growing.found");
                let script = Script::new(decision, label, moves, Aim::Gain { rounds });
                self.scripts.borrow_mut().push(script);
                out.push(line);
            }
        }
        out
    }

    /// Whether this line is a repetition for what it leaves: it is weighed beside the lines that begin with the same move.
    pub(super) fn grows(&self, line: &Line) -> bool {
        let scripts = self.scripts.borrow();
        let gains = |script: &&Script| matches!(script.aim, Aim::Gain { .. });
        scripts
            .iter()
            .filter(gains)
            .any(|script| script.label == line.label)
    }

    /// What a round trip that draws leads to from here, looked for with a part of the time of its own.
    pub(super) fn dig_found(
        &self,
        decision: &Decision,
        tree: &TurnTree,
        root: &Marking,
    ) -> Option<Found> {
        if !decision.is("priority") || decision.game.raw.get("stack").truthy() {
            return None;
        }
        let left = self.left();
        let begins = self.now();
        let in_time = |share: f64| self.counted.is_some() || self.now() < begins + share * left;
        let found = dig(
            &tree.net,
            root,
            me(),
            Effort::default(),
            &|| in_time(REPEAT_SHARE),
            &|| in_time(DIG_SHARE),
        );
        match &found {
            Some(Found::Now(..)) => self.count("dig.wins"),
            Some(Found::Dig(_)) => self.count("dig.found"),
            None => {}
        }
        found
    }

    /// The repetition there is from here, and how often it wins: as often as the card looked for comes over every order of the
    /// library (1 when it does in all of them) and as they hold no answer to a move of it, over every hand they may have. No
    /// game is played out for it. None when there is none, or the Engine does not offer its first move.
    pub(super) fn repetition(
        &self,
        found: Option<Found>,
        tree: &TurnTree,
        root: &Rc<Marking>,
        decision: &Decision,
    ) -> Option<Repetition> {
        let net = &tree.net;
        // (one that wins with what is there comes before one that has to find a card)
        let wins = |script: &&Script| matches!(script.aim, Aim::Win { kept: None });
        let there = self.scripts.borrow().iter().find(wins).cloned();
        let found = match (there, found) {
            (Some(script), _) => Err(script.moves),
            (None, Some(found)) => Ok(found),
            (None, None) => return None,
        };
        let whole = found.is_err();
        let (moves, kept, chance, aim, what) = match found {
            Err(moves) => {
                let what = Sym::new("until they have lost");
                (moves, None, 1.0, Aim::Win { kept: None }, what)
            }
            Ok(found) => match found {
                Found::Now(card, line) => {
                    let aim = Aim::Win { kept: card };
                    let with = card.map_or_else(String::new, |card| format!(", with {card}"));
                    (
                        line.line,
                        card,
                        1.0,
                        aim,
                        sym!("until they have lost{with}"),
                    )
                }
                Found::Dig(dig) => {
                    let wanted: Map<Sym, Wanted> = dig
                        .wanted
                        .into_iter()
                        .map(|(card, (last, line))| {
                            let there = root.at(sym!("lib:me:{card}"));
                            (card, Wanted { there, last, line })
                        })
                        .collect();
                    let cards: Vec<&str> = wanted.keys().map(|card| card.as_str()).collect();
                    let what = sym!("again until {} has come", cards.join(" or "));
                    let aim = Aim::Card {
                        trip: dig.before.len(),
                        drawn: dig.drawn,
                        wanted,
                        chance: dig.chance,
                    };
                    let moves = dig
                        .before
                        .into_iter()
                        .chain(dig.trip)
                        .collect::<Vec<Played>>();
                    (moves, None, dig.chance, aim, what)
                }
            },
        };
        let first = moves.first()?;
        let made: Vec<Step> = first[..=move_at(net, first)?]
            .iter()
            .map(|id| Step::new(*id))
            .collect();
        let first = net.transitions.need(made.last()?.transition);
        let mut after = (**root).clone();
        for step in &made {
            after = net.settle(&net.try_fire(&after, &net.transitions.need(step.transition))?);
        }
        let mine = if whole {
            (**root).clone()
        } else {
            crate::search::digs::veiled((**root).clone(), me(), kept)
        };
        let deals = self.deals(decision, root);
        let label = sym!("{}, {what}", first.label);
        let script = Script::new(decision, label, moves, aim);
        let asked = &script.moves[..script.moves.len().min(ANSWERED)];
        let stopped = attempt(|| {
            stopped(&deals, &|hand| {
                let mut cards = Marking::new();
                for card in hand {
                    cards.add(sym!("hand:opponent:{card}"), 1.0);
                }
                let (m, _) = tree.melange(&mine, &(cards, Map::default()));
                tree.repond(&m, asked, root, &|m, at| {
                    let still = script.from(net, at).holds(net, m);
                    if !still {
                        self.count("dig.restGone");
                    }
                    still
                })
            })
        })
        .unwrap_or_else(|error| {
            self.note(error);
            1.0
        });
        let won = chance * (1.0 - stopped);
        for (what, is) in [
            ("dig.mayNotCome", chance < 1.0),
            ("dig.mayBeStopped", stopped > 0.0),
            ("dig.isStopped", stopped >= 1.0),
        ] {
            if is {
                self.count(what);
            }
        }
        let line = Line {
            value: won,
            plays: 1,
            weighed: true,
            ..Line::new(made, after, label)
        };
        if self.move_of(decision, net, &line).is_none() {
            self.count("dig.notOffered");
            return None;
        }
        Some(Repetition { won, line, script })
    }

    /// `choice` with the repetition as its best line, when it is worth more: when it does not win, it is worth no more than
    /// waiting. One that always wins comes before all that is not proved, and one that begins with the very move of the best line
    /// before that line: the move is the same, and what follows it is told to the end.
    pub(super) fn dug_for(
        &self,
        mut choice: Choice,
        found: Option<&Repetition>,
        net: &Live,
    ) -> Choice {
        let Some(Repetition { won, line, script }) = found else {
            return choice;
        };
        let waiting = choice.lines.iter().filter(|li| waits(net, li));
        let waiting = first_max(waiting.map(|li| li.value), |v| *v).unwrap_or(choice.standing);
        let value = won + (1.0 - won) * waiting.min(1.0);
        let first = script
            .moves
            .first()
            .and_then(|played| played.get(move_at(net, played)?));
        let same = |best: &Line| *won > 0.0 && first_move(net, best) == first.copied();
        let better = |best: &Line| {
            best.value >= value && (best.sure || *won < 1.0) && (best.sure || !same(best))
        };
        if choice.best.as_ref().is_some_and(better) {
            self.count("dig.notBest");
            return choice;
        }
        let line = Line {
            value,
            ..line.clone()
        };
        self.scripts.borrow_mut().push(script.clone());
        choice.lines.push(line.clone());
        choice.best = Some(line);
        choice
    }

    /// The line chosen is a repetition: it is played on from its first move.
    /// Another line that begins with the first move of a repetition that wins is played as that repetition: the move is the same,
    /// and what follows it is told to the end.
    pub(super) fn begins_script(&self, net: &Live, played: Option<&Line>) {
        let found = std::mem::take(&mut *self.scripts.borrow_mut());
        let first = played.and_then(|line| first_move(net, line));
        let chosen = |script: &Script| played.is_some_and(|line| line.label == script.label);
        let same = |script: &Script| {
            let begins = script
                .moves
                .first()
                .and_then(|played| played.get(move_at(net, played)?));
            matches!(script.aim, Aim::Win { .. }) && begins.copied() == first
        };
        let at = found.iter().position(chosen);
        let at = at.or_else(|| found.iter().position(same));
        let mut held = at.and_then(|at| found.into_iter().nth(at));
        if let Some(script) = &mut held {
            self.count("script.begun");
            script.goes_on(net, self.floated.get());
        }
        *self.script.borrow_mut() = held;
    }

    /// The next move of the repetition being played, or the answer it has for this question. None: it has none.
    pub(super) fn script_goes_on(&self, decision: &Decision) -> Option<Ir> {
        let script = self.script.borrow().clone()?;
        let ends = |why: &str| {
            self.count(&format!("script.{why}"));
            *self.script.borrow_mut() = None;
            None
        };
        if decision.game.turn() != script.turn {
            return ends("turned");
        }
        if decision.is("resolutionChoice") {
            return attempt(|| self.scripted(decision, &script)).unwrap_or_else(|error| {
                self.note(error);
                None
            });
        }
        if !decision.is("priority") {
            return None;
        }
        if let Some(top) = decision.game.stack().last() {
            if top.get("controller").py_str() != decision.player_id.as_str() {
                let stands = attempt(|| self.stands(decision, &script));
                if !stands.is_ok_and(|stands| stands) {
                    return ends("answered"); // (what they did changes it: it is weighed)
                }
                self.count("script.stands");
            } else if let Some(made) = self.over_triggers(decision, &script) {
                return Some(made);
            }
            let passing = decision.first("passPriority")?;
            self.count("script.waits");
            self.tells(decision, &script, passing.label(), &Marking::new());
            return Some(decision.choose(&passing));
        }
        let mut script = script;
        let read = attempt(|| {
            let seat = self.seat(decision).ok()?;
            let m = &seat.marking;
            if let Some(card) = script.come(m) {
                let Some(won) = self.won_now(decision, &seat.net, m, &script, card) else {
                    return Some(Err(format!("come.{card}")));
                };
                self.count("script.found");
                script = won;
            }
            let holds = script.at < script.moves.len() && script.holds(&seat.net, m);
            if !holds {
                return Some(Err("gone".to_owned()));
            }
            let made = &script.moves[script.at];
            let made = &made[..=move_at(&seat.net, made)?];
            let steps: Vec<Step> = made.iter().map(|id| Step::new(*id)).collect();
            let actions = self.offered(decision, &seat.net, &steps);
            let actions = actions.filter(|a| !a.is_empty());
            Some(match actions {
                Some(actions) => {
                    script.goes_on(&seat.net, self.floated.get());
                    Ok((actions, m.clone()))
                }
                None => Err("notOffered".to_owned()),
            })
        });
        let (actions, m) = match read {
            Ok(Some(Ok(found))) => found,
            Ok(Some(Err(why))) => return ends(&why),
            Ok(None) => return ends("noNet"),
            Err(error) => {
                self.note(error);
                return ends("error");
            }
        };
        self.tells(decision, &script, actions[0].label(), &m);
        *self.script.borrow_mut() = Some(script);
        *self.plan.borrow_mut() = None;
        *self.performed.borrow_mut() = None;
        self.count("script.played");
        Some(decision.choose(&actions[0]))
    }

    /// The move the repetition makes while my triggers wait, once nothing else of mine does.
    fn over_triggers(&self, decision: &Decision, script: &Script) -> Option<Ir> {
        let mut stack = decision.game.stack().into_iter();
        if script.answers.is_empty() || !stack.all(|o| *o.get("abilityKind") == *"triggeredAbility")
        {
            return None;
        }
        let seat = self.seat(&decision.answering(may_answer(decision))).ok()?;
        let at = script.over(&seat.net)?;
        let step = Step::new(script.answers[at]);
        let actions = self.offered(decision, &seat.net, &[step]);
        // (not offered yet: a trigger over the others has first to untap what it taps)
        let action = actions.and_then(|found| found.into_iter().next())?;
        let mut script = script.clone();
        script.answers.remove(at);
        self.count("script.over");
        self.tells(decision, &script, action.label(), &seat.marking);
        *self.script.borrow_mut() = Some(script);
        Some(decision.choose(&action))
    }

    /// The win a card that has come gives: the line it was looked for with, at once or once the round is over, or the one found
    /// from this position.
    fn won_now(
        &self,
        decision: &Decision,
        net: &Live,
        m: &Marking,
        script: &Script,
        card: Sym,
    ) -> Option<Script> {
        let Aim::Card { trip, wanted, .. } = &script.aim else {
            return None;
        };
        let line = &wanted.get(&card)?.line;
        let kept = Some(card);
        let round = &dig_round(net, me());
        let over: &[Played] = if script.at > *trip {
            &script.moves[script.at..]
        } else {
            &[]
        };
        let after: Vec<Played> = over.iter().chain(line).cloned().collect();
        let known = [line, &after];
        let mut known = known.into_iter();
        let found = known
            .find(|line| wins_through(net, m, me(), line, round, kept))
            .cloned();
        let found = found.or_else(|| {
            let until = self.now() + COME_SHARE * self.left();
            let more = || self.counted.is_some() || self.now() < until;
            won_with(net, m, me(), card, Effort::default(), &more).map(|won| won.line)
        })?;
        let first = found.first()?;
        let first = net.transitions.need(first[move_at(net, first)?]).label;
        let label = sym!("{first}, until they have lost, with {card}");
        Some(Script::new(decision, label, found, Aim::Win { kept }))
    }

    /// Whether the rest of the repetition is there once the whole stack has resolved: what they put on it, then what is mine
    /// under it, my move with the answers it has. False when something of it is not read.
    fn stands(&self, decision: &Decision, script: &Script) -> bool {
        let bare = decision.answering(may_answer(decision));
        let Ok(seat) = self.seat(&bare) else {
            return false;
        };
        let tree = self.turn_tree(&seat, decision);
        let root = Rc::new(seat.marking.clone());
        tree.compte(&root);
        tree.c.borrow_mut().clear();
        let end = catching(|| {
            let _timed = Timed(&*tree.e);
            tree.e.sides.begins(self.counted.is_none());
            let until = self.now() + REPEAT_SHARE * self.left().max(0.0);
            tree.e.deadline.set(Some(until));
            let raw = &decision.game.raw;
            let mut objects = read_stack(&tree, &root, raw, decision.player_id, &|what| {
                self.count(what)
            })?;
            let mut m = (*root).clone();
            while !objects.is_empty() {
                if objects[0].side == me()
                    && let Some(after) = answers_of(&tree.net, &m, objects[0].obj.coup(), script)
                {
                    objects.remove(0);
                    m = after;
                    continue;
                }
                let all: Vec<_> = objects.iter().map(|o| &*o.obj).collect();
                let (after, countered) = tree.premier(&m, &all);
                m = after;
                let resolved = objects[0].clone();
                if let Some(countered) = countered {
                    objects.remove(countered);
                }
                objects.remove(0);
                if resolved.side == me() && !resolved.obj.coup().is("trigger") {
                    m = plays_on(&tree.net, &m, me(), &script.answers)?;
                }
            }
            Some(m)
        });
        let Some(m) = end.ok().flatten() else {
            self.count("stands.unread");
            return false;
        };
        let m = self.once_empty(decision, &seat, m);
        let over = script.over(&tree.net).is_some(); // (a move of it was to be made over them)
        let stands = !over && (script.come(&m).is_some() || script.holds(&tree.net, &m));
        if !stands {
            self.count("stands.gone");
        }
        stands
    }

    fn tells(&self, decision: &Decision, script: &Script, choice: Sym, m: &Marking) {
        self.say(
            decision,
            choice,
            format!("{choice}: {}.", script.label),
            ir!({"model": V5, "repetition": script.told(m)}),
        );
    }

    /// The answer the move being made has for what an ability of mine asks as it is put on the stack or resolves.
    fn scripted(&self, decision: &Decision, script: &Script) -> Option<Ir> {
        let asked = decision.request_id;
        let actions = decision.actions();
        if asked.starts_with("triggerOrder:") {
            let given = actions.first()?; // (each was read by itself: any order)
            self.tells(decision, script, given.label(), &Marking::new());
            return Some(decision.choose(given));
        }
        let card = names(Some(text(
            decision
                .raw()
                .get("sourceCard")
                .get("definition")
                .get("name"),
        )));
        let seat = self.seat(&decision.bare()).ok()?;
        let net = &seat.net;
        let ways: Vec<Arc<Transition>> = script
            .answers
            .iter()
            .map(|id| net.transitions.need(*id))
            .filter(|t| t.is("trigger") && meet(&card, &names(t.card)))
            .collect();
        if asked.starts_with("triggerTargets:") {
            let fit = |wanted: Fit| {
                let fits = |a: &&Action| {
                    let mut ways = ways.iter();
                    ways.any(|way| fits_targets(decision, net, way, a) == wanted)
                };
                actions.iter().find(fits)
            };
            let aimed = fit(Fit::Exact).or_else(|| fit(Fit::ByName))?;
            self.count("script.aimed");
            self.tells(decision, script, aimed.label(), &Marking::new());
            return Some(decision.choose(aimed));
        }
        let pays = decision.request_id.starts_with("optionalPayment:");
        let (yes, no) = if pays {
            pay_or_not(&actions)
        } else {
            yes_and_no(&actions)
        }?;
        let way = ways.first()?;
        if way.told("declined").truthy() {
            self.count("script.declined");
            self.tells(decision, script, no.label(), &Marking::new());
            return Some(decision.choose(no));
        }
        let taken = paying(decision, &actions, way)
            .or_else(|| self.given_away(decision, script, &seat.marking, &actions))
            .unwrap_or(yes);
        *self.performed.borrow_mut() = resolving(decision).map(|stack| Performed {
            stack,
            way: way.clone(),
        });
        self.count("script.performed");
        self.tells(decision, script, taken.label(), &Marking::new());
        Some(decision.choose(taken))
    }

    /// Of the cards that may be discarded for it, none the repetition is for: the one that leaves the best position.
    fn given_away<'a>(
        &self,
        decision: &Decision,
        script: &Script,
        m: &Marking,
        actions: &'a [Action],
    ) -> Option<&'a Action> {
        let kept: Set<Sym> = match &script.aim {
            Aim::Win { kept } => kept.iter().copied().collect(),
            Aim::Gain { .. } => Set::default(),
            Aim::Card { wanted, .. } => wanted.keys().copied().collect(),
        };
        let kept: Vec<Set<Sym>> = kept.iter().map(|card| names(Some(*card))).collect();
        let seat = self.seat(&decision.bare()).ok()?;
        let tree = self.turn_tree(&seat, decision);
        let root = Rc::new(m.clone());
        let options: Vec<(&Action, bool, f64)> = actions
            .iter()
            .filter_map(|action| {
                let id = action.decisions().get("costDiscardCard").sym()?;
                let card = names(Some(decision.game.card(Some(id))?.name()));
                let is = |p: Sym| {
                    let held = p.strip_prefix("hand:me:").map(Sym::new);
                    held.is_some_and(|held| meet(&card, &names(Some(held))))
                };
                let (place, _) = m.iter().find(|(p, _)| is(*p))?;
                let name = place.strip_prefix("hand:me:")?;
                let mut after = m.clone();
                for (p, n) in [
                    (place, -1.0),
                    (Sym::new("hand:me"), -1.0),
                    (sym!("gy:me:{name}"), 1.0),
                    (Sym::new("gy:me"), 1.0),
                ] {
                    after.add(p, n);
                }
                let free = !kept.iter().any(|kept| meet(kept, &card));
                Some((action, free, tree.note(&root, &after, me())))
            })
            .collect();
        let best = first_max(options, |(_, free, value)| (*free, *value))?;
        Some(best.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{Deals, stopped, without};
    use deepdeck_net::Sym;
    use deepdeck_net::pyrandom::Random;
    use std::cell::RefCell;

    #[test]
    fn hands_are_counted_without_the_pairs() {
        // one of each kind: of the six pairs of four cards, two are out
        assert_eq!(without(&[1, 1, 1, 1], &[(0, 1), (0, 2)])[2], 4.0);
        // two alike that answer together
        assert_eq!(without(&[2, 1], &[(0, 0)]), vec![1.0, 3.0, 2.0]);
    }

    #[test]
    fn how_often_they_hold_an_answer_is_counted_over_every_hand() {
        let [stop, pitch, blue, land] = ["Stop", "Pitch", "Blue", "Land"].map(Sym::new);
        let deals = Deals {
            hidden: 2,
            size: 3,
            mine: vec![],
            pools: vec![vec![stop, pitch, blue, land, land]],
            weights: vec![1.0],
            rng: RefCell::new(Random::new(1)),
            dealt: RefCell::new(vec![]),
        };
        let answers =
            |hand: &[Sym]| hand.contains(&stop) || hand.contains(&pitch) && hand.contains(&blue);
        // of the ten hands, four hold the first and one the two others
        assert!((stopped(&deals, &answers) - 0.5).abs() < 1e-12);
    }
}
