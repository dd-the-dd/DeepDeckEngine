//! Between two games of a match: which cards of my sideboard come in, and for which cards of my main deck.
//!
//! No card is named here and no kind of card is preferred. A card is worth what the games opened with it are worth: the
//! first turns of the next game are played out on the net of my cards and of the opponent's cards I have seen, on the same
//! deals for every card compared. A swap is made only when it is proven on deals that did not choose it.

use crate::agent::ahead::{Refused, Try, Want};
use crate::agent::decision::{Decision, attempt, text};
use crate::agent::planner::{FULL, net_id};
use crate::agent::playouts::exact::{mean, stdev};
use crate::agent::tree::{definitions_seen, front};
use crate::agent::value::{Found, NoNet, TreeAgent, me};
use crate::search::turn_tree::{Ordre, Ouvre, Partie, TurnTree};
use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::build::turn::set_phase;
use deepdeck_net::pynum::round_to;
use deepdeck_net::pyrandom::Random;
use deepdeck_net::{Ir, Map, Marking, Set, Sym, ir, sym};
use std::rc::Rc;

/// The seconds between two games: to find the swaps, and in all, the opening hands of the new deck weighed too.
pub const SEARCH_SECONDS: f64 = 13.0;
pub const SECONDS: f64 = 19.0;
/// What is left before the Engine stops waiting.
const MARGIN: f64 = 3.0;
/// The turns played out, the two players' together.
pub const TURNS: usize = 6;
const HAND: usize = 7;
const DECK: usize = 60;
/// The part of the time that ranks the cards; the rest proves the swaps.
const RANKING: f64 = 0.45;
/// The deals between two cuts of the ranking, and the cards it keeps on each side.
const ROUND: usize = 6;
const KEPT: usize = 3;
/// The part of the deals a card must be played in to be judged. One that waits in hand to the end of these turns (too dear for
/// them, or only of use to a card the net does not read) would look worth nothing: it is told, and stays where it is.
const PLAYED: f64 = 0.25;
/// The standard errors a gain must exceed. (Read several times as the deals come in: more than for a single reading.)
pub const DOUBT: f64 = 2.5;
/// The deals after which a swap is judged, and those that must have told the two cards apart.
const JUDGED: [usize; 5] = [24, 48, 96, 192, 384];
const TOLD_APART: usize = 8;
/// The copies of a card a deck may have, basic lands aside.
const COPIES: f64 = 4.0;
/// A card of the opponent's deck that was not seen: the net does not know it.
const UNKNOWN: &str = "Hidden card";
const MODEL: &str = "sideboard-v5";

/// One copy out, one in, and the proof: what a game that shows the card gains, on so many deals.
#[derive(Clone, Debug)]
pub struct Swap {
    pub out: Sym,
    pub into: Sym,
    pub gain: f64,
    pub error: f64,
    pub deals: usize,
}

/// The first turns of the next game, on one net for every configuration of my deck.
struct Games {
    tree: Rc<TurnTree>,
    root: Rc<Marking>,
    /// The opponent's deck as its cards seen make it likely.
    theirs: Vec<Sym>,
    /// The cards of my deck that these turns show: my hand and my draws.
    shown: usize,
    turns: usize,
}

impl Games {
    /// The value of the n-th deal, `card` in the place of the deck the deal shows, among these other cards; and whether a card
    /// of that name was played.
    fn play(&self, n: usize, card: Sym, others: &[Sym]) -> (f64, bool) {
        let mut rng = Random::new(7919 * (n as i64 + 1));
        let at = rng.below(self.shown.min(others.len() + 1));
        let mut theirs = self.theirs.clone();
        rng.shuffle(&mut theirs);
        let mut mine = others.to_vec();
        rng.shuffle(&mut mine);
        mine.insert(at, card);
        let mut dealt = (*self.root).clone();
        let mut left: Ordre = Map::default();
        for (side, mut cards) in [(me(), mine), (Sym::new("opponent"), theirs)] {
            let library = cards.split_off(HAND.min(cards.len()));
            for (zone, held) in [("hand", &cards), ("lib", &library)] {
                for name in held.iter().filter(|name| **name != *UNKNOWN) {
                    dealt.add(sym!("{zone}:{side}:{name}"), 1.0);
                }
            }
            left.insert(side, library);
        }
        let opens: Ouvre = Rc::new(move || (dealt.clone(), left.clone()));
        let game = Partie::new(&self.tree, self.root.clone(), opens, self.turns, false);
        while game.avance() {}
        let played = game.jouees.borrow().iter().any(|turn| turn.contains(&card));
        let value = *game.valeurs().last().expect("a turn played");
        (value, played)
    }
}

