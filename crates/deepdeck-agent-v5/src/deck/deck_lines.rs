//! Port of `deck_lines.py`: my deck's winning lines read at a position, how likely each is to be assembled, and when.

use crate::deck::cast_report::card_effect;
use crate::deck::lethal::keywords_of;
use crate::deck::line_odds::{comb, true_div};
use crate::deck::lines::{Node, PieceSearch, chapters, whole};
use crate::deck::plan_values::{InPlay, PlanValues};
use crate::deck::resources::{CARD, Resources};
use crate::deck::win::{
    CLOCK_HITS, Push, WinTargets, combat_push, impact, share as win_share, toxic_of,
};
use deepdeck_net::build::commanders::COMMANDER_DAMAGE;
use deepdeck_net::cards::cast_profile::matches;
use deepdeck_net::cards::graph::{build_effect_graph, main_deck};
use deepdeck_net::cards::routes::RouteFinder;
use deepdeck_net::kinds::{owner_of, power_of};
use deepdeck_net::pynum::{first_max, first_min, pymax, pymin};
use deepdeck_net::zones::{IN_PLAY_ZONES, STEPS, phase_place};
use deepdeck_net::{Expr, Ir, Live, Map, Marking, Set, Sym, sym};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::rc::Rc;

/// The turns a line's odds are averaged over: now, then my next three.
pub const TURNS: i64 = 4;
pub const MAX_LINES: usize = 12;
pub const MAX_NODES: usize = 200;
/// The time the search for a deck's lines may take, once per deck, before the game.
pub const SEARCH_SECONDS: f64 = 5.0;
/// Line families of which the goal in play is one piece, never the whole: the others are done once their goal is.
const STAYING: [&str; 8] = [
    "loop",
    "landBurst",
    "copy",
    "pumpToDamage",
    "altWin",
    "fling",
    "powerToCards",
    "deathTrigger",
];
/// Roles that only put the goal (or a loop's piece) into the graveyard.
const BINS: [&str; 4] = ["binner", "outlet", "loopBinner", "loopOutlet"];
const CACHE: usize = 50_000;
const HELD_ZONES: [&str; 5] = ["hand", "gy", "lib", "lore", "command"];
/// The zone `Potential::parts` gives a blocked attacker.
const PAIR: &str = "blocked";

/// One card that meets a need: the mana it costs from hand, and the turns it takes after.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Way {
    pub card: Sym,
    pub mana: i64,
    pub delay: i64,
    /// It is no piece itself: cast from hand, it finds one.
    pub finds: bool,
    /// It meets the need as it enters: a copy already in play has done it, and meets it no more.
    pub entering: bool,
}

impl Way {
    pub fn new(card: Sym, mana: i64) -> Self {
        Self {
            card,
            mana,
            delay: 0,
            finds: false,
            entering: false,
        }
    }
}

/// One piece of a line: any one of `ways`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Need {
    pub ways: Vec<Way>,
    /// Met by a copy in play; off: a card that has to be in hand.
    pub stays: bool,
    /// Met too while one of these cards is in my graveyard.
    pub binned: Vec<Sym>,
}

/// The attacker a line's `per_turn` push comes from, at its printed size.
#[derive(Clone, Copy, Debug)]
pub struct Body {
    pub card: Sym,
    pub power: f64,
    pub infect: bool,
    pub toxic: f64,
}

impl Body {
    /// `per_turn` with its attack made at `bonus` more power.
    pub fn resized(&self, per_turn: &Push, bonus: f64) -> Push {
        let push = |power| combat_push(power, self.infect, self.toxic);
        let (was, now) = (push(self.power), push(self.power + bonus));
        Push {
            life: per_turn.life - was.life + now.life,
            poison: per_turn.poison - was.poison + now.poison,
            mill: per_turn.mill,
        }
    }
}

/// One winning line of a deck.
#[derive(Clone, Debug)]
pub struct DeckLine {
    pub goal: Vec<Sym>,
    pub needs: Vec<Need>,
    pub impact: f64,
    pub family: Sym,
    pub once: Option<Push>,
    /// What the goal does to the opponent's axes, when the impact comes from it.
    pub per_turn: Option<Push>,
    pub body: Option<Body>,
}

impl DeckLine {
    /// Its impact against `targets`; `bonus`: the power its body has there beyond the printed one, `dies`: the body has no
    /// toughness there, so nothing is left after the turn it lands.
    pub fn size(&self, targets: &WinTargets, hits: i64, bonus: f64, dies: bool) -> f64 {
        let (Some(once), Some(per_turn)) = (self.once, self.per_turn) else {
            return if dies { 0.0 } else { self.impact };
        };
        let per_turn = match &self.body {
            _ if dies => Push::default(),
            Some(body) if bonus != 0.0 => body.resized(&per_turn, bonus),
            _ => per_turn,
        };
        impact(&once, &per_turn, targets, hits)
    }

    fn stays(&self) -> bool {
        STAYING.contains(&self.family.as_str())
    }
}

/// A card whose ability finds a card of the library: which ones, to where, and when.
#[derive(Clone, Debug)]
pub struct Tutor {
    pub card: Sym,
    pub finds: Set<Sym>,
    pub to_play: bool,
    /// What the ability costs once the card is in play.
    pub mana: i64,
    /// The Saga chapter that finds it.
    pub chapter: Option<i64>,
    /// The ability is used from play: a copy in play still finds a card.
    pub waits: bool,
}

/// My cards at a position, by name, as the lines read them.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub play: Map<Sym, i64>,
    pub hand: Map<Sym, i64>,
    pub graveyard: Map<Sym, i64>,
    pub library: Map<Sym, i64>,
    /// The cards I cannot place: my library and the cards drawn since that nobody named.
    pub unseen: i64,
    /// How many of them are in my hand.
    pub unknown: i64,
    /// The mana my permanents make in one turn.
    pub mana: i64,
    pub lore: Map<Sym, i64>,
    /// My commanders in the command zone, and what each costs more there.
    pub command: Map<Sym, i64>,
}

fn held(cards: &Map<Sym, i64>, card: Sym) -> i64 {
    cards.get(&card).copied().unwrap_or(0)
}

