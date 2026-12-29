//! Port of `line_combos.py`: the winning lines of several cheap cards on one turn (copies one event makes free, a hand of
//! lands put into play at once).

use crate::deck::cast_report::Condition;
use crate::deck::deck_lines::{DeckLine, Need, Way};
use crate::deck::land_play::{Behaviour, card_behaviour};
use crate::deck::lines::{PieceSearch, card_of, whole};
use crate::deck::win::{CLOCK_HITS, Push, impact};
use deepdeck_net::cards::cast_profile::matches;
use deepdeck_net::cards::readers::{event_cost, searches};
use deepdeck_net::pynum::{pymax, pymin};
use deepdeck_net::pyrandom::Random;
use deepdeck_net::{Ir, Map, Set, Sym, sym};

/// The shuffled lists a burst of lands is played on, once per deck, always the same ones.
pub const SHUFFLES: usize = 400;
/// The other cards seen by the turn of the burst: five of the opening hand and two draws.
pub const OTHER_CARDS: usize = 7;
/// The lands already played by then: they do not enter with the burst.
pub const LANDS_PLAYED: i64 = 2;
pub const MOST_COPIES: i64 = 3;
/// The most mana a card that helps the line may cost.
pub const CHEAP: i64 = 2;

impl PieceSearch {
    fn way(&self, name: Sym) -> Way {
        Way::new(
            name,
            whole(self.cards[&name].get("profile").get("cost").get("total")),
        )
    }

    fn permanent(&self, name: Sym) -> bool {
        self.cards[&name].get("profile").get("permanent").truthy()
    }

    /// Any one of these cards, from hand.
    fn need(&self, names: &[Sym]) -> Need {
        Need {
            ways: names.iter().map(|n| self.way(*n)).collect(),
            stays: false,
            binned: vec![],
        }
    }

    fn behaviour(&self, name: Sym) -> Behaviour {
        card_behaviour(&self.graph, &self.nodes, self.side, name)
    }

    /// The cheap spells that put a copy of `card` on top of my library: from it (true) or from my graveyard.
    fn tops(&self, card: Sym) -> Map<Sym, bool> {
        let me = self.side;
        let (library, graveyard) = (sym!("res:{me}:library"), sym!("res:{me}:graveyard"));
        let mut out: Map<Sym, bool> = Map::default();
        for edge in self.edges() {
            let name = card_of(edge);
            if edge.get("type").text() != "moves"
                || edge.get("side").sym() != Some(me)
                || edge.get("to").sym() != Some(library)
                || edge.get("position").text() != "top"
                || !self.cards.contains_key(&name)
                || name == card
                || self.permanent(name)
                || self.way(name).mana > CHEAP
                || edge.get("filter").truthy() && !matches(&self.cards[&card], edge.get("filter"))
            {
                continue;
            }
            let from = edge.get("from").sym();
            if from == Some(library) {
                out.insert(name, true);
            } else if from == Some(graveyard) {
                out.entry(name).or_insert(false);
            }
        }
        out
    }

    /// The lines of a spell one event makes free, by the number of copies cast.
    pub fn freed_copies(&self) -> Vec<DeckLine> {
        let (me, opponent) = (Sym::new("me"), Sym::new("opponent"));
        let mut out = Vec::new();
        let names: Vec<Sym> = self.cards.keys().copied().collect();
        for (name, card) in &self.cards {
            let name = *name;
            let asked = card
                .get("profile")
                .get("alternativeCosts")
                .items()
                .iter()
                .find_map(|alt| event_cost(alt.get("when"), opponent));
            if !asked.is_some_and(|(place, _)| place.starts_with("searched:"))
                || self.permanent(name)
            {
                continue;
            }
            // (`if not once` never holds: a `Push` is always true in Python)
            let (once, _) = self.push(name);
            let frees: Vec<Sym> = names
                .iter()
                .copied()
                .filter(|n| {
                    self.rules(*n)
                        .iter()
                        .filter(|r| r.is_map())
                        .any(|r| searches(r, me, opponent).contains(&opponent))
                })
                .collect();
            if frees.is_empty() {
                continue;
            }
            let draws: Vec<Sym> = names
                .iter()
                .copied()
                .filter(|n| {
                    *n != name
                        && !self.permanent(*n)
                        && self.way(*n).mana <= CHEAP
                        && self.behaviour(*n).draw
                })
                .collect();
            let tops = self.tops(name);
            let both: Vec<Sym> = tops
                .iter()
                .filter(|(n, found)| **found && frees.contains(n))
                .map(|(n, _)| *n)
                .collect();
            let backs: Vec<Sym> = tops
                .iter()
                .filter(|(_, found)| !**found)
                .map(|(n, _)| *n)
                .collect();
            let copy = Need {
                ways: vec![Way::new(name, 0)],
                stays: false,
                binned: vec![],
            };
            let copies_of = |times: i64, first: Vec<Need>, copies: i64| {
                let done = once.scaled(times as f64);
                let nothing = Push::default();
                DeckLine {
                    goal: vec![name],
                    needs: first
                        .into_iter()
                        .chain(std::iter::repeat_n(copy.clone(), copies as usize))
                        .collect(),
                    impact: impact(&done, &nothing, &self.win, CLOCK_HITS),
                    family: "freedCopies".into(),
                    once: Some(done),
                    per_turn: Some(nothing),
                    body: None,
                }
            };
            for copies in 1..=MOST_COPIES.min(self.deck.copies[&name]) {
                out.push(copies_of(copies, vec![self.need(&frees)], copies));
                if !draws.is_empty() && !both.is_empty() {
                    // what frees them finds one more, drawn at once
                    out.push(copies_of(
                        copies + 1,
                        vec![self.need(&both), self.need(&draws)],
                        copies,
                    ));
                }
                if !draws.is_empty() && !backs.is_empty() && copies < MOST_COPIES {
                    // one already cast comes back
                    out.push(copies_of(
                        copies + 1,
                        vec![self.need(&frees), self.need(&backs), self.need(&draws)],
                        copies,
                    ));
                }
            }
        }
        out
    }

