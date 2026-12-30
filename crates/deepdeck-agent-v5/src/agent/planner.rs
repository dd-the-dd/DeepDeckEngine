//! Port of `net_planner.py`: the bridge between the Engine's decisions and a net's moves, around Playbook v2.
//!
//! `Planner` is Python's chain `NetPlannerAgent`, `AdversarialPlannerAgent`, `_TreePlanner` in one struct, as v5 uses it: it
//! never searches. What it notes for the choices a played move asks as it resolves is `Planned`.

use crate::agent::adversary::{given_up, sacrifice_keys};
use crate::agent::ahead::{Refused, Try, Want};
use crate::agent::decision::{Action, Decision, Table, action_id, fold, mapping};
use crate::agent::tree::DeckList;
use crate::agent::wearing::{Fighter, Wearing, wearing, wears};
use crate::search::block_answers::block_parts;
use crate::search::seat::Seat;
use crate::search::step::Step;
use deepdeck_net::build::reader::known_library_depth;
use deepdeck_net::cards::readers::{IMPENDING, card_called, wished};
use deepdeck_net::kinds::{COLORLESS, protected_colors};
use deepdeck_net::{Ir, Live, Map, PetriNet, Set, Sym, Transition, sym};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub const PLANNED: [&str; 3] = ["priority", "attackers", "blockers"];
/// Plan steps the Engine does by itself.
pub const NOT_ACTIONS: [&str; 14] = [
    "mana", "trigger", "draw", "discard", "delve", "hit", "strike", "die", "lose", "claim",
    "attach", "putBack", "look", "offer",
];
/// Plan steps played by passing priority.
pub const PASSES: [&str; 2] = ["pass", "resolve"];
const GRAVEYARD_SUFFIXES: [&str; 7] = [
    "@fromGraveyard",
    "@flashback",
    "@escape",
    "@jumpStart",
    "@retrace",
    "@graveyardCastWithDiscard",
    "@permitted",
];
/// `AdversarialPlannerAgent`'s name in the explanations.
pub const MODEL: &str = "net-andor/v2";
/// The transitions a net has at most with cards that were not seen (`net_tree.LARGE`).
pub const LARGE: usize = 14_000;
/// The transitions a net of the cards seen has at most while it is built. Beyond, the nets of the cards at hand are played on
/// instead (`net_tree.FULL`).
pub const FULL: usize = 100_000;

pub fn is_quiet(t: &Transition) -> bool {
    NOT_ACTIONS.iter().any(|k| t.is(k))
}

pub fn is_pass(t: &Transition) -> bool {
    PASSES.iter().any(|k| t.is(k))
}

/// `ALTERNATIVE.search(id)`: `@alt` and a digit.
pub fn alternative(id: &str) -> bool {
    id.match_indices("@alt")
        .any(|(at, found)| id[at + found.len()..].starts_with(|c: char| c.is_ascii_digit()))
}

/// `t.side or "me"`
pub fn side_of(t: &Transition) -> Sym {
    t.side.unwrap_or_else(|| Sym::new("me"))
}

/// `t.side in (None, "me")`
pub fn is_mine(t: &Transition) -> bool {
    t.side.is_none_or(|s| *s == *"me")
}

/// `str(name)` of a name that may be missing.
pub fn said(name: Option<Sym>) -> Sym {
    name.unwrap_or_else(|| Sym::new("None"))
}

/// `(net.kinds.get((side, kind)) or {}).get("card") or kind`
pub fn kind_name(net: &PetriNet, side: Sym, kind: Sym) -> Sym {
    net.kinds
        .get(&(side, kind))
        .and_then(|i| i.card)
        .filter(|c| !c.is_empty())
        .unwrap_or(kind)
}

/// The card whose Engine action fires a transition.
pub fn acting_card(net: &PetriNet, t: &Transition) -> Option<Sym> {
    if t.is("cast") {
        if let Some(fused) = t.told("fused").sym() {
            return Some(fused); // a fused split spell is cast from its card
        }
    }
    match t.told("grantedTo").sym().filter(|_| t.is("activate")) {
        Some(holder) => Some(kind_name(net, side_of(t), holder)),
        None => cast_card(t),
    }
}

/// The card a move is of: the whole card for a face cast or played on its own (`faceOf`).
pub fn cast_card(t: &Transition) -> Option<Sym> {
    t.told("faceOf")
        .sym()
        .filter(|_| t.is("cast") || t.is("land"))
        .or(t.card)
}

/// `SACRIFICED_STATES`: the net zone a sacrifice takes its permanent from, as the state the Engine shows it in.
fn sacrificed_as(zone: &str) -> Option<&'static str> {
    Some(match zone {
        "bf" => "bf",
        "tapped" => "tapped",
        "new" => "new",
        "atk" | "struck" | "done" => "atk",
        "blocking" => "blocking",
        _ => return None,
    })
}

/// The kind of the permanent the move gives up: sacrificed, or returned to its owner's hand as a cost.
pub fn given_as_cost(t: &Transition) -> Option<Sym> {
    t.told("sacrifices").or(t.told("returnsCost")).sym()
}

/// The state the move's sacrifice takes its permanent in.
pub fn sacrificed_state(t: &Transition) -> Option<&'static str> {
    let own = format!("{}:{}", side_of(t), given_as_cost(t)?);
    t.inputs
        .iter()
        .filter_map(|(place, _)| place.as_str().split_once(':'))
        .filter(|(_, rest)| *rest == own)
        .filter_map(|(zone, _)| sacrificed_as(zone))
        .last()
}