impl PieceSearch {
    /// The complete lines, best bound first (`time.monotonic` is `clock`).
    pub fn pieces(&self, max_lines: usize, seconds: f64, clock: &dyn Fn() -> f64) -> Vec<DeckLine> {
        let started = clock();
        let entering = RouteFinder::new(&self.graph).bins_on_entering(self.side);
        let mut open: Vec<Node> = self
            .starts()
            .into_iter()
            .filter(|n| n.condition.is_none())
            .collect();
        let mut order = open.len();
        open.iter_mut()
            .enumerate()
            .for_each(|(i, node)| node.order = i);
        let mut found: Vec<DeckLine> = Vec::new();
        for _ in 0..MAX_NODES {
            if open.is_empty() || found.len() >= max_lines || clock() - started >= seconds {
                break;
            }
            let next =
                first_min(0..open.len(), |i| (open[*i].priority, open[*i].order)).unwrap_or(0);
            let node = open.swap_remove(next);
            if node.open.is_empty() {
                let line = self.line(&node, &entering);
                if !found
                    .iter()
                    .any(|known| known.goal == line.goal && known.needs == line.needs)
                {
                    found.push(line);
                }
                continue;
            }
            for child in self.expand(&node) {
                open.push(Node { order, ..child });
                order += 1;
            }
        }
        found
    }

    /// `entering`: the cards that fill my graveyard only as they enter.
    fn line(&self, node: &Node, entering: &Set<Sym>) -> DeckLine {
        let (goal, family, size) = (&node.goal[..], node.family, node.impact);
        let needs = node
            .groups
            .iter()
            .map(|group| {
                let role = group.role.as_str();
                let binned =
                    if !BINS.contains(&role) && !(role == "inHand" && group.phase == "setup") {
                        vec![]
                    } else if self.cards.contains_key(&group.label) {
                        vec![group.label]
                    } else {
                        goal.to_vec()
                    };
                let permanent = group
                    .cards()
                    .iter()
                    .filter_map(|c| self.cards.get(c))
                    .all(|c| c.get("profile").get("permanent").truthy());
                Need {
                    ways: group
                        .alternatives
                        .iter()
                        .map(|a| Way {
                            card: a.card,
                            mana: a.mana(),
                            delay: group.delay,
                            finds: false,
                            entering: BINS.contains(&role) && entering.contains(&a.card),
                        })
                        .collect(),
                    stays: permanent && !matches!(role, "inHand" | "pitch"),
                    binned,
                }
            })
            .collect();
        let line = DeckLine {
            goal: goal.to_vec(),
            needs,
            impact: size,
            family,
            once: None,
            per_turn: None,
            body: None,
        };
        let worth =
            |(once, per_turn, _): &(Push, Push, Sym)| impact(once, per_turn, &self.win, CLOCK_HITS);
        let pushes = goal
            .iter()
            .filter(|g| self.cards.contains_key(*g))
            .map(|g| {
                let (once, per_turn) = self.push(*g);
                (once, per_turn, *g)
            });
        match first_max(pushes, worth) {
            Some(best) if (worth(&best) - size).abs() <= 1e-6 => {
                let rules = self.rules(best.2);
                let body = Body {
                    card: best.2,
                    power: card_effect(&self.graph, &self.nodes, self.side, best.2).power,
                    infect: keywords_of(rules).iter().any(|k| *k == *"infect"),
                    toxic: toxic_of(rules),
                };
                DeckLine {
                    once: Some(best.0),
                    per_turn: Some(best.1),
                    body: Some(body),
                    ..line
                }
            }
            _ => line, // (its worth is not its body's)
        }
    }
}

/// The cards of `side` whose abilities search its library for a card (to hand or into play).
pub fn find_tutors(graph: &Ir, definitions: &Map<Sym, Ir>, side: Sym) -> Vec<Tutor> {
    let routes = RouteFinder::new(graph);
    let cards: Vec<&Ir> = graph
        .get("cards")
        .items()
        .iter()
        .filter(|c| c.get("side").sym() == Some(side))
        .collect();
    let places: Map<Sym, bool> = ["hand", "permanents", "artifacts", "creatures", "lands"]
        .into_iter()
        .map(|r| (sym!("res:{side}:{r}"), r != "hand"))
        .collect();
    let library = sym!("res:{side}:library");
    let mut found: Map<(Sym, Sym), Tutor> = Map::default();
    for edge in graph.get("edges").items() {
        let to_play = edge.get("to").sym().and_then(|to| places.get(&to)).copied();
        let Some(to_play) = to_play.filter(|_| {
            edge.get("type").text() == "moves"
                && edge.get("side").sym() == Some(side)
                && edge.get("from").sym() == Some(library)
                && (edge.get("chosen").truthy() || edge.get("filter").truthy())
        }) else {
            continue;
        };
        let node = routes.ability(edge.get("via"));
        let name: Sym = if node.get("card").truthy() {
            node.get("card").py_str().into()
        } else {
            continue;
        };
        let finds: Set<Sym> = cards
            .iter()
            .filter(|c| c.get("name").sym() != Some(name) && matches(c, edge.get("filter")))
            .map(|c| c.get("name").py_str().into())
            .collect();
        if finds.is_empty() {
            continue;
        }
        let rules = definitions
            .get(&name)
            .map_or(&[][..], |d| d.get("rules").items());
        let rule = match node.get("index") {
            Ir::Int(index) => usize::try_from(*index).ok().and_then(|i| rules.get(i)),
            _ => None,
        };
        let chapter = rule.and_then(|rule| chapters(rule.get("event")).into_iter().min());
        let used = node.get("abilityType").text() == "activatedAbility";
        let mana = if used {
            whole(routes.enabler_cost(edge.get("via")).0.get("total"))
        } else {
            0
        };
        let tutor = Tutor {
            card: name,
            finds,
            to_play,
            mana,
            chapter,
            waits: used || chapter.is_some(),
        };
        let key = (name, edge.get("via").text().into());
        if found
            .get(&key)
            .is_none_or(|known| to_play && !known.to_play)
        {
            found.insert(key, tutor);
        }
    }
    found.into_values().collect()
}

type Counts = Vec<(Sym, i64)>;
/// What the odds of a line read: the line, its cards per zone, the counts, the lore, the commanders and
/// their cost.
type OddsKey = (usize, [Counts; 4], [i64; 3], Counts, Counts);