    /// The line of a permanent that puts the hand's lands into play, with a spell that digs for lands.
    pub fn land_bursts(&self) -> Vec<DeckLine> {
        let does: Vec<(Sym, Behaviour)> = self
            .cards
            .keys()
            .map(|n| (*n, self.behaviour(*n)))
            .collect();
        let dumps: Vec<Sym> = does
            .iter()
            .filter(|(_, a)| a.dump)
            .map(|(n, _)| *n)
            .collect();
        let digs: Vec<(Sym, &(i64, Ir))> = does
            .iter()
            .filter(|(n, _)| !self.permanent(*n))
            .filter_map(|(n, a)| Some((*n, a.reveal.as_ref()?)))
            .collect();
        if dumps.is_empty() || digs.is_empty() {
            return vec![];
        }
        let lands: Set<Sym> = self
            .cards
            .keys()
            .copied()
            .filter(|n| self.is_land(*n))
            .collect();
        let starts = self.starts();
        let named: Vec<(Sym, i64, f64)> = starts
            .iter()
            .filter_map(|n| match n.condition {
                Some(Condition::DistinctLandNames(least)) => Some((n.goal[0], least, n.impact)),
                _ => None,
            })
            .collect();
        let pairs: Vec<(Vec<Set<Sym>>, f64)> = starts
            .iter()
            .filter(|n| n.family == *"copy")
            .map(|n| {
                (
                    n.groups
                        .iter()
                        .map(|g| g.cards())
                        .collect::<Vec<Set<Sym>>>(),
                    n.impact,
                )
            })
            .filter(|(groups, _)| groups.iter().all(|g| g.iter().any(|c| lands.contains(c))))
            .collect();
        digs.into_iter()
            .map(|(dig, reveal)| {
                (
                    dig,
                    self.burst(dumps[0], dig, reveal, &lands, &named, &pairs),
                )
            })
            .filter(|(_, size)| *size > 0.0)
            .map(|(dig, size)| DeckLine {
                goal: vec![dumps[0], dig],
                needs: vec![
                    Need {
                        stays: true,
                        ..self.need(&dumps)
                    },
                    self.need(&[dig]),
                ],
                impact: size,
                family: "landBurst".into(),
                once: None,
                per_turn: None,
                body: None,
            })
            .collect()
    }

    /// The mean share of the win of one burst.
    fn burst(
        &self,
        dump: Sym,
        dig: Sym,
        (amount, stop): &(i64, Ir),
        lands: &Set<Sym>,
        named: &[(Sym, i64, f64)],
        pairs: &[(Vec<Set<Sym>>, f64)],
    ) -> f64 {
        let mut rest = self.deck.copies.clone();
        *rest.entry(dump).or_insert(0) -= 1;
        *rest.entry(dig).or_insert(0) -= 1;
        let mut deck: Vec<Sym> = rest
            .iter()
            .flat_map(|(n, k)| std::iter::repeat_n(*n, (*k).max(0) as usize))
            .collect();
        deck.sort_unstable();
        let stops: Map<Sym, bool> = rest
            .keys()
            .filter_map(|n| self.cards.get(n).map(|card| (*n, matches(card, stop))))
            .collect();
        let mut rng = Random::from_text(&format!("{dump}+{dig}"));
        let mut total = 0.0;
        for _ in 0..SHUFFLES {
            rng.shuffle(&mut deck);
            let mut seen = deck.len().min(OTHER_CARDS);
            let mut left = if *amount == 0 { 1 } else { *amount };
            while seen < deck.len() {
                left -= i64::from(stops.get(&deck[seen]).copied().unwrap_or(true));
                seen += 1;
                if left <= 0 {
                    break;
                }
            }
            let mut there: Map<Sym, i64> = Map::default();
            for card in deck[..seen].iter().filter(|c| lands.contains(*c)) {
                *there.entry(*card).or_insert(0) += 1;
            }
            let enter = (there.values().sum::<i64>() - LANDS_PLAYED).max(0);
            let mut size = pairs
                .iter()
                .filter(|(groups, _)| {
                    enter > 0
                        && groups
                            .iter()
                            .all(|g| g.iter().any(|c| there.contains_key(c)))
                })
                .map(|(_, worth)| *worth)
                .reduce(pymax)
                .unwrap_or(0.0);
            for (goal, least, each) in named {
                let copies = there.get(goal).copied().unwrap_or(0);
                if copies > 0 && there.len() as i64 >= *least {
                    size = pymax(size, pymin(1.0, each * enter as f64 * copies as f64));
                }
            }
            total += size;
        }
        total / SHUFFLES as f64
    }
}
