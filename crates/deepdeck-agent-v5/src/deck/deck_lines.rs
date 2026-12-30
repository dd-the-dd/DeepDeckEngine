//! Port of `deck_lines.py`: my deck's winning lines read at a position, how likely each is to be assembled, and when.

use crate::deck::cast_report::card_effect;
use crate::deck::lethal::keywords_of;
use crate::deck::line_odds::{Alternative, Cost, Group, Then, ZERO, comb, cost_key, true_div};
use crate::deck::lines::{Node, PieceSearch, chapters, whole};
use crate::deck::paying::{
    Act, COLOURS, Counted, Job, Made, Plan, Playable, Price, Source, Sources, Step, Toll,
};
use crate::deck::resources::{CARD, Resources};
use crate::deck::win::{
    CLOCK_HITS, Push, WinTargets, combat_push, impact, share as win_share, toxic_of,
};
use deepdeck_net::cards::cast_profile::matches;
use deepdeck_net::cards::graph::{build_effect_graph, main_deck};
use deepdeck_net::cards::routes::RouteFinder;
use deepdeck_net::kinds::power_of;
use deepdeck_net::marking::Tokens;
use deepdeck_net::pynum::{first_max, first_min, pymax};
use deepdeck_net::zones::{IN_PLAY_ZONES, STEPS, phase_place};
use deepdeck_net::{
    Expr, Family, Guard, Ir, Live, Map, Marking, PetriNet, Set, Sym, Transition, constant, sym,
};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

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
const HELD_ZONES: [&str; 4] = ["hand", "gy", "lib", "lore"];
/// The zone `Potential::parts` gives a blocked attacker.
const PAIR: &str = "blocked";

/// One card that meets a need: what it asks for from the hand, in order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Way {
    pub card: Sym,
    pub steps: Rc<[Step]>,
    /// It is no piece itself: cast from hand, it finds one.
    pub finds: bool,
}