fn sorted_counts(counts: impl Iterator<Item = (Sym, i64)>) -> Counts {
    let mut out: Counts = counts.collect();
    out.sort_unstable();
    out
}

/// The lines of one deck, and the exact odds of assembling each from a position. A line is named by its rank in `lines`.
pub struct DeckLines {
    pub lines: Vec<DeckLine>,
    pub lands: Set<Sym>,
    pub tutors: Vec<Tutor>,
    pub finds: Map<Sym, Set<Sym>>,
    /// Each card's mana value as cast (what a card found into my hand still costs).
    pub costs: Map<Sym, i64>,
    pub turns: i64,
    /// The mean mana value of its nonland cards.
    pub card_cost: f64,
    /// The mean impact of its threats: what one card is worth when nothing says which it is.
    pub card_worth: f64,
    /// My lands that find a land and put it into play, and which.
    pub finders: Map<Sym, Set<Sym>>,
    /// How long the lines took to find.
    pub seconds: f64,
    /// The cards a line needs, or that find one.
    pub pieces: Set<Sym>,
    needs: Vec<Vec<Need>>,
    relevant: Vec<Set<Sym>>,
    odds: RefCell<FxHashMap<OddsKey, Rc<[f64]>>>,
}

impl DeckLines {
    pub fn new(
        lines: Vec<DeckLine>,
        lands: Set<Sym>,
        tutors: Vec<Tutor>,
        costs: Map<Sym, i64>,
        turns: i64,
        card_cost: f64,
    ) -> Self {
        let mut finds: Map<Sym, Set<Sym>> = Map::default();
        for tutor in &tutors {
            finds
                .entry(tutor.card)
                .or_default()
                .extend(tutor.finds.iter().copied());
        }
        let mut sizes: Map<&[Sym], f64> = Map::default();
        for line in &lines {
            let size = sizes.entry(&line.goal).or_insert(0.0);
            *size = pymax(*size, line.impact);
        }
        let card_worth = if sizes.is_empty() {
            0.0
        } else {
            sizes.values().fold(0.0, |s, v| s + v) / sizes.len() as f64
        };
        let mut finders: Map<Sym, Set<Sym>> = Map::default();
        for tutor in tutors
            .iter()
            .filter(|t| lands.contains(&t.card) && t.to_play && t.waits)
        {
            let found: Set<Sym> = tutor
                .finds
                .iter()
                .copied()
                .filter(|c| lands.contains(c))
                .collect();
            if !found.is_empty() {
                finders.insert(tutor.card, found);
            }
        }
        let mut out = Self {
            lands,
            tutors,
            finds,
            costs,
            turns,
            card_cost,
            card_worth,
            finders,
            seconds: 0.0,
            pieces: Set::default(),
            needs: vec![],
            relevant: vec![],
            odds: RefCell::default(),
            lines,
        };
        out.needs = out
            .lines
            .iter()
            .map(|line| line.needs.iter().map(|n| out.widened(n)).collect())
            .collect();
        out.relevant = out
            .lines
            .iter()
            .zip(&out.needs)
            .map(|(line, needs)| out.cards(line, needs))
            .collect();
        out.pieces = out
            .needs
            .iter()
            .flatten()
            .flat_map(|n| &n.ways)
            .map(|w| w.card)
            .collect();
        out
    }

    /// No line at all.
    pub fn none() -> Self {
        Self::new(vec![], Set::default(), vec![], Map::default(), TURNS, 0.0)
    }

    /// The lines of a compiled deck list (cards with their Engine `rules`); `clock`: `time.monotonic`.
    pub fn of_deck(
        deck: &[Ir],
        max_lines: usize,
        seconds: f64,
        clock: &dyn Fn() -> f64,
    ) -> Rc<DeckLines> {
        let started = clock();
        let main = main_deck(deck);
        let search = PieceSearch::new(build_effect_graph(deck, &[]), "me".into(), &main);
        if search.cards.is_empty() {
            return Rc::new(Self::none());
        }
        let freed = search.freed_copies();
        // (a free cost with a condition is no line by itself: its own lines say what meets the condition)
        let mut lines: Vec<DeckLine> = search
            .pieces(max_lines, seconds, clock)
            .into_iter()
            .filter(|line| {
                line.family != *"alternativeCost" || !freed.iter().any(|f| f.goal == line.goal)
            })
            .collect();
        lines.extend(freed);
        lines.extend(search.land_bursts());
        let total = |name: &Sym| whole(search.cards[name].get("profile").get("cost").get("total"));
        let spells: Vec<i64> = main
            .iter()
            .map(|c| Sym::from(c.get("name").py_str()))
            .filter(|n| search.cards.contains_key(n) && !search.is_land(*n))
            .map(|n| total(&n))
            .collect();
        let card_cost = if spells.is_empty() {
            0.0
        } else {
            spells.iter().sum::<i64>() as f64 / spells.len() as f64
        };
        let lands = search
            .cards
            .keys()
            .copied()
            .filter(|n| search.is_land(*n))
            .collect();
        let tutors = find_tutors(&search.graph, &search.definitions, search.side);
        let costs = search.cards.keys().map(|n| (*n, total(n))).collect();
        let mut out = Self::new(lines, lands, tutors, costs, TURNS, card_cost);
        out.seconds = clock() - started;
        Rc::new(out)
    }

    /// The need with the cards that find one of its cards among its ways: cast from hand.
    fn widened(&self, need: &Need) -> Need {
        let mut ways = need.ways.clone();
        for way in &need.ways {
            for tutor in &self.tutors {
                if !tutor.finds.contains(&way.card) || tutor.to_play && !need.stays {
                    continue;
                }
                let mana = held(&self.costs, tutor.card)
                    + tutor.mana
                    + if tutor.to_play { 0 } else { way.mana };
                let waits = tutor
                    .chapter
                    .filter(|c| *c != 0)
                    .map_or(0, |chapter| (chapter - 1).max(0));
                ways.push(Way {
                    card: tutor.card,
                    mana,
                    delay: way.delay + waits,
                    finds: true,
                    entering: false,
                });
            }
        }
        let mut best: Map<Sym, Way> = Map::default();
        for way in ways {
            let known = best.entry(way.card).or_insert(way);
            if (way.delay, way.mana) < (known.delay, known.mana) {
                *known = way;
            }
        }
        Need {
            ways: best.into_values().collect(),
            stays: need.stays,
            binned: need.binned.clone(),
        }
    }