/// The deck these cards were seen of: each as many times as its share of them, at least as many as were seen at once.
pub fn likely_deck(shown: &Map<Sym, (i64, Ir)>) -> Vec<Sym> {
    let seen: i64 = shown.values().map(|(n, _)| n).sum();
    let mut cards: Vec<(Sym, usize)> = shown
        .values()
        .map(|(n, card)| {
            let most = if text(card.get("typeLine")).contains("Basic") {
                DECK as f64
            } else {
                COPIES
            };
            let share = (*n as f64 * DECK as f64 / seen as f64).round();
            (
                text(card.get("name")),
                share.min(most).max(*n as f64) as usize,
            )
        })
        .collect();
    cards.sort();
    let mut out: Vec<Sym> = cards
        .into_iter()
        .flat_map(|(name, n)| std::iter::repeat_n(name, n))
        .collect();
    out.truncate(DECK.max(seen as usize));
    out.resize(out.len().max(DECK), Sym::new(UNKNOWN));
    out
}

fn is_land(card: &Ir) -> bool {
    text(card.get("typeLine")).contains("Land")
}

/// The list without one copy of this card.
fn less(deck: &[Sym], card: Sym) -> Vec<Sym> {
    let mut out = deck.to_vec();
    if let Some(at) = out.iter().position(|c| *c == card) {
        out.remove(at);
    }
    out
}

/// What the search is given: my main deck and my sideboard, a name per copy, and the names it may move.
struct Pool {
    main: Vec<Sym>,
    side: Vec<Sym>,
    lands: Set<Sym>,
    /// The cards of which the net leaves something out: they stay where they are.
    unread: Set<Sym>,
}

impl Pool {
    fn names(&self, from: &[Sym]) -> Vec<Sym> {
        let mut out: Vec<Sym> = from
            .iter()
            .copied()
            .filter(|name| !self.unread.contains(name))
            .collect();
        out.sort();
        out.dedup();
        out
    }
}

/// How the swaps were found.
#[derive(Default)]
struct Told {
    swaps: Vec<Swap>,
    /// The swaps tried and not proven, the last measure of each.
    refused: Vec<Swap>,
    games: usize,
    /// The cards hardly played in these turns (`PLAYED`).
    waiting: Vec<Sym>,
    /// The deals that ranked the cards.
    ranked: usize,
}