impl Way {
    pub fn new(card: Sym, steps: Vec<Step>) -> Self {
        Self {
            card,
            steps: steps.into(),
            finds: false,
        }
    }
    /// A spell, or a land.
    pub fn cast(card: Sym, price: Price) -> Self {
        Self::new(card, vec![Step::new(card, Act::Cast, price)])
    }
    /// Its mana as printed, all its turns together.
    pub fn mana(&self) -> i64 {
        self.steps.iter().map(|s| s.price.total()).sum()
    }
    /// The turns it takes after the one it is played.
    pub fn delay(&self) -> i64 {
        self.steps.iter().map(|s| s.wait).sum()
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
    pub mana: Cost,
    /// It taps the card or gives it up; it waits for a creature to be able to tap.
    pub taps: bool,
    pub sick: bool,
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
    pub lore: Map<Sym, i64>,
    /// Those in play that are untapped and may tap.
    pub ready: Map<Sym, i64>,
    /// What makes mana each turn (and my other lands), and what is used up as it does.
    pub there: Counted,
    pub once: Counted,
    /// The same, of what may still be used this turn (the mana there already is one).
    pub there_now: Counted,
    pub once_now: Counted,
    /// The lands I may play in a turn.
    pub drops: i64,
    /// My cards as sources, and whether they enter tapped, under a number.
    pub cards: (u32, Rc<CardSources>),
    /// What the position adds to the price of each step.
    pub tolls: Vec<Toll>,
}

pub type CardSources = Map<Sym, (u16, bool)>;

fn held(cards: &Map<Sym, i64>, card: Sym) -> i64 {
    cards.get(&card).copied().unwrap_or(0)
}

impl PieceSearch {
    /// The complete lines, best bound first (`time.monotonic` is `clock`).
    pub fn pieces(&self, max_lines: usize, seconds: f64, clock: &dyn Fn() -> f64) -> Vec<DeckLine> {
        let started = clock();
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
                let line = self.line(&node.goal, node.family, &node.groups, node.impact);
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

    fn line(&self, goal: &[Sym], family: Sym, groups: &[Group], size: f64) -> DeckLine {
        let needs = groups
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
                        .map(|a| Way::new(a.card, self.steps(group, a)))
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

impl PieceSearch {
    /// What a piece asks for from the hand to the end of its part: the card itself, then its ability.
    fn steps(&self, group: &Group, piece: &Alternative) -> Vec<Step> {
        let (role, card) = (group.role.as_str(), piece.card);
        if matches!(role, "inHand" | "pitch") {
            return vec![];
        }
        // (what brings a card back, or grows a creature, comes after it is there)
        let after = matches!(role, "reanimation" | "pump") && group.phase == "deploy";
        let land = self.cards.contains_key(&card) && self.is_land(card);
        let act = if land { Act::Land } else { Act::Cast };
        let mut steps = vec![Step {
            rank: u8::from(after && piece.does == Then::Nothing),
            ..Step::new(card, act, Price::of(&piece.cost))
        }];
        let mut rank = steps[0].rank;
        let price = Price::of(&piece.then);
        match piece.does {
            Then::Use => {
                let (taps, sick) = self.uses(card, &piece.then);
                rank = if BINS.contains(&role) { 0 } else { 2 };
                steps.push(Step {
                    wait: i64::from(sick),
                    taps,
                    rank,
                    ..Step::new(card, Act::Use, price)
                });
            }
            Then::Cast(other) => {
                rank = 2;
                steps.push(Step {
                    rank,
                    ..Step::new(other, Act::Cast, price)
                });
            }
            Then::Nothing => {}
        }
        let wait = group.delay.max(i64::from(piece.sick));
        if wait > 0 {
            steps.push(Step {
                wait,
                taps: piece.sick,
                rank,
                ..Step::new(card, Act::Ready, Price::default())
            });
        }
        steps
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
            cost_key(&routes.enabler_cost(edge.get("via")).0)
        } else {
            ZERO
        };
        let own = |kinds: &[&str]| {
            used && rule.is_some_and(|rule| {
                rule.get("costs").items().iter().any(|c| {
                    kinds.contains(&c.kind())
                        && c.get("permanent").or(c.get("object")).kind() == "self"
                })
            })
        };
        let creature = definitions
            .get(&name)
            .is_some_and(|d| d.get("typeLine").py_str().contains("Creature"));
        let tutor = Tutor {
            card: name,
            finds,
            to_play,
            mana,
            taps: own(&["tap", "sacrificePermanent", "exileSource"]),
            sick: creature && own(&["tap"]) && !keywords_of(rules).iter().any(|k| *k == *"haste"),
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
/// What the odds of a line read: the line, its cards per zone, the counts, the lore, and what pays.
type OddsKey = (usize, [Counts; 4], [i64; 3], Counts, Paid);
/// What pays for a line: what makes mana, what is used up as it does, what my cards make, what the position asks for more.
type Paid = (Counted, Counted, u32, Vec<Toll>);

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
    /// What each card costs as cast (what a card found into my hand still does).
    pub costs: Map<Sym, Price>,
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
    /// The colours each line's costs tell apart.
    colours: Vec<u8>,
    /// The ability of each of `tutors` as a step.
    uses: Vec<Step>,
    /// The steps whose price a position may change, by `Step::toll` (the first: none).
    pub asked: Vec<(Sym, Act, Price)>,
    pub sources: RefCell<Sources>,
    /// Each list of what my cards make, under a number.
    made: RefCell<FxHashMap<Vec<(Sym, u16, bool)>, (u32, Rc<CardSources>)>>,
    odds: RefCell<FxHashMap<OddsKey, Rc<[f64]>>>,
}

impl DeckLines {
    pub fn new(
        lines: Vec<DeckLine>,
        lands: Set<Sym>,
        tutors: Vec<Tutor>,
        costs: Map<Sym, Price>,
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
            colours: vec![],
            uses: vec![],
            asked: vec![(Sym::new(""), Act::Ready, Price::default())],
            sources: RefCell::default(),
            made: RefCell::default(),
            odds: RefCell::default(),
            lines,
        };
        out.needs = out
            .lines
            .iter()
            .map(|line| line.needs.iter().map(|n| out.widened(n)).collect())
            .collect();
        out.uses = out.tutors.iter().map(Self::used).collect();
        let mut asked = std::mem::take(&mut out.asked);
        let mut numbered = |step: &Step| {
            let mut step = *step;
            if matches!(step.act, Act::Cast | Act::Use) {
                let this = (step.card, step.act, step.price);
                let known = asked.iter().position(|a| *a == this);
                step.toll = known.unwrap_or_else(|| {
                    asked.push(this);
                    asked.len() - 1
                }) as u16;
            }
            step
        };
        for step in &mut out.uses {
            *step = numbered(step);
        }
        for way in out.needs.iter_mut().flatten().flat_map(|n| &mut n.ways) {
            way.steps = way.steps.iter().map(&mut numbered).collect();
        }
        out.asked = asked;
        let found = out.uses.iter().fold(0, |all, s| all | s.price.colours());
        out.colours = out
            .needs
            .iter()
            .map(|needs| {
                let ways = needs.iter().flat_map(|n| &n.ways);
                ways.flat_map(|w| w.steps.iter())
                    .fold(found, |all, s| all | s.price.colours())
            })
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
        let costs = search
            .cards
            .keys()
            .map(|n| (*n, Price::of(&search.cost(*n))))
            .collect();
        let mut out = Self::new(lines, lands, tutors, costs, TURNS, card_cost);
        out.seconds = clock() - started;
        Rc::new(out)
    }

    /// The ability of a tutor in play.
    fn used(tutor: &Tutor) -> Step {
        Step {
            taps: tutor.taps,
            ..Step::new(tutor.card, Act::Use, Price::of(&tutor.mana))
        }
    }

    /// What a card found still asks for: itself from the hand, or only what comes after when it is put into play.
    fn found<'a>(tutor: &Tutor, way: &'a Way) -> &'a [Step] {
        let arrives = |s: &&Step| matches!(s.act, Act::Cast | Act::Land);
        let skipped = usize::from(tutor.to_play && way.steps.first().filter(arrives).is_some());
        &way.steps[skipped..]
    }

    /// The need with the cards that find one of its cards among its ways: cast from hand.
    fn widened(&self, need: &Need) -> Need {
        let mut ways = need.ways.clone();
        for way in &need.ways {
            for tutor in &self.tutors {
                if !tutor.finds.contains(&way.card) || tutor.to_play && !need.stays {
                    continue;
                }
                let card = tutor.card;
                let mut steps = vec![if self.lands.contains(&card) {
                    Step::new(card, Act::Land, Price::default())
                } else {
                    let price = self.costs.get(&card).copied().unwrap_or_default();
                    Step::new(card, Act::Cast, price)
                }];
                if let Some(chapter) = tutor.chapter {
                    if chapter > 1 {
                        steps.push(Step {
                            wait: chapter - 1,
                            ..Step::new(card, Act::Ready, Price::default())
                        });
                    }
                } else if tutor.waits {
                    steps.push(Step {
                        wait: i64::from(tutor.sick),
                        ..Self::used(tutor)
                    });
                }
                if let (true, Some(arrives), Some(last)) =
                    (tutor.to_play, way.steps.first(), steps.last_mut())
                {
                    last.rank = arrives.rank;
                }
                steps.extend(Self::found(tutor, way));
                ways.push(Way {
                    finds: true,
                    ..Way::new(card, steps)
                });
            }
        }
        let mut best: Map<Sym, Way> = Map::default();
        for way in ways {
            let known = best.entry(way.card).or_insert_with(|| way.clone());
            if (way.delay(), way.mana()) < (known.delay(), known.mana()) {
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

    /// The number of a list of what my cards make, and the list.
    pub fn cards_make(&self, mut cards: Vec<(Sym, u16, bool)>) -> (u32, Rc<CardSources>) {
        cards.sort_unstable();
        let mut made = self.made.borrow_mut();
        let next = made.len() as u32;
        made.entry(cards)
            .or_insert_with_key(|cards| {
                let all = cards.iter().map(|(c, n, tapped)| (*c, (*n, *tapped)));
                (next, Rc::new(all.collect()))
            })
            .clone()
    }

    /// The sources as the costs of the line tell them apart.
    fn narrowed(&self, line: usize, there: &Counted) -> Counted {
        let mut sources = self.sources.borrow_mut();
        let mut out: Map<u16, i64> = Map::default();
        for (number, n) in there {
            *out.entry(sources.narrowed(*number, self.colours[line]))
                .or_insert(0) += n;
        }
        let mut out: Counted = out.into_iter().collect();
        out.sort_unstable();
        out
    }

    /// Whether the line is assembled at the position itself: its pieces are in place, and what is untapped pays for the rest.
    pub fn done(&self, line: usize, seen: &Seen) -> bool {
        self.by(line, seen, 0) >= 1.0
    }

    /// P(the line is assembled by turn t) for t = 0 (the position) to `turns` - 1. A line whose goal is in play is asked for
    /// the next copy (`Potential` counts the ones in play).
    pub fn assembled(&self, line: usize, seen: &Seen) -> Rc<[f64]> {
        if self.done(line, seen) {
            return vec![1.0; self.turns as usize].into();
        }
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
        let paid = (
            self.narrowed(line, &seen.there),
            self.narrowed(line, &seen.once),
            seen.cards.0,
            seen.tolls.clone(),
        );
        let key = (
            line,
            zones,
            [seen.unseen, seen.unknown, seen.drops],
            lore,
            paid,
        );
        if let Some(known) = self.odds.borrow().get(&key) {
            return known.clone();
        }
        let mut curve: Vec<f64> = vec![0.0];
        for turn in 1..self.turns {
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
                .cloned()
                .collect(),
            stays: need.stays,
            binned: need.binned.clone(),
        }
    }

    /// The steps at the position.
    fn jobs(&self, line: usize, steps: &[Step], seen: &Seen) -> Vec<Job> {
        let mut sources = self.sources.borrow_mut();
        let mut jobs: Vec<Job> = steps
            .iter()
            .map(|step| {
                let toll = seen.tolls.get(step.toll as usize).copied();
                let toll = toll.unwrap_or_default();
                let mut price = step.price;
                price.generic = (price.generic + toll.more).max(0);
                let source = seen.cards.1.get(&step.card).map(|(number, tapped)| {
                    (sources.narrowed(*number, self.colours[line]), *tapped)
                });
                Job {
                    act: step.act,
                    price,
                    toll,
                    wait: step.wait,
                    taps: step.taps,
                    rank: step.rank,
                    source,
                }
            })
            .collect();
        for i in 1..jobs.len() {
            let tapped = jobs[i - 1].act == Act::Land && jobs[i - 1].source.is_some_and(|s| s.1);
            if tapped && jobs[i].act == Act::Use && jobs[i].taps {
                jobs[i].wait = jobs[i].wait.max(1);
            }
        }
        jobs
    }

    fn by(&self, line: usize, seen: &Seen, turn: i64) -> f64 {
        if turn == 0 {
            let there = |need: &Need| {
                need.binned.iter().any(|c| held(&seen.graveyard, *c) > 0)
                    || need.stays
                        && need
                            .ways
                            .iter()
                            .any(|w| !w.finds && held(&seen.play, w.card) > 0)
            };
            if !self.needs[line].iter().all(there) {
                return 0.0;
            }
        }
        let (mut play, mut ready) = (seen.play.clone(), seen.ready.clone());
        if !self.lines[line].stays() {
            for card in &self.lines[line].goal {
                play.shift_remove(card); // the copies in play are counted already: this is the next one
            }
        }
        let mut chains: Vec<Rc<[Job]>> = Vec::new(); // what each piece in place still asks for
        let mut kept: Counted = Vec::new();
        let mut missing: Vec<Need> = Vec::new();
        for need in self.needs[line]
            .iter()
            .map(|n| self.findable(n, &seen.library))
        {
            if need.binned.iter().any(|c| held(&seen.graveyard, *c) > 0) {
                continue;
            }
            let Some(there) = need
                .ways
                .iter()
                .find(|w| need.stays && !w.finds && held(&play, w.card) > 0)
            else {
                if turn == 0 {
                    return 0.0;
                }
                missing.push(need);
                continue;
            };
            *play.entry(there.card).or_insert(0) -= 1;
            let uses = there.steps.iter().position(|s| s.act == Act::Use);
            let mut left = uses.map_or(vec![], |i| self.jobs(line, &there.steps[i..], seen));
            if turn == 0 && there.steps.iter().any(|s| s.taps) {
                // it has to tap now
                let able = ready.entry(there.card).or_insert(0);
                *able -= 1;
                if *able < 0 {
                    return 0.0;
                }
                left.iter_mut().take(1).for_each(|job| job.wait = 0);
            }
            if self.lands.contains(&there.card)
                && let Some((number, _)) = seen.cards.1.get(&there.card)
            {
                let mut sources = self.sources.borrow_mut();
                kept.push((sources.narrowed(*number, self.colours[line]), 1));
            }
            if !left.is_empty() {
                chains.push(left.into());
            }
        }
        if chains.is_empty() && missing.is_empty() {
            return 1.0;
        }
        if turn == 0 {
            let (there, once) = (
                self.narrowed(line, &seen.there_now),
                self.narrowed(line, &seen.once_now),
            );
            let sources = self.sources.borrow();
            let plan = Plan {
                sources: &sources,
                chains: &chains,
                drops: 0,
                last: 0,
            };
            return f64::from(plan.works(0, vec![], &there, &once, kept));
        }
        // the cards that meet a need or make mana, those that do the same together
        let mut classes: Vec<Class> = Vec::new();
        let mut add = |meets: Vec<(usize, Rc<[Job]>)>, land: Option<(u16, bool)>, have, left| {
            if meets.is_empty() && land.is_none() || have + left <= 0 {
                return;
            }
            let same = classes
                .iter_mut()
                .find(|c| c.land == land && c.meets == meets);
            match same {
                Some(class) => {
                    class.have += have;
                    class.left += left;
                }
                None => classes.push(Class {
                    meets,
                    land,
                    have,
                    left,
                }),
            }
        };
        let mut useful = 0;
        let cards: Set<Sym> = seen
            .hand
            .keys()
            .chain(seen.library.keys())
            .copied()
            .collect();
        for card in cards {
            let (have, left) = (held(&seen.hand, card), held(&seen.library, card).max(0));
            let meets: Vec<(usize, Rc<[Job]>)> = missing
                .iter()
                .enumerate()
                .filter_map(|(i, need)| {
                    let way = need.ways.iter().find(|w| w.card == card)?;
                    (turn > way.delay()).then(|| (i, self.jobs(line, &way.steps, seen).into()))
                })
                .collect();
            let land = seen
                .cards
                .1
                .get(&card)
                .filter(|_| self.lands.contains(&card))
                .map(|(number, tapped)| {
                    let mut sources = self.sources.borrow_mut();
                    (sources.narrowed(*number, self.colours[line]), *tapped)
                })
                .filter(|(number, _)| self.sources.borrow().makes(*number));
            if !meets.is_empty() || land.is_some() {
                useful += left;
            }
            add(meets, land, have, left);
        }
        for (tutor, used) in self.tutors.iter().zip(&self.uses) {
            // one in play finds a piece for certain, at a known turn
            let copies = held(&play, tutor.card);
            if !tutor.waits || copies <= 0 {
                continue;
            }
            let lore = held(&seen.lore, tutor.card);
            let ready = tutor.chapter.map_or(1, |chapter| (chapter - lore).max(1));
            if tutor.chapter.is_some_and(|chapter| lore >= chapter) || turn < ready {
                continue;
            }
            let first = if tutor.chapter.is_some() {
                Step {
                    wait: ready,
                    ..Step::new(tutor.card, Act::Ready, Price::default())
                }
            } else {
                *used
            };
            let meets = missing
                .iter()
                .enumerate()
                .filter_map(|(i, need)| {
                    let own = need.ways.iter().filter(|w| {
                        !w.finds
                            && tutor.finds.contains(&w.card)
                            && held(&seen.library, w.card) > 0
                            && turn >= ready + w.delay()
                            && (need.stays || !tutor.to_play)
                    });
                    let way = first_min(own, |w| (w.mana(), w.card))?;
                    let steps = [&[first][..], Self::found(tutor, way)].concat();
                    Some((i, self.jobs(line, &steps, seen).into()))
                })
                .collect();
            add(meets, None, copies, 0);
        }
        classes.sort_by_key(|c| c.meets.is_empty()); // (the lands last: a piece missing ends the count sooner)
        let total = seen.unseen.max(useful);
        let there = self.narrowed(line, &seen.there);
        let once = self.narrowed(line, &seen.once);
        let sources = self.sources.borrow();
        let hands = Hands {
            plan: Plan {
                sources: &sources,
                chains: &[],
                drops: seen.drops,
                last: turn,
            },
            chains,
            needs: missing.len(),
            there,
            once,
            kept,
            drawn: seen.unseen.min(seen.unknown + turn),
            total,
            classes,
            known: RefCell::default(),
        };
        hands.odds()
    }
}

/// Cards that do the same for a line: the needs each meets, and the land it is; how many are at hand, and in the library.
struct Class {
    meets: Vec<(usize, Rc<[Job]>)>,
    land: Option<(u16, bool)>,
    have: i64,
    left: i64,
}

/// The hands of one line by one turn.
struct Hands<'a> {
    plan: Plan<'a>,
    chains: Vec<Rc<[Job]>>,
    needs: usize,
    there: Counted,
    once: Counted,
    kept: Counted,
    /// The cards seen by then, of `total` unseen now.
    drawn: i64,
    total: i64,
    classes: Vec<Class>,
    /// What was planned already: the class each need is met by, and the lands left to play.
    known: RefCell<FxHashMap<(Vec<usize>, Vec<Playable>), bool>>,
}

impl Hands<'_> {
    /// P(the cards seen hold every missing need, and what pays for all of it): the sum of the multivariate hypergeometric
    /// weights of the hands that do. The cards seen by the turn count from the first one on: which turn each comes is not
    /// told apart.
    fn odds(&self) -> f64 {
        let mut counts: Vec<i64> = self.classes.iter().map(|c| c.have).collect();
        if self.enough(&counts) {
            return 1.0;
        }
        let good = self.hands(0, &mut counts, &[1], self.total);
        true_div(good, comb(self.total, self.drawn))
    }

    /// The hands that do, once the classes before `k` are counted: `ways[u]` of them with `u` cards drawn so far, `rest` cards
    /// not counted yet. The cards counted are not enough by themselves.
    fn hands(&self, k: usize, counts: &mut [i64], ways: &[u128], rest: i64) -> u128 {
        let Some(class) = self.classes.get(k) else {
            return 0;
        };
        let drawn = ways.iter().position(|w| *w > 0).unwrap_or(0) as i64;
        let lacks = |i: usize| {
            let meets = |c: &Class| c.meets.iter().any(|(need, _)| *need == i);
            let mut each = self.classes.iter().zip(counts.iter());
            !each.any(|(c, n)| *n > 0 && meets(c))
        };
        let lacking = (0..self.needs).filter(|i| lacks(*i)).count() as i64;
        if drawn + lacking > self.drawn {
            return 0;
        }
        let rest = rest - class.left;
        let most = class.left.min(self.drawn - drawn);
        let lands = if class.land.is_some() {
            self.plan.drops * self.plan.last
        } else {
            0
        };
        // (more of them than the line can use changes nothing)
        let used = most.min(class.meets.len() as i64 + lands);
        let with = |least: i64, up_to: i64| {
            let mut out = vec![0_u128; self.drawn as usize + 1];
            for (u, n) in ways.iter().enumerate().filter(|(_, n)| **n > 0) {
                for a in least..=up_to.min(self.drawn - u as i64) {
                    out[u + a as usize] += n * comb(class.left, a);
                }
            }
            out
        };
        let mut good = 0;
        for a in 0..=used {
            counts[k] = class.have + a;
            if a > 0 && self.enough(counts) {
                let all = with(a, most);
                good += all
                    .iter()
                    .enumerate()
                    .map(|(u, n)| n * comb(rest, self.drawn - u as i64))
                    .sum::<u128>();
                break;
            }
            let up_to = if a == used { most } else { a };
            good += self.hands(k + 1, counts, &with(a, up_to), rest);
        }
        counts[k] = class.have;
        good
    }

    /// Whether these cards meet every need and are paid for, in one way or another.
    fn enough(&self, counts: &[i64]) -> bool {
        self.meet(&mut counts.to_vec(), &mut vec![])
    }

    fn meet(&self, left: &mut [i64], by: &mut Vec<usize>) -> bool {
        let need = by.len();
        if need == self.needs {
            return self.paid(left, by);
        }
        for (k, class) in self.classes.iter().enumerate() {
            if left[k] <= 0 || !class.meets.iter().any(|(i, _)| *i == need) {
                continue;
            }
            left[k] -= 1;
            by.push(k);
            let met = self.meet(left, by);
            by.pop();
            left[k] += 1;
            if met {
                return true;
            }
        }
        false
    }

    fn paid(&self, left: &[i64], by: &[usize]) -> bool {
        let most = self.plan.drops * self.plan.last;
        let mut pool: Vec<Playable> = Vec::new();
        for (class, n) in self.classes.iter().zip(left).filter(|(_, n)| **n > 0) {
            let Some((source, tapped)) = class.land else {
                continue;
            };
            match pool.iter_mut().find(|p| (p.0, p.1) == (source, tapped)) {
                Some(same) => same.2 = most.min(same.2 + n),
                None => pool.push((source, tapped, most.min(*n))),
            }
        }
        let key = (by.to_vec(), pool);
        if let Some(known) = self.known.borrow().get(&key) {
            return *known;
        }
        let mut chains = self.chains.clone();
        for (need, k) in by.iter().enumerate() {
            let (_, jobs) = self.classes[*k]
                .meets
                .iter()
                .find(|(i, _)| *i == need)
                .expect("a class that meets it");
            chains.push(jobs.clone());
        }
        let plan = Plan {
            chains: &chains,
            ..self.plan
        };
        let works = plan.works(1, key.1.clone(), &self.there, &self.once, self.kept.clone());
        self.known.borrow_mut().insert(key, works);
        works
    }
}

/// (zone, side, kind) of a place that holds a card or a permanent.
type Parts = Option<(Sym, Sym, Sym)>;
/// What the next assembly of my lines reads: the cards per zone, the counts, the targets and the sizes, what pays, and the
/// lines assembled already.
type AheadKey = ([Counts; 5], [i64; 4], Vec<u64>, Paid, Vec<bool>);

/// A line whose creature has a bonus of its own that the net follows.
struct Sized {
    line: usize,
    /// Its printed toughness.
    toughness: f64,
    /// (the amount's place, power, toughness per unit of it)
    grows: Vec<(Sym, f64, f64)>,
}

/// A mana ability of a permanent of mine.
struct ManaMove {
    move_: Arc<Transition>,
    /// It is there again next turn; off: used up, or it does not untap.
    lasts: bool,
    /// Used up, not only tapped.
    leaves: bool,
}

/// The mana abilities of one kind of permanent.
#[derive(Default)]
struct Making {
    moves: Vec<ManaMove>,
    /// Its source, when nothing of the position changes it.
    still: Option<u16>,
}

impl Making {
    /// It is used up as it makes its mana.
    fn once(&self) -> bool {
        self.moves.iter().all(|m| m.leaves)
    }
}

/// A step of the lines at the net's own price.
struct Asked {
    /// Each way to pay for it: its generic mana, that of the empty position, what it grows by for each other spell of the turn
    /// (times the permanents in play that say so), the restricted mana it may be paid with.
    moves: Vec<(Expr, f64, Vec<(f64, Vec<Sym>)>, u32)>,
    gives: i64,
}

/// My mana and the prices of my lines, read from the net's own moves.
struct ManaMoves {
    player: Sym,
    makes: Map<Sym, Making>,
    /// My lands: whether each always enters tapped.
    lands: Vec<(Sym, bool)>,
    /// The other cards of the lines that make mana.
    others: Vec<Sym>,
    /// The lands that find another, and which.
    finders: Map<Sym, Vec<Sym>>,
    asked: Vec<Asked>,
    /// Nothing of the position changes a price.
    plain: bool,
    /// The cards that from my hand do nothing but make mana, once: how each is cast, and how it then makes it (none: as it is
    /// cast).
    fast: Map<Sym, Vec<(Arc<Transition>, Vec<Arc<Transition>>)>>,
    /// All the places a source or a price reads, and what was read of each of their contents.
    read: Vec<Sym>,
    memo: RefCell<FxHashMap<Vec<u64>, Rc<Reading>>>,
}

/// What my cards make and cost while the places `ManaMoves::read` hold the same.
struct Reading {
    kinds: RefCell<Map<Sym, Option<u16>>>,
    fast: RefCell<Map<Sym, Option<u16>>>,
    cards: (u32, Rc<CardSources>),
    tolls: Vec<Toll>,
}

/// A marking without what the spells of this turn add to the next ones.
struct Calm<'a>(&'a Marking, &'a PetriNet);

impl Tokens for Calm<'_> {
    fn tokens(&self, place: Sym) -> f64 {
        if self.1.per_cast.contains_key(&place) {
            0.0
        } else {
            self.0.at(place)
        }
    }
}

/// The colour a place of mana is of.
fn colour_of(place: Sym, front: &str) -> Option<Option<usize>> {
    let symbol = place.as_str().strip_prefix(front)?;
    Some(COLOURS.iter().position(|c| *c == symbol))
}

/// The restrictions on the mana among these places (`only:side:n`), one bit each.
fn only_of(arcs: &[(Sym, Expr)], player: Sym) -> u32 {
    let front = format!("only:{player}:");
    arcs.iter()
        .filter_map(|(p, _)| p.as_str().strip_prefix(front.as_str())?.parse::<u32>().ok())
        .fold(0, |all, n| all | 1 << n.min(31))
}

impl ManaMoves {
    fn new(net: &Live, lines: &DeckLines, player: Sym, land_finders: bool) -> Self {
        let mut makes: Map<Sym, Making> = Map::default();
        let untaps: Set<Sym> = net
            .transitions
            .values()
            .filter(|t| t.is("pass"))
            .flat_map(|t| t.transfers.iter())
            .filter(|(a, b)| a.starts_with("tapped:") && b.starts_with("bf:"))
            .map(|(a, _)| *a)
            .collect();
        let front = format!("bf:{player}:");
        let mut enters: Map<Sym, bool> = Map::default();
        for t in net
            .transitions
            .values()
            .filter(|t| t.side == Some(player) && (t.is("mana") || t.is("land")))
        {
            if t.is("land") {
                if let Some(card) = t.card {
                    let untapped = sym!("bf:{player}:{card}");
                    let tapped = !t.outputs.iter().any(|(p, _)| *p == untapped);
                    let known = enters.entry(card).or_insert(true);
                    *known = *known && tapped;
                }
                continue;
            }
            for (place, _) in &t.inputs {
                let Some(kind) = place.as_str().strip_prefix(front.as_str()) else {
                    continue;
                };
                let tapped = sym!("tapped:{player}:{kind}");
                let taps = t.outputs.iter().any(|(p, _)| *p == tapped);
                makes.entry(kind.into()).or_default().moves.push(ManaMove {
                    move_: t.clone(),
                    lasts: taps && untaps.contains(&tapped),
                    leaves: !taps,
                });
            }
        }
        for making in makes.values_mut() {
            // (one that may be used up for more, and taps for less, is kept: it lasts)
            if making.moves.iter().any(|m| m.lasts) {
                making.moves.retain(|m| m.lasts);
            }
        }
        let lands: Vec<(Sym, bool)> = lines
            .lands
            .iter()
            .map(|land| (*land, enters.get(land).copied().unwrap_or(false)))
            .collect();
        let others = lines
            .pieces
            .iter()
            .copied()
            .filter(|c| !lines.lands.contains(c) && makes.contains_key(c))
            .collect();
        let finders = lines
            .finders
            .iter()
            .filter(|(card, _)| land_finders && !makes.contains_key(*card))
            .map(|(card, finds)| (*card, finds.iter().copied().collect()))
            .collect();
        let asked: Vec<Asked> = lines
            .asked
            .iter()
            .map(|(card, act, price)| Self::asked(net, lines, player, (*card, *act, price)))
            .collect();
        let plain = asked.iter().all(|a| {
            a.gives == 0
                && a.moves
                    .iter()
                    .all(|(w, _, _, may)| w.constant().is_some() && *may == 0)
        });
        let mut out = Self {
            player,
            makes,
            lands,
            others,
            finders,
            asked,
            plain,
            fast: Map::default(),
            read: vec![],
            memo: RefCell::default(),
        };
        out.fast = out.fast_mana(net);
        let empty = Marking::default();
        let mut still: Vec<(Sym, u16)> = Vec::new();
        for (kind, making) in &out.makes {
            let fixed = making.moves.iter().all(|m| {
                let arcs = m.move_.inputs.iter().chain(&m.move_.outputs);
                out.conditions(&m.move_).next().is_none()
                    && m.move_.generic.is_none_or(|(_, w)| w.constant().is_some())
                    && arcs.clone().all(|(_, w)| w.constant().is_some())
                    && out.asks(&m.move_).next().is_none()
            });
            if fixed {
                let land = lines.lands.contains(&card_of_kind(net, player, *kind));
                let ways = making.moves.iter().map(|m| out.made(&m.move_, &empty));
                let source = Source {
                    ways: ways.collect(),
                    land,
                };
                still.push((*kind, lines.sources.borrow_mut().number(source)));
            }
        }
        for (kind, number) in still {
            out.makes[&kind].still = Some(number);
        }
        out.read = out.places();
        out
    }