    fn cards(&self, line: &DeckLine, needs: &[Need]) -> Set<Sym> {
        needs
            .iter()
            .flat_map(|n| &n.ways)
            .map(|w| w.card)
            .chain(line.goal.iter().copied())
            .chain(self.lands.iter().copied())
            .chain(line.needs.iter().flat_map(|n| n.binned.iter().copied()))
            .collect()
    }

    // -- the odds

    /// P(the line is assembled by turn t) for t = 0 (the position) to `turns` - 1. A line whose goal is in play is asked for
    /// the next copy (`Potential` counts the ones in play).
    pub fn assembled(&self, line: usize, seen: &Seen) -> Rc<[f64]> {
        let cards = &self.relevant[line];
        let kept = |counts: &Map<Sym, i64>| {
            sorted_counts(
                counts
                    .iter()
                    .filter(|(c, n)| **n > 0 && cards.contains(*c))
                    .map(|(c, n)| (*c, *n)),
            )
        };
        let zones = [&seen.play, &seen.hand, &seen.graveyard, &seen.library].map(kept);
        let lore = sorted_counts(seen.lore.iter().map(|(c, n)| (*c, *n)));
        let command = seen.command.iter().filter(|(c, _)| cards.contains(*c));
        // (a tax may be 0: one more of each)
        let command = sorted_counts(command.map(|(c, tax)| (*c, tax + 1)));
        let key = (
            line,
            zones,
            [seen.unseen, seen.unknown, seen.mana],
            lore,
            command,
        );
        if let Some(known) = self.odds.borrow().get(&key) {
            return known.clone();
        }
        let mut curve: Vec<f64> = Vec::new();
        for turn in 0..self.turns {
            let odds = self.by(line, seen, turn);
            curve.push(curve.iter().copied().fold(odds, pymax));
        }
        let mut all = self.odds.borrow_mut();
        if all.len() >= CACHE {
            all.clear();
        }
        let odds: Rc<[f64]> = curve.into();
        all.insert(key, odds.clone());
        odds
    }

    /// The need without the cards that would search the library for a copy it no longer holds.
    fn findable(&self, need: &Need, library: &Map<Sym, i64>) -> Need {
        let own: Vec<Sym> = need
            .ways
            .iter()
            .filter(|w| !w.finds && held(library, w.card) > 0)
            .map(|w| w.card)
            .collect();
        let finds = |w: &Way| {
            self.finds
                .get(&w.card)
                .is_some_and(|found| own.iter().any(|c| found.contains(c)))
        };
        Need {
            ways: need
                .ways
                .iter()
                .filter(|w| !w.finds || finds(w))
                .copied()
                .collect(),
            stays: need.stays,
            binned: need.binned.clone(),
        }
    }

    fn by(&self, line: usize, seen: &Seen, turn: i64) -> f64 {
        let (mut play, mut hand) = (seen.play.clone(), seen.hand.clone());
        let mut command = seen.command.clone();
        if !self.lines[line].stays() {
            for card in &self.lines[line].goal {
                play.shift_remove(card); // the copies in play are counted already: this is the next one
            }
        }
        let mut fixed: Vec<i64> = Vec::new(); // the mana of each piece at hand
        let mut missing: Vec<Need> = Vec::new();
        for need in self.needs[line]
            .iter()
            .map(|n| self.findable(n, &seen.library))
        {
            if need.binned.iter().any(|c| held(&seen.graveyard, *c) > 0) {
                continue;
            }
            if let Some(there) = need
                .ways
                .iter()
                .find(|w| need.stays && !w.finds && !w.entering && held(&play, w.card) > 0)
            {
                *play.entry(there.card).or_insert(0) -= 1;
                continue;
            }
            // (from the hand, or a commander from the command zone when it is to be cast)
            let ready = need.ways.iter().filter(|w| turn > w.delay).filter_map(|w| {
                if held(&hand, w.card) > 0 {
                    return Some((w.mana, w.card, true));
                }
                let tax = command.get(&w.card).filter(|_| need.stays || w.finds)?;
                Some((w.mana + tax, w.card, false))
            });
            if let Some((mana, card, in_hand)) = first_min(ready, |w| *w) {
                if in_hand {
                    *hand.entry(card).or_insert(0) -= 1;
                } else {
                    command.shift_remove(&card);
                }
                fixed.push(mana);
                continue;
            }
            missing.push(need);
        }
        if turn == 0 {
            return if fixed.is_empty() && missing.is_empty() {
                1.0
            } else {
                0.0
            };
        }
        let mut library: Map<Sym, i64> = seen
            .library
            .iter()
            .filter(|(_, n)| **n > 0)
            .map(|(c, n)| (*c, *n))
            .collect();
        for tutor in &self.tutors {
            // one in play finds a piece for certain, at a known turn
            if !tutor.waits || held(&play, tutor.card) <= 0 {
                continue;
            }
            let lore = held(&seen.lore, tutor.card);
            let ready = tutor.chapter.map_or(1, |chapter| (chapter - lore).max(1));
            if tutor.chapter.is_some_and(|chapter| lore >= chapter) || turn < ready {
                continue;
            }
            let mut ranks: Vec<usize> = (0..missing.len()).collect();
            ranks.sort_by_key(|i| {
                missing[*i]
                    .ways
                    .iter()
                    .map(|w| held(&library, w.card))
                    .sum::<i64>()
            });
            for i in ranks {
                let need = &missing[i];
                let own = need.ways.iter().filter(|w| {
                    tutor.finds.contains(&w.card)
                        && held(&library, w.card) > 0
                        && turn >= ready + w.delay
                        && (need.stays || !tutor.to_play)
                });
                if let Some(way) = first_min(own, |w| (w.mana, w.card)).copied() {
                    *library.entry(way.card).or_insert(0) -= 1;
                    missing.remove(i);
                    fixed.push(tutor.mana + if tutor.to_play { 0 } else { way.mana });
                    *play.entry(tutor.card).or_insert(0) -= 1;
                    break;
                }
            }
        }
        self.drawn(&missing, &fixed, &library, &hand, seen, turn)
    }

