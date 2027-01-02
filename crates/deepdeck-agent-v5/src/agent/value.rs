//! Port of `net_value.py`: the budget of a decision, the nets it is read on, the plan it follows, the combat, and what is
//! said of it. What `net_tree.py` overrides is in `tree.rs`, and only there.

use crate::agent::ahead::{Ahead, Brought, Counted, Made, Tables, Want};
use crate::agent::decision::{Action, Decision, Table, action_id, attempt, mapping, text};
use crate::agent::ignored::Ignored;
use crate::agent::loop_shortcut::LoopMeter;
use crate::agent::mulligan::Hands;
use crate::agent::planner::{
    self, Combat, NetKey, PLANNED, Planner, meet, names, net_id, net_key, shared, stacked_spells,
    tally,
};
use crate::agent::playbook_readers::sacrificed_as_cost;
use crate::agent::tree::{Carried, DeckList, Performed, Played, Script, Told, Tried, checks};
use crate::agent::whole;
use crate::deck::deck_lines::{DeckLines, MAX_LINES, Potential, SEARCH_SECONDS};
use crate::deck::plan_values::{ListSheet, PlanValues, Sheet};
use crate::deck::win::WinTargets;
use crate::outside::Options;
use crate::search::comparator::{View, hidden_keys};
use crate::search::premove::{END, PASS, Plan, Point, make_plan};
use crate::search::scenarios::{Choice, Line, OWN, ScenarioSearch};
use crate::search::step::Step;
use crate::search::turn_tree::TurnTree;
use crate::search::win_share::{Clock, WinShare};
use deepdeck_net::cards::readers::main_deck;
use deepdeck_net::marking::MarkingKey;
use deepdeck_net::pynum::{first_max, round_to};
use deepdeck_net::stop::{Stop, catching, raise};
use deepdeck_net::{Ir, Live, Map, Marking, PetriNet, Set, Sym, ir, sym};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub const MODEL: &str = "net-value/v1";
/// The share of the budget kept for what follows the search.
pub const RESERVE: f64 = 0.1;
/// The share of the time left that a decision waits for a net being built, before it does without.
pub const WAITING: f64 = 0.5;
/// The seconds of a wait that nothing ends but the net itself.
const NO_LIMIT: f64 = 1e6;
/// A reading has this long (a quarter of the budget at most) whatever was spent before it.
pub const EARLY_MS: f64 = 100.0;
/// The answer is ready this long before the Engine stops waiting for it.
pub const DEADLINE_MARGIN_MS: f64 = 100.0;
/// In the key of a net of the cards that are there only (`at_hand`): no other position's net.
pub const AT_HAND: &str = "atHand";
const PERMANENTS: [&str; 6] = [
    "Creature",
    "Artifact",
    "Enchantment",
    "Land",
    "Planeswalker",
    "Battle",
];
const MY_ZONES: [&str; 5] = ["hand", "battlefield", "graveyard", "exile", "commandZone"];
const BASIC_LAND_TYPES: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];

/// The decision's net is still being made, and there is no other to read it on (`_NoNet`).
#[derive(Debug)]
pub struct NoNet;

/// The steps of a line still to do, and their net.
pub type Left = (Rc<Live>, Vec<Step>);

pub type Found<T> = Result<T, NoNet>;

pub fn me() -> Sym {
    Sym::new("me")
}

/// `f"{x:.0%}"`, `f"{x:+.0%}"`
pub fn percent(x: f64) -> String {
    format!("{:.0}%", 100.0 * x)
}
pub fn signed(x: f64) -> String {
    format!("{:+.0}%", 100.0 * x)
}

/// The sizes of a net of the cards at hand (`there`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Now,
    Near,
    Wide,
}

/// The cards of a net of the cards at hand.
#[derive(Clone)]
pub struct There {
    pub key: NetKey,
    /// The part of the key that names my cards.
    pub cards: NetKey,
    pub deck: Vec<Ir>,
    pub mine: Vec<Ir>,
    pub seen: Vec<Ir>,
    pub depth: i64,
}

/// A decision's position on the net.
#[derive(Clone)]
pub struct Seat {
    pub net: Rc<Live>,
    pub andor: Rc<crate::search::seat::Seat>,
    pub marking: Marking,
    pub observed: View,
    /// The view quantities this decision does not show.
    pub skip: Vec<Sym>,
}

/// A net asked for beside the decisions: what it was asked with.
struct Job {
    deck: Rc<Vec<Ir>>,
    key: NetKey,
    /// The keys of what it may be made with instead (`Listed::keys`).
    keys: Vec<(i64, NetKey)>,
    ids: Vec<Sym>,
    near: bool,
}

/// The agent's switches.
#[derive(Clone, Copy, Debug)]
pub struct Switches {
    /// Play the plan's next move while nothing unexpected shows; off: weigh at every decision.
    pub premove: bool,
    /// Count what each side still has coming (`Potential`); off: damage alone.
    pub line_values: bool,
    /// My own payments are not the opponent's progress, and a land that finds a land counts as its mana.
    pub investment: bool,
    /// What is coming is read against the life left at the end of the line.
    pub clock: bool,
    /// Weigh the lines on another net while the position's is being made; off: no line is weighed then (`without`).
    pub stale: bool,
    /// Read the simplest lines before all are listed, and always leave a reading `EARLY_MS`.
    pub early: bool,
    /// Count what the matchup says of answers held and of threats in play (`PlanValues`). Off unless it is asked for.
    pub plan_values: bool,
    /// With it, an answer held counts for what it is worth when nothing of what comes is known in advance (`kept_for`).
    pub plan_low: bool,
}

impl Switches {
    /// `_option`: as `DEEPDECK_NET_VALUE_<NAME>` said, else on.
    pub fn of(options: &Options) -> Self {
        let said = |name: &str| {
            options
                .value
                .iter()
                .find(|(key, _)| *key == *name)
                .is_none_or(|(_, on)| *on)
        };
        let asked = |name: &str| options.value.iter().any(|(key, on)| *key == *name && *on);
        Self {
            premove: said("premove"),
            line_values: said("line_values"),
            investment: said("investment"),
            clock: said("clock"),
            stale: said("stale"),
            early: said("early"),
            plan_values: asked("plan_values"),
            plan_low: asked("plan_low"),
        }
    }
}

/// Puts a deadline away when it goes out of scope (Python's `finally: e.deadline = None`).
pub struct Timed<'a>(pub &'a Clock);

impl Drop for Timed<'_> {
    fn drop(&mut self) {
        self.0.deadline.set(None);
        *self.0.halted.borrow_mut() = None;
    }
}

/// Gives a cell its value back when it goes out of scope.
pub struct Back<'a, T: Copy>(pub &'a Cell<T>, pub T);

impl<T: Copy> Drop for Back<'_, T> {
    fn drop(&mut self) {
        self.0.set(self.1);
    }
}

struct Held<'a>(&'a dyn Ahead);

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.0.hold(false);
    }
}

/// Playbook v5: `NetValueAgent` and `TurnTreeAgent` in one, around a caller that answers for the Engine and, for the choices no net
/// is read for yet, for Playbook v2 (`Table`).
pub struct TreeAgent {
    /// The bridge to the Engine.
    pub planner: Planner,
    pub ahead: Rc<dyn Ahead>,
    pub on: Switches,
    /// A budget in work done: the agent's clock stands still. None: in time.
    pub counted: Option<Counted>,
    /// The time of one decision.
    pub max_ms: Cell<f64>,
    pub full_ms: f64,
    /// Plays of mine a line may make before its attack (`ScenarioSearch::moves`).
    pub moves: i64,
    /// The turns a playout goes on for.
    pub turns: usize,
    /// "known", "discover" or anything else.
    pub knows: Sym,
    /// Whether a decision with no net made yet reads the net of the cards there (`at_hand`).
    pub parts: Cell<bool>,

    // the decision
    /// When the Engine's question came: all that is weighed to answer it has the same time.
    pub came: Cell<f64>,
    /// The milliseconds added to its time for a net made on the spot (`give_back`).
    lent: Cell<f64>,
    pub started: Cell<f64>,
    /// When the Engine stops waiting for the decision to come.
    pub answer_by: Cell<Option<f64>>,
    /// The milliseconds the decision has from `started`.
    pub budget: Cell<f64>,
    pub explanation: RefCell<Option<Ir>>,
    pub choice: RefCell<Option<Rc<Choice>>>,
    pub recorded: RefCell<Option<Ir>>,
    /// Why the decision was made without weighing its position, and how (`without`).
    pub unweighed: Cell<Option<(&'static str, &'static str)>>,
    /// The plan the decision began with.
    had: RefCell<Option<Rc<Plan>>>,
    /// The nets the decision was read on, other than the full net of its position (`reads`).
    pub read_as: RefCell<Set<Sym>>,
    /// The cards the position has and the net it was read on does not (`whole::lacking`): none, or the decision is a fault.
    pub lacks: RefCell<Set<Sym>>,
    /// The moves offered that the net it was read on has none for (`whole::unread`).
    pub unread: RefCell<Set<Sym>>,
    /// The cards some net was not read for, as it lacked them.
    pub set_aside: RefCell<Set<Sym>>,
    /// What the nets read in this game leave out of the cards.
    pub ignored: RefCell<Ignored>,
    before: RefCell<Map<Sym, i64>>,
    pub plan: RefCell<Option<Rc<Plan>>>,
    /// The move that is being played when it is only the mana for the line's first one (`offered`).
    pub floated: Cell<Option<Sym>>,
    pub value_counters: RefCell<Map<Sym, i64>>,
    pub value_errors: RefCell<Vec<Sym>>,
    /// The milliseconds this decision spent making a net itself (`made_now`).
    made_here: Cell<f64>,
    /// The names in its key, its transitions and its places.
    made_size: Cell<[i64; 3]>,
    /// The milliseconds it waited for a net made beside the decisions.
    waited: Cell<f64>,