/// `over(share)`: whether this share of the time is gone.
fn search(
    pool: &mut Pool,
    play: &mut dyn FnMut(usize, Sym, &[Sym]) -> (f64, bool),
    over: &dyn Fn(f64) -> bool,
) -> Told {
    let mut told = Told::default();
    let (mut outs, mut ins) = (pool.names(&pool.main), pool.names(&pool.side));
    // (a land for a land, a spell for a spell: the first turns alone would play too few lands)
    let lands = pool.lands.clone();
    let movable = |a: &[Sym], b: &[Sym]| -> Vec<Sym> {
        a.iter()
            .filter(|x| b.iter().any(|y| lands.contains(*x) == lands.contains(y)))
            .copied()
            .collect()
    };
    (outs, ins) = (movable(&outs, &ins), movable(&ins, &outs));
    if outs.is_empty() || ins.is_empty() {
        return told;
    }
    let mut values: Map<Sym, Vec<f64>> = Map::default();
    let mut plays: Map<Sym, usize> = Map::default();
    let mut n = 0;
    while !over(RANKING) {
        // (the same deal for every card, among the deck without one card that may leave)
        let there: Vec<Sym> = pool
            .main
            .iter()
            .copied()
            .filter(|c| outs.contains(c))
            .collect();
        let others = less(&pool.main, there[Random::new(n as i64).below(there.len())]);
        let every: Set<Sym> = outs.iter().chain(&ins).copied().collect();
        let mut got = vec![];
        for card in &every {
            if n >= ROUND && over(RANKING) {
                break;
            }
            got.push((*card, play(n, *card, &others)));
            told.games += 1;
        }
        if got.len() < every.len() {
            break;
        }
        for (card, (value, played)) in got {
            values.entry(card).or_default().push(value);
            *plays.entry(card).or_insert(0) += usize::from(played);
        }
        n += 1;
        if n % ROUND == 0 {
            for side in [&mut outs, &mut ins] {
                side.retain(|card| {
                    let judged = lands.contains(card) || plays[card] as f64 >= PLAYED * n as f64;
                    if !judged {
                        told.waiting.push(*card);
                    }
                    judged
                });
            }
            if outs.is_empty() || ins.is_empty() {
                break;
            }
            // (half of the cards go on, land for land and spell for spell)
            let worth = |card: &Sym| mean(&values[card]);
            for (side, sign) in [(&mut outs, 1.0), (&mut ins, -1.0)] {
                let mut kept = vec![];
                for land in [false, true] {
                    let mut some: Vec<Sym> = side
                        .iter()
                        .copied()
                        .filter(|c| lands.contains(c) == land)
                        .collect();
                    some.sort_by(|a, b| {
                        (sign * worth(a))
                            .total_cmp(&(sign * worth(b)))
                            .then(a.cmp(b))
                    });
                    some.truncate(KEPT.max(some.len().div_ceil(2)));
                    kept.extend(some);
                }
                *side = kept;
            }
        }
    }
    told.ranked = n;
    if n < ROUND {
        return told;
    }
    let mut left: Vec<(f64, Sym, Sym)> = vec![];
    for out in &outs {
        for into in ins
            .iter()
            .filter(|x| lands.contains(*x) == lands.contains(out))
        {
            let gains: Vec<f64> = values[into]
                .iter()
                .zip(&values[out])
                .map(|(a, b)| a - b)
                .collect();
            let gain = mean(&gains);
            if gain > 0.0 && into != out {
                left.push((gain, *out, *into));
            }
        }
    }
    left.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    let mut next = n; // (no deal that ranked the cards proves a swap)
    while !left.is_empty() && !over(1.0) {
        let (_, out, into) = left[0];
        let others = less(&pool.main, out);
        let mut gains: Vec<f64> = vec![];
        let measure = |gains: &[f64]| {
            let error = if gains.len() > 1 {
                stdev(gains) / (gains.len() as f64).sqrt()
            } else {
                1.0
            };
            Swap {
                out,
                into,
                gain: mean(gains),
                error,
                deals: gains.len(),
            }
        };
        let mut proven = None;
        while !over(1.0) {
            gains.push(play(next, into, &others).0 - play(next, out, &others).0);
            told.games += 2;
            next += 1;
            let Some(at) = JUDGED.iter().position(|n| *n == gains.len()) else {
                continue;
            };
            let swap = measure(&gains);
            let apart = gains.iter().filter(|gain| **gain != 0.0).count();
            if apart >= TOLD_APART && swap.gain > DOUBT * swap.error {
                proven = Some(true);
            } else if at + 1 == JUDGED.len()
                || swap.gain + swap.error <= 0.0
                || (at > 0 && swap.gain <= swap.error / 2.0)
            {
                proven = Some(false);
            }
            if proven.is_some() {
                break;
            }
        }
        if proven != Some(true) {
            if !gains.is_empty() {
                told.refused.push(measure(&gains));
            }
            left.remove(0);
            continue;
        }
        told.swaps.push(measure(&gains));
        pool.main = less(&pool.main, out);
        pool.main.push(into);
        pool.side = less(&pool.side, into);
        pool.side.push(out);
        // (a card brought in does not leave again, nor the other way round: the copies left of both go on)
        left.retain(|(_, a, b)| pool.main.contains(a) && pool.side.contains(b));
    }
    told
}

impl TreeAgent {
    /// The opponent's cards an observation shows are known in the next games of the match. This is all a sideboard is chosen
    /// from, also when the opponent's list is given (`knows`).
    pub(crate) fn shows(&self, raw: &Ir, player_id: Sym) {
        let mut now: Map<Sym, (i64, Ir)> = Map::default();
        for card in definitions_seen(raw, player_id) {
            now.entry(Sym::new(front(&card.get("name").py_str())))
                .or_insert((0, card))
                .0 += 1;
        }
        let mut shown = self.shown.borrow_mut();
        for (name, (n, card)) in now {
            let most = n.max(shown.get(&name).map_or(0, |held| held.0));
            shown.insert(name, (most, card));
        }
    }

