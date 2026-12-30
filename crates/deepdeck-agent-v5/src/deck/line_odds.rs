//! Port of `line_odds.py`: the odds of holding a line's pieces.
//!
//! v5's search for a deck's lines waives every cost (`_PieceSearch.curve` is `piece_curve`), so a model here is Python's
//! `LineModel(..., mana=False)` with `ignore_mana`: its piece classes, no mana class, no setup turn. The odds with mana
//! (`_mana`, `_staged`, `_pays_both`, `first_possible`) are not ported.

use crate::deck::castability::fetch_colors;
use deepdeck_net::pynum::{pymin, round_to};
use deepdeck_net::pyrandom::Random;
use deepdeck_net::{Ir, Map, Set, Sym};
use std::cell::RefCell;

pub const SEED: i64 = 20261211;
pub const MAX_STATES: usize = 100_000;
pub const FALLBACK_SAMPLES: usize = 4000;
const HAND_SIZE: i64 = 7;

/// (generic, the pips of each colour).
pub type Cost = (i64, Vec<(Sym, i64)>);
pub const ZERO: Cost = (0, vec![]);

pub fn cost_key(cost: &Ir) -> Cost {
    let whole = |n: &Ir| n.num().unwrap_or(0.0) as i64;
    let mut pips: Vec<(Sym, i64)> = cost
        .get("pips")
        .entries()
        .iter()
        .map(|(k, v)| (*k, whole(v)))
        .filter(|(_, n)| *n != 0)
        .collect();
    pips.sort_unstable();
    (whole(cost.get("generic")), pips)
}

pub fn add_costs(costs: &[Cost]) -> Cost {
    let mut pips: Map<Sym, i64> = Map::default();
    for (colour, n) in costs.iter().flat_map(|(_, pips)| pips) {
        *pips.entry(*colour).or_insert(0) += n;
    }
    let mut pips: Vec<(Sym, i64)> = pips.into_iter().collect();
    pips.sort_unstable();
    (costs.iter().map(|(g, _)| g).sum(), pips)
}

pub fn cost_total(cost: &Cost) -> i64 {
    cost.0 + cost.1.iter().map(|(_, n)| n).sum::<i64>()
}

/// `line_odds.py:85`
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Alternative {
    pub card: Sym,
    pub cost: Cost,
    /// Paid on the deploy turn when the group is set up earlier (an activation).
    pub then: Cost,
    /// What `then` pays for.
    pub does: Then,
    /// A creature that has to tap for the line: in play since the start of the turn (CR 302.6).
    pub sick: bool,
}

/// What an alternative still asks for once its card is there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Then {
    #[default]
    Nothing,
    /// An ability of the card, as the line is completed.
    Use,
    /// This other card, cast.
    Cast(Sym),
}

impl Alternative {
    pub fn new(card: Sym, cost: Cost) -> Self {
        Self {
            card,
            cost,
            then: ZERO,
            does: Then::Nothing,
            sick: false,
        }
    }
    /// The same, its ability used as the line is completed.
    pub fn used(card: Sym, cost: Cost, then: Cost) -> Self {
        Self {
            then,
            does: Then::Use,
            ..Self::new(card, cost)
        }
    }
    /// Its mana, both turns together.
    pub fn mana(&self) -> i64 {
        cost_total(&self.cost) + cost_total(&self.then)
    }
}

/// `line_odds.py:93`
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Group {
    pub role: Sym,
    pub label: Sym,
    pub alternatives: Vec<Alternative>,
    /// "setup" or "deploy".
    pub phase: &'static str,
    pub land: bool,
    pub delay: i64,
}

impl Group {
    pub fn new(role: &str, label: Sym, alternatives: Vec<Alternative>) -> Self {
        Self {
            role: role.into(),
            label,
            alternatives,
            phase: "deploy",
            land: false,
            delay: 0,
        }
    }
    pub fn setup(self) -> Self {
        Self {
            phase: "setup",
            ..self
        }
    }
    pub fn cards(&self) -> Set<Sym> {
        self.alternatives.iter().map(|a| a.card).collect()
    }
}

/// `line_odds.py:111`
#[derive(Clone, Debug, Default)]
pub struct DeckView {
    pub copies: Map<Sym, i64>,
    pub lands: Map<Sym, Vec<Sym>>,
    pub oneshot: Map<Sym, Vec<Sym>>,
    pub rituals: Set<Sym>,
}