    // the nets
    jobs: RefCell<Map<Sym, Job>>,
    named: Cell<u64>,
    made: RefCell<Vec<Made>>,
    made_near: RefCell<Vec<Made>>,
    /// The last job asked of the near line, when it was one of the larger nets.
    near_wide: RefCell<Option<Sym>>,
    pub near_failed: RefCell<Set<NetKey>>,
    pub failed: RefCell<Set<NetKey>>,
    pub lines: RefCell<Option<Rc<DeckLines>>>,
    /// The lines of the decks played, by their list.
    lines_of: RefCell<Map<Sym, Rc<DeckLines>>>,
    /// The matchup's sheet (`Switches::plan_values`), and the opposing list it was read from.
    sheet: RefCell<Option<(Sym, Rc<Sheet>)>>,
    pub searches: RefCell<Map<usize, (Rc<Live>, Rc<ScenarioSearch>)>>,

    // `TurnTreeAgent`
    /// Each seat's list, by player id.
    pub decks: RefCell<Map<Sym, Rc<DeckList>>>,
    pub library: RefCell<Vec<Rc<DeckList>>>,
    pub guess: RefCell<Vec<(f64, Rc<DeckList>)>>,
    /// The opponent's cards seen in this game: by front name, the most copies at once and the card.
    pub game: RefCell<Map<Sym, (i64, Ir)>>,
    /// The same for the earlier games against this opponent ("discover").
    pub earlier: RefCell<Map<Sym, (i64, Ir)>>,
    /// What one cycle of the loop I play brings.
    pub meter: RefCell<LoopMeter>,
    /// What the last decision's playouts said.
    pub tree: RefCell<Option<Ir>>,
    /// The last main phase weighed: its turn and step.
    pub looked: RefCell<Option<(i64, Sym)>>,
    /// The decision weighed last had a move that may be repeated until it wins.
    pub repeats: Cell<bool>,
    /// The repetition being played, and those found for the decision being weighed (`tree::digs`).
    pub script: RefCell<Option<Script>>,
    pub scripts: RefCell<Vec<Script>>,
    /// The answers of the line whose move is being played (`tree::carried`).
    pub carried: RefCell<Option<Carried>>,
    /// The value of what this decision chose, the one told before it, and whether they are held against each other.
    pub worth_now: Cell<Option<f64>>,
    pub told_last: RefCell<Option<Told>>,
    pub checks: Cell<bool>,
    /// The seconds of a playout, from the last decision's.
    pub cost: Cell<f64>,
    pub tried: RefCell<Option<Tried>>,
    pub gone: Cell<(usize, i64)>,
    /// Whether a line that wins this turn is looked for (`win_now`); off only to measure what that costs.
    pub seeks: Cell<bool>,
    /// The positions read for it in this decision.
    pub sought: Cell<i64>,
    /// The optional action being done (`tree::optional`), and the objects seen on the stack, by id.
    pub performed: RefCell<Option<Performed>>,
    /// The order chosen for the cards kept on top of my library.
    pub on_top: RefCell<Vec<Sym>>,
    /// The object that had me order cards last, and that order: what its "you may shuffle" keeps.
    pub just_ordered: RefCell<(String, Vec<Sym>)>,
    /// The order chosen for triggers put on the stack together, by their ids, the first to resolve first.
    pub first_to_last: RefCell<Vec<Sym>>,
    /// The cards still to discard of those chosen at once at the end of the turn.
    pub discarding: RefCell<Vec<Sym>>,
    /// What I played last: the Engine asks what pays for it before the observation shows it.
    pub playing: RefCell<Option<Action>>,
    pub on_stack: RefCell<Map<Sym, Ir>>,
    /// The objects a payment was weighed with, and the question that will ask for them.
    pub to_give: RefCell<Option<(Sym, Vec<Sym>)>>,
    pub went: RefCell<Vec<Played>>,
    /// The positions this turn's decisions were taken at (`stood_at`), and the turn.
    pub stood: RefCell<(i64, Set<MarkingKey>)>,
    /// The turns played to their end from the turn's last decision (`all_in`).
    pub deal: Cell<usize>,
    /// The turn of the last decision (`turned`).
    pub present: Cell<i64>,
    /// The ids of the cards each seat brought.
    pub ids: RefCell<Map<Sym, Set<Sym>>>,
    /// The net the decision was read on.
    pub at: RefCell<Option<Rc<Live>>>,
    /// The position it was read from.
    pub at_marking: RefCell<Marking>,
    /// Why the line asked for last was not offered (`offered`).
    pub refused: Cell<Option<Sym>>,
    /// By the Engine action that makes a line's mana first (`offered`): the steps left once it is done.
    pub after: RefCell<Map<Sym, Left>>,
    /// What the mana just made is for, and where the game was (`paid_for`).
    pub owed: RefCell<Option<(String, Left)>>,
    /// The mana abilities the Engine offers for each card opened at this decision (`covered`).
    pub makes: RefCell<(Option<Sym>, Map<Sym, Vec<Action>>)>,
    /// The chance of winning that is not worth more thinking (`tree::STAKE_PLAYOUTS`); 0: the playouts have all their time.
    pub stake: f64,
    pub trees: RefCell<Map<usize, (Rc<Live>, Rc<TurnTree>)>>,
    pub hands: RefCell<Option<Rc<Hands>>>,
    /// The same when I play first: no draw on my first turn.
    pub hands_first: RefCell<Option<Rc<Hands>>>,
    /// The last net of a hand (`hand_tree`): the hand, its playouts and the position of a first turn.
    pub hand_net: RefCell<Option<(Set<Sym>, Rc<TurnTree>, Marking)>>,
    /// The first turn those nets are read on.
    pub opening_raw: RefCell<Ir>,
    /// The deck `hands` was made for.
    pub hands_of: RefCell<Map<Sym, i64>>,
    /// The cards to put on the bottom of the hand just kept.
    pub bottom: RefCell<Vec<Sym>>,
    /// The card of mine last weighed that chooses a name as it enters, and its best name.
    pub naming: RefCell<Option<(Sym, Sym)>>,
}

impl TreeAgent {
    /// `TurnTreeAgent(fallback, seconds=, knows=, turns=)`
    pub fn new(
        table: Rc<dyn Table>,
        ahead: Rc<dyn Ahead>,
        options: &Options,
        seconds: f64,
        knows: Sym,
        turns: usize,
        counted: Option<Counted>,
    ) -> Self {
        Self {
            planner: Planner::new(table),
            ahead,
            on: Switches::of(options),
            counted,
            max_ms: Cell::new(1000.0 * seconds),
            full_ms: 1000.0 * seconds,
            moves: 2,
            turns,
            knows,
            parts: Cell::new(true),
            came: Cell::new(0.0),
            lent: Cell::new(0.0),
            started: Cell::new(0.0),
            answer_by: Cell::new(None),
            budget: Cell::new(1000.0 * seconds),
            explanation: RefCell::default(),
            choice: RefCell::default(),
            recorded: RefCell::default(),
            unweighed: Cell::default(),
            had: RefCell::default(),
            read_as: RefCell::default(),
            lacks: RefCell::default(),
            unread: RefCell::default(),
            set_aside: RefCell::default(),
            ignored: RefCell::default(),
            before: RefCell::default(),
            plan: RefCell::default(),
            floated: Cell::new(None),
            value_counters: RefCell::default(),
            value_errors: RefCell::default(),
            made_here: Cell::new(0.0),
            made_size: Cell::default(),
            waited: Cell::new(0.0),
            jobs: RefCell::default(),
            named: Cell::new(0),
            made: RefCell::default(),
            made_near: RefCell::default(),
            near_wide: RefCell::default(),
            near_failed: RefCell::default(),
            failed: RefCell::default(),
            lines: RefCell::default(),
            lines_of: RefCell::default(),
            sheet: RefCell::default(),
            searches: RefCell::default(),
            decks: RefCell::default(),
            library: RefCell::default(),
            guess: RefCell::default(),
            game: RefCell::default(),
            earlier: RefCell::default(),
            meter: RefCell::new(LoopMeter::new()),
            tree: RefCell::default(),
            looked: RefCell::default(),
            repeats: Cell::new(false),
            script: RefCell::default(),
            scripts: RefCell::default(),
            carried: RefCell::default(),
            worth_now: Cell::new(None),
            told_last: RefCell::default(),
            checks: Cell::new(checks()),
            cost: Cell::new(0.15),
            tried: RefCell::default(),
            gone: Cell::new((0, 0)),
            seeks: Cell::new(true),
            sought: Cell::new(0),
            performed: RefCell::default(),
            discarding: RefCell::default(),
            playing: RefCell::default(),
            on_top: RefCell::default(),
            just_ordered: RefCell::default(),
            first_to_last: RefCell::default(),
            on_stack: RefCell::default(),
            to_give: RefCell::default(),
            went: RefCell::default(),
            stood: RefCell::default(),
            present: Cell::default(),
            deal: Cell::new(0),
            ids: RefCell::default(),
            at: RefCell::default(),
            at_marking: RefCell::default(),
            refused: Cell::new(None),
            after: RefCell::default(),
            owed: RefCell::default(),
            makes: RefCell::default(),
            stake: options.stake / 100.0,
            trees: RefCell::default(),
            hands: RefCell::default(),
            hands_first: RefCell::default(),
            hand_net: RefCell::default(),
            opening_raw: RefCell::new(Ir::Null),
            hands_of: RefCell::default(),
            bottom: RefCell::default(),
            naming: RefCell::default(),
        }
    }

    pub fn count(&self, what: &str) {
        tally(&self.value_counters, what, 1);
    }

    /// `time.perf_counter()`; it stands still with a budget in work done.
    pub fn now(&self) -> f64 {
        if self.counted.is_some() {
            0.0
        } else {
            self.ahead.now()
        }
    }

    /// The same, as a value.
    pub fn ticking(&self) -> Rc<dyn Fn() -> f64> {
        if self.counted.is_some() {
            return Rc::new(|| 0.0);
        }
        let ahead = self.ahead.clone();
        Rc::new(move || ahead.now())
    }

    // -- the game