/// The zones of the Engine a card is played from, by the net's.
const PLAYED_FROM: [(&str, &str); 8] = [
    ("hand", "hand"),
    ("gy", "graveyard"),
    ("flash", "graveyard"),
    ("mayCast", "graveyard"),
    ("exile", "exile"),
    ("playable", "exile"),
    ("recast", "exile"),
    ("adventure", "exile"),
];

/// The zones the move takes its own card from, as the Engine names them.
pub fn played_from(net: &PetriNet, t: &Transition) -> Vec<&'static str> {
    let (side, wanted) = (side_of(t), names(acting_card(net, t)));
    t.inputs
        .iter()
        .filter_map(|(place, _)| {
            let parts: Vec<&str> = place.as_str().splitn(3, ':').collect();
            let [zone, q, card] = parts[..] else {
                return None;
            };
            let (_, from) = PLAYED_FROM.iter().find(|(z, _)| *z == zone)?;
            (side == *q && meet(&names(Some(Sym::new(card))), &wanted)).then_some(*from)
        })
        .collect()
}

/// The state of the permanent an ability is activated from, when the move takes or reads it on the battlefield.
pub fn source_state(net: &PetriNet, t: &Transition) -> Option<&'static str> {
    if !t.is("activate") && !t.is("mana") {
        return None;
    }
    let (side, wanted) = (side_of(t), names(acting_card(net, t)));
    t.inputs.iter().chain(&t.reads).find_map(|(place, _)| {
        let parts: Vec<&str> = place.as_str().splitn(3, ':').collect();
        let [zone, q, kind] = parts[..] else {
            return None;
        };
        let state = ["bf", "tapped", "new"].into_iter().find(|s| *s == zone)?;
        (side == *q && meet(&names(Some(kind_name(net, side, Sym::new(kind)))), &wanted))
            .then_some(state)
    })
}

/// The kind of the permanent an ability is activated from, when the move takes or reads it on the battlefield.
pub fn source_kind(net: &PetriNet, t: &Transition) -> Option<Sym> {
    if !t.is("activate") && !t.is("mana") {
        return None;
    }
    let (side, wanted) = (side_of(t), names(acting_card(net, t)));
    t.inputs.iter().chain(&t.reads).find_map(|(place, _)| {
        let mut parts = place.as_str().splitn(3, ':');
        let (zone, q, kind) = (parts.next()?, parts.next()?, Sym::new(parts.next()?));
        (["bf", "tapped", "new"].contains(&zone)
            && side == *q
            && meet(&names(Some(kind_name(net, side, kind))), &wanted))
        .then_some(kind)
    })
}

/// The state the Engine shows a permanent in, as the net's zones read it.
pub fn permanent_state(decision: &Decision, id: Sym) -> Option<&'static str> {
    let game = &decision.game;
    let card = game.permanent(Some(id))?;
    let combat = game.raw.get("combat");
    for (key, ident, state) in [
        ("attackers", "attackerId", "atk"),
        ("blockers", "blockerId", "blocking"),
    ] {
        if combat
            .get(key)
            .items()
            .iter()
            .any(|e| e.is_map() && e.get(ident).py_str() == id.as_str())
        {
            return Some(state);
        }
    }
    if card.tapped() {
        return Some("tapped");
    }
    let stats = game.raw.get("calculatedStats").get(&id);
    let creature = card.type_line().contains("Creature") || stats.has("currentPower");
    let sick = (card.raw().get("summoningSick").truthy()
        || card.raw().get("summoningSickness").truthy())
        && creature
        && !stats
            .get("keywords")
            .items()
            .iter()
            .chain(card.definition().get("keywords").items())
            .any(|k| k.py_str().to_lowercase().contains("haste"));
    Some(if sick { "new" } else { "bf" })
}

/// A cast for an alternative cost: only the options that use one, of the same mode when the move names it. Any other
/// cast: the options that pay the card's own cost, when some do.
pub fn alternative_cost(t: &Transition, actions: Vec<Action>) -> Vec<Action> {
    let used = |a: &Action| a.decisions().get("useAlternativeCost").truthy();
    let free = |a: &Action| a.decisions().get("withoutPayingManaCost").truthy(); // a permanent lets it be cast for no mana
    let only = |keep: &dyn Fn(&Action) -> bool| {
        actions
            .iter()
            .filter(|a| keep(a))
            .cloned()
            .collect::<Vec<_>>()
    };
    // for its impending cost, a card is cast as the permanent that cost makes it
    let impending = |a: &Action| a.decisions().get("useImpending").truthy();
    if t.card.is_some_and(|card| card.contains(IMPENDING)) {
        return only(&impending);
    }
    if actions.iter().any(impending) {
        return alternative_cost(t, only(&|a| !impending(a)));
    }
    if t.told("free").truthy() {
        return only(&free);
    }
    let evoke = t.told("evoke").truthy();
    if !(alternative(&t.id) || evoke) {
        let own = only(&|a| !used(a) && !free(a));
        let own = if own.is_empty() {
            only(&|a| !used(a))
        } else {
            own
        };
        return if own.is_empty() { actions } else { own };
    }
    let mode = if evoke {
        Some(Sym::new("evoke"))
    } else {
        t.told("alternativeCostMode").sym()
    };
    only(&|a| {
        used(a)
            && mode.is_none_or(|mode| {
                let shown = a.decisions().get("alternativeCostMode");
                fold(&if shown.truthy() {
                    shown.py_str()
                } else {
                    mode.as_str().to_owned()
                }) == fold(&mode)
            })
    })
}