    /// The list of the match, in the Engine's order: its place there ends a card's id.
    pub(crate) fn brings(&self, known_deck: &[Ir]) {
        if known_deck.iter().any(|c| c.get("rules").truthy()) {
            *self.pool.borrow_mut() = known_deck.to_vec();
        }
    }

    /// The main deck of the next game. The one just played stands when nothing better is proven, or when nothing can be read.
    pub fn sideboards(&self, decision: &Decision) -> Option<Ir> {
        let choice = decision.choice();
        if choice.kind() != "cardSelection" {
            return None;
        }
        let began = self.came.get();
        // (the loser of a game begins the next one)
        let winner = decision.game.raw.get("outcome").get("winner");
        self.begins_next
            .set(winner.truthy() && winner.py_str() != decision.player_id.as_str());
        let listed = |ids: &Ir| -> Vec<Sym> {
            ids.items()
                .iter()
                .map(|id| Sym::from(id.py_str()))
                .collect()
        };
        let every = listed(choice.get("candidateCardInstanceIds"));
        let played = decision
            .actions()
            .iter()
            .map(|action| listed(action.decisions().get("initialMainDeckIds")))
            .find(|ids| !ids.is_empty())?;
        let pool = self.pool.borrow().clone();
        let place = |id: Sym| -> Option<usize> {
            let (head, n) = id.as_str().rsplit_once(':')?;
            let n: usize = n.parse().ok()?;
            let card = pool.get(n)?;
            head.ends_with(&format!(":{}", card.get("id").py_str()))
                .then_some(n)
        };
        let keep = |why: &str| {
            self.count("sideboard.unread");
            self.say(
                decision,
                "keep",
                format!("The main deck stays as it is: {why}."),
                ir!({"model": MODEL, "swaps": Ir::list(Vec::<Ir>::new())}),
            );
            Some(decision.choose_cards(&played))
        };
        let Some(places) = every
            .iter()
            .map(|id| Some((*id, place(*id)?)))
            .collect::<Option<Map<Sym, usize>>>()
        else {
            return keep("its cards are not those of the list I was given");
        };
        if self.shown.borrow().is_empty() {
            return keep("I have seen none of the opponent's cards");
        }
        let name = |id: &Sym| text(pool[places[id]].get("name"));
        let (main, side): (Vec<Sym>, Vec<Sym>) =
            every.iter().copied().partition(|id| played.contains(id));
        let last = self
            .answer_by
            .get()
            .filter(|_| self.counted.is_none())
            .map_or(f64::INFINITY, |by| by - MARGIN - began);
        let found = attempt(|| {
            self.best_swaps(
                &pool,
                main.iter().map(name).collect(),
                side.iter().map(name).collect(),
                SEARCH_SECONDS.min(0.7 * last),
            )
        });
        let (told, unread, size) = match found {
            Ok(Ok(found)) => found,
            Ok(Err(NoNet)) => return keep("no net could be made of the cards seen"),
            Err(error) => {
                self.note(error);
                return keep("the net could not be read");
            }
        };
        let mut chosen = main;
        let mut out_of = side;
        for swap in &told.swaps {
            let out = chosen
                .iter()
                .position(|id| name(id) == swap.out)
                .expect("a copy that leaves");
            let into = out_of
                .iter()
                .position(|id| name(id) == swap.into)
                .expect("a copy that comes in");
            std::mem::swap(&mut chosen[out], &mut out_of[into]);
        }
        chosen.sort();
        let searched = self.now() - began;
        self.count(if told.swaps.is_empty() {
            "sideboard.kept"
        } else {
            "sideboard.changed"
        });
        let shares = self.shown_share();
        let row = |swap: &Swap| {
            ir!({"out": swap.out, "in": swap.into, "gain": round_to(swap.gain, 4), "error": round_to(swap.error, 4),
                 "deals": swap.deals as i64, "gainPerGame": round_to(swap.gain * shares, 4)})
        };
        let points = |x: f64| format!("{:+.1}", 100.0 * x);
        let mut said = if told.swaps.is_empty() {
            "Same main deck: no swap is proven better against the cards seen.".to_owned()
        } else {
            let rows: Vec<String> = told
                .swaps
                .iter()
                .map(|s| {
                    format!(
                        "{} for {} ({} points when drawn, ±{:.1}, {} deals)",
                        s.into,
                        s.out,
                        points(s.gain),
                        100.0 * s.error,
                        s.deals
                    )
                })
                .collect();
            format!("In: {}.", rows.join("; "))
        };
        if !unread.is_empty() {
            let names: Vec<&str> = unread.iter().map(|name| name.as_str()).collect();
            said += &format!(
                " Not judged, as the net does not read all they do: {}.",
                names.join(", ")
            );
        }
        if !told.waiting.is_empty() {
            let names: Vec<&str> = told.waiting.iter().map(|name| name.as_str()).collect();
            said += &format!(
                " Not judged, as the {TURNS} turns read hardly play them: {}.",
                names.join(", ")
            );
        }
        if !told.swaps.is_empty() {
            let there: Set<usize> = chosen.iter().map(|id| places[id]).collect();
            let deck: Vec<Ir> = pool
                .iter()
                .enumerate()
                .map(|(i, card)| match places.values().any(|n| *n == i) {
                    true => card.with("isSideboard", !there.contains(&i)).with(
                        "section",
                        if there.contains(&i) {
                            "main"
                        } else {
                            "sideboard"
                        },
                    ),
                    false => card.clone(),
                })
                .collect();
            self.takes(deck, (SECONDS.min(last) - searched).max(1.0));
        }
        let plan = ir!({"model": MODEL, "swaps": Ir::list(told.swaps.iter().map(row).collect::<Vec<Ir>>()),
                        "notProven": Ir::list(told.refused.iter().map(row).collect::<Vec<Ir>>()),
                        "notRead": Ir::list(unread), "notPlayed": Ir::list(told.waiting.iter().copied()), "cardsSeen": self.shown.borrow().values().map(|(n, _)| n).sum::<i64>(),
                        "games": told.games as i64, "ranked": told.ranked as i64, "netSize": size as i64,
                        "searchMs": round_to(1000.0 * searched, 1), "ms": round_to(1000.0 * (self.now() - began), 1)});
        self.say(
            decision,
            if told.swaps.is_empty() {
                "keep"
            } else {
                "swap"
            },
            said,
            plan,
        );
        Some(decision.choose_cards(&chosen))
    }