impl DeckView {
    pub fn size(&self) -> i64 {
        self.copies.values().sum()
    }
    /// `cards`: one side's `graph["cards"]` entries (name, copies, typeLine, profile).
    pub fn from_graph_cards(cards: &[Ir]) -> DeckView {
        let fetches = fetch_colors(cards);
        let mut view = DeckView::default();
        for card in cards {
            let name: Sym = card.get("name").py_str().into();
            view.copies.insert(
                name,
                card.find("copies")
                    .map_or(1, |n| n.num().unwrap_or(0.0) as i64),
            );
            let mana = card.get("profile").get("mana");
            let units = || {
                mana.get("units")
                    .items()
                    .iter()
                    .map(|u| u.py_str().into())
                    .collect::<Vec<Sym>>()
            };
            if card.get("profile").get("isLand").truthy() {
                let made = match fetches.get(&name) {
                    Some(colours) => vec![if colours.is_empty() {
                        "C".into()
                    } else {
                        *colours
                    }],
                    None => units(),
                };
                view.lands.insert(name, made);
            } else if mana.kind() == "oneShot" {
                view.oneshot.insert(
                    name,
                    units()
                        .into_iter()
                        .map(|u| if u == *"*" { "WUBRG".into() } else { u })
                        .collect(),
                );
            } else if mana.kind() == "ritual" {
                view.rituals.insert(name);
            }
        }
        view
    }
}

struct DrawClass {
    copies: i64,
    cap: i64,
}

/// The piece classes and the predicate of one line (`LineModel.pieces_only`).
pub struct LineModel {
    copies: Map<Sym, i64>,
    delay: i64,
    classes: Vec<DrawClass>,
    class_of: Map<Sym, usize>,
    /// Per group, the classes that meet it.
    options: Vec<Vec<usize>>,
    memo: RefCell<Map<Vec<i64>, bool>>,
}

impl LineModel {
    pub fn pieces_only(groups: &[Group], deck: &DeckView) -> Self {
        let mut uses: Map<Sym, i64> = Map::default();
        for card in groups.iter().flat_map(Group::cards) {
            *uses.entry(card).or_insert(0) += 1;
        }
        let mut classes = Vec::new();
        let mut class_of: Map<Sym, usize> = Map::default();
        for (name, copies) in &deck.copies {
            if let Some(used) = uses.get(name) {
                class_of.insert(*name, classes.len());
                classes.push(DrawClass {
                    copies: *copies,
                    cap: *copies.min(used),
                });
            }
        }
        let options = groups
            .iter()
            .map(|g| {
                g.cards()
                    .iter()
                    .filter_map(|card| class_of.get(card).copied())
                    .collect()
            })
            .collect();
        Self {
            copies: deck.copies.clone(),
            delay: groups.iter().map(|g| g.delay).max().unwrap_or(0),
            classes,
            class_of,
            options,
            memo: RefCell::default(),
        }
    }

    /// `possible`: each group has a card of its own among `counts`.
    fn possible(&self, counts: &[i64]) -> bool {
        if let Some(known) = self.memo.borrow().get(counts) {
            return *known;
        }
        let found = self.given(0, &mut counts.to_vec());
        self.memo.borrow_mut().insert(counts.to_vec(), found);
        found
    }

    fn given(&self, group: usize, left: &mut [i64]) -> bool {
        let Some(options) = self.options.get(group) else {
            return true;
        };
        options.iter().any(|i| {
            if left[*i] <= 0 {
                return false;
            }
            left[*i] -= 1;
            let found = self.given(group + 1, left);
            left[*i] += 1;
            found
        })
    }

    fn capped(&self, counts: &[i64]) -> Vec<i64> {
        counts
            .iter()
            .zip(&self.classes)
            .map(|(n, c)| *n.min(&c.cap))
            .collect()
    }
}

/// Cards seen by `turn` on the play: the opening hand plus one draw a turn from the second on.
pub fn seen_cards(turn: i64) -> i64 {
    HAND_SIZE + turn - 1
}

/// `math.comb`
pub fn comb(n: i64, k: i64) -> u128 {
    if k < 0 || k > n {
        return 0;
    }
    (0..k.min(n - k) as u128).fold(1, |c, i| c * (n as u128 - i) / (i + 1))
}