/// A card's name and its faces' names. What the net adds to the name of a permanent that is no creature now is no part of it
/// (`card_called`). A token the Engine names `X Token` is `X` in the net: both names are its.
pub fn names(name: Option<Sym>) -> Set<Sym> {
    let folded = name.map_or_else(|| Sym::new(""), |n| fold(card_called(&n)));
    if folded.is_empty() {
        return Set::default();
    }
    let mut out: Set<Sym> = [folded]
        .into_iter()
        .chain(
            folded
                .as_str()
                .split("//")
                .map(|part| Sym::new(part.trim())),
        )
        .collect();
    let tokens: Vec<Sym> = out
        .iter()
        .filter_map(|n| n.as_str().strip_suffix(" token"))
        .map(Sym::new)
        .collect();
    out.extend(tokens);
    out
}

/// `bool(a & b)`
pub fn meet(a: &Set<Sym>, b: &Set<Sym>) -> bool {
    a.iter().any(|x| b.contains(x))
}

/// Do two names call the same card? A face name in common is enough.
pub fn same_card(wanted: Option<Sym>, name: Option<Sym>) -> bool {
    meet(&names(wanted), &names(name))
}

/// Is a cast option of a card with faces the face the net's cast plays?
pub fn same_face(t: &Transition, action: &Action) -> bool {
    let card = said(cast_card(t));
    if !t.is("cast") || !card.contains(" // ") {
        return true;
    }
    let label = fold(&action.label());
    let adventure = matches!(action.decisions().get("castAsAdventure"), Ir::Bool(true));
    let casts = |face: &str| {
        label
            .as_str()
            .strip_prefix("cast ")
            .and_then(|rest| rest.strip_prefix(face))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', ':']))
    };
    if t.told("faceOf").truthy() {
        return adventure || casts(&fold(t.card.map_or("", Sym::as_str)));
    }
    !adventure
        && !fold(&card)
            .as_str()
            .split("//")
            .skip(1)
            .any(|face| casts(face.trim()))
}

/// `[x for x in items if keep(x)] or items`
pub fn or_all<T: Clone>(items: Vec<T>, keep: impl Fn(&T) -> bool) -> Vec<T> {
    let kept: Vec<T> = items.iter().filter(|x| keep(x)).cloned().collect();
    if kept.is_empty() { items } else { kept }
}

/// The opponent's spells I may answer: those of `answered`, the stack of a position read as if it were empty.
pub fn stacked_spells(raw: &Ir, player_id: Sym) -> Vec<Ir> {
    let mut found: Map<Sym, Ir> = Map::default();
    for item in raw.get("answered").items() {
        let definition = item.get("card").get("definition");
        if definition.is_map()
            && definition.get("name").truthy()
            && !item.get("abilityKind").truthy()
            && item.get("controller").py_str() != player_id.as_str()
        {
            found.insert(
                Sym::from(definition.get("name").py_str()),
                definition.clone(),
            );
        }
    }
    found.into_values().collect()
}

/// The key of a net: the names of what it is built from, sorted (Python's frozenset).
pub type NetKey = Rc<Vec<Sym>>;

pub fn net_key(names: impl IntoIterator<Item = Sym>) -> NetKey {
    let mut out: Vec<Sym> = names.into_iter().collect();
    out.sort_unstable();
    out.dedup();
    Rc::new(out)
}

/// `len(a & b)` of two keys.
pub fn shared(a: &[Sym], b: &[Sym]) -> usize {
    a.iter()
        .filter(|name| b.binary_search(name).is_ok())
        .count()
}

/// What the net of an observation is built from.
pub struct Listed {
    pub key: NetKey,
    /// The key by how many assumed decks the net has the cards of: it names what the net holds, and no card left out.
    pub keys: Vec<(i64, NetKey)>,
    /// My tokens in play.
    pub mine: Vec<Ir>,
    /// The opponent's cards seen.
    pub seen: Vec<Ir>,
}

/// (the card's faces, its cards by name with their counts, as shown): the cards a step picks.
pub type Picks = (Set<Sym>, Map<Sym, i64>, Sym);

/// Where an equip activation takes its Equipment from, and to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EquipAim {
    /// The equip activation.
    pub equips: Sym,
    /// The kind the Equipment moves to, or `stays`.
    pub to: Sym,
    /// The kind of the creature it is on (`carry:`), none when it is attached to nothing (`loose:`).
    pub from: Option<Sym>,
    /// Whether the move says which of the two it is.
    pub held: bool,
    /// Whether it is aimed at the creature it is on (the move takes it from nowhere).
    pub again: bool,
    /// The creature it is on, when the move takes it off that one itself: whose, and its kind.
    pub leaves: Option<(Sym, Sym)>,
    /// The state of the creature it moves to.
    pub state: Option<&'static str>,
}

/// What the plan's step being played has the later choices answer.
#[derive(Clone, Default)]
pub struct Planned {
    /// The card of the creature the last chosen step sacrifices, and the state it is in.
    pub sacrifice: Option<Sym>,
    pub sacrifice_state: Option<&'static str>,
    /// The Equipment on it.
    pub sacrifice_wears: Option<Wearing>,
    /// The colour the step's protection is from, chosen as it resolves.
    pub colour: Option<char>,
    /// The target the step's trigger picks as it resolves: (the cards it may be of, the target's card, it is theirs).
    pub aimed: Option<(Set<Sym>, Sym, bool)>,
    pub picks: Option<Picks>,
    pub copy: Option<(Set<Sym>, Sym)>,
    pub equip: Option<EquipAim>,
    /// (the land played, the land it returns, tapped)
    pub returns: Option<(Sym, Sym, bool)>,
    /// How the plan pays its convoke cast: the creatures (card, zone), the mana (card, colour).
    pub convoke: Option<(Vec<(Sym, Sym)>, Vec<(Sym, Sym)>)>,
    pub offers: Map<Sym, i64>,
    pub warded: bool,
    pub discards: Vec<(Option<Sym>, Sym, bool)>,
    /// The land whose life may be paid for it to enter untapped, and the plan's answer.
    pub entry: Option<(Sym, bool)>,
    pub put_backs: Vec<Sym>,
    pub picks_miss: Option<String>,
}