    /// `NetValueAgent.on_game_start`, without the word to Playbook v2: the caller has it.
    pub fn starts(&self, raw: &Ir, player_id: Sym, known_deck: &[Ir]) {
        *self.plan.borrow_mut() = None;
        *self.ignored.borrow_mut() = Ignored::default();
        let deck = self.planner.my_deck();
        self.planner.start_game(known_deck);
        if !Rc::ptr_eq(&self.planner.my_deck(), &deck) {
            self.forget_ahead();
        }
        self.find_lines();
        self.find_sheet();
        self.foresee(raw, player_id);
    }

    /// `use_deck`, without Playbook v2's part.
    pub fn use_deck(&self, cards: &[Ir]) {
        self.forget_ahead();
        self.planner.set_deck(cards);
        self.find_lines();
        self.foresee(&Ir::empty(), Sym::new(""));
    }

    /// Another deck: nothing made or being made beside the decisions is of use.
    pub fn forget_ahead(&self) {
        self.ahead.forget();
        self.jobs.borrow_mut().clear();
        self.made.borrow_mut().clear();
        self.made_near.borrow_mut().clear();
        self.failed.borrow_mut().clear();
        self.near_failed.borrow_mut().clear();
    }

    /// My deck's lines, found before the game (never on a decision's time).
    pub fn find_lines(&self) {
        let deck = self.planner.my_deck();
        if !self.on.line_values || deck.is_empty() {
            return;
        }
        let lines = attempt(|| self.read_lines(&deck)).unwrap_or_else(|error| {
            self.count("linesFailed");
            self.note(error);
            Rc::new(DeckLines::none())
        });
        if !self
            .lines
            .borrow()
            .as_ref()
            .is_some_and(|held| Rc::ptr_eq(held, &lines))
        {
            *self.lines.borrow_mut() = Some(lines);
            self.searches.borrow_mut().clear();
        }
    }

    /// The sheet of my deck against the one list the opponent is known to play, read before the game (never on a decision's
    /// time). Without such a list there is none.
    pub fn find_sheet(&self) {
        if !self.on.plan_values || !self.on.line_values {
            return;
        }
        let found = attempt(|| self.read_sheet()).unwrap_or_else(|error| {
            self.count("sheetFailed");
            self.note(error);
            None
        });
        *self.sheet.borrow_mut() = found;
        self.searches.borrow_mut().clear();
    }

    fn read_sheet(&self) -> Option<(Sym, Rc<Sheet>)> {
        let from = self.now();
        let assumed = self.planner.assumed.borrow().clone();
        let [list] = &assumed[..] else { return None };
        let cards = list.listed().filter(|_| !list.partial)?;
        let theirs: Vec<Ir> = cards
            .iter()
            .flat_map(|c| {
                let copies = list.copies.get(&Sym::from(c.get("name").py_str()));
                std::iter::repeat_n(c.clone(), copies.copied().unwrap_or(0).max(0) as usize)
            })
            .collect();
        let mine = self.planner.my_deck();
        if theirs.is_empty() || mine.is_empty() {
            return None;
        }
        let of = |deck: &[Ir]| Rc::new(ListSheet::new(&main_deck(deck), self.read_lines(deck)));
        let (mine, theirs) = (of(&mine), of(&theirs));
        let ms = 1000.0 * (self.now() - from);
        Some((list.id, Rc::new(Sheet { mine, theirs, ms })))
    }

    /// The sheet on a net, while the opponent is still taken to play the list it was read from.
    fn plan_on(&self, net: &Rc<Live>) -> Option<PlanValues> {
        let sheet = self.sheet.borrow();
        let (list, sheet) = sheet.as_ref()?;
        (self.planner.deck_ids() == [*list])
            .then(|| PlanValues::new(net.clone(), sheet.clone(), me(), self.on.plan_low))
    }

    /// `_lines_of`
    fn read_lines(&self, deck: &[Ir]) -> Rc<DeckLines> {
        let key = Sym::from(Ir::list(deck.iter().cloned()).json(true));
        if let Some(found) = self.lines_of.borrow().get(&key) {
            return found.clone();
        }
        let clock = || self.now(); // (with a budget in work done, `MAX_NODES` and `MAX_LINES` alone end it)
        let found = DeckLines::of_deck(deck, MAX_LINES, SEARCH_SECONDS, &clock);
        self.lines_of.borrow_mut().insert(key, found.clone());
        found
    }

    pub fn last_decision_explanation(&self) -> Ir {
        self.explanation
            .borrow()
            .clone()
            .unwrap_or_else(|| self.planner.explanation.borrow().clone())
    }

    /// What the last planned decision weighed (`Choice::explain`); None when nothing was weighed.
    pub fn explain(&self) -> Option<Ir> {
        self.choice
            .borrow()
            .as_ref()
            .map(|choice| choice.explain(6))
    }

    /// The first errors of the match are kept as they are; all of them are counted by kind (`error.NetTooLarge`).
    pub fn note(&self, error: String) {
        let kind = error.split(['(', ':', '\n']).next().unwrap_or_default();
        self.count(&format!("error.{}", kind.trim()));
        let mut held = self.value_errors.borrow_mut();
        if held.len() < 5 {
            held.push(Sym::from(error));
        }
    }

    pub fn say(&self, decision: &Decision, choice: impl Into<Ir>, reason: String, plan: Ir) {
        *self.explanation.borrow_mut() = Some(
            ir!({"kind": decision.kind(), "choice": choice, "reason": reason, "netPlan": plan}),
        );
    }

    // -- a decision

    /// Another turn begins: what the tables hold by position goes. A net plays on for turns, and the positions of a turn do not
    /// come back in the next one: kept, they were gigabytes in a long game. The same is worked out again if one does.
    pub fn turned(&self) {
        crate::later::give_all(); // (what no pause was long enough for: two turns are never held)
        for (_, search) in self.searches.borrow().values() {
            search.e.turned();
        }
        for (_, tree) in self.trees.borrow().values() {
            tree.e.turned(); // (its search may be gone from `searches`)
            tree.turned();
        }
        for held in [&self.planner.andor, &self.planner.across] {
            held.borrow().values().for_each(|seat| seat.turned());
        }
    }

    /// `NetValueAgent.make_decision`
    pub fn decide_in_time(&self, decision: &Decision) -> Ir {
        *self.explanation.borrow_mut() = None;
        *self.choice.borrow_mut() = None;
        *self.recorded.borrow_mut() = None;
        let answered = attempt(|| {
            self.ahead.hold(true);
            let _held = Held(&*self.ahead);
            self.answer(decision)
        });
        self.answer_by.set(None);
        self.foresee(&decision.game.raw, decision.player_id);
        answered.unwrap_or_else(|error| std::panic::resume_unwind(Box::new(error))) // (it was told where it happened)
    }