    /// The spells that only make mana, and the permanents that only do and are used up by it.
    fn fast_mana(&self, net: &Live) -> Map<Sym, Vec<(Arc<Transition>, Vec<Arc<Transition>>)>> {
        let mut out: Map<Sym, Vec<(Arc<Transition>, Vec<Arc<Transition>>)>> = Map::default();
        let (pool, booked) = (
            sym!("mana:{}", self.player),
            ["mana", "storm", "gy", "exile", "trig"],
        );
        let casts = net.transitions.values().filter(|t| {
            t.is("cast")
                && t.side == Some(self.player)
                && t.inputs
                    .iter()
                    .any(|(p, _)| p.starts_with(&format!("hand:{}:", self.player)))
        });
        for t in casts {
            let Some(card) = t.card else { continue };
            let made = t.outputs.iter().any(|(p, _)| *p == pool);
            let front = |p: Sym| p.as_str().split(':').next().unwrap_or("");
            if made && t.outputs.iter().all(|(p, _)| booked.contains(&front(*p))) {
                out.entry(card).or_default().push((t.clone(), vec![]));
            } else if let Some(making) = self.makes.get(&card).filter(|m| m.once()) {
                let ways = making.moves.iter().map(|m| m.move_.clone()).collect();
                out.entry(card).or_default().push((t.clone(), ways));
            }
        }
        out
    }