/// The declarations of one combat (`_declarations`).
pub struct Combat {
    pub key: Sym,
    /// (attacker, blocker, block); an attack has no blocker.
    pub todo: Vec<(Fighter, Option<Fighter>, i64)>,
    pub listed: Set<Sym>,
    /// The attackers blocked so far, by block.
    pub taken: Map<Sym, i64>,
    /// The attackers declared so far, and the instance chosen last.
    pub declared: Vec<Fighter>,
    pub last: Option<Sym>,
    /// The attackers the Engine offers but did not take.
    pub barred: Set<Sym>,
    /// What the lines of `choice` were read on.
    pub net: Option<Rc<Live>>,
    pub choice: Option<Rc<crate::search::scenarios::Choice>>,
    pub reason: String,
    /// All of it is declared: what is asked next is another combat, of the same turn or not.
    pub over: bool,
}

/// `net_planner.py:192`
pub struct Planner {
    pub table: Rc<dyn Table>,
    pub deck: RefCell<Rc<Vec<Ir>>>,
    /// The sideboard's cards a wish of the deck can take: the net holds them, outside the library.
    pub wished: RefCell<Vec<Ir>>,
    pub rules: RefCell<Map<Sym, Ir>>,
    pub nets: RefCell<Map<NetKey, Rc<Live>>>,
    pub known_depth: Cell<i64>,
    pub combat: RefCell<Option<Combat>>,
    /// Whether Playbook v2 was asked this decision.
    pub asked: Cell<bool>,
    pub explanation: RefCell<Ir>,
    pub counters: RefCell<Map<Sym, i64>>,
    pub errors: RefCell<Vec<Sym>>,
    pub unmapped: RefCell<Map<Sym, i64>>,
    pub planned: RefCell<Planned>,
    pub shortcut_offered: Cell<bool>,
    /// The searches, by their net.
    pub andor: RefCell<Map<usize, Rc<Seat>>>,
    /// By net, the opponent's seat, made with mine (`ahead::Packed`).
    pub across: RefCell<Map<usize, Rc<Seat>>>,
    /// The opponent's deck as it is taken to be, the likeliest first.
    pub assumed: RefCell<Vec<Rc<DeckList>>>,
    /// By assumed decks: how many of them the net has room for, once it was too large with more.
    pub limits: RefCell<Map<Vec<Sym>, i64>>,
    /// The nets that were too large.
    pub refused: Refused,
    /// By card (`Ir::ident`; the decks keep them): 0 it was seen, else the rank of the assumed deck it is from.
    pub place: RefCell<Map<usize, i64>>,
}

/// Which net this is.
pub fn net_id(net: &Rc<Live>) -> usize {
    Rc::as_ptr(net) as usize
}

pub fn tally(counters: &RefCell<Map<Sym, i64>>, what: &str, more: i64) {
    *counters.borrow_mut().entry(Sym::new(what)).or_insert(0) += more;
}

impl Planner {
    pub fn new(table: Rc<dyn Table>) -> Self {
        Self {
            table,
            deck: RefCell::default(),
            wished: RefCell::default(),
            rules: RefCell::default(),
            nets: RefCell::default(),
            known_depth: Cell::new(0),
            combat: RefCell::default(),
            asked: Cell::default(),
            explanation: RefCell::new(Ir::Null),
            counters: RefCell::default(),
            errors: RefCell::default(),
            unmapped: RefCell::default(),
            planned: RefCell::default(),
            shortcut_offered: Cell::new(false),
            andor: RefCell::default(),
            across: RefCell::default(),
            assumed: RefCell::default(),
            limits: RefCell::default(),
            refused: Refused::default(),
            place: RefCell::default(),
        }
    }

    pub fn count(&self, what: &str) {
        tally(&self.counters, what, 1);
    }

    pub fn my_deck(&self) -> Rc<Vec<Ir>> {
        self.deck.borrow().clone()
    }

    /// `_TreePlanner._set_deck`: my compiled list, the net's side "me".
    pub fn set_deck(&self, cards: &[Ir]) {
        let main: Vec<Ir> = cards
            .iter()
            .filter(|c| {
                c.is_map() && !c.get("isSideboard").truthy() && *c.get("section") != "sideboard"
            })
            .cloned()
            .collect();
        let held = self.my_deck();
        if !held.is_empty()
            && crate::agent::tree::same_counts(
                &crate::agent::tree::names_of(&main),
                &crate::agent::tree::names_of(&held),
            )
        {
            return; // (the next game of a match: the same cards, dealt again; their net stands)
        }
        if main != *held {
            *self.rules.borrow_mut() = main
                .iter()
                .filter(|c| c.get("rules").truthy())
                .map(|c| (fold(&c.get("name").py_str()), c.clone()))
                .collect();
            *self.deck.borrow_mut() = Rc::new(main);
            self.nets.borrow_mut().clear();
            self.known_depth.set(0);
        }
        let given: Vec<Ir> = cards.iter().filter(|c| c.is_map()).cloned().collect();
        *self.wished.borrow_mut() = wished(&given);
    }

    pub fn start_game(&self, known_deck: &[Ir]) {
        if known_deck.iter().any(|c| c.get("rules").truthy()) {
            self.set_deck(known_deck);
        }
        *self.combat.borrow_mut() = None;
    }