    /// `NetValueAgent._answer`
    pub fn answer_planned(&self, decision: &Decision) -> Ir {
        if !PLANNED.contains(&decision.kind().as_str()) {
            // a choice a played step asks as it resolves, or one no net is read for yet
            return self.planner.make_decision(decision);
        }
        if decision.is("priority") {
            *self.planner.combat.borrow_mut() = None; // (nobody has priority while attackers or blockers are declared)
        }
        self.unweighed.set(None);
        self.made_here.set(0.0);
        self.made_size.set([0; 3]);
        self.waited.set(0.0);
        *self.had.borrow_mut() = self.plan.borrow().clone();
        self.begins();
        *self.before.borrow_mut() = self.value_counters.borrow().clone();
        self.count("decisions");
        self.read_as.borrow_mut().clear();
        for held in [&self.lacks, &self.unread, &self.set_aside] {
            held.borrow_mut().clear();
        }
        let answered = attempt(|| -> Result<Ir, &'static str> {
            if self.planner.my_deck().is_empty() {
                return Err("noDeck");
            }
            if self.budget.get() <= 0.0 {
                return Err("late");
            }
            let found = if decision.is("priority") {
                self.priority(decision)
            } else {
                self.combat(decision)
            };
            found.map_err(|NoNet| "noNet")
        });
        let out = match answered {
            Ok(Ok(response)) => response,
            Ok(Err(why)) => self.without(decision, why),
            Err(error) => {
                self.note(error);
                *self.planner.combat.borrow_mut() = None;
                self.without(decision, "error")
            }
        };
        let ms = 1000.0 * (self.now() - self.started.get());
        if ms > self.budget.get() {
            self.count("overBudget");
        }
        let listed = |held: &RefCell<Set<Sym>>| {
            let mut out: Vec<Sym> = held.borrow().iter().copied().collect();
            out.sort();
            out
        };
        let (read_as, lacks) = (listed(&self.read_as), listed(&self.lacks));
        let (unread, set_aside) = (listed(&self.unread), listed(&self.set_aside));
        for how in &read_as {
            self.count(&format!("reads.{how}"));
        }
        if !lacks.is_empty() {
            self.count("reads.lacks");
        }
        if !unread.is_empty() {
            self.count("reads.unread");
        }
        if !set_aside.is_empty() {
            self.count("reads.setAside");
        }
        let (waited, opened) = decision.asked_for();
        let waited = if self.counted.is_some() { 0.0 } else { waited }; // (the same on any PC)
        *self.recorded.borrow_mut() = Some(ir!({
            // of `ms`: what the Engine took to say what cards offer, how many times, and what a net made on the spot took
            "engineMs": round_to(1000.0 * waited, 1), "opened": opened as i64, "netMs": round_to(self.made_here.get(), 1),
            "netSize": Ir::list(self.made_size.get()), "netWaitMs": round_to(self.waited.get(), 1),
            "net": Ir::list(read_as), "lacks": Ir::list(lacks), "unread": Ir::list(unread), "setAside": Ir::list(set_aside),
            "turn": decision.game.turn(), "step": decision.game.step(), "kind": decision.kind(),
            "ms": round_to(ms, 1), "budget": round_to(self.budget.get(), 1),
            "without": self.unweighed.get().map(|(why, how)| Ir::list([why, how]))
        }));
        out
    }

    /// The effects the nets of this game leave out, by card (`Ignored::told`).
    pub fn effects_ignored(&self) -> Ir {
        self.ignored.borrow().told(&self.planner.my_deck())
    }

    /// `decision_record`: what the last decision did (None when it was not this agent's to weigh), without the time by phase.
    pub fn decision_record(&self) -> Option<Ir> {
        let mut out = self.recorded.borrow().clone()?;
        let before = self.before.borrow();
        let mut did: Vec<Sym> = self
            .value_counters
            .borrow()
            .iter()
            .filter(|(k, n)| **n > before.get(*k).copied().unwrap_or(0) && **k != *"decisions")
            .map(|(k, _)| *k)
            .collect();
        did.sort();
        out = out.with("did", Ir::list(did));
        if let Some(choice) = self.choice.borrow().as_ref() {
            let mut ranked: Vec<&Line> = choice.lines.iter().collect();
            ranked.sort_by(|a, b| {
                Choice::rank(b)
                    .partial_cmp(&Choice::rank(a))
                    .expect("a value")
            });
            let mut limits: Vec<Sym> = choice.limits.iter().map(|l| Sym::new(l)).collect();
            limits.sort();
            let best = ranked
                .iter()
                .take(2)
                .map(|l| Ir::list([Ir::Str(l.label), round_to(l.value, 4).into()]));
            out = out.merged(&ir!({
                "best": Ir::list(best), "lines": ranked.len() as i64, "readings": choice.readings, "width": choice.width,
                "standing": round_to(choice.standing, 4), "moves": self.moves, "limits": Ir::list(limits),
                "passes": choice.passes, "reach": Ir::map(choice.reach.clone())
            }));
        }
        if let Some(tree) = self.tree.borrow().as_ref() {
            out = out.with("tree", tree.clone());
        }
        if let Some((_, sheet)) = self.sheet.borrow().as_ref() {
            let targets = WinTargets::for_deck(60, false);
            let (mine, theirs) = (sheet.mine.told(&targets), sheet.theirs.told(&targets));
            let told = ir!({"ms": round_to(sheet.ms, 1), "mine": mine, "theirs": theirs});
            out = out.with("sheet", told);
        }
        Some(out)
    }

    /// The answer when the position could not be weighed: `why` is `noNet` (none was ready that lacks nothing), `late`, `error`,
    /// `noLine`, `noScore`, `stack` or `noDeck`. The plan's next move when the game is where the plan has it and the Engine offers
    /// it (`plan`); else the best line this decision weighed before it stopped (`weighed`); else what commits the least (`least`).
    pub fn without(&self, decision: &Decision, why: &'static str) -> Ir {
        let bare = !decision.game.raw.get("stack").truthy();
        let read = |work: &dyn Fn() -> Option<Ir>| {
            attempt(work).unwrap_or_else(|error| {
                self.note(error);
                None
            })
        };
        let (how, response) = if let Some(next) = read(&|| {
            if !bare || !decision.is("priority") {
                return None;
            }
            self.plan_goes_on(decision)
        }) {
            ("plan", next)
        } else {
            *self.plan.borrow_mut() = None;
            match read(&|| self.weighed_before(decision, bare)) {
                Some(best) => ("weighed", best),
                None => ("least", self.planner.least(decision)),
            }
        };
        self.count(&format!("without.{how}"));
        self.count(&format!("without.why.{why}"));
        self.unweighed.set(Some((why, how)));
        let id = action_id(&response);
        let label = decision
            .actions()
            .iter()
            .find(|a| Some(a.id()) == id)
            .map(Action::label)
            .or(id);
        let said = label.map_or_else(|| "None".to_owned(), |l| l.to_string());
        let told = match how {
            "plan" => "the plan's next move, its position not weighed again",
            "weighed" => "the best of what was weighed before it stopped",
            _ => "nothing was weighed, it commits the least",
        };
        self.say(
            decision,
            said.clone(),
            format!("{said}: {told} ({why})."),
            ir!({"model": MODEL, "without": Ir::list([why, how])}),
        );
        response
    }

    /// The next move of the plan, read on the plan's own net.
    fn plan_goes_on(&self, decision: &Decision) -> Option<Ir> {
        let plan = self
            .had
            .borrow()
            .clone()
            .filter(|plan| self.holds(&plan.net, decision))?;
        *self.plan.borrow_mut() = Some(plan.clone());
        let seat = self.seat_on(plan.net.clone(), decision);
        let point = self.found_planned(decision, &seat)?; // (in a main phase not weighed yet too: it cannot be)
        self.goes_on(decision, &seat, &plan, &point)
    }

    /// The best line of this decision that the Engine offers.
    fn weighed_before(&self, decision: &Decision, bare: bool) -> Option<Ir> {
        let choice = self.choice.borrow().clone()?;
        let best = choice.best.clone()?;
        let net = self.at.borrow().clone()?;
        if !decision.is("priority") {
            let best = self.offered_best(decision, &net, &choice);
            let steps = declaration(decision, &net, &best);
            let key = combat_key(decision);
            let combat = declarations(key, &net, &steps, choice.clone(), said(&best));
            *self.planner.combat.borrow_mut() = Some(combat);
            return Some(self.planner.combat_step(decision).0);
        }
        if !bare {
            return None;
        }
        if !acts(&net, &best) {
            return decision
                .first("passPriority")
                .map(|pass| decision.choose(&pass));
        }
        let actions = self.offered(decision, &net, &best.steps)?;
        Some(self.planner.one_of(decision, &actions))
    }

    /// The decision's position on the net.
    pub fn seat(&self, decision: &Decision) -> Found<Seat> {
        Ok(self.seat_on(self.net_of(decision)?, decision))
    }

    fn seat_on(&self, net: Rc<Live>, decision: &Decision) -> Seat {
        let andor = self.planner.searcher(&net);
        if self.on.early {
            self.search(&net, &andor).e.warm(); // (nothing in it can be stopped: not in a reading's time)
        }
        let marking = self.planner.marking(&net, decision);
        let observed = self.planner.observed(&net, decision, &marking);
        let mut skip: Set<Sym> = hidden_keys(&decision.game.raw, &decision.player_id);
        skip.insert(Sym::new("triggers:"));
        Seat {
            net,
            andor,
            marking,
            observed,
            skip: skip.into_iter().collect(),
        }
    }

    /// The lines of the decision's position, weighed in the time that is left; None when none could be. `going_on`: the
    /// plan the position (`marking`, its own) is still on, whose values and tree carry on.
    pub fn weigh(
        &self,
        decision: &Decision,
        seat: &Seat,
        going_on: Option<&Plan>,
        marking: Option<&Marking>,
    ) -> Option<Rc<Choice>> {
        *self.at.borrow_mut() = Some(seat.net.clone());
        *self.at_marking.borrow_mut() = seat.marking.clone();
        self.count("planned");
        let mut left = self.left();
        if self.on.early {
            left = left.max(
                (EARLY_MS / 1000.0)
                    .min(self.budget.get() / 4000.0)
                    .min(self.remaining()),
            );
        }
        let priority = decision.is("priority");
        let root = marking.unwrap_or(&seat.marking);
        let search = self.search(&seat.net, &seat.andor);
        let holdings = self.holdings(decision, &seat.net, root);
        if left <= 0.0 {
            self.count("noTime"); // (the net took it all; the next decision has it)
            return None;
        }
        let read = |seconds: f64| {
            let _timed = self.counting(&search.e);
            search.choose(
                root,
                holdings.as_ref(),
                priority,
                Some(if priority { self.moves } else { 0 }),
                priority,
                seconds,
                going_on.map(|plan| &plan.origin),
                None,
                decision.is("blockers"),
                self.on.early,
                false,
            )
        };
        let choice = Rc::new(self.read_on(&read, left, decision, seat));
        *self.choice.borrow_mut() = Some(choice.clone());
        if choice.truncated() {
            self.count("truncated");
        }
        if choice.out_of_time() {
            self.count("outOfTime");
        }
        if choice.at_cap() {
            self.count("atCap");
        }
        if choice.best.is_none() && !choice.lines.is_empty() {
            self.count("lone"); // (one line read, its rivals not: no choice was made)
        }
        choice.best.is_some().then_some(choice)
    }

    /// With a budget in work done, the reading that begins stops after so many positions.
    pub fn counting<'a>(&self, e: &'a Rc<WinShare>) -> Option<Timed<'a>> {
        let until = e.readings.get() + self.counted?.readings;
        let read = e.clone();
        *e.halted.borrow_mut() = Some(Rc::new(move || read.readings.get() >= until)); // (`Timed` lets go of it)
        Some(Timed(e))
    }

    pub fn search(
        &self,
        net: &Rc<Live>,
        andor: &Rc<crate::search::seat::Seat>,
    ) -> Rc<ScenarioSearch> {
        let id = net_id(net);
        if let Some((held, search)) = self.searches.borrow().get(&id) {
            if Rc::ptr_eq(held, net) {
                return search.clone();
            }
        }
        if self.searches.borrow().len() > 16 {
            self.searches.borrow_mut().clear();
        }
        let made = Rc::new(self.scenarios_on(net, andor));
        self.searches
            .borrow_mut()
            .insert(id, (net.clone(), made.clone()));
        made
    }

    /// `_scenarios_on`, both of them.
    fn scenarios_on(
        &self,
        net: &Rc<Live>,
        andor: &Rc<crate::search::seat::Seat>,
    ) -> ScenarioSearch {
        let potential = self.on.line_values.then(|| {
            let mut potential = Potential::new(
                net.clone(),
                self.lines.borrow().clone(),
                me(),
                0.5,
                self.on.investment,
                self.on.clock,
                true,
            );
            potential.plan = self.plan_on(net);
            Rc::new(potential)
        });
        let e = Rc::new(WinShare::new(andor.clone(), potential, self.ticking()));
        e.divides.set(true);
        if let Some(theirs) = self.planner.across.borrow().get(&net_id(net)) {
            e.seats.borrow_mut().insert(theirs.player, theirs.clone());
        }
        let found = ScenarioSearch::new(e, self.moves, 64, 32, 6, self.on.investment);
        *found.own.borrow_mut() = OWN.to_vec();
        found
    }

    /// A question comes: its time begins.
    pub fn comes(&self) {
        self.came.set(self.now());
        self.lent.set(0.0);
        self.begins();
    }

    /// Something is weighed for the question: it has what is left of the question's time (`max_ms`), whatever was weighed for
    /// it before.
    pub fn begins(&self) {
        self.started.set(self.came.get());
        let most = self
            .last_moment()
            .filter(|_| self.counted.is_none())
            .map_or(f64::INFINITY, |last| 1000.0 * (last - self.came.get()));
        self.budget
            .set((self.allowed() + self.lent.get()).min(most.max(0.0)));
    }

    /// Whether the question's time is over: what is weighed so far answers it.
    pub fn late(&self) -> bool {
        self.counted.is_none() && self.left() <= 0.0
    }

    /// The seconds the decision still has for its search.
    pub fn left(&self) -> f64 {
        self.remaining() - self.budget.get().min(self.max_ms.get()) * RESERVE / 1000.0
    }

    /// The seconds until the answer must be ready.
    pub fn remaining(&self) -> f64 {
        self.budget.get() / 1000.0 - (self.now() - self.started.get())
    }

    /// The decision's milliseconds: `max_ms`, or what is left until `DEADLINE_MARGIN_MS` before the Engine's deadline when
    /// that is less.
    pub fn allowed(&self) -> f64 {
        let most = self.max_ms.get();
        match self.answer_by.get().filter(|_| self.counted.is_none()) {
            None => most,
            Some(by) => most
                .min(1000.0 * (by - self.started.get()) - DEADLINE_MARGIN_MS)
                .max(0.0),
        }
    }

    // -- beside the decisions

    fn has_net(&self, key: &NetKey) -> bool {
        self.planner.nets.borrow().contains_key(key)
    }

    /// The net the decision is read on (`net_for`), and what is to be told of it.
    pub fn net_of(&self, decision: &Decision) -> Found<Rc<Live>> {
        let net = self.net_for(decision)?;
        let lacks = whole::lacking(&net, decision);
        debug_assert!(lacks.is_empty(), "read on a net with no {lacks:?}");
        self.lacks.borrow_mut().extend(lacks);
        self.unread
            .borrow_mut()
            .extend(whole::unread(&net, decision));
        self.ignored
            .borrow_mut()
            .read(&net, &decision.game.raw, decision.player_id);
        Ok(net)
    }

    /// Whether the net has every card of the position; it is not read when it lacks one, and that is told.
    fn holds(&self, net: &Live, decision: &Decision) -> bool {
        let lacks = whole::lacking(net, decision);
        let all = lacks.is_empty();
        self.set_aside.borrow_mut().extend(lacks);
        all
    }

    /// Told with the decision: it was not read on the full net of its position, with every deck assumed.
    fn reads(&self, what: &str) {
        self.read_as.borrow_mut().insert(Sym::new(what));
    }

    /// The full net to read the decision on: its own, made ahead or waited for; while its own is being made, the last one
    /// that lacks nothing of the position (`stale`), else the net of the cards at hand. None that lacks a card is read.
    fn net_for(&self, decision: &Decision) -> Found<Rc<Live>> {
        self.collect();
        let (raw, player_id) = (&decision.game.raw, decision.player_id);
        let mut key = self.planner.listed(raw, player_id).key;
        let closest = |key: &NetKey| {
            if self.on.stale {
                self.closest(key, decision)
            } else {
                None
            }
        };
        if let Some(job) = self.asked(raw, player_id) {
            let left = WAITING * self.left();
            let mut known = closest(&key);
            // (one that has taken longer than that already is no closer to its end: the cards at hand are read)
            let wait = if known.is_some() {
                self.ahead.remaining(job) <= left
            } else {
                self.ahead.spent(job) <= left || !self.on.stale
            };
            if wait {
                self.waits(job, left);
                self.count("net.waited");
                self.collect();
                // (it may have been made without the cards there was no room for)
                key = self.planner.listed(raw, player_id).key;
                known = closest(&key);
            }
            if !self.has_net(&key) && !self.failed.borrow().contains(&key) {
                let known = self.instead(known, decision)?;
                self.count("net.stale");
                return self.with_stack(known, decision);
            }
        }
        let own = self.planner.nets.borrow().get(&key).cloned();
        if let Some(net) = own.filter(|net| self.holds(net, decision)) {
            if self.planner.fewer_decks() {
                self.reads("fewerDecks");
            }
            if !self.planner.wished.borrow().is_empty() && net.wished.is_empty() {
                self.reads("noSideboard");
            }
            return self.with_stack(net, decision);
        }
        // (it could not be made, and failing again here would only take time; or it lacks a card)
        let known = self.instead(closest(&key), decision)?;
        self.with_stack(known, decision)
    }

    /// The net read instead of the position's own: `older`, one made for another position, else the cards at hand.
    fn instead(&self, older: Option<Rc<Live>>, decision: &Decision) -> Found<Rc<Live>> {
        if older.is_some() {
            self.reads("older");
            return older.ok_or(NoNet);
        }
        if !self.on.stale {
            return Err(NoNet);
        }
        self.at_hand(decision, true).ok_or(NoNet)
    }

    /// `known` when it plays the opponent's spells on the stack; else the net of the cards at hand, which is made with them: a
    /// spell the net does not have cannot be weighed, nor can its answers.
    fn with_stack(&self, known: Rc<Live>, decision: &Decision) -> Found<Rc<Live>> {
        let spells = stacked_spells(&decision.game.raw, decision.player_id);
        let plays = |name: Sym| {
            known
                .transitions
                .values()
                .any(|t| t.of("opponent") && t.is("cast") && t.card == Some(name))
        };
        if spells
            .iter()
            .all(|c| plays(Sym::from(c.get("name").py_str())))
        {
            return Ok(known);
        }
        self.at_hand(decision, false).ok_or(NoNet)
    }

    /// While no net of my deck is made yet: a net of cards that are there, of three sizes (`There`), each kept once made. The
    /// two larger ones are made beside the decisions, by a thread of their own. The smallest is made here when no net made so
    /// far lacks nothing of the position, until the Engine stops waiting. None when it is not ready by then, or cannot be read.
    /// `wide`: the largest is wanted too.
    pub fn at_hand(&self, decision: &Decision, wide: bool) -> Option<Rc<Live>> {
        if !self.parts.get() {
            return None;
        }
        let (raw, player_id) = (&decision.game.raw, decision.player_id);
        // (a net without the cards that can come back does not see what they do)
        let mut also = whole::offered_cards(decision);
        also.extend(whole::brought_back(raw, player_id));
        also.extend(whole::known_on_top(raw, player_id));
        let needed = whole::needed(decision);
        let [now, near] =
            [Size::Now, Size::Near].map(|size| self.there(raw, player_id, size, &also, &needed));
        let largest = wide.then(|| self.there(raw, player_id, Size::Wide, &also, &needed));
        let most = largest.as_ref().unwrap_or(&near);
        let mut beside = None;
        if !self.has_net(&most.key) {
            beside = self.ask_near(&near, most);
            if let Some(job) = beside {
                if !self.has_net(&near.key) {
                    let left = WAITING * self.left();
                    if self.ahead.spent(job) <= left {
                        self.waits(job, left);
                    }
                }
            }
            self.collect_near();
        }
        let ready = |size: &&There| {
            let net = self.planner.nets.borrow().get(&size.key).cloned();
            net.is_some_and(|net| self.holds(&net, decision))
        };
        let mut key = [most, &near, &now]
            .into_iter()
            .find(ready)
            .map(|size| size.key.clone());
        if key.is_none() {
            let nets = self.planner.nets.borrow();
            let made = nets.iter().filter(|(k, net)| {
                k.contains(&Sym::new(AT_HAND)) && whole::lacking(net, decision).is_empty()
            });
            let fit = |(k, _): &(&NetKey, &Rc<Live>)| {
                let known = shared(k, &near.key);
                (shared(k, &now.cards), known, -((k.len() - known) as i64))
            };
            key = best_of(made, fit, |(_, net)| net.transitions.len()).map(|(k, _)| k.clone());
            drop(nets);
            if key.is_none() && !self.has_net(&now.key) {
                // (the same net is being made beside: it is nearer to its end than one begun here)
                let same = |job: &Sym| {
                    let jobs = self.jobs.borrow();
                    jobs.get(job).is_some_and(|j| j.key == now.key)
                };
                if let Some(job) = beside.filter(same) {
                    self.waited_out(job);
                }
                key = if self.has_net(&now.key) {
                    Some(now.key.clone())
                } else {
                    self.made_now(&now)
                };
                key = key.filter(|_| ready(&&now));
            }
        }
        let key = key?;
        self.count("net.atHand");
        self.reads("atHand");
        self.planner.nets.borrow().get(&key).cloned()
    }

    /// Waits for a net made beside the decisions; the time it takes this one is told.
    fn waits(&self, job: Sym, seconds: f64) {
        let began = self.now();
        self.ahead.wait(job, seconds);
        self.waited
            .set(self.waited.get() + 1000.0 * (self.now() - began));
    }

    /// Waits until the Engine's deadline for a net made beside the decisions, unless its line has another to make too. What it
    /// takes over its share is given back to the reading.
    fn waited_out(&self, job: Sym) {
        if self.ahead.busy(job, true) {
            return;
        }
        let (began, left) = (self.now(), WAITING * self.left());
        let last = self.last_moment();
        self.waits(job, last.map_or(NO_LIMIT, |last| (last - began).max(0.0)));
        self.count("net.waitedOut");
        self.collect_near();
        self.give_back(began, left, last);
    }

    /// When an answer must be on its way, if the Engine said until when it waits.
    fn last_moment(&self) -> Option<f64> {
        let by = self.answer_by.get();
        by.map(|by| by - DEADLINE_MARGIN_MS / 1000.0)
    }

    /// The time taken since `began` over the share `left` is added to the decision's, until `last`.
    fn give_back(&self, began: f64, left: f64, last: Option<f64>) {
        let over = self.now() - began - left.max(0.0);
        if over > 0.0 {
            let most = last.map_or(f64::INFINITY, |last| 1000.0 * (last - self.started.get()));
            let budget = self.budget.get();
            let longer = budget.max((budget + 1000.0 * over).min(most));
            self.lent.set(self.lent.get() + longer - budget);
            self.budget.set(longer);
        }
    }

    /// The key of the net of `there`, made on the decision's time, until the Engine's deadline. What it takes over its share is
    /// given back to the reading.
    fn made_now(&self, there: &There) -> Option<NetKey> {
        let (began, left) = (self.now(), WAITING * self.left());
        let last = self.last_moment();
        let until = last.filter(|_| self.counted.is_none());
        let want = self.planner.want(
            Sym::new(AT_HAND),
            &there.deck,
            &there.mine,
            &there.seen,
            there.depth,
            true,
            None,
        );
        let ids = self.planner.deck_ids();
        let out = match attempt(|| catching(|| self.ahead.make_now(&want, until))) {
            Ok(Ok(Ok(brought))) => {
                self.adopt(&there.key, &[], brought, ids);
                Some(there.key.clone())
            }
            Ok(Err(Stop::OutOfTime)) => {
                self.count("net.atHandLate");
                None
            }
            Ok(Err(stop)) => {
                self.note(format!("{stop:?}"));
                None
            }
            Ok(Ok(Err(name))) => {
                self.note(name.to_string());
                None
            }
            Err(error) => {
                self.note(error);
                None
            }
        };
        self.made_in(1000.0 * (self.now() - began));
        self.made_here
            .set(self.made_here.get() + 1000.0 * (self.now() - began));
        if let Some(net) = self.planner.nets.borrow().get(&there.key) {
            let size = [there.key.len(), net.transitions.len(), net.places.len()];
            self.made_size.set(size.map(|n| n as i64));
        }
        self.give_back(began, left, last);
        out
    }

    /// The cards that are there, by `size`. `Now`: all my hand, both players' cards in play, and `also`, the cards of the moves the
    /// Engine offers. `Near`: with my deck's lands of a basic land type (what a fetch finds). `Wide`: every zone I see, and all
    /// my deck's lands. And whatever is `needed` that no list has (a card from outside the game, one the other player has of mine).
    /// Two sizes that hold the same cards have the same key: it is one net, made once.
    fn there(
        &self,
        raw: &Ir,
        player_id: Sym,
        size: Size,
        also: &Set<Sym>,
        needed: &[(Ir, bool)],
    ) -> There {
        let players = || raw.get("players").items().iter().filter(|p| p.is_map());
        let none = Ir::Null;
        let mine = players()
            .find(|p| p.get("id").py_str() == player_id.as_str())
            .unwrap_or(&none);
        let names = |player: &Ir, zones: &[&str], out: &mut Set<Sym>| {
            for card in zones.iter().flat_map(|zone| player.get(zone).items()) {
                out.extend(faces(card.get("definition")));
            }
        };
        let types = |card: &Ir| text(card.get("typeLine"));
        let land = |card: &Ir| types(card).contains("Land");
        let (mut there, mut shown) = (also.clone(), also.clone());
        let stacked = stacked_spells(raw, player_id);
        let zones: &[&str] = if size == Size::Wide {
            &MY_ZONES
        } else {
            &["hand", "battlefield", "commandZone"]
        };
        names(mine, zones, &mut there);
        let open: Vec<&str> = zones
            .iter()
            .copied()
            .filter(|zone| *zone != "hand")
            .collect();
        players().for_each(|p| names(p, &open, &mut shown));
        let among =
            |names: &Set<Sym>, card: &Ir| faces(card).iter().any(|face| names.contains(face));
        let deck: Vec<Ir> = self
            .planner
            .my_deck()
            .iter()
            .filter(|c| {
                among(&there, c)
                    || size == Size::Wide && land(c)
                    || size == Size::Near
                        && land(c)
                        && BASIC_LAND_TYPES.iter().any(|kind| types(c).contains(kind))
            })
            .cloned()
            .collect();
        let listed = self.planner.listed(raw, player_id);
        stacked.iter().for_each(|c| shown.extend(faces(c)));
        let mut seen: Vec<Ir> = listed
            .seen
            .iter()
            .filter(|c| among(&shown, c))
            .cloned()
            .collect();
        let mut mine = listed.mine;
        for (card, is_mine) in needed {
            let called = known_as(card);
            let is_it = |c: &&Ir| meet(&known_as(c), &called);
            if *is_mine {
                if !called.is_empty() && !deck.iter().chain(&mine).any(|c| is_it(&c)) {
                    let wished = self.planner.wished.borrow();
                    let card = wished.iter().find(is_it).unwrap_or(card);
                    mine.push(card.with("isSideboard", false));
                }
            } else if !called.is_empty() && !seen.iter().any(|c| is_it(&c)) {
                let whose = listed.seen.iter().find(is_it).unwrap_or(card);
                seen.push(whose.clone());
            }
        }
        let depth = self.planner.known_depth.get();
        let name = |c: &Ir| c.get("name").py_str();
        let cards = net_key(
            deck.iter()
                .map(|c| Sym::from(name(c)))
                .chain(mine.iter().map(|c| sym!("token:{}", name(c)))),
        );
        let key = net_key(
            cards
                .iter()
                .copied()
                .chain([Sym::new(AT_HAND)])
                .chain(seen.iter().map(|c| sym!("seen:{}", name(c))))
                .chain([sym!("knownDepth:{depth}")]),
        );
        There {
            key,
            cards,
            deck,
            mine,
            seen,
            depth,
        }
    }

    /// The name of the job of this net, for the deck I have.
    fn job(&self, key: &NetKey, keys: Vec<(i64, NetKey)>, near: bool) -> Sym {
        let deck = self.planner.my_deck();
        let mut jobs = self.jobs.borrow_mut();
        if let Some((name, _)) = jobs
            .iter()
            .find(|(_, j)| j.near == near && j.key == *key && Rc::ptr_eq(&j.deck, &deck))
        {
            return *name;
        }
        self.named.set(self.named.get() + 1);
        let name = sym!("net:{}", self.named.get());
        jobs.insert(
            name,
            Job {
                deck,
                key: key.clone(),
                keys,
                ids: self.planner.deck_ids(),
                near,
            },
        );
        name
    }

    /// The job of the smaller of the two nets that is not made yet. The larger never makes the smaller wait.
    fn ask_near(&self, near: &There, wide: &There) -> Option<Sym> {
        self.collect_near();
        for (there, now) in [(near, true), (wide, false)] {
            if self.has_net(&there.key) || self.near_failed.borrow().contains(&there.key) {
                continue;
            }
            let name = self.job(&there.key, vec![], true);
            let cut = now && self.near_wide.borrow().is_some() && self.ahead.busy(name, true);
            *self.near_wide.borrow_mut() = (!now).then_some(name);
            self.ahead.ask(
                Want {
                    wide: !now,
                    ..self.planner.want(
                        name,
                        &there.deck,
                        &there.mine,
                        &there.seen,
                        there.depth,
                        true,
                        None,
                    )
                },
                cut,
            );
            return Some(name);
        }
        None
    }

    /// The nets done, each to its line.
    fn receive(&self) {
        for made in self.ahead.finished() {
            self.made_in(made.ms);
            if made.near {
                &self.made_near
            } else {
                &self.made
            }
            .borrow_mut()
            .push(made);
        }
    }

    /// Counts the time a net took: `net.madeMs` in all, `net.slowestMs` the longest.
    fn made_in(&self, ms: f64) {
        self.count("net.made");
        let mut counters = self.value_counters.borrow_mut();
        *counters.entry(Sym::new("net.madeMs")).or_insert(0) += ms as i64;
        let most = counters.entry(Sym::new("net.slowestMs")).or_insert(0);
        *most = (*most).max(ms as i64);
    }

    fn collect_near(&self) {
        self.receive();
        for made in self.made_near.take() {
            let Some(job) = self.taken(&made) else {
                continue;
            };
            match made.net {
                Ok(brought) => self.adopt(&job.key, &job.keys, brought, job.ids),
                Err(error) => {
                    self.near_failed.borrow_mut().insert(job.key);
                    self.note(error.to_string());
                }
            }
        }
    }

    /// What a net was asked with, if it is still of use.
    fn taken(&self, made: &Made) -> Option<Job> {
        let job = self.jobs.borrow_mut().shift_remove(&made.key)?;
        Rc::ptr_eq(&job.deck, &self.planner.my_deck()).then_some(job)
    }

    /// Of the nets made so far that lack nothing of the position, the one that knows the most of what `key` names, and the least
    /// besides.
    fn closest(&self, key: &NetKey, decision: &Decision) -> Option<Rc<Live>> {
        let nets = self.planner.nets.borrow();
        let made = nets.iter().filter(|(k, net)| {
            !k.contains(&Sym::new(AT_HAND)) && whole::lacking(net, decision).is_empty()
        });
        let fit = |(k, _): &(&NetKey, &Rc<Live>)| {
            let known = shared(k, key) as i64;
            known - (k.len() as i64 - known)
        };
        best_of(made, fit, |(_, net)| net.transitions.len()).map(|(_, net)| net.clone())
    }

    /// `TurnTreeAgent._asked`: the job that makes the net of an observation (None: the net is known already).
    pub fn asked(&self, raw: &Ir, player_id: Sym) -> Option<Sym> {
        let listed = self.planner.listed(raw, player_id);
        if self.has_net(&listed.key) || self.failed.borrow().contains(&listed.key) {
            return None;
        }
        let name = self.job(&listed.key, listed.keys, false);
        let deck = self.planner.my_deck();
        self.ahead.ask(
            self.planner.want(
                name,
                &deck,
                &listed.mine,
                &listed.seen,
                self.planner.known_depth.get(),
                false,
                None,
            ),
            false,
        );
        Some(name)
    }

    /// Takes every net made since the last decision, the ones whose position is past too: they may stand in for the next.
    pub fn collect(&self) {
        self.receive();
        for made in self.made.take() {
            let Some(job) = self.taken(&made) else {
                continue;
            };
            match made.net {
                Ok(brought) => self.adopt(&job.key, &job.keys, brought, job.ids),
                Err(error) => {
                    if !self.has_net(&job.key) {
                        self.failed.borrow_mut().insert(job.key);
                    }
                    self.count("net.failed");
                    self.note(error.to_string());
                }
            }
        }
    }

    /// Puts what a thread made where the decisions look for it: under the key that names what it holds (`keys`).
    fn adopt(&self, key: &NetKey, keys: &[(i64, NetKey)], (packed, limit): Brought, ids: Vec<Sym>) {
        let held = keys.iter().find(|(n, _)| Some(*n) == limit);
        let key = held.map_or(key, |(_, key)| key);
        self.count("net.ahead");
        self.planner.made_with(ids, limit);
        let Tables { net, seats } = packed.open();
        self.planner.seats_made(&net, seats);
        self.planner.nets.borrow_mut().insert(key.clone(), net);
    }

    /// Has the net made that the next decisions will need: the position's, with the opponent's cards still on the stack where
    /// they are going.
    pub fn foresee(&self, raw: &Ir, player_id: Sym) {
        if self.planner.my_deck().is_empty() {
            return;
        }
        let done = attempt(|| {
            let coming = resolved(raw, player_id);
            let there = whole::present(&coming, player_id);
            let whole = || {
                self.planner.nets.borrow().iter().any(|(k, net)| {
                    !k.contains(&Sym::new(AT_HAND)) && whole::absent(net, &there).is_empty()
                })
            };
            if self.asked(&coming, player_id).is_some()
                && self.on.stale
                && self.parts.get()
                && raw.get("players").truthy()
                && !whole()
            {
                let mut also = whole::brought_back(&coming, player_id);
                also.extend(whole::known_on_top(&coming, player_id));
                self.ask_near(
                    &self.there(&coming, player_id, Size::Near, &also, &there),
                    &self.there(&coming, player_id, Size::Wide, &also, &there),
                );
            }
        });
        if let Err(error) = done {
            self.note(error); // the decision that needs it makes it
        }
    }

    // -- the plan

    pub fn has_plan(&self) -> bool {
        self.plan.borrow().is_some()
    }

    /// The point of the plan this decision is; None (the plan dropped, the reason counted) when there is none.
    pub fn found_planned(&self, decision: &Decision, seat: &Seat) -> Option<Rc<Point>> {
        if !self.on.premove {
            return None;
        }
        let Some(plan) = self.plan.borrow().clone() else {
            self.lost("noPlan");
            return None;
        };
        if !Rc::ptr_eq(&plan.net, &seat.net) {
            self.lost("net");
            return None;
        }
        let kind = decision.kind();
        let found = plan.find(&kind, &seat.observed, &seat.skip);
        if found.is_none() {
            self.lost(plan.surprise(&kind, &seat.observed, &seat.skip));
        }
        found
    }

    /// The plan no longer stands.
    pub fn lost(&self, reason: &str) {
        *self.plan.borrow_mut() = None;
        self.count(&format!("replan.{reason}"));
    }

    /// `line` is the plan from here on: its first move is the one being played.
    pub fn keep(
        &self,
        seat: &Seat,
        choice: &Choice,
        line: &Line,
        origin: Option<&Marking>,
        refused: Option<Set<Sym>>,
    ) {
        *self.plan.borrow_mut() = None;
        if !self.on.premove || line.base().is_none() && line.plays == 0 {
            return; // (a line of plays not read further is followed to its last play)
        }
        let search = self.search(&seat.net, &seat.andor);
        let e = &*search.e;
        let _timed = Timed(e);
        e.deadline
            .set(Some(self.started.get() + self.budget.get() / 1000.0));
        let cap = if line.base().is_some() {
            self.moves
        } else {
            line.plays
        };
        let made = catching(|| {
            make_plan(
                e,
                line,
                &choice.root,
                line.start.as_ref().or(origin),
                Some(cap),
                Some(&seat.observed),
            )
        });
        let plan = match made {
            Ok(plan) => plan,
            Err(Stop::OutOfTime) => return, // (the next decision is weighed)
            Err(stop) => raise(stop),
        };
        plan.refused
            .borrow_mut()
            .extend(refused.into_iter().flatten());
        plan.played(self.floated.get());
        *self.plan.borrow_mut() = Some(Rc::new(plan));
    }

    fn premoved(&self, decision: &Decision, plan: &Plan, response: Ir) -> Ir {
        plan.played(self.floated.get());
        self.count("premoved");
        let id = action_id(&response);
        let label = decision
            .actions()
            .iter()
            .find(|a| Some(a.id()) == id)
            .map(Action::label)
            .or(id);
        let said = label.map_or_else(|| "None".to_owned(), |l| l.to_string());
        let told = ir!({
            "kind": decision.kind(), "choice": said.clone(),
            "reason": format!("{said}: the next move of the plan ({}, {}); nothing unexpected.", plan.label, signed(plan.value)),
            "netPlan": ir!({"model": MODEL, "premoved": true, "line": plan.label, "value": round_to(plan.value, 4)})
        });
        *self.explanation.borrow_mut() = Some(told);
        response
    }

    /// The plan's move at `point`; None when there is none left, or the Engine does not offer it.
    fn goes_on(&self, decision: &Decision, seat: &Seat, plan: &Plan, point: &Point) -> Option<Ir> {
        if point.kind == END {
            return None;
        }
        if let Some(passing) = decision
            .first("passPriority")
            .filter(|_| point.kind == PASS)
        {
            // (what else there was to do was weighed with the plan)
            self.floated.set(None);
            return Some(self.premoved(decision, plan, decision.choose(&passing)));
        }
        let actions = self
            .offered(decision, &seat.net, &point.steps)
            .filter(|a| !a.is_empty())?;
        let played = self.planner.one_of(decision, &actions);
        self.carries_steps(decision, &seat.net, plan.label, &point.steps);
        Some(self.premoved(decision, plan, played))
    }

    /// `NetValueAgent._priority`
    pub fn priority_planned(&self, decision: &Decision) -> Found<Ir> {
        let passing = decision.first("passPriority");
        let stack = decision.game.raw.get("stack");
        if stack.truthy() {
            if let Some(passing) = passing.as_ref().filter(|_| {
                self.has_plan()
                    && stack
                        .items()
                        .iter()
                        .all(|o| o.get("controller").py_str() == decision.player_id.as_str())
            }) {
                self.count("resolving");
                self.say(
                    decision,
                    passing.label(),
                    format!("{}: the plan's move resolves.", passing.label()),
                    ir!({"model": MODEL, "resolving": true}),
                );
                return Ok(decision.choose(passing));
            }
            if self.has_plan() {
                self.lost("stack");
            }
            return Ok(self.without(decision, "stack")); // the net has no stack
        }
        if let Some(passing) = passing
            .as_ref()
            .filter(|_| others(decision).is_empty() && !decision.deferred())
        {
            self.count("forced");
            self.say(
                decision,
                passing.label(),
                format!("{}: nothing else to play.", passing.label()),
                ir!({"model": MODEL, "forced": true}),
            );
            return Ok(decision.choose(passing));
        }
        let seat = self.seat(decision)?;
        let point = self.found(decision, &seat);
        let mut plan = point.as_ref().and_then(|_| self.plan.borrow().clone());
        if let (Some(held), Some(point)) = (plan.clone(), point.as_ref()) {
            if point.kind == END {
                self.lost("horizon");
            } else if let Some(next) = self.goes_on(decision, &seat, &held, point) {
                return Ok(next);
            } else {
                self.lost("unmapped");
                plan = None; // the Engine is not where the plan thinks
            }
        }
        let point = point.filter(|_| plan.is_some());
        Ok(self.decide(decision, &seat, plan.as_deref(), point.as_deref()))
    }

    /// What the permanents an action sacrifices as its cost are worth to my plan, their mana included
    /// (`Potential::pieces_value`); 0 when it pays none.
    pub fn paid_loss(
        &self,
        decision: &Decision,
        seat: &Seat,
        chosen: &Action,
        marking: &Marking,
    ) -> f64 {
        let paid: Vec<Sym> = sacrificed_as_cost(decision, chosen)
            .iter()
            .map(|card| card.name())
            .collect();
        let search = self.search(&seat.net, &seat.andor);
        match &search.e.potential {
            Some(potential) if !paid.is_empty() => potential.pieces_value(marking, marking, &paid),
            _ => 0.0,
        }
    }

    /// The best line's declaration, settled at the combat's first decision and declared one creature at a time by the planner
    /// (`Planner::combat_step`).
    fn combat(&self, decision: &Decision) -> Found<Ir> {
        let key = combat_key(decision);
        if self
            .planner
            .combat
            .borrow()
            .as_ref()
            .is_none_or(|combat| combat.key != key || combat.over)
        {
            let held = whole::held_back(decision);
            let asked = held.as_ref().unwrap_or(decision);
            let seat = self.seat(asked)?;
            self.found(asked, &seat); // (never a point: the plan does not choose who attacks and who blocks)
            let Some(choice) = self.weigh(asked, &seat, None, None) else {
                return Ok(self.without(decision, "noLine"));
            };
            let best = &self.offered_best(decision, &seat.net, &choice);
            let steps = declaration(decision, &seat.net, best);
            self.keep(&seat, &choice, best, None, None);
            let reason = format!("the best line is {}. {}", said(best), scenarios(best));
            let combat = declarations(key, &seat.net, &steps, choice.clone(), reason);
            *self.planner.combat.borrow_mut() = Some(combat);
            self.count("combat");
        }
        let barred = self.declares_again(decision);
        let (response, label) = if barred.is_empty() {
            self.planner.combat_step(decision)
        } else {
            let left: Vec<Action> = decision
                .actions()
                .into_iter()
                .filter(|a| {
                    !a.is("declareAttacker")
                        || a.attacker_id().is_none_or(|id| !barred.contains(&id))
                })
                .collect();
            self.planner.combat_step(&decision.narrowed(&left))
        };
        let (choice, reason) = {
            let held = self.planner.combat.borrow();
            let combat = held.as_ref().expect("the combat was planned");
            (combat.choice.clone(), combat.reason.clone())
        };
        let label = label
            .or_else(|| action_id(&response))
            .map_or_else(|| "None".to_owned(), |l| l.to_string());
        *self.choice.borrow_mut() = choice.clone();
        let plan = match choice {
            Some(choice) => ir!({"model": MODEL, "winShare": choice.explain(6), "override": false}),
            None => ir!({"model": MODEL, "premoved": true}),
        };
        self.say(decision, label.clone(), format!("{label}: {reason}"), plan);
        Ok(response)
    }

    /// The best line; of an attack, the best one whose every attacker the Engine offers.
    fn offered_best(&self, decision: &Decision, net: &PetriNet, choice: &Choice) -> Line {
        let best = choice.best.clone().expect("a choice was made");
        if !decision.is("attackers") {
            return best;
        }
        let listed = listed_cards(net);
        let offered =
            |line: &Line| whole::all_offered(decision, &attackers(net, &line.steps), &listed);
        if offered(&best) {
            return best;
        }
        self.count("combat.notOffered");
        choice.best_of(&offered).unwrap_or(best) // (then those it offers of the best line attack)
    }

    /// When the Engine does not take the attacker chosen last, or no longer offers one still to declare, what is left to declare is
    /// that of the best line with the attackers it has and others it offers; with none, nothing more. Gives the attackers it
    /// does not take.
    fn declares_again(&self, decision: &Decision) -> Set<Sym> {
        let mut held = self.planner.combat.borrow_mut();
        let Some(combat) = held.as_mut().filter(|_| decision.is("attackers")) else {
            return Set::default();
        };
        let (Some(net), Some(choice)) = (combat.net.clone(), combat.choice.clone()) else {
            return Set::default();
        };
        let ignored = combat
            .last
            .take()
            .filter(|id| whole::ignored(decision, *id));
        if let Some(id) = ignored {
            self.count("combat.ignored");
            combat.barred.insert(id);
            combat.declared.pop();
        }
        let free: Vec<Action> = decision
            .actions()
            .into_iter()
            .filter(|a| {
                a.attacker_id()
                    .is_some_and(|id| !combat.barred.contains(&id))
            })
            .collect();
        let open = decision.narrowed(&free);
        let left: Vec<Option<Sym>> = combat.todo.iter().map(|(card, ..)| *card).collect();
        if ignored.is_some() || !whole::all_offered(&open, &left, &combat.listed) {
            self.count("combat.again");
            let rest = |line: &Line| {
                whole::less(&attackers(&net, &line.steps), &combat.declared)
                    .filter(|rest| whole::all_offered(&open, rest, &combat.listed))
            };
            let best = choice.best_of(&|line| rest(line).is_some());
            let todo = best.as_ref().and_then(rest).unwrap_or_default();
            combat.todo = todo.into_iter().map(|card| (card, None, 0)).collect();
            combat.reason = match best {
                Some(best) => format!(
                    "the best line the Engine offers is {}. {}",
                    said(&best),
                    scenarios(&best)
                ),
                None => "the Engine offers no other attack that was weighed.".to_owned(),
            };
        }
        combat.barred.clone()
    }
}