    /// The places that what is read of the position depends on.
    fn places(&self) -> Vec<Sym> {
        let mut read: Set<Sym> = Set::default();
        let mut of = |t: &Transition| {
            for guard in self.conditions(t) {
                read.insert(guard.place);
                read.extend(guard.rhs.reads());
            }
            read.extend(self.asks(t).map(|(p, _)| *p));
            let arcs = t.inputs.iter().chain(&t.outputs).map(|(_, w)| *w);
            for w in arcs.chain(t.generic.map(|(_, w)| w)) {
                read.extend(w.reads());
            }
        };
        for making in self.makes.values().filter(|m| m.still.is_none()) {
            making.moves.iter().for_each(|m| of(&m.move_));
        }
        for (cast, ways) in self.fast.values().flatten() {
            of(cast);
            ways.iter().for_each(|t| of(t));
        }
        for (generic, _, each, _) in self.asked.iter().flat_map(|a| &a.moves) {
            read.extend(generic.reads());
            read.extend(each.iter().flat_map(|(_, there)| there.iter().copied()));
        }
        let finds = self.finders.values().flatten();
        read.extend(finds.map(|c| sym!("lib:{}:{c}", self.player)));
        let mut read: Vec<Sym> = read.into_iter().collect();
        read.sort_unstable();
        read
    }