    /// `AdversarialPlannerAgent.make_decision`: a choice a played step asks as it resolves, or one no net is read for yet.
    pub fn make_decision(&self, decision: &Decision) -> Ir {
        self.note_shortcut(decision);
        let response = self
            .planned_sacrifice(decision)
            .or_else(|| self.coloured(decision))
            .unwrap_or_else(|| self.fall_back(decision));
        // no proof is ever run: `_proof_verified` is None
        let told = self.explanation.borrow().clone();
        if told.is_map() {
            let plan = mapping(told.get("netPlan")).clone();
            let plan = if plan.is_map() { plan } else { Ir::empty() };
            *self.explanation.borrow_mut() = told
                .with("proofVerified", Ir::Null)
                .with("netPlan", plan.with("proofVerified", Ir::Null));
        }
        response
    }

    /// One of the actions that are the same move to the net: the one that gives up the fewest cards, the Engine's first.
    pub fn one_of(&self, decision: &Decision, actions: &[Action]) -> Ir {
        let given = |a: &Action| given_up(a, &sacrifice_keys(decision.card_for(a).as_ref())).len();
        let one = actions.iter().min_by_key(|a| given(a));
        decision.choose(one.expect("a move has an action"))
    }

    /// The legal answer that commits the least: pass, or declare nothing more. When the Engine asks for an attacker or a blocker,
    /// the weakest creature.
    pub fn least(&self, decision: &Decision) -> Ir {
        let done = ["passPriority", "finishAttackers", "finishBlockers"];
        if let Some(done) = done.iter().find_map(|kind| decision.first(kind)) {
            return decision.choose(&done);
        }
        let actions: Vec<Action> = decision
            .actions()
            .into_iter()
            .filter(|a| !a.is("cancelAttacker") && !a.is("cancelBlocker"))
            .collect();
        let power = |a: &Action| decision.card_for(a).map_or(0, |c| c.power());
        let one = actions.iter().min_by_key(|a| power(a));
        decision.choose(one.expect("the Engine offers an answer"))
    }

    /// `_plain_fallback`: Playbook v2 decides, a choice no net is read for yet.
    fn fall_back(&self, decision: &Decision) -> Ir {
        assert!(
            !PLANNED.contains(&decision.kind().as_str()),
            "Playbook v2 decides no {}",
            decision.kind()
        );
        self.asked.set(true);
        let response = self.table.fallback(decision);
        let mut told = self.table.fallback_said();
        if let Some(miss) = self.planned.borrow_mut().picks_miss.take() {
            let plan = if told.get("netPlan").is_map() {
                told.get("netPlan").clone()
            } else {
                Ir::empty()
            };
            let base = if told.is_map() {
                told.clone()
            } else {
                Ir::empty()
            };
            told = base.with("netPlan", plan.with("model", MODEL).with("unmapped", miss));
        }
        *self.explanation.borrow_mut() = told;
        response
    }

    /// What the net of an observation is built from (`NetPlannerAgent._listed`), my view of the opponent's cards alone.
    fn listed_seen(&self, raw: &Ir, player_id: Sym) -> (Set<Sym>, Vec<Ir>, Vec<Ir>) {
        let (mut seen, mut mine): (Map<Sym, Ir>, Map<Sym, Ir>) = Default::default();
        let rules = self.rules.borrow();
        let show = |seen: &mut Map<Sym, Ir>, definition: &Ir| {
            let name = fold(&definition.get("name").py_str());
            seen.entry(name)
                .or_insert_with(|| rules.get(&name).unwrap_or(definition).clone());
        };
        for player in raw.get("players").items().iter().filter(|p| p.is_map()) {
            if player.get("id").py_str() == player_id.as_str() {
                for card in player.get("battlefield").items() {
                    let definition = card.get("definition");
                    if !definition.is_map() || !definition.get("name").truthy() {
                        continue;
                    }
                    if definition.get("isToken").truthy() || card.get("isToken").truthy() {
                        mine.entry(Sym::from(definition.get("name").py_str()))
                            .or_insert_with(|| definition.with("isToken", true));
                    } else if card.get("owner").truthy()
                        && card.get("owner").py_str() != player_id.as_str()
                    {
                        // an opponent's card I control: its rules stay on its owner's side
                        show(&mut seen, definition);
                    }
                }
                continue;
            }
            for zone in ["battlefield", "graveyard", "exile"] {
                for card in player.get(zone).items() {
                    let definition = card.get("definition");
                    if definition.is_map() && definition.get("name").truthy() {
                        show(&mut seen, definition);
                    }
                }
            }
        }
        // (cast for the first time, it is in no zone yet: it is what I answer)
        stacked_spells(raw, player_id)
            .iter()
            .for_each(|definition| show(&mut seen, definition));
        self.known_depth
            .set(self.known_depth.get().max(known_library_depth(raw) as _));
        let key = seen
            .keys()
            .copied()
            .chain(mine.keys().map(|name| sym!("token:{name}")))
            .chain([sym!("knownDepth:{}", self.known_depth.get())])
            .collect();
        (
            key,
            mine.into_values().collect(),
            seen.into_values().collect(),
        )
    }