/// What I may do besides passing and making mana.
pub fn others(decision: &Decision) -> Vec<Action> {
    decision
        .actions()
        .into_iter()
        .filter(|a| !a.is("passPriority") && !a.decisions().get("manaAbility").truthy())
        .collect()
}

/// The card of each attacker of these steps (`planner::kind_card`).
pub fn attackers(net: &PetriNet, steps: &[Step]) -> Vec<Option<Sym>> {
    let mut out = vec![];
    for step in steps {
        let t = net.transitions.need(step.transition);
        if t.is("attack") {
            let kind = t.id.as_str().splitn(3, ':').nth(2);
            let card = planner::kind_card(net, me(), Sym::new(kind.expect("a kind attacks")));
            out.extend((0..step.times).map(|_| card));
        }
    }
    out
}

/// The names of the creatures the net has by card.
fn listed_cards(net: &PetriNet) -> Set<Sym> {
    net.kinds
        .values()
        .filter(|kind| kind.card_copy)
        .flat_map(|kind| planner::names(Some(planner::said(kind.card))))
        .collect()
}

/// The combat the planner declares, from the net's attack or block steps.
fn declarations(
    key: Sym,
    net: &Rc<Live>,
    steps: &[Step],
    choice: Rc<Choice>,
    reason: String,
) -> Combat {
    let mut todo: Vec<(Option<Sym>, Option<Sym>, i64)> = attackers(net, steps)
        .into_iter()
        .map(|card| (card, None, 0))
        .collect();
    let blocks: Vec<Step> = steps
        .iter()
        .filter(|step| net.transitions.need(step.transition).is("block"))
        .copied()
        .collect();
    todo.extend(Planner::block_declarations(net, &blocks, &|id| {
        net.transitions.need(id)
    }));
    Combat {
        key,
        todo,
        listed: listed_cards(net),
        taken: Map::default(),
        declared: vec![],
        last: None,
        barred: Set::default(),
        net: Some(net.clone()),
        choice: Some(choice),
        reason,
        over: false,
    }
}