    /// P(the cards seen by `turn` hold every missing need, and the lands that pay for all of it): the sum of the multivariate
    /// hypergeometric weights of the hands that do.
    fn drawn(
        &self,
        missing: &[Need],
        fixed: &[i64],
        library: &Map<Sym, i64>,
        hand: &Map<Sym, i64>,
        seen: &Seen,
        turn: i64,
    ) -> f64 {
        let lands_held: i64 = hand
            .iter()
            .filter(|(c, _)| self.lands.contains(*c))
            .map(|(_, n)| n)
            .sum();
        let pays = |costs: &[i64], drawn: i64| {
            let made = (1..=turn).map(|t| seen.mana + t.min(lands_held + drawn));
            let last = seen.mana + turn.min(lands_held + drawn);
            fixed.iter().chain(costs).copied().max().unwrap_or(0) <= last
                && fixed.iter().chain(costs).sum::<i64>() <= made.sum::<i64>()
        };
        // a card -> the needs it meets, each at its mana
        let mut meets: Map<Sym, Map<usize, i64>> = Map::default();
        for (i, need) in missing.iter().enumerate() {
            for way in need
                .ways
                .iter()
                .filter(|w| held(library, w.card) > 0 && turn > w.delay)
            {
                meets.entry(way.card).or_default().insert(i, way.mana);
            }
        }
        let mut classes: Map<Vec<(usize, i64)>, i64> = Map::default();
        for (card, needs) in &meets {
            let mut needs: Vec<(usize, i64)> = needs.iter().map(|(i, mana)| (*i, *mana)).collect();
            needs.sort_unstable();
            *classes.entry(needs).or_insert(0) += library[card];
        }
        let lands: i64 = library
            .iter()
            .filter(|(c, _)| self.lands.contains(*c) && !meets.contains_key(*c))
            .map(|(_, n)| n)
            .sum();
        let n = seen.unseen.min(seen.unknown + turn);
        let useful: i64 = classes.values().sum::<i64>() + lands;
        let total = seen.unseen.max(useful);
        let rest = total - useful;
        if missing.is_empty() && pays(&[], 0) {
            return 1.0;
        }
        let kinds: Vec<(&Vec<(usize, i64)>, i64)> =
            classes.iter().map(|(k, copies)| (k, *copies)).collect();
        let mut good: u128 = 0;
        let mut drawn = vec![0; kinds.len()];
        loop {
            let left = n - drawn.iter().sum::<i64>();
            if left >= 0 {
                let mut options = Vec::new();
                cheapest(
                    &kinds,
                    missing.len(),
                    0,
                    &mut drawn.clone(),
                    &mut vec![],
                    &mut options,
                );
                if !options.is_empty() {
                    let ways: u128 = kinds
                        .iter()
                        .zip(&drawn)
                        .map(|((_, copies), a)| comb(*copies, *a))
                        .product();
                    for a in 0..=lands.min(left) {
                        if left - a <= rest && options.iter().any(|costs| pays(costs, a)) {
                            good += ways * comb(lands, a) * comb(rest, left - a);
                        }
                    }
                }
            }
            // the next hand (`itertools.product`)
            let Some(k) = (0..kinds.len())
                .rev()
                .find(|k| drawn[*k] < kinds[*k].1.min(n))
            else {
                break;
            };
            drawn[k] += 1;
            drawn[k + 1..].fill(0);
        }
        true_div(good, comb(total, n))
    }
}

/// The costs of every way to give each missing need a card of its own.
fn cheapest(
    kinds: &[(&Vec<(usize, i64)>, i64)],
    needs: usize,
    i: usize,
    left: &mut [i64],
    costs: &mut Vec<i64>,
    out: &mut Vec<Vec<i64>>,
) {
    if i == needs {
        out.push(costs.clone());
        return;
    }
    for (k, (kind, _)) in kinds.iter().enumerate() {
        let cost = kind
            .iter()
            .find(|(need, _)| *need == i)
            .map(|(_, mana)| *mana);
        if let Some(cost) = cost.filter(|_| left[k] > 0) {
            left[k] -= 1;
            costs.push(cost);
            cheapest(kinds, needs, i + 1, left, costs, out);
            costs.pop();
            left[k] += 1;
        }
    }
}

/// (zone, side, kind) of a place that holds a card or a permanent.
type Parts = Option<(Sym, Sym, Sym)>;
/// What the next assembly of my lines reads: the cards per zone, the counts, the targets and the sizes.
type AheadKey = ([Counts; 6], [i64; 4], Vec<u64>);

/// A line whose creature has a bonus of its own that the net follows.
struct Sized {
    line: usize,
    /// Its printed toughness.
    toughness: f64,
    /// (the amount's place, power, toughness per unit of it)
    grows: Vec<(Sym, f64, f64)>,
}

/// What each player still has coming at a marking of one net, in [0, 1]: my deck's lines and the board, `weight` of it
/// counted against damage already dealt.
pub struct Potential {
    pub net: Rc<Live>,
    pub lines: Rc<DeckLines>,
    pub player: Sym,
    pub weight: f64,
    pub land_finders: bool,
    pub clock: bool,
    /// Called for each line whose odds are counted: it may raise to stop.
    pub tick: RefCell<Option<Rc<dyn Fn()>>>,
    pub development: bool,
    pub resources: Option<Resources>,
    /// What the matchup says (`Switches::plan_values`).
    pub plan: Option<PlanValues>,
    split: RefCell<FxHashMap<Sym, Parts>>,
    line_worths: RefCell<FxHashMap<AheadKey, Rc<Vec<(Sym, f64)>>>>,
    makes: Map<Sym, f64>,
    /// By (side, kind): its power, and whether it has infect.
    bodies: Map<(Sym, Sym), (Expr, bool)>,
    sized: Vec<Sized>,
}

impl Potential {
    /// `TreeAgent::turned`
    pub fn turned(&self) {
        crate::later::drops(self.line_worths.take());
        if let Some(resources) = &self.resources {
            resources.turned();
        }
        if let Some(plan) = &self.plan {
            plan.turned();
        }
    }