    /// `_TreePlanner._listed`: with the cards the opponent's deck is taken to play.
    pub fn listed(&self, raw: &Ir, player_id: Sym) -> Listed {
        let (key, mine, seen) = self.listed_seen(raw, player_id);
        let front = |name: &str| fold(crate::agent::tree::front(name));
        let name_of = |card: &Ir| crate::agent::decision::text(card.get("name"));
        let shown: Set<Sym> = seen.iter().map(|c| front(&name_of(c))).collect();
        let mut cards: Map<Sym, Ir> = Map::default();
        let mut ranks: Map<Sym, i64> = Map::default();
        for (rank, deck) in self.assumed.borrow().iter().enumerate() {
            for card in deck.listed().iter().flat_map(|cards| cards.iter()) {
                let name = card.get("name").py_str();
                let new = match cards.entry(fold(&name)) {
                    indexmap::map::Entry::Vacant(free) => {
                        free.insert(card.clone());
                        true
                    }
                    indexmap::map::Entry::Occupied(held) => held.get().ident() == card.ident(),
                };
                if new {
                    let place = if shown.contains(&front(&name)) {
                        0
                    } else {
                        rank as i64 + 1
                    };
                    self.place.borrow_mut().insert(card.ident(), place);
                    ranks.insert(fold(&name), place);
                }
            }
        }
        if cards.is_empty() {
            return Listed {
                key: net_key(key),
                keys: vec![],
                mine,
                seen,
            };
        }
        let fronts: Set<Sym> = cards
            .values()
            .map(|c| front(&c.get("name").py_str()))
            .collect();
        for card in seen {
            let name = name_of(&card);
            if !cards.contains_key(&fold(&name)) && !fronts.contains(&front(&name)) {
                cards.insert(fold(&name), card);
            }
        }
        let holding = |limit: i64| {
            let there = cards
                .keys()
                .copied()
                .filter(|name| ranks.get(name).is_none_or(|rank| *rank <= limit));
            net_key(key.iter().copied().chain(there))
        };
        let limits = self.limits_tried();
        Listed {
            key: holding(limits[0]),
            keys: limits.into_iter().map(|n| (n, holding(n))).collect(),
            mine,
            seen: cards.into_values().collect(),
        }
    }

    fn assumed_ids(&self) -> Vec<Sym> {
        self.assumed.borrow().iter().map(|d| d.id).collect()
    }

    /// How many of the assumed decks a net is made with: as many as there was room for, then the likeliest one, then none.
    fn limits_tried(&self) -> Vec<i64> {
        let ids = self.assumed_ids();
        let room = self.limits.borrow().get(&ids).copied();
        let limit = room.unwrap_or(ids.len() as i64);
        let mut out = vec![limit];
        if limit > 1 {
            out.push(1);
        }
        if limit > 0 {
            out.push(0);
        }
        out
    }

    /// `_TreePlanner._built` as a job: the net with the cards of as many assumed decks as it had room for, then with the
    /// likeliest one only, then with the cards seen.
    /// `most`: the size of the last of them (`FULL`).
    pub fn want(
        &self,
        key: Sym,
        deck: &[Ir],
        mine: &[Ir],
        seen: &[Ir],
        depth: i64,
        near: bool,
        most: Option<usize>,
    ) -> Want {
        let place = self.place.borrow();
        let rank = |c: &Ir| place.get(&c.ident()).copied().unwrap_or(0);
        let ways = self
            .limits_tried()
            .into_iter()
            .map(|limit| {
                let theirs: Vec<Ir> = seen.iter().filter(|c| rank(c) <= limit).cloned().collect();
                let guessed = limit > 0 && theirs.iter().any(|c| rank(c) != 0);
                Try {
                    theirs,
                    limit,
                    most: if guessed {
                        2 * LARGE
                    } else {
                        most.unwrap_or(FULL)
                    },
                    fits: guessed.then_some(LARGE),
                }
            })
            .collect();
        let own = |c: &&Ir| {
            !c.get("isSideboard").truthy()
                && c.find("section").is_none_or(|s| s.py_str() != "sideboard")
        };
        Want {
            key,
            mine: deck.iter().filter(own).chain(mine).cloned().collect(),
            wished: self
                .wished
                .borrow()
                .iter()
                .map(|c| c.with("isSideboard", true).with("quantity", 1_i64))
                .collect(),
            ways,
            depth: depth.max(0) as usize,
            near,
            wide: false,
            refused: self.refused.clone(),
        }
    }

    /// Whether the net has no room for all the decks assumed.
    pub fn fewer_decks(&self) -> bool {
        let ids = self.assumed_ids();
        self.limits
            .borrow()
            .get(&ids)
            .is_some_and(|limit| *limit < ids.len() as i64)
    }

    /// What `_built` learned of these decks: the net has room for `limit` of them.
    pub fn made_with(&self, ids: Vec<Sym>, limit: Option<i64>) {
        if let Some(limit) = limit {
            self.limits.borrow_mut().insert(ids, limit);
        }
    }

    /// Keeps the tables that came with a net.
    pub fn seats_made(&self, net: &Rc<Live>, [mine, theirs]: [Rc<Seat>; 2]) {
        for (held, seat) in [(&self.andor, mine), (&self.across, theirs)] {
            let mut held = held.borrow_mut();
            if held.len() > 16 {
                held.clear();
            }
            held.insert(net_id(net), seat);
        }
    }

    /// The ids `made_with` is told of.
    pub fn deck_ids(&self) -> Vec<Sym> {
        self.assumed_ids()
    }

    pub fn unmapped(&self, what: &str) {
        let parts: Vec<&str> = what.split(':').take(2).collect();
        tally(&self.unmapped, &parts.join(":"), 1);
    }