/// The combat a decision belongs to, with `Combat::over`: a turn may have several.
fn combat_key(decision: &Decision) -> Sym {
    sym!("{}:{}", decision.kind(), decision.game.turn())
}

/// The steps of the best line that this decision declares: my attacks before the pass, or my blocks in the line's reading
/// with no intervention.
fn declaration(decision: &Decision, net: &PetriNet, best: &Line) -> Vec<Step> {
    if decision.is("attackers") {
        return best
            .steps
            .iter()
            .filter(|s| net.transitions.need(s.transition).is("attack"))
            .copied()
            .collect();
    }
    best.base()
        .and_then(|reading| reading.events.iter().find(|e| e.what == *"block"))
        .filter(|block| block.side == *"me")
        .map(|block| block.steps.clone())
        .unwrap_or_default()
}

/// Whether the line has a step the Engine plays as an action (a pass is one); a line with none is the pass.
pub fn acts(net: &PetriNet, line: &Line) -> bool {
    Planner::action_step(net, &line.steps).is_some()
}

// -- what a decision says

pub fn said(line: &Line) -> String {
    format!(
        "{} ({}{})",
        line.label,
        signed(line.value),
        if line.sure { ", sure" } else { "" }
    )
}

pub fn scenarios(line: &Line) -> String {
    let told: Vec<String> = line
        .scenarios
        .iter()
        .map(|s| {
            let answer = s
                .answer
                .filter(|a| !a.is_empty())
                .map_or_else(String::new, |a| format!(" ({a})"));
            format!(
                "{}{answer}: {} x {}",
                s.to_dict().get("name").py_str(),
                percent(s.probability),
                signed(s.value)
            )
        })
        .collect();
    format!("Scenarios: {}.", told.join("; "))
}