    /// Whether a mana ability may be used at this position.
    fn able(&self, t: &Transition, marking: &Marking) -> bool {
        self.conditions(t).all(|g| g.holds(marking))
            && self
                .asks(t)
                .all(|(p, w)| marking.at(*p) >= w.value(marking))
    }

    /// The source a card of my hand is once, its own cost owed.
    fn fast_source(&self, lines: &DeckLines, card: Sym, calm: &Calm) -> Option<u16> {
        let mut ways: Vec<Made> = Vec::new();
        for (cast, makes) in self.fast.get(&card)? {
            let paid = self.made(cast, calm);
            if !self.conditions(cast).all(|g| g.holds(calm.0)) {
                continue;
            }
            if makes.is_empty() {
                ways.push(paid);
            }
            // (it is there once cast: with what its own cast adds)
            let mut there = calm.0.clone();
            for (place, w) in cast.outputs.iter().filter(|_| !makes.is_empty()) {
                there.add(*place, w.value(calm.0));
            }
            for t in makes.iter().filter(|t| self.able(t, &there)) {
                let mut made = self.made(t, calm);
                made.owes = made.owes.plus(&paid.owes);
                ways.push(made);
            }
        }
        if ways.is_empty() {
            return None;
        }
        let source = Source { ways, land: false };
        Some(lines.sources.borrow_mut().number(source))
    }