    /// `NetPlannerAgent._planned_sacrifice`: a choice made as an effect resolves of the permanent to sacrifice.
    pub fn sacrificed(&self, decision: &Decision) -> Option<Ir> {
        let (wanted, state, on) = {
            let planned = self.planned.borrow();
            (
                planned.sacrifice.filter(|c| !c.is_empty())?,
                planned.sacrifice_state,
                planned.sacrifice_wears.clone(),
            )
        };
        if !decision.is("resolutionChoice") {
            return None;
        }
        let wanted = fold(&wanted);
        let mut named: Vec<(Action, Vec<Sym>)> = vec![];
        for action in decision.actions() {
            let ids: Vec<Sym> = action
                .decisions()
                .entries()
                .iter()
                .filter(|(key, value)| key.to_lowercase().contains("sacrific") && value.is_list())
                .flat_map(|(_, value)| value.items())
                .filter_map(Ir::sym)
                .collect();
            if !ids.is_empty()
                && ids.iter().all(|i| {
                    same_card(Some(wanted), decision.game.card(Some(*i)).map(|c| c.name()))
                })
            {
                named.push((action, ids));
            }
        }
        // of copies, the one that wears what the plan's does
        let named = or_all(named, |(_, ids)| {
            ids.iter().all(|i| wears(decision, on.as_ref(), *i))
        });
        let first = named.first()?.clone();
        let fitting = named.into_iter().find(|(_, ids)| {
            state.is_none() || ids.iter().all(|i| permanent_state(decision, *i) == state)
        });
        if fitting.is_none() {
            self.count("line.sacrificeState"); // no copy in the planned state: the first one
        }
        let (action, ids) = fitting.unwrap_or(first);
        {
            let mut planned = self.planned.borrow_mut();
            planned.sacrifice = None;
            planned.sacrifice_state = None;
            planned.sacrifice_wears = None;
        }
        self.count("planned.sacrifice");
        self.explain_choice(
            decision,
            action.name(),
            format!("{}: the plan's step sacrifices it.", action.name()),
            "net-astar/v1",
        );
        if decision.choice().kind() == "cardSelection" {
            return Some(decision.choose_cards(&ids)); // a card selection is answered with its cards
        }
        Some(decision.choose(&action))
    }

    /// The colour asked as a protection resolves: the one the plan gives it for.
    fn coloured(&self, decision: &Decision) -> Option<Ir> {
        let colour = self.planned.borrow().colour?;
        if !decision.is("resolutionChoice") {
            return None;
        }
        let word = match colour {
            'W' => "white",
            'U' => "blue",
            'B' => "black",
            'R' => "red",
            COLORLESS => "colorless",
            _ => "green",
        };
        let says = |value: &Ir| value.sym().is_some_and(|v| v.eq_ignore_ascii_case(word));
        let action = decision.actions().into_iter().find(|a| {
            let mut values = a.decisions().entries().iter().map(|(_, v)| v);
            values.any(|v| says(v) || v.is_list() && v.items().iter().any(says))
        })?;
        self.planned.borrow_mut().colour = None;
        self.count("planned.colour");
        self.explain_choice(
            decision,
            word.into(),
            format!("Protection from {word}: the plan's step gives it."),
            "net-astar/v1",
        );
        Some(decision.choose(&action))
    }

    pub fn explain_choice(&self, decision: &Decision, choice: Sym, reason: String, model: &str) {
        *self.explanation.borrow_mut() = Ir::map([
            ("kind", Ir::Str(decision.kind())),
            ("choice", Ir::Str(choice)),
            ("reason", reason.into()),
            ("netPlan", Ir::map([("model", model)])),
        ]);
    }

    /// `NetPlannerAgent._match_actions`: the Engine's legal actions for the card of a plan step, with each one's card.
    pub fn card_actions(&self, decision: &Decision, net: &PetriNet, t: &Transition) -> Vec<Action> {
        let sacrificed = given_as_cost(t);
        {
            let mut planned = self.planned.borrow_mut();
            planned.sacrifice = sacrificed.map(|kind| kind_name(net, Sym::new("me"), kind));
            planned.sacrifice_state = sacrificed_state(t);
            planned.sacrifice_wears = sacrificed.and_then(|kind| wearing(net, side_of(t), kind));
            planned.colour = match protected_colors(t.told("grant").sym())[..] {
                [colour] => Some(colour),
                _ => None,
            };
        }
        let kind = if t.is("cast") {
            "castSpell"
        } else if t.is("land") {
            "playLand"
        } else if t.is("activate") {
            "activateAbility"
        } else {
            return vec![];
        };
        if !is_mine(t) {
            return vec![];
        }
        let wanted = names(acting_card(net, t));
        let mut actions: Vec<Action> = decision
            .actions_of(kind)
            .into_iter()
            .filter(|a| meet(&wanted, &names(decision.name_for(a))))
            .collect();
        if t.is("cast") {
            // a card with faces: the option of the face the net casts
            actions.retain(|a| same_face(t, a));
            let buried = GRAVEYARD_SUFFIXES.iter().any(|s| t.id.contains(s));
            actions = or_all(actions, |a| {
                (*a.decisions().get("castSourceZone") == "graveyard") == buried
            });
            actions = alternative_cost(t, actions);
            // a fused split spell is the Engine's fused cast of the card; a half is not
            let fused = t.told("fused").truthy();
            actions.retain(|a| a.decisions().get("fused").truthy() == fused);
        }
        if t.is("cast") || t.is("land") {
            // the copy of the zone the net takes it from: one in hand is not one exiled that may be played
            let from = played_from(net, t);
            let zone = from.first().copied().unwrap_or("hand");
            actions = or_all(actions, |a| {
                a.decisions()
                    .find("castSourceZone")
                    .map_or(zone == "hand", |z| *z == *zone)
            });
        }
        if t.is("activate") && !t.told("grantedTo").truthy() {
            // (a granted one: not the card's own index)
            actions = or_all(actions, |a| {
                a.decisions().get("abilityRuleIndex") == t.told("ability")
            });
        }
        if let Some(state) = source_state(net, t) {
            // of several copies, the one in the state the move takes it in
            actions = or_all(actions, |a| {
                a.card_instance_id()
                    .is_some_and(|i| permanent_state(decision, i) == Some(state))
            });
        }
        if let Some(on) = source_kind(net, t).and_then(|kind| wearing(net, side_of(t), kind)) {
            // the one that wears what the move's does
            actions = self.wearing_as(decision, actions, |a| {
                a.card_instance_id()
                    .is_some_and(|i| wears(decision, Some(&on), i))
            });
        }
        actions
    }