/// Of nets that all lack nothing of a position, given in the order they were made: the one that fits it best, then the one with
/// the most moves, then the last made. Never the one that happens to be stored first.
pub fn best_of<T, K: PartialOrd>(
    nets: impl Iterator<Item = T>,
    fit: impl Fn(&T) -> K,
    moves: impl Fn(&T) -> usize,
) -> Option<T> {
    first_max(nets.enumerate(), |(at, net)| (fit(net), moves(net), *at)).map(|(_, net)| net)
}

/// The names a card goes by (`names`), those of its faces too.
fn known_as(card: &Ir) -> Set<Sym> {
    let faces = shown_faces(card).map(|face| text(face.get("name")));
    std::iter::once(text(card.get("name")))
        .chain(faces)
        .flat_map(|name| names(Some(name)))
        .collect()
}

/// The faces of a card that transforms: the Engine names it after the one it shows.
fn shown_faces(card: &Ir) -> impl Iterator<Item = &Ir> {
    let rules = card.get("rules").items().iter();
    rules.flat_map(|rule| rule.get("transformFaces").items())
}

/// `_faces`: the names of a card, a face each.
pub fn faces(card: &Ir) -> Vec<Sym> {
    let mut out: Vec<Sym> = std::iter::once(card)
        .chain(shown_faces(card))
        .flat_map(|named| text(named.get("name")).as_str().split(" // "))
        .filter(|name| !name.is_empty())
        .map(crate::agent::decision::fold)
        .collect();
    out.dedup();
    out
}