    fn reading(&self, net: &Live, lines: &DeckLines, marking: &Marking) -> Rc<Reading> {
        let key: Vec<u64> = self.read.iter().map(|p| marking.at(*p).to_bits()).collect();
        if let Some(known) = self.memo.borrow().get(&key) {
            return known.clone();
        }
        let lands = self.lands.iter().copied();
        let others = self.others.iter().map(|c| (*c, false));
        let cards = lands.chain(others).filter_map(|(card, tapped)| {
            Some((card, self.source(net, lines, card, marking)?, tapped))
        });
        let calm = Calm(marking, net);
        let tolls = self.asked.iter().filter(|_| !self.plain);
        let reading = Rc::new(Reading {
            kinds: RefCell::default(),
            fast: RefCell::default(),
            cards: lines.cards_make(cards.collect()),
            tolls: tolls.map(|a| a.toll(&calm)).collect(),
        });
        let mut memo = self.memo.borrow_mut();
        if memo.len() >= CACHE {
            memo.clear();
        }
        memo.insert(key, reading.clone());
        reading
    }

    /// What the net asks for a step: the moves of that printed price, or all the card has when none is.
    fn asked(
        net: &Live,
        lines: &DeckLines,
        player: Sym,
        (card, act, price): (Sym, Act, &Price),
    ) -> Asked {
        let kind = if act == Act::Cast { "cast" } else { "activate" };
        let front = format!("mana:{player}:");
        let empty = Marking::default();
        let moves: Vec<&Arc<Transition>> = net
            .transitions
            .values()
            .filter(|t| t.is(kind) && t.side == Some(player) && t.card == Some(card))
            .filter(|_| matches!(act, Act::Cast | Act::Use))
            .collect();
        let printed = |t: &Transition| {
            let mut asks = Price::default();
            if let Some((_, w)) = t.generic {
                asks.generic = w.value(&empty) as i64;
            }
            for (place, w) in &t.inputs {
                let n = w.constant().unwrap_or(0.0) as i64;
                match colour_of(*place, &front) {
                    Some(Some(i)) => asks.pips[i] += n,
                    Some(None) => asks.generic += n,
                    None => {}
                }
            }
            asks
        };
        let same: Vec<&Arc<Transition>> = moves
            .iter()
            .copied()
            .filter(|t| printed(t) == *price)
            .collect();
        let moves = if same.is_empty() { moves } else { same };
        let (bf, tapped) = (format!("bf:{player}:"), format!("tapped:{player}:"));
        let given = |t: &Transition| {
            let lands = t.inputs.iter().filter(|(p, _)| {
                let kind = p.as_str().strip_prefix(bf.as_str());
                let kind = kind.or(p.as_str().strip_prefix(tapped.as_str()));
                kind.is_some_and(|k| {
                    let of = card_of_kind(net, player, k.into());
                    of != card && lines.lands.contains(&of)
                })
            });
            // (a land that is only tapped comes out tapped)
            let gone = lands.filter(|(p, _)| {
                let rest = p.as_str().split_once(':').map_or("", |(_, rest)| rest);
                let still = [sym!("bf:{rest}"), sym!("tapped:{rest}")];
                !t.outputs.iter().any(|(out, _)| still.contains(out))
            });
            gone.map(|(_, w)| w.constant().unwrap_or(0.0) as i64)
                .sum::<i64>()
        };
        let gives = moves.iter().map(|t| given(t)).min().unwrap_or(0);
        let mut ways: Vec<(Expr, f64, Vec<(f64, Vec<Sym>)>, u32)> = Vec::new();
        for t in moves {
            let generic = t.generic.map_or(constant(0.0), |(_, w)| w);
            let terms = generic.as_lin().map_or(&[][..], |lin| &lin.terms[..]);
            let each = terms
                .iter()
                .filter_map(|term| {
                    let (_, there) = net.per_cast.get(&term.place)?;
                    Some((term.coef, there.clone()))
                })
                .collect();
            let way = (
                generic,
                generic.value(&empty),
                each,
                only_of(&t.inputs, player),
            );
            if !ways.contains(&way) {
                ways.push(way);
            }
        }
        Asked { moves: ways, gives }
    }

