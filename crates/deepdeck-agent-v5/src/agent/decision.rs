//! What the agent reads of the Agent SDK's `Decision`, `Action`, `Card` and `Game` (`decisions.py`, `views.py`), over the
//! data the caller gives, and what it asks of the caller while it decides (`Table`).
//!
//! An answer is data too: `{"actionId", "numberValue", "cardInstanceIds"}`, only what it says.

use deepdeck_net::stop::Stop;
use deepdeck_net::{Ir, Map, Sym};
use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

/// The two questions of a decision that go back to the caller.
pub trait Table {
    /// Playbook v2's answer (`fallback.make_decision`), for the choices no net is read for yet: never a priority, an attack or a block.
    fn fallback(&self, decision: &Decision) -> Ir;
    /// Playbook v2's `last_decision_explanation`.
    fn fallback_said(&self) -> Ir;
    /// `Decision._propose`: the Engine's decision after this proposal.
    fn propose(&self, proposal: &Ir) -> Ir;
    /// Seconds on the caller's clock, for the time its answers take (always 0 without one).
    fn now(&self) -> f64 {
        0.0
    }
}

/// `name.casefold()`
pub fn fold(name: &str) -> Sym {
    Sym::from(name.to_lowercase().replace('ß', "ss"))
}

/// `str(value or "")`
pub fn text(value: &Ir) -> Sym {
    match value {
        Ir::Str(s) => *s,
        _ if value.truthy() => Sym::from(value.py_str()),
        _ => Sym::new(""),
    }
}

/// `views._integer`: `int(value)`, else `default`.
pub fn integer(value: &Ir, default: i64) -> i64 {
    whole(value).unwrap_or(default)
}