/// The observation once the stack resolves, as far as the cards in play go: each card of the opponent's on it, last in its
/// player's battlefield or graveyard (what it does as it resolves is not guessed).
pub fn resolved(raw: &Ir, player_id: Sym) -> Ir {
    let coming: Vec<(String, &Ir)> = raw
        .get("stack")
        .items()
        .iter()
        .rev()
        .filter(|o| o.is_map())
        .map(|o| (o.get("controller").py_str(), o.get("card")))
        .filter(|(owner, card)| {
            owner != player_id.as_str() && card.is_map() && card.get("definition").is_map()
        })
        .collect();
    if coming.is_empty() {
        return raw.clone();
    }
    let players = raw.get("players").items().iter().map(|player| {
        if !player.is_map() {
            return player.clone();
        }
        let shown: Set<String> = ["battlefield", "graveyard", "exile"]
            .iter()
            .flat_map(|zone| player.get(zone).items())
            .filter(|c| c.is_map())
            .map(|c| c.get("instanceId").py_str())
            .collect();
        let mut player = player.clone();
        for (owner, card) in &coming {
            if *owner == player.get("id").py_str()
                && !shown.contains(&card.get("instanceId").py_str())
            {
                let kinds = text(card.get("definition").get("typeLine"));
                let zone = if PERMANENTS.iter().any(|kind| kinds.contains(kind)) {
                    "battlefield"
                } else {
                    "graveyard"
                };
                let cards = Ir::list(player.get(zone).items().iter().chain([*card]).cloned());
                player = player.with(zone, cards);
            }
        }
        player
    });
    let players = Ir::list(players.collect::<Vec<Ir>>());
    raw.with("players", players)
        .with("stack", Ir::list(Vec::<Ir>::new()))
}

// Not used by v5, not ported: `_decide`, `_starts`, `_casts`, `_outcome`, `_plan_passes`, `_read_on`, `_asked` and `_there`'s
// position (`tree.rs` has the live ones), the arbiter, `_refit`, `_fitted`, `_strangers` (nothing is pruned), `_think_on` and `_Rest`
// (`ponder` off), `turn_ms`, `_share`, `_quick`, `summary`, `FirstToWinAgent`; `background` and `fast` are always on