    /// What a mana ability needs besides its source and its mana: the guards that are not about the order of the moves.
    fn conditions<'a>(&self, t: &'a Transition) -> impl Iterator<Item = &'a Guard> + use<'a> {
        t.guards.iter().filter(|g| {
            let place = g.place.as_str();
            g.family != Family::Order
                && !["mana:", "phase:", "window:"]
                    .iter()
                    .any(|front| place.starts_with(front))
        })
    }

    /// The other places it takes from or reads.
    fn asks<'a>(&self, t: &'a Transition) -> impl Iterator<Item = &'a (Sym, Expr)> + use<'a> {
        let own = t.card.map(|card| (sym!("{card}"), t.side));
        t.inputs.iter().chain(&t.reads).filter(move |(p, _)| {
            let place = p.as_str();
            let fronts = ["mana:", "phase:", "window:", "once:", "only:"];
            let of_own = own.is_some_and(|(card, side)| {
                let front = sym!("bf:{}:", side.unwrap_or(Sym::new("")));
                let kind = place.strip_prefix(front.as_str());
                kind.is_some_and(|k| k.split('+').next() == Some(card.as_str()))
            });
            !of_own && !fronts.iter().any(|front| place.starts_with(front))
        })
    }

    fn made<M: Tokens>(&self, t: &Transition, marking: &M) -> Made {
        let (pool, front) = (
            sym!("mana:{}", self.player),
            format!("mana:{}:", self.player),
        );
        let mut made = Made {
            only: only_of(&t.outputs, self.player),
            ..Made::default()
        };
        let mut total = 0;
        for (place, w) in &t.outputs {
            let n = w.value(marking).round() as i64;
            if *place == pool {
                total += n;
            } else if let Some(Some(i)) = colour_of(*place, &front) {
                made.pips[i] += n;
            }
        }
        made.other = (total - made.pips.iter().sum::<i64>()).max(0);
        if let Some((_, w)) = t.generic {
            made.owes.generic += w.value(marking).round() as i64;
        }
        for (place, w) in &t.inputs {
            let n = w.value(marking).round() as i64;
            match colour_of(*place, &front) {
                Some(Some(i)) => made.owes.pips[i] += n,
                Some(None) => made.owes.generic += n,
                None => {}
            }
        }
        made
    }

    /// The source a kind is at this position, None for what makes no mana and is no land.
    fn source(&self, net: &Live, lines: &DeckLines, kind: Sym, marking: &Marking) -> Option<u16> {
        let card = card_of_kind(net, self.player, kind);
        let land = lines.lands.contains(&card);
        let number = |ways: Vec<Made>| {
            let source = Source { ways, land };
            Some(lines.sources.borrow_mut().number(source))
        };
        if let Some(making) = self.makes.get(&kind).or_else(|| self.makes.get(&card)) {
            if making.still.is_some() {
                return making.still;
            }
            let able = making.moves.iter().filter(|m| self.able(&m.move_, marking));
            return number(able.map(|m| self.made(&m.move_, marking)).collect());
        }
        if let Some(finds) = self.finders.get(&card) {
            // a land that finds another is worth what it finds
            let there = finds
                .iter()
                .filter(|c| marking.at(sym!("lib:{}:{c}", self.player)) > 0.0);
            let found = there.filter_map(|c| {
                let number = self.source(net, lines, *c, marking)?;
                Some(lines.sources.borrow().ways(number))
            });
            return number(found.flatten().collect());
        }
        if !land {
            return None;
        }
        if net.has(sym!("bf:{}:{card}", self.player)) {
            return number(vec![]);
        }
        // the net does not know this land: one mana of any colour
        let any = (0..5).map(|i| {
            let mut made = Made::default();
            made.pips[i] = 1;
            made
        });
        number(any.collect())
    }