/// `int(value)`; None where Python raises.
pub fn whole(value: &Ir) -> Option<i64> {
    match value {
        Ir::Int(n) => Some(*n),
        Ir::Bool(b) => Some(i64::from(*b)),
        Ir::Float(x) if x.is_finite() => Some(x.trunc() as i64),
        Ir::Str(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// `x if isinstance(x, Mapping) else {}`: what is no mapping reads as one with nothing in it.
pub fn mapping(value: &Ir) -> &Ir {
    if value.is_map() { value } else { &Ir::Null }
}

/// Python's `try: ... except Exception`: the message of what went wrong.
pub fn attempt<T>(work: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(work)).map_err(|held| {
        if let Some(stop) = held.downcast_ref::<Stop>() {
            return format!("{stop:?}");
        }
        held.downcast_ref::<String>()
            .cloned()
            .or_else(|| held.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_else(|| "error".into())
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Action(pub Ir);

impl Action {
    pub fn raw(&self) -> &Ir {
        &self.0
    }
    pub fn id(&self) -> Sym {
        text(self.0.get("id"))
    }
    pub fn kind(&self) -> Sym {
        text(self.0.get("kind"))
    }
    pub fn is(&self, kind: &str) -> bool {
        self.kind() == *kind
    }
    pub fn label(&self) -> Sym {
        let said = text(self.0.get("label"));
        if said.is_empty() { self.kind() } else { said }
    }
    /// `action.label or action.id`
    pub fn name(&self) -> Sym {
        let label = self.label();
        if label.is_empty() { self.id() } else { label }
    }
    fn held(&self, key: &str) -> Option<Sym> {
        Some(text(self.0.get(key))).filter(|s| !s.is_empty())
    }
    pub fn card_instance_id(&self) -> Option<Sym> {
        self.held("cardInstanceId")
    }
    pub fn attacker_id(&self) -> Option<Sym> {
        self.held("attackerId")
    }
    pub fn blocker_id(&self) -> Option<Sym> {
        self.held("blockerId")
    }
    /// `(action.raw.get("decisions") or {})`
    pub fn decisions(&self) -> &Ir {
        mapping(self.0.get("decisions"))
    }
    /// `(action.raw.get("targets") or {})`
    pub fn targets(&self) -> &Ir {
        self.0.get("targets")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card(pub Ir);

impl Card {
    pub fn raw(&self) -> &Ir {
        &self.0
    }
    pub fn definition(&self) -> &Ir {
        mapping(self.0.find("definition").unwrap_or(&self.0))
    }
    pub fn id(&self) -> Sym {
        text(self.0.get("instanceId").or(self.definition().get("id")))
    }
    pub fn name(&self) -> Sym {
        let said = text(self.definition().get("name").or(self.0.get("name")));
        if said.is_empty() {
            Sym::new("Unknown card")
        } else {
            said
        }
    }
    pub fn type_line(&self) -> Sym {
        text(self.definition().get("typeLine").or(self.0.get("typeLine")))
    }
    pub fn rules(&self) -> &[Ir] {
        self.definition().get("rules").items()
    }
    pub fn controller(&self) -> Sym {
        text(self.0.get("controller"))
    }
    pub fn owner(&self) -> Sym {
        text(self.0.get("owner"))
    }
    pub fn tapped(&self) -> bool {
        self.0.get("tapped").truthy()
    }
    pub fn power(&self) -> i64 {
        let counters = mapping(self.0.get("counters"));
        integer(self.definition().get("power"), 0)
            + integer(self.0.get("powerModifier"), 0)
            + integer(counters.get("+1/+1"), 0)
            - integer(counters.get("-1/-1"), 0)
    }
}

const ZONES: [&str; 7] = [
    "library",
    "hand",
    "battlefield",
    "graveyard",
    "exile",
    "sideboard",
    "commandZone",
];

/// The Engine's visible observation.
#[derive(Clone, Debug)]
pub struct Game {
    pub raw: Ir,
    pub player_id: Sym,
}

impl Game {
    pub fn turn(&self) -> i64 {
        integer(self.raw.get("turnNumber"), 1)
    }
    pub fn step(&self) -> Sym {
        text(self.raw.get("step"))
    }
    pub fn players(&self) -> impl Iterator<Item = &Ir> {
        self.raw
            .get("players")
            .items()
            .iter()
            .filter(|p| p.is_map())
    }
    pub fn player(&self, id: Sym) -> Option<&Ir> {
        self.players().find(|p| text(p.get("id")) == id)
    }
    /// The cards of one of my zones.
    pub fn my_zone(&self, zone: &str) -> Vec<Card> {
        let me = self
            .player(self.player_id)
            .unwrap_or_else(|| panic!("player {} is absent from the observation", self.player_id));
        cards_of(me, zone)
    }
    pub fn is_my_turn(&self) -> bool {
        let index = integer(self.raw.get("activePlayer"), -1);
        usize::try_from(index)
            .ok()
            .and_then(|i| self.players().nth(i))
            .is_some_and(|p| text(p.get("id")) == self.player_id)
    }
    pub fn stack(&self) -> Vec<&Ir> {
        self.raw
            .get("stack")
            .items()
            .iter()
            .filter(|item| item.is_map())
            .collect()
    }
    pub fn card(&self, id: Option<Sym>) -> Option<Card> {
        let id = id.filter(|id| !id.is_empty())?;
        self.players()
            .flat_map(|p| ZONES.iter().flat_map(|z| cards_of(p, z)))
            .chain(
                self.stack()
                    .into_iter()
                    .map(|item| item.get("card"))
                    .filter(|c| c.is_map())
                    .map(|c| Card(c.clone())),
            )
            .find(|c| c.id() == id)
    }
    pub fn permanent(&self, id: Option<Sym>) -> Option<Card> {
        let id = id.filter(|id| !id.is_empty())?;
        self.players()
            .flat_map(|p| cards_of(p, "battlefield"))
            .find(|c| c.id() == id)
    }
    /// `{str(p["id"]): "me" | "opponent"}`, and the other way round where a side is asked by name.
    pub fn sides(&self) -> Map<Sym, Sym> {
        crate::search::comparator::sides(&self.raw, &self.player_id)
    }
}

pub fn cards_of(player: &Ir, zone: &str) -> Vec<Card> {
    player
        .get(zone)
        .items()
        .iter()
        .filter(|c| c.is_map())
        .map(|c| Card(c.clone()))
        .collect()
}

/// One Engine question. Its data changes when a proposal is answered (`open`, `list_all`).
#[derive(Clone)]
pub struct Decision {
    pub request_id: Sym,
    pub player_id: Sym,
    raw: RefCell<Ir>,
    pub game: Rc<Game>,
    table: Option<Rc<dyn Table>>,
    /// How many times what is offered was replaced.
    replaced: Cell<u64>,
    /// The seconds the caller took to answer the proposals, and their number: of every copy of this question.
    asked: Rc<Cell<(f64, u64)>>,
    /// The openings the Engine refused, with what it showed then: the position is the same, and so would its answer be.
    refused: Rc<RefCell<Map<(Sym, String), Ir>>>,
}

impl Decision {
    pub fn new(
        request_id: Sym,
        player_id: Sym,
        raw: Ir,
        observation: Ir,
        table: Option<Rc<dyn Table>>,
    ) -> Self {
        Self {
            request_id,
            player_id,
            raw: RefCell::new(raw),
            game: Rc::new(Game {
                raw: observation,
                player_id,
            }),
            table,
            replaced: Cell::new(0),
            asked: Rc::default(),
            refused: Rc::default(),
        }
    }
    /// The same question on another position; it proposes nothing.
    pub fn at(&self, observation: Ir) -> Self {
        Self::new(
            self.request_id,
            self.player_id,
            self.raw(),
            observation,
            None,
        )
    }
    /// The same question, still the Engine's own, on the position as it is to be read.
    pub fn seen_as(&self, observation: Ir) -> Self {
        Self {
            game: Rc::new(Game {
                raw: observation,
                player_id: self.player_id,
            }),
            ..self.clone()
        }
    }
    /// The same position with nothing on the stack.
    pub fn bare(&self) -> Self {
        self.at(self.game.raw.with("stack", Ir::list(Vec::<Ir>::new())))
    }
    /// The same position with nothing on the stack; `answered`: what was on it may be answered (`planner::stacked_spells`).
    pub fn answering(&self, answered: bool) -> Self {
        let nothing = Ir::list(Vec::<Ir>::new());
        let stack = if answered {
            self.game.raw.get("stack").clone()
        } else {
            nothing.clone()
        };
        self.at(self.game.raw.with("stack", nothing).with("answered", stack))
    }
    /// The same question with these options only.
    pub fn narrowed(&self, actions: &[Action]) -> Self {
        Self {
            raw: RefCell::new(
                self.raw()
                    .with("options", Ir::list(actions.iter().map(|a| a.0.clone()))),
            ),
            table: None,
            ..self.clone()
        }
    }
    pub fn raw(&self) -> Ir {
        self.raw.borrow().clone()
    }
    pub fn kind(&self) -> Sym {
        text(self.raw.borrow().get("kind"))
    }
    pub fn is(&self, kind: &str) -> bool {
        self.kind() == *kind
    }
    /// What is asked, by the words of the Engine's id and none of its numbers: `resolutionChoice.searchedCards`.
    pub fn asks(&self) -> String {
        let mut out = self.kind().to_string();
        let mut told: Vec<&str> = vec!["stack", "resolution"];
        for part in self.request_id.as_str().split(':') {
            let word = part.trim_end_matches(|c: char| c.is_ascii_digit());
            let letters = !word.is_empty() && word.chars().all(|c| c.is_ascii_alphabetic());
            if letters && part != self.player_id.as_str() && !told.contains(&word) {
                told.push(word);
                out = format!("{out}.{word}");
            }
        }
        out
    }
    /// Whether legal actions exist that `actions` does not show.
    pub fn deferred(&self) -> bool {
        self.table.is_some() && matches!(self.raw.borrow().get("optionsDeferred"), Ir::Bool(true))
    }
    pub fn refusal(&self) -> Option<Sym> {
        self.raw.borrow().get("refusal").sym()
    }
    /// Whether it is the Engine's own question, not one narrowed or moved by the agent.
    pub fn is_own(&self) -> bool {
        self.table.is_some()
    }
    /// The question as Playbook v2 left it: it may have had every action listed.
    pub fn now_is(&self, raw: Ir) {
        *self.raw.borrow_mut() = raw;
    }
    fn ask(&self, proposal: &Ir) {
        let table = self
            .table
            .clone()
            .expect("a deferred decision has its caller");
        let began = table.now();
        let raw = table.propose(proposal);
        let (seconds, times) = self.asked.get();
        self.asked.set((seconds + table.now() - began, times + 1));
        *self.raw.borrow_mut() = raw;
        self.replaced.set(self.replaced.get() + 1);
    }
    /// (the seconds the Engine took to say what cards offer, how many times it was asked) since the question came.
    pub fn asked_for(&self) -> (f64, u64) {
        self.asked.get()
    }
    /// Changes when what is offered may have. (Not told by where the question is in memory: the next one may be put there.)
    pub fn replaced(&self) -> u64 {
        self.replaced.get()
    }
    /// These actions as the Engine offers them now, their card opened again when another one was since; none when it no longer
    /// offers them.
    pub fn still_offered(&self, actions: &[Action]) -> Vec<Action> {
        let there = || {
            let now = self.actions();
            actions
                .iter()
                .filter(|a| now.iter().any(|b| b.id() == a.id()))
                .cloned()
                .collect::<Vec<Action>>()
        };
        let found = there();
        let card = actions.first().and_then(Action::card_instance_id);
        match card.filter(|_| found.is_empty() && self.deferred()) {
            Some(card) => {
                self.open(card, None);
                there()
            }
            None => found,
        }
    }
    /// Replaces `actions` by the pass and what this card offers; false when it offers nothing.
    pub fn open(&self, card: Sym, choices: Option<&Ir>) -> bool {
        let there = || {
            self.actions()
                .iter()
                .any(|a| a.card_instance_id() == Some(card))
        };
        if !self.deferred() {
            return there();
        }
        let mut proposal = Ir::map([("proposal", "open"), ("cardInstanceId", card.as_str())]);
        if let Some(choices) = choices.filter(|c| c.truthy()) {
            proposal = proposal.with("choices", choices.clone());
        }
        let key = (card, proposal.get("choices").json(false));
        let known = self.refused.borrow().get(&key).cloned();
        if let Some(known) = known {
            *self.raw.borrow_mut() = known;
            self.replaced.set(self.replaced.get() + 1);
            return false;
        }
        self.ask(&proposal);
        if !self.deferred() {
            return there();
        }
        let opened = *self.raw.borrow().get("openedCardInstanceId") == *card;
        // (one that shows another card's actions is asked again: what is shown must be what the Engine has)
        if !opened
            && self.refusal().is_some()
            && self.actions().iter().all(|a| a.is("passPriority"))
        {
            self.refused.borrow_mut().insert(key, self.raw());
        }
        opened
    }
    /// Replaces `actions` by every legal action.
    pub fn list_all(&self) {
        if self.deferred() {
            self.ask(&Ir::map([("proposal", "all")]));
        }
    }
    /// `decision.choice or {}`
    pub fn choice(&self) -> Ir {
        mapping(self.raw.borrow().get("choice")).clone()
    }
    pub fn actions(&self) -> Vec<Action> {
        self.raw
            .borrow()
            .get("options")
            .items()
            .iter()
            .filter(|a| a.is_map())
            .map(|a| Action(a.clone()))
            .collect()
    }
    pub fn actions_of(&self, kind: &str) -> Vec<Action> {
        let kind = kind.to_lowercase();
        self.actions()
            .into_iter()
            .filter(|a| a.kind().to_lowercase() == kind)
            .collect()
    }
    pub fn first(&self, kind: &str) -> Option<Action> {
        self.actions_of(kind).into_iter().next()
    }
    pub fn card_for(&self, action: &Action) -> Option<Card> {
        self.game.card(action.card_instance_id())
    }
    /// `getattr(decision.card_for(action), "name", None)`
    pub fn name_for(&self, action: &Action) -> Option<Sym> {
        self.card_for(action).map(|c| c.name())
    }
    pub fn choose(&self, action: &Action) -> Ir {
        let id = action.id();
        assert!(
            self.actions().iter().any(|a| a.id() == id),
            "{id} is not a legal action for {}",
            self.request_id
        );
        played(id)
    }
    pub fn choose_number(&self, value: i64) -> Ir {
        let choice = self.choice();
        let bound = |key: &str| {
            choice
                .find(key)
                .map_or(value, |v| whole(v).expect("a bound is a number"))
        };
        let (low, high) = (bound("minimum"), bound("maximum"));
        assert!(
            low <= value && value <= high,
            "number must be between {low} and {high}"
        );
        let action = self.actions().into_iter().next().map(|a| a.id());
        Ir::map([
            ("actionId", Ir::from(action)),
            ("numberValue", value.into()),
        ])
    }
    pub fn choose_cards(&self, ids: &[Sym]) -> Ir {
        let choice = self.choice();
        let listed = |key: &str| {
            choice
                .get(key)
                .items()
                .iter()
                .map(|v| Sym::from(v.py_str()))
                .collect::<Vec<Sym>>()
        };
        let twice = || ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id));
        if choice.kind() == "cardSelection" {
            let candidates = listed("candidateCardInstanceIds");
            let low = choice.find("minimum").and_then(whole).unwrap_or(0);
            let high = choice
                .find("maximum")
                .and_then(whole)
                .unwrap_or(candidates.len() as i64);
            assert!(
                low <= ids.len() as i64 && ids.len() as i64 <= high,
                "select between {low} and {high} cards"
            );
            assert!(
                !twice() && ids.iter().all(|i| candidates.contains(i)),
                "card selection contains a duplicate or an illegal card"
            );
        } else if choice.kind() == "cardOrder" {
            let cards = listed("cardInstanceIds");
            assert!(
                ids.len() == cards.len()
                    && ids.iter().all(|i| cards.contains(i))
                    && cards.iter().all(|i| ids.contains(i)),
                "card order must contain every candidate exactly once"
            );
        }
        Ir::map([("cardInstanceIds", Ir::list(ids.iter().copied()))])
    }
}

/// `DecisionResponse(action_id=id)`
pub fn played(id: Sym) -> Ir {
    Ir::map([("actionId", id)])
}

/// `response.action_id`
pub fn action_id(response: &Ir) -> Option<Sym> {
    response.get("actionId").sym()
}