/// `a / b` of two Python integers: the nearest float, even past 2^53.
pub fn true_div(a: u128, b: u128) -> f64 {
    const EXACT: u128 = 1 << 53;
    if a <= EXACT && b <= EXACT {
        return a as f64 / b as f64;
    }
    let (mut quotient, mut rest, mut exponent) = (a / b, a % b, 0);
    while rest != 0 && quotient < 1 << 60 {
        rest <<= 1;
        quotient = quotient << 1 | u128::from(rest >= b);
        if rest >= b {
            rest -= b;
        }
        exponent -= 1;
    }
    (quotient | u128::from(rest != 0)) as f64 * 2f64.powi(exponent)
}

/// `_states`, None past `MAX_STATES` (`StateSpaceTooLarge`).
fn states(model: &LineModel, max_draw: i64) -> Option<Map<(i64, Vec<i64>), f64>> {
    let mut states: Map<(i64, Vec<i64>), f64> = Map::from_iter([((0, vec![]), 1.0)]);
    for class in &model.classes {
        let mut next: Map<(i64, Vec<i64>), f64> = Map::default();
        for ((drawn, counts), weight) in &states {
            for a in 0..=class.copies.min(max_draw - drawn) {
                let mut counts = counts.clone();
                counts.push(a.min(class.cap));
                *next.entry((drawn + a, counts)).or_insert(0.0) +=
                    weight * comb(class.copies, a) as f64;
            }
            if next.len() > MAX_STATES {
                return None;
            }
        }
        states = next;
    }
    Some(states)
}

/// Online `delay` turns after possible.
fn delayed(curve: Vec<f64>, delay: i64, horizon: i64) -> Vec<f64> {
    let mut out = vec![0.0; delay as usize];
    out.extend(curve);
    out.truncate(horizon as usize);
    out
}

/// P(line online by turn T), T = 1..horizon, on the play.
pub fn exact_curve(model: &LineModel, horizon: i64) -> Vec<f64> {
    let inner = if horizon > model.delay {
        possible_curve(model, horizon - model.delay)
    } else {
        Some(vec![])
    };
    match inner {
        Some(curve) => delayed(curve, model.delay, horizon),
        None => monte_carlo_curve(model, horizon, FALLBACK_SAMPLES),
    }
}

fn possible_curve(model: &LineModel, horizon: i64) -> Option<Vec<f64>> {
    let library: i64 = model.copies.values().sum();
    let other = library - model.classes.iter().map(|c| c.copies).sum::<i64>();
    let draws: Vec<i64> = (1..=horizon).map(|t| seen_cards(t).min(library)).collect();
    let plain = states(model, draws.iter().copied().max().unwrap_or(0).max(0))?;
    let curve = draws
        .into_iter()
        .map(|n| {
            // Weights summed per capped vector first: the predicate runs once per vector.
            let mut weights: Map<&[i64], f64> = Map::default();
            for ((drawn, counts), weight) in &plain {
                if 0 <= n - drawn && n - drawn <= other {
                    *weights.entry(counts).or_insert(0.0) += weight * comb(other, n - drawn) as f64;
                }
            }
            let p = weights
                .iter()
                .filter(|(counts, _)| model.possible(counts))
                .fold(0.0, |sum, (_, weight)| sum + weight);
            round_to(pymin(1.0, p / comb(library, n) as f64), 6)
        })
        .collect();
    Some(curve)
}

/// The same predicate, sampled.
fn monte_carlo_curve(model: &LineModel, horizon: i64, samples: usize) -> Vec<f64> {
    let mut random = Random::new(SEED);
    let mut library: Vec<Option<usize>> = model
        .copies
        .iter()
        .flat_map(|(card, n)| {
            std::iter::repeat_n(model.class_of.get(card).copied(), (*n).max(0) as usize)
        })
        .collect();
    let mut hits = vec![0i64; horizon as usize];
    for _ in 0..samples {
        random.shuffle(&mut library);
        let mut counts = vec![0i64; model.classes.len()];
        let mut drawn = 0;
        for turn in 1..=horizon {
            let target = (seen_cards(turn) as usize).min(library.len());
            while drawn < target {
                if let Some(i) = library[drawn] {
                    counts[i] += 1;
                }
                drawn += 1;
            }
            hits[turn as usize - 1] += i64::from(model.possible(&model.capped(&counts)));
        }
    }
    delayed(
        hits.into_iter()
            .map(|h| round_to(h as f64 / samples as f64, 4))
            .collect(),
        model.delay,
        horizon,
    )
}