    pub fn new(
        net: Rc<Live>,
        lines: Option<Rc<DeckLines>>,
        player: Sym,
        weight: f64,
        land_finders: bool,
        clock: bool,
        development: bool,
    ) -> Self {
        let lines = lines.unwrap_or_else(|| Rc::new(DeckLines::none()));
        let mut makes: Map<Sym, f64> = Map::default();
        let mana = sym!("mana:{player}");
        for t in net
            .transitions
            .values()
            .filter(|t| t.is("mana") && t.side == Some(player))
        {
            for (place, _) in &t.inputs {
                let (zone, rest) = place
                    .as_str()
                    .split_once(':')
                    .unwrap_or((place.as_str(), ""));
                let (side, kind) = rest.split_once(':').unwrap_or((rest, ""));
                let tapped = sym!("tapped:{rest}");
                if zone == "bf" && player == *side && t.outputs.iter().any(|(p, _)| *p == tapped) {
                    let made = t
                        .outputs
                        .iter()
                        .filter(|(p, _)| *p == mana)
                        .fold(0.0, |sum, (_, w)| {
                            sum + w.constant().filter(|n| *n != 0.0).unwrap_or(1.0)
                        });
                    let known = makes.entry(kind.into()).or_insert(0.0);
                    *known = pymax(*known, made);
                }
            }
        }
        let bodies = net
            .kinds
            .iter()
            .map(|((side, kind), info)| {
                (
                    (*side, *kind),
                    (power_of(*side, *kind, info), info.keywords.has("infect")),
                )
            })
            .collect();
        let mut grows: Map<Sym, Vec<(Sym, f64, f64)>> = Map::default();
        for (counted, holder, place, unit) in &net.count_unborn {
            let (side, kind) = holder
                .as_str()
                .split_once(':')
                .unwrap_or((holder.as_str(), ""));
            if player == *side {
                let grown = if place.starts_with("boost:") {
                    (*counted, *unit, 0.0)
                } else {
                    (*counted, 0.0, *unit)
                };
                grows.entry(kind.into()).or_default().push(grown);
            }
        }
        let sized = lines
            .lines
            .iter()
            .enumerate()
            .filter_map(|(line, each)| {
                let card = each.body.as_ref()?.card;
                let grows = grows.get(&card)?.clone();
                Some(Sized {
                    line,
                    toughness: net.kinds[&(player, card)].toughness,
                    grows,
                })
            })
            .collect();
        let resources = development.then(|| Resources::new(net.clone()));
        Self {
            net,
            lines,
            player,
            weight,
            land_finders,
            clock,
            tick: RefCell::default(),
            development,
            resources,
            plan: None,
            split: RefCell::default(),
            line_worths: RefCell::default(),
            makes,
            bodies,
            sized,
        }
    }

    /// The card a permanent's kind is of (a kind with a keyword or an Aura is its card's).
    pub fn card(&self, side: Sym, kind: Sym) -> Sym {
        card_of_kind(&self.net, side, kind)
    }

    /// `side`'s permanents by kind (blocked attackers included).
    pub fn in_play(&self, marking: &Marking, side: Sym) -> Map<Sym, i64> {
        let mut out: Map<Sym, i64> = Map::default();
        for (place, count) in marking.iter() {
            let Some((zone, _, kind)) = self.parts(place).filter(|parts| parts.1 == side) else {
                continue;
            };
            if zone == *PAIR || IN_PLAY_ZONES.contains(&zone.as_str()) && count >= 1.0 {
                *out.entry(kind).or_insert(0) += count as i64;
            }
        }
        out
    }

    /// (zone, side, kind) of a place that holds a card or a permanent (a blocked attacker's zone is `PAIR`), None for any
    /// other: split once per net, since every reading asks for every place.
    fn parts(&self, place: Sym) -> Parts {
        *self.split.borrow_mut().entry(place).or_insert_with(|| {
            if let Some((side, kind)) = self.net.pairs.get(&place) {
                return Some((PAIR.into(), *side, *kind));
            }
            let mut parts = place.as_str().splitn(3, ':');
            let (zone, side, kind) = (parts.next()?, parts.next()?, parts.next()?);
            (IN_PLAY_ZONES.contains(&zone) || HELD_ZONES.contains(&zone))
                .then(|| (zone.into(), side.into(), kind.into()))
        })
    }

    pub fn seen(&self, marking: &Marking) -> Seen {
        let me = self.player;
        let mut seen = Seen::default();
        for (place, count) in marking.iter() {
            let Some((zone, _, kind)) = self
                .parts(place)
                .filter(|parts| parts.1 == me && count >= 1.0)
            else {
                continue;
            };
            let counts = match zone.as_str() {
                "hand" => &mut seen.hand,
                "gy" => &mut seen.graveyard,
                "lib" => &mut seen.library,
                "command" => {
                    let casts = marking.at(sym!("commandCasts:{me}:{kind}"));
                    seen.command.insert(kind, 2 * casts as i64);
                    continue;
                }
                "lore" => {
                    if let Some((name, chapter)) = kind
                        .as_str()
                        .rsplit_once(':')
                        .filter(|(name, _)| !name.is_empty())
                        && !chapter.is_empty()
                        && chapter.chars().all(|c| c.is_ascii_digit())
                    {
                        let known = seen.lore.entry(name.into()).or_insert(0);
                        *known = chapter.parse().unwrap_or(0).max(*known);
                    }
                    continue;
                }
                _ => continue,
            };
            *counts.entry(kind).or_insert(0) += count as i64;
        }
        let kinds = self.in_play(marking, me);
        for (kind, count) in &kinds {
            *seen.play.entry(self.card(me, *kind)).or_insert(0) += count;
        }
        seen.unknown =
            (marking.at(sym!("hand:{me}")) as i64 - seen.hand.values().sum::<i64>()).max(0);
        seen.unseen = marking.at(sym!("lib:{me}")) as i64 + seen.unknown;
        let mut mana = kinds.iter().fold(0.0, |sum, (kind, n)| {
            sum + self.makes.get(kind).copied().unwrap_or(0.0) * *n as f64
        });
        if self.land_finders {
            mana += self
                .lines
                .finders
                .iter()
                .filter(|(_, finds)| finds.iter().any(|land| held(&seen.library, *land) > 0))
                .map(|(card, _)| held(&seen.play, *card))
                .sum::<i64>() as f64;
        }
        seen.mana = mana as i64;
        seen
    }