    /// What pays for my lines at a position.
    fn seen(
        &self,
        net: &Live,
        lines: &DeckLines,
        marking: &Marking,
        kinds: &Map<Sym, i64>,
        seen: &mut Seen,
    ) {
        if lines.lines.is_empty() {
            return;
        }
        let me = self.player;
        let count = |counts: &mut Counted, number: u16, n: i64| {
            if n <= 0 {
                return;
            }
            match counts.iter_mut().find(|(known, _)| *known == number) {
                Some((_, held)) => *held += n,
                None => counts.push((number, n)),
            }
        };
        let reading = self.reading(net, lines, marking);
        for (kind, n) in kinds {
            let known = reading.kinds.borrow().get(kind).copied();
            let number = known.unwrap_or_else(|| {
                let number = self.source(net, lines, *kind, marking);
                reading.kinds.borrow_mut().insert(*kind, number);
                number
            });
            let Some(number) = number else {
                continue;
            };
            let untapped = marking.at(sym!("bf:{me}:{kind}")) as i64;
            let making = self.makes.get(kind);
            if making.is_none_or(|m| m.moves.iter().any(|m| m.lasts)) {
                count(&mut seen.there, number, *n);
                count(&mut seen.there_now, number, untapped);
                continue;
            }
            let leaves = making.is_some_and(|m| m.moves.iter().any(|m| m.leaves));
            count(&mut seen.once, number, if leaves { *n } else { untapped });
            count(&mut seen.once_now, number, untapped);
        }
        for (card, n) in &seen.hand {
            if !self.fast.contains_key(card) {
                continue;
            }
            let known = reading.fast.borrow().get(card).copied();
            let number = known.unwrap_or_else(|| {
                let number = self.fast_source(lines, *card, &Calm(marking, net));
                reading.fast.borrow_mut().insert(*card, number);
                number
            });
            if let Some(number) = number {
                count(&mut seen.once, number, *n);
            }
        }
        // the mana that is there already
        let pool = marking.at(sym!("mana:{me}")).round() as i64;
        if pool > 0 {
            let mut made = Made::default();
            for (i, colour) in COLOURS.iter().enumerate() {
                made.pips[i] = marking.at(sym!("mana:{me}:{colour}")).round() as i64;
            }
            made.other = (pool - made.pips.iter().sum::<i64>()).max(0);
            let source = Source {
                ways: vec![made],
                land: false,
            };
            let number = lines.sources.borrow_mut().number(source);
            count(&mut seen.once_now, number, 1);
        }
        seen.there.sort_unstable();
        seen.once.sort_unstable();
        seen.drops = 1 + marking.at(sym!("extraLand:{me}")).max(0.0) as i64;
        seen.cards = reading.cards.clone();
        seen.tolls = reading.tolls.clone();
    }
}

impl Asked {
    fn toll(&self, calm: &Calm) -> Toll {
        let ways = self.moves.iter().map(|(generic, printed, each, may)| {
            let each = each
                .iter()
                .map(|(coef, there)| coef * there.iter().map(|p| calm.0.at(*p)).sum::<f64>())
                .sum::<f64>();
            Toll {
                more: (generic.value(calm) - printed).round() as i64,
                each: each.round() as i64,
                may: *may,
                gives: self.gives,
            }
        });
        first_min(ways, |t| (t.more, t.each)).unwrap_or(Toll {
            gives: self.gives,
            ..Toll::default()
        })
    }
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
    split: RefCell<FxHashMap<Sym, Parts>>,
    line_worths: RefCell<FxHashMap<AheadKey, Rc<Vec<(Sym, f64)>>>>,
    /// How my permanents make mana, and what the steps of the lines cost, as the net says it.
    mana: ManaMoves,
    /// By (side, kind): its power, and whether it has infect.
    bodies: Map<(Sym, Sym), (Expr, bool)>,
    sized: Vec<Sized>,
}

impl Potential {
    /// `TreeAgent::turned`
    pub fn turned(&self) {
        self.line_worths.take();
        self.mana.memo.take();
        if let Some(resources) = &self.resources {
            resources.turned();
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
        let mana = ManaMoves::new(&net, &lines, player, land_finders);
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
            split: RefCell::default(),
            line_worths: RefCell::default(),
            mana,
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
            let card = self.card(me, *kind);
            *seen.play.entry(card).or_insert(0) += count;
            let ready = marking.at(sym!("bf:{me}:{kind}")) as i64;
            *seen.ready.entry(card).or_insert(0) += ready;
        }
        seen.unknown =
            (marking.at(sym!("hand:{me}")) as i64 - seen.hand.values().sum::<i64>()).max(0);
        seen.unseen = marking.at(sym!("lib:{me}")) as i64 + seen.unknown;
        self.mana
            .seen(&self.net, &self.lines, marking, &kinds, &mut seen);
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

    /// The attacks `player` still makes before the other side's board, unblocked, kills it: the one whose turn it is attacks
    /// first. At least one, at most `CLOCK_HITS`.
    pub fn attacks_left(&self, marking: &Marking, player: Sym) -> i64 {
        let other = self.other(player);
        let mut pushed = Push::default();
        for (kind, count) in self.in_play(marking, other) {
            if let Some((power, infect)) = self.bodies.get(&(other, kind)) {
                pushed =
                    pushed + combat_push(power.value(marking), *infect, 0.0).scaled(count as f64);
            }
        }
        let taken = win_share(&pushed, &self.targets(marking, player));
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
        let targets = self.targets(if self.clock { marking } else { root }, loser);
        let hits = if self.clock {
            self.attacks_left(marking, player)
        } else {
            CLOCK_HITS
        };
        let mine = player == self.player;
        let kinds = self.in_play(marking, player);
        let mut goals: Map<Sym, f64> = Map::default();
        let sizes = if mine {
            self.sizes(marking, &targets, hits)
        } else {
            Map::default()
        };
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
        let mut out: Vec<(Sym, f64)> = Vec::new();
        for (kind, count) in kinds {
            let mut size = 0.0;
            if let Some((power, infect)) = self.bodies.get(&(player, kind)) {
                let attack = combat_push(power.value(marking), *infect, 0.0);
                size = impact(&Push::default(), &attack, &targets, hits);
            }
            let card = self.card(player, kind);
            size = pymax(size, goals.get(&card).copied().unwrap_or(0.0));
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
        ]
        .map(|zone| sorted_counts(zone.iter().map(|(c, n)| (*c, *n))));
        let numbers = [targets.life, targets.poison, targets.library]
            .into_iter()
            .chain(sizes.values().copied());
        let done: Vec<bool> = (0..self.lines.lines.len())
            .map(|line| self.lines.done(line, seen))
            .collect();
        let paid = (
            seen.there.clone(),
            seen.once.clone(),
            seen.cards.0,
            seen.tolls.clone(),
        );
        let key = (
            zones,
            [seen.unseen, seen.unknown, seen.drops, hits],
            numbers.map(f64::to_bits).collect::<Vec<u64>>(),
            paid,
            done,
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