    /// `_combat_step`: the declarations still to make, one creature at a time. Gives the answer and what it is called.
    pub fn combat_step(&self, decision: &Decision) -> (Ir, Option<Sym>) {
        let finish = decision.first(if decision.is("attackers") {
            "finishAttackers"
        } else {
            "finishBlockers"
        });
        let mut held = self.combat.borrow_mut();
        let combat = held.as_mut().expect("the combat was planned");
        for index in 0..combat.todo.len() {
            let (attacker, blocker, block) = combat.todo[index].clone();
            if let Some(action) = declare(
                decision,
                &attacker,
                blocker.as_ref(),
                &combat.listed,
                &combat.taken,
                block,
            ) {
                combat.todo.remove(index);
                let blocks = action.blocker_id().or_else(|| action.card_instance_id());
                let found = attacker.wears(decision, action.attacker_id())
                    && blocker.is_none_or(|b| b.wears(decision, blocks));
                self.wearer_found(decision, found);
                if let Some(id) = action.attacker_id() {
                    combat.taken.insert(id, block);
                }
                if decision.is("attackers") {
                    combat.declared.push(attacker);
                    combat.last = action.attacker_id();
                }
                self.count("planned");
                return (decision.choose(&action), Some(action.name()));
            }
        }
        combat.last = None;
        combat.over = finish.is_some();
        drop(held);
        let Some(finish) = finish else {
            // (the Engine asks for an attack or a block the best line does not have)
            self.unmapped(&format!("no finish ({})", decision.kind()));
            self.count("combat.required");
            let response = self.least(decision);
            let label = action_id(&response);
            return (response, label);
        };
        self.count("planned");
        (decision.choose(&finish), Some(finish.name()))
    }

    /// `(attacker, blocker, block)` per blocker. The number of the block says which blockers share an attacker.
    pub fn block_declarations(
        net: &PetriNet,
        steps: &[Step],
        need: &dyn Fn(Sym) -> std::sync::Arc<Transition>,
    ) -> Vec<(Fighter, Option<Fighter>, i64)> {
        let mut todo = vec![];
        let mut last: Map<(Sym, Sym), i64> = Map::default();
        let mut count = 0;
        for step in steps {
            let t = need(step.transition);
            let (p, a, _, blockers) = block_parts(&t);
            let joins = !t.inputs.iter().any(|(place, _)| place.starts_with("atk:"))
                && last.contains_key(&(p, a));
            for _ in 0..step.times {
                if !joins {
                    count += 1;
                    last.insert((p, a), count);
                }
                let block = last[&(p, a)];
                todo.extend(blockers.iter().map(|b| {
                    (
                        Fighter::of(net, p, a),
                        Some(Fighter::of(net, Sym::new("me"), *b)),
                        block,
                    )
                }));
            }
        }
        todo
    }
}

/// The card a kind is named after; None for a token or an unlisted creature.
pub fn kind_card(net: &PetriNet, side: Sym, kind: Sym) -> Option<Sym> {
    net.kinds
        .get(&(side, kind))
        .filter(|i| i.card_copy)
        .map(|i| said(i.card))
}

/// A legal declaration of this attacker (and blocker): a named card by name, a token or unlisted creature as any creature
/// whose card no list names. `taken`: the attackers blocked already, by block.
pub fn declare(
    decision: &Decision,
    attacker: &Fighter,
    blocker: Option<&Fighter>,
    listed: &Set<Sym>,
    taken: &Map<Sym, i64>,
    block: i64,
) -> Option<Action> {
    if decision.is("attackers") {
        let options: Vec<Action> = decision
            .actions_of("declareAttacker")
            .into_iter()
            .filter(|a| attacker.is(decision, a.attacker_id(), listed))
            .collect();
        return or_all(options, |a| {
            a.targets()
                .entries()
                .iter()
                .any(|(_, v)| v.py_str().contains("player"))
        })
        .into_iter()
        .next();
    }
    let begun = taken.values().any(|b| *b == block);
    let power = |a: &Action| {
        a.attacker_id()
            .and_then(|id| decision.game.card(Some(id)))
            .map_or(0, |c| c.power())
    };
    // the net gives the creatures it cannot name one power, their average: any of them is the one it blocks, and what
    // gets through is the least when that is the strongest
    let blocking = |a: &Action| a.blocker_id().or_else(|| a.card_instance_id());
    let mut choices = decision.actions_of("declareBlocker");
    if attacker.card.is_none() {
        choices.sort_by_key(|a| std::cmp::Reverse(power(a)));
    }
    choices.into_iter().find(|action| {
        let of = taken
            .get(&action.attacker_id().unwrap_or_else(|| Sym::new("")))
            .copied();
        if if begun {
            of != Some(block)
        } else {
            of.is_some()
        } {
            return false;
        }
        blocker.is_none_or(|b| b.is(decision, blocking(action), listed))
            && attacker.is(decision, action.attacker_id(), listed)
    })
}

// Not used by v5, not ported: NetPlannerAgent.__getattr__, use_deck, _search, _net, _priority, _act, _reason, _explain, _first_action,
// _combat_plan, _option's memo, _time_phases (`phase_clock` stays outside), summary