    /// What `loser` has left to lose at `root`: its life, its poison counters to ten, its library.
    fn targets(&self, root: &Marking, loser: Sym) -> WinTargets {
        let get = |place: &str| root.at(sym!("{place}:{loser}"));
        let life = get("startLife") + get("lifeGained") - get("lifeLost");
        WinTargets {
            life: pymax(1.0, life),
            poison: pymax(1.0, 10.0 - get("poison")),
            library: pymax(1.0, get("lib")),
        }
    }

    fn other(&self, player: Sym) -> Sym {
        self.net
            .players
            .iter()
            .copied()
            .find(|p| *p != player)
            .expect("two players")
    }

    /// The share of the win that `hits` attacks of this creature of `player`'s, unblocked, are by its combat damage as a
    /// commander (CR 903.10a), from what it has dealt at `root`. 0 for any other.
    fn commander_share(
        &self,
        root: &Marking,
        player: Sym,
        card: Sym,
        power: f64,
        hits: f64,
    ) -> f64 {
        let loser = self.other(player);
        let dealt = sym!("commanderDamage:{loser}:{player}:{card}");
        if power <= 0.0 || !self.net.has(dealt) {
            return 0.0;
        }
        pymin(
            1.0,
            power * hits / pymax(1.0, COMMANDER_DAMAGE - root.at(dealt)),
        )
    }
    /// `commander_share` for a permanent's kind: a token or another card that copies the commander is none.
    fn kind_share(&self, root: &Marking, player: Sym, kind: Sym, power: f64, hits: f64) -> f64 {
        let info = self.net.kinds.get(&(player, kind));
        let own = info.filter(|k| !k.token && k.card_copy && k.copy_of.is_none());
        let card = own
            .and_then(|k| k.card)
            .filter(|_| owner_of(player, kind) == player);
        card.map_or(0.0, |card| {
            self.commander_share(root, player, card, power, hits)
        })
    }

    /// The attacks `player` still makes before the other side's board, unblocked, kills it: the one whose turn it is attacks
    /// first. At least one, at most `CLOCK_HITS`.
    pub fn attacks_left(&self, marking: &Marking, player: Sym) -> i64 {
        let other = self.other(player);
        let mut pushed = Push::default();
        let mut led = 0.0;
        for (kind, count) in self.in_play(marking, other) {
            if let Some((power, infect)) = self.bodies.get(&(other, kind)) {
                let one = self.kind_share(marking, other, kind, power.value(marking), 1.0);
                led = pymax(led, one);
                pushed =
                    pushed + combat_push(power.value(marking), *infect, 0.0).scaled(count as f64);
            }
        }
        let taken = pymax(led, win_share(&pushed, &self.targets(marking, player)));
        if taken <= 0.0 {
            return CLOCK_HITS;
        }
        let first = STEPS
            .iter()
            .any(|step| marking.at(phase_place(&player, step)) >= 1.0);
        CLOCK_HITS.min(((1.0 / taken - 1e-9).ceil() as i64 - i64::from(!first)).max(1))
    }

    /// Each thing `player` has coming, and the share of the win it is worth (unweighted): the permanents in play, one entry a
    /// copy, then (mine only) the next assembly of each line.
    pub fn worths(&self, marking: &Marking, root: &Marking, player: Sym) -> Vec<(Sym, f64)> {
        let loser = self.other(player);
        let from = if self.clock { marking } else { root };
        let targets = self.targets(from, loser);
        let hits = if self.clock {
            self.attacks_left(marking, player)
        } else {
            CLOCK_HITS
        };
        let mine = player == self.player;
        let kinds = self.in_play(marking, player);
        let mut goals: Map<Sym, f64> = Map::default();
        let mut sizes = if mine {
            self.sizes(marking, &targets, hits)
        } else {
            Map::default()
        };
        for (i, line) in self.lines.lines.iter().enumerate().filter(|_| mine) {
            let Some(body) = &line.body else { continue };
            let led = self.commander_share(from, player, body.card, body.power, hits as f64);
            if led > 0.0 {
                let known = sizes
                    .entry(i)
                    .or_insert_with(|| line.size(&targets, hits, 0.0, false));
                *known = pymax(*known, led);
            }
        }
        let size_of = |i: usize| {
            sizes
                .get(&i)
                .copied()
                .unwrap_or_else(|| self.lines.lines[i].size(&targets, hits, 0.0, false))
        };
        if mine {
            for (i, line) in self
                .lines
                .lines
                .iter()
                .enumerate()
                .filter(|(_, line)| !line.stays())
            {
                for card in &line.goal {
                    let known = goals.entry(*card).or_insert(0.0);
                    *known = pymax(*known, size_of(i));
                }
            }
        }
        let views = self.plan.as_ref().map(|plan| plan.views(marking));
        let planned: Map<Sym, InPlay> = self.plan.as_ref().map_or_else(Map::default, |plan| {
            let powers: Vec<(Sym, f64)> = kinds
                .keys()
                .filter_map(|k| Some((*k, self.bodies.get(&(player, *k))?.0.value(marking))))
                .collect();
            plan.in_play(
                marking,
                views.as_ref().expect("read with it"),
                player,
                &powers,
                &targets,
            )
        });
        let mut out: Vec<(Sym, f64)> = Vec::new();
        for (kind, count) in kinds {
            let mut size = 0.0;
            if let Some((power, infect)) = self.bodies.get(&(player, kind)) {
                let attack = combat_push(power.value(marking), *infect, 0.0);
                size = impact(&Push::default(), &attack, &targets, hits);
                let power = power.value(marking);
                size = pymax(
                    size,
                    self.kind_share(from, player, kind, power, hits as f64),
                );
            }
            let card = self.card(player, kind);
            size = pymax(size, goals.get(&card).copied().unwrap_or(0.0));
            if let Some(plan) = planned.get(&kind) {
                let infect = self.bodies.get(&(player, kind)).is_some_and(|b| b.1);
                let attack = combat_push(plan.power, infect, 0.0);
                size = pymax(size, impact(&Push::default(), &attack, &targets, hits));
                size = pymin(1.0, pymax(size, plan.lines) * (1.0 + plan.safer));
            }
            if size > 0.0 {
                out.extend(std::iter::repeat_n((card, size), count.max(0) as usize));
            }
        }
        if mine && !self.lines.lines.is_empty() {
            out.extend(
                self.lines_ahead(&self.seen(marking), &targets, hits, &sizes)
                    .iter()
                    .copied(),
            );
        }
        if let Some(resources) = &self.resources {
            let cards = resources.cards(marking, player);
            if cards > 0.0 {
                out.push(("cards and mana".into(), 1.0 - (1.0 - CARD).powf(cards)));
            }
        }
        if let (Some(plan), Some(views)) = (&self.plan, &views) {
            let against = self.targets(from, player);
            let kept = plan.reserve(marking, root, views, player, &against, hits);
            out.extend(kept.into_iter().map(|worth| ("answer kept".into(), worth)));
        }
        out
    }