    /// The chance that the first turns show one given card of my deck.
    fn shown_share(&self) -> f64 {
        self.cards_shown() as f64 / DECK as f64
    }

    /// My hand and my draws of these turns, but for the one of a first turn.
    fn cards_shown(&self) -> usize {
        HAND + TURNS / 2 - usize::from(self.begins_next.get())
    }

    /// The deck of the next game: its nets, its lines and its opening hands. (The Engine tells the list of the match only once.)
    fn takes(&self, deck: Vec<Ir>, seconds: f64) {
        self.use_deck(&deck);
        *self.pool.borrow_mut() = deck;
        self.hands_seconds.set(seconds);
        if let Err(error) = attempt(|| self.open_hands()) {
            self.note(error);
        }
        self.hands_seconds.set(crate::agent::tree::MULLIGAN_SECONDS);
    }

    /// The swaps proven in this time, the cards of my list the net does not read whole, and the size of the net.
    fn best_swaps(
        &self,
        pool: &[Ir],
        main: Vec<Sym>,
        side: Vec<Sym>,
        seconds: f64,
    ) -> Found<(Told, Vec<Sym>, usize)> {
        let began = self.came.get();
        let name = |c: &Ir| text(c.get("name"));
        let mut cards: Map<Sym, Ir> = Map::default();
        for card in pool {
            cards
                .entry(name(card))
                .or_insert_with(|| card.with("isSideboard", false).with("section", "main"));
        }
        let cards: Vec<Ir> = cards.into_values().collect();
        let theirs: Vec<Ir> = self
            .shown
            .borrow()
            .values()
            .map(|(_, card)| card.clone())
            .collect();
        let want = Want {
            key: Sym::new("sideboard"),
            mine: cards.clone(),
            wished: vec![],
            ways: vec![Try {
                theirs: theirs.clone(),
                limit: 0,
                most: FULL,
                fits: None,
            }],
            depth: 0,
            near: true,
            wide: false,
            refused: Refused::default(),
        };
        let made = self.ahead.make_now(&want, None).map_err(|_| NoNet)?;
        let crate::agent::ahead::Tables { net, seats } = made.0.open();
        let andor = seats[0].clone();
        self.planner.seats_made(&net, seats);
        // (freed whatever happens: this net serves once)
        struct Once<'a>(&'a TreeAgent, usize);
        impl Drop for Once<'_> {
            fn drop(&mut self) {
                self.0.searches.borrow_mut().shift_remove(&self.1);
                self.0.planner.andor.borrow_mut().shift_remove(&self.1);
                self.0.planner.across.borrow_mut().shift_remove(&self.1);
            }
        }
        let _once = Once(self, net_id(&net));
        let judged: Set<Sym> = main.iter().chain(&side).copied().collect();
        let mut unread: Vec<Sym> = net
            .unread
            .keys()
            .copied()
            .filter(|card| judged.contains(card))
            .collect();
        unread.sort();
        let tree = TurnTree::new(&self.search(&net, &andor).e, &cards, &theirs);
        tree.combats.set(0);
        let games = Games {
            root: Rc::new(self.first_turn(&net, main.len() as i64)),
            tree,
            theirs: likely_deck(&self.shown.borrow()),
            shown: self.cards_shown(),
            turns: TURNS,
        };
        let mut pool = Pool {
            main,
            side,
            lands: cards.iter().filter(|c| is_land(c)).map(name).collect(),
            unread: unread.iter().copied().collect(),
        };
        let most = self.counted.map(|c| 40 * c.hands.max(1) as usize);
        let played = std::cell::Cell::new(0);
        let over = |share: f64| match most {
            Some(most) => played.get() as f64 >= share * most as f64,
            None => self.now() - began >= share * seconds,
        };
        let mut play = |n: usize, card: Sym, others: &[Sym]| {
            played.set(played.get() + 1);
            games.play(n, card, others)
        };
        let told = search(&mut pool, &mut play, &over);
        Ok((told, unread, net.transitions.len()))
    }

    /// The first turn of a game, both hands dealt and unknown.
    fn first_turn(&self, net: &deepdeck_net::Live, size: i64) -> Marking {
        let nothing = || Ir::list(Vec::<Ir>::new());
        let hidden = |id: String| ir!({"name": UNKNOWN, "typeLine": "", "instanceId": id});
        let many = |id: &str, zone: &str, n: i64| {
            Ir::list(
                (0..n)
                    .map(|i| hidden(format!("{zone}{id}{i}")))
                    .collect::<Vec<Ir>>(),
            )
        };
        let hand = HAND as i64;
        let player = |id: &str, size: i64| {
            ir!({"id": id, "life": crate::deck::win::LIFE as i64, "commandZone": nothing(), "hand": many(id, "h", hand), "handCount": hand,
                 "libraryCount": size - hand, "library": many(id, "l", size - hand), "battlefield": nothing(), "graveyard": nothing(),
                 "exile": nothing(), "manaPool": Ir::empty(), "landPlaysRemaining": 1_i64})
        };
        let raw = ir!({"turnNumber": 1_i64, "activePlayer": 0_i64, "step": "untap", "stack": nothing(),
                       "players": Ir::list(vec![player("me", size), player("them", DECK as i64)]),
                       "combat": ir!({"attackers": nothing(), "blockers": nothing()})});
        let read = ir!({"playerId": me(), "observation": raw});
        let bare: Marking = marking_from_decision(net, &read, None)
            .iter()
            .filter(|(p, _)| !p.starts_with("phase:") && !p.starts_with("window:"))
            .collect();
        let mut out = bare;
        let first = if self.begins_next.get() {
            me()
        } else {
            Sym::new("opponent")
        };
        set_phase(
            &mut out,
            &[me(), Sym::new("opponent")],
            first,
            Sym::new("main1"),
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(cards: &[(&str, usize)]) -> Vec<Sym> {
        cards
            .iter()
            .flat_map(|(name, n)| std::iter::repeat_n(Sym::new(name), *n))
            .collect()
    }

    fn pool(main: &[(&str, usize)], side: &[(&str, usize)], unread: &[&str]) -> Pool {
        Pool {
            main: names(main),
            side: names(side),
            lands: [Sym::new("Land")].into_iter().collect(),
            unread: unread.iter().map(|name| Sym::new(name)).collect(),
        }
    }

    /// Games whose value is the card's own and a noise of the deal's: `(worth of a card, noise)`.
    fn found(mut pool: Pool, worth: &dyn Fn(Sym) -> f64, noise: f64, most: usize) -> (Told, Pool) {
        let played = std::cell::Cell::new(0);
        let over = |share: f64| played.get() as f64 >= share * most as f64;
        let mut play = |n: usize, card: Sym, _: &[Sym]| {
            played.set(played.get() + 1);
            let mut rng = Random::new(n as i64);
            let own = Random::new((n * 31 + card.as_str().len()) as i64).random() - 0.5;
            (
                rng.random() + worth(card) + noise * own,
                card != Sym::new("Waits"),
            )
        };
        let told = search(&mut pool, &mut play, &over);
        (told, pool)
    }

    #[test]
    fn a_better_card_comes_in_for_the_worst_one_and_the_deck_keeps_its_size() {
        let deck = pool(
            &[("Good", 4), ("Weak!", 2), ("Land", 20)],
            &[("Better!!", 3), ("Bad", 2)],
            &[],
        );
        let worth = |card: Sym| match card.as_str() {
            "Better!!" => 0.6,
            "Good" => 0.5,
            "Bad" => -0.5,
            _ => 0.0,
        };
        let (told, after) = found(deck, &worth, 0.1, 4000);
        let weak = told
            .swaps
            .iter()
            .filter(|s| s.out == Sym::new("Weak!"))
            .count();
        assert_eq!(weak, 2, "{:?}", told.swaps);
        assert!(
            told.swaps
                .iter()
                .all(|s| s.into == Sym::new("Better!!") && s.gain > DOUBT * s.error)
        );
        assert_eq!((after.main.len(), after.side.len()), (26, 5));
        assert_eq!(after.main.iter().filter(|c| **c == *"Land").count(), 20);
    }

    #[test]
    fn a_gain_within_its_error_changes_nothing() {
        let deck = pool(&[("One", 4), ("Land", 20)], &[("Three", 3)], &[]);
        let (told, after) = found(deck, &|_| 0.0, 1.0, 3000);
        assert!(told.swaps.is_empty(), "{:?}", told.swaps);
        assert_eq!(after.main, names(&[("One", 4), ("Land", 20)]));
    }

    #[test]
    fn a_card_the_net_does_not_read_stays_where_it_is() {
        let deck = pool(
            &[("Good", 4), ("Unread", 2)],
            &[("Better", 3), ("Dark", 1)],
            &["Unread", "Better"],
        );
        let worth = |card: Sym| if card == Sym::new("Better") { 9.0 } else { 0.0 };
        let (told, _) = found(deck, &worth, 0.0, 500);
        assert!(told.swaps.is_empty(), "{:?}", told.swaps);
    }

    /// It is worth nothing to these turns, and may be what the deck is built on.
    #[test]
    fn a_card_never_played_does_not_leave() {
        let deck = pool(&[("Good", 4), ("Waits", 2)], &[("Better", 3)], &[]);
        let worth = |card: Sym| match card.as_str() {
            "Better" => 0.5,
            "Good" => 0.6,
            _ => 0.0,
        };
        let (told, _) = found(deck, &worth, 0.0, 500);
        assert!(told.swaps.is_empty(), "{:?}", told.swaps);
        assert_eq!(told.waiting, vec![Sym::new("Waits")]);
    }

    #[test]
    fn the_deck_of_the_cards_seen() {
        let card = |name: &str, kind: &str| ir!({"name": name, "typeLine": kind});
        let shown: Map<Sym, (i64, Ir)> = [
            ("Island", 3, "Basic Land"),
            ("Bear", 1, "Creature"),
            ("Bolt", 2, "Instant"),
        ]
        .into_iter()
        .map(|(name, n, kind)| (Sym::new(name), (n, card(name, kind))))
        .collect();
        let deck = likely_deck(&shown);
        let of = |name: &str| deck.iter().filter(|c| **c == *name).count();
        assert_eq!(
            (
                deck.len(),
                of("Island"),
                of("Bear"),
                of("Bolt"),
                of(UNKNOWN)
            ),
            (60, 30, 4, 4, 22)
        );
    }
}