    /// The impact of each line whose creature's own bonus depends on the game (`sized`), at the size it would have at
    /// `marking`.
    fn sizes(&self, marking: &Marking, targets: &WinTargets, hits: i64) -> Map<usize, f64> {
        self.sized
            .iter()
            .map(
                |Sized {
                     line,
                     toughness,
                     grows,
                 }| {
                    let power = grows
                        .iter()
                        .fold(0.0, |sum, (place, per, _)| sum + per * marking.at(*place));
                    let left = toughness
                        + grows
                            .iter()
                            .fold(0.0, |sum, (place, _, per)| sum + per * marking.at(*place));
                    (
                        *line,
                        self.lines.lines[*line].size(targets, hits, power, left <= 0.0),
                    )
                },
            )
            .collect()
    }

    /// What a card of mine spent for nothing costs: the mean worth of a threat of my deck. With the cards themselves counted
    /// (`resources`), the position after it says so already.
    pub fn card_lost(&self) -> f64 {
        if self.resources.is_some() {
            0.0
        } else {
            self.weight * self.lines.card_worth
        }
    }

    /// The next assembly of each line of mine, once per hand, board and library: most readings of a decision end with the
    /// same ones.
    fn lines_ahead(
        &self,
        seen: &Seen,
        targets: &WinTargets,
        hits: i64,
        sizes: &Map<usize, f64>,
    ) -> Rc<Vec<(Sym, f64)>> {
        let zones = [
            &seen.play,
            &seen.hand,
            &seen.graveyard,
            &seen.library,
            &seen.lore,
            &seen.command,
        ]
        .map(|zone| sorted_counts(zone.iter().map(|(c, n)| (*c, *n))));
        let numbers = [targets.life, targets.poison, targets.library]
            .into_iter()
            .chain(sizes.values().copied());
        let key = (
            zones,
            [seen.unseen, seen.unknown, seen.mana, hits],
            numbers.map(f64::to_bits).collect::<Vec<u64>>(),
        );
        if let Some(known) = self.line_worths.borrow().get(&key) {
            return known.clone();
        }
        let tick = self.tick.borrow().clone();
        let mut best: Map<&[Sym], f64> = Map::default();
        for (i, line) in self.lines.lines.iter().enumerate() {
            if let Some(tick) = &tick {
                tick();
            }
            let odds = self.lines.assembled(i, seen);
            let odds = if self.clock {
                &odds[..odds.len().min(hits as usize + 1)]
            } else {
                &odds[..]
            };
            let size = sizes
                .get(&i)
                .copied()
                .unwrap_or_else(|| line.size(targets, hits, 0.0, false));
            let worth = size * odds.iter().fold(0.0, |sum, p| sum + p) / odds.len() as f64;
            let known = best.entry(&line.goal).or_insert(0.0);
            *known = pymax(*known, worth);
        }
        let name = |goal: &[Sym]| {
            Sym::from(
                goal.iter()
                    .map(|g| g.as_str())
                    .collect::<Vec<&str>>()
                    .join(" + "),
            )
        };
        let found: Rc<Vec<(Sym, f64)>> = Rc::new(
            best.into_iter()
                .filter(|(_, worth)| *worth > 0.0)
                .map(|(goal, worth)| (name(goal), worth))
                .collect(),
        );
        let mut all = self.line_worths.borrow_mut();
        if all.len() >= CACHE {
            all.clear();
        }
        all.insert(key, found.clone());
        found
    }

    /// The share of the win `player` has coming at `marking`. Each thing on its own may be blocked, removed or come too late
    /// (`weight`), so with one threat ready a second one still counts. Without `development` the doubt is on the whole.
    pub fn share(&self, marking: &Marking, root: &Marking, player: Sym) -> f64 {
        let worths = self.worths(marking, root, player);
        if self.development {
            return 1.0
                - worths
                    .iter()
                    .fold(1.0, |left, (_, worth)| left * (1.0 - self.weight * worth));
        }
        self.weight
            * (1.0
                - worths
                    .iter()
                    .fold(1.0, |left, (_, worth)| left * (1.0 - worth)))
    }

    /// What losing these permanents of mine together, each a kind or a card, takes off my share: its attacks, its mana, and
    /// the lines that need it.
    pub fn pieces_value(&self, marking: &Marking, root: &Marking, cards: &[Sym]) -> f64 {
        let me = self.player;
        let mut without = marking.clone();
        for card in cards {
            let found = without
                .iter()
                .filter(|(_, n)| *n >= 1.0)
                .filter_map(|(place, _)| {
                    let (zone, side, kind) = self.parts(place)?;
                    let named = IN_PLAY_ZONES.contains(&zone.as_str())
                        && side == me
                        && (kind == *card || self.card(me, kind) == *card);
                    named.then_some((kind != *card, place, kind))
                });
            // (the kind of that name before the card's others)
            let Some((_, place, kind)) = found.min() else {
                continue;
            };
            without.add(place, -1.0);
            without.add(sym!("gy:{me}:{}", self.card(me, kind)), 1.0);
        }
        self.share(marking, root, me) - self.share(&without, root, me)
    }
}

/// The card a permanent's kind is of.
pub(crate) fn card_of_kind(net: &Live, side: Sym, kind: Sym) -> Sym {
    let known = net
        .kinds
        .get(&(side, kind))
        .and_then(|info| info.card)
        .filter(|card| !card.is_empty());
    known.unwrap_or_else(|| kind.as_str().split('+').next().unwrap_or("").into())
}

// Not used by v5, not ported: Potential.piece_value
