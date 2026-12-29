//! Port of `loops.py`: free loops of permanents, whose actions bring the board back to where it started with a gain.
//!
//! What a loop is told by (its actions, its attack, the creature each Aura enchants) is not kept: only `Loop.notes` reads it.

use crate::deck::lethal::keywords_of;
use crate::deck::spell_loops::find_spell_loops;
use crate::deck::win::{Push, combat_push, toxic_of};
use deepdeck_net::cards::cast_profile::{matches, parse_cost};
use deepdeck_net::{Ir, Map, Set, Sym};
use rustc_hash::FxHashSet;
use std::cell::Cell;
use std::collections::VecDeque;

pub const MAX_DEPTH: usize = 8;
pub const MAX_PIECES: usize = 3;
pub const MAX_INSTANCES: usize = 4;
pub const MAX_CONFIGS: i64 = 3000;
pub const MAX_BRANCHES: usize = 16;
pub const MAX_MANA: i64 = 8;
pub const BATTLEFIELD: &str = "battlefield";
pub const GRAVEYARD: &str = "graveyard";
pub const HAND: &str = "hand";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Untap,
    /// A token copy.
    Copy,
    Reanimate,
    Sacrifice,
    Damage,
    Mana,
}

/// One loop-relevant effect (`loops.py:57`).
#[derive(Clone, Debug)]
pub struct Effect {
    pub kind: Does,
    /// The filter of its target (Null: any).
    pub where_: Ir,
    pub amount: f64,
    pub of_self: bool,
    pub haste: bool,
}

/// Python compares effects without their filter (`compare=False`): two ways that differ by it only are one, the first.
impl PartialEq for Effect {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.amount == other.amount
            && self.of_self == other.of_self
            && self.haste == other.haste
    }
}

impl Effect {
    pub fn new(kind: Does, where_: Ir, amount: f64) -> Self {
        Self {
            kind,
            where_,
            amount,
            of_self: false,
            haste: false,
        }
    }
}

pub type Branch = Vec<Effect>;

/// `ability.sacrifice`: what the cost sacrifices.
#[derive(Clone, Debug)]
pub enum Sacrifice {
    Itself,
    /// (the filter, not the source)
    Chosen(Ir, bool),
}

/// `loops.py:73`
#[derive(Clone, Debug)]
pub struct Ability {
    pub taps: bool,
    pub mana: i64,
    pub sacrifice: Option<Sacrifice>,
    pub branches: Vec<Branch>,
}

/// `loops.py:86`
#[derive(Clone, Debug)]
pub struct Behavior {
    pub definition: Ir,
    pub abilities: Vec<Ability>,
    /// Abilities it gives the permanent it is attached to (an Aura).
    pub grants: Vec<Ability>,
    pub enters: Vec<Vec<Branch>>,
    pub leaves: Vec<Vec<Branch>>,
    pub haste: bool,
}

pub fn type_line(definition: &Ir) -> String {
    let line = definition.get("typeLine");
    if line.truthy() {
        line.py_str()
    } else {
        String::new()
    }
}

impl Behavior {
    fn is(&self, word: &str) -> bool {
        type_line(&self.definition).contains(word)
    }
    pub fn creature(&self) -> bool {
        self.is("Creature")
    }
    pub fn aura(&self) -> bool {
        self.is("Aura")
    }
    pub fn legendary(&self) -> bool {
        self.is("Legendary")
    }
    pub fn effects(&self) -> impl Iterator<Item = &Effect> {
        self.abilities
            .iter()
            .chain(&self.grants)
            .flat_map(|a| &a.branches)
            .chain(self.enters.iter().chain(&self.leaves).flatten())
            .flatten()
    }
    pub fn relevant(&self) -> bool {
        self.effects().next().is_some()
    }
    /// It taps itself for an effect (or grants that to what it enchants).
    pub fn engine(&self) -> bool {
        self.abilities.iter().chain(&self.grants).any(|a| a.taps)
    }
    pub fn untaps(&self) -> bool {
        self.effects().any(|e| e.kind == Does::Untap)
    }
}

pub fn decisions(node: &Ir) -> Map<Sym, Ir> {
    node.get("declaration")
        .get("decisions")
        .items()
        .iter()
        .filter(|d| d.is_map())
        .map(|d| (d.get("id").py_str().into(), d.clone()))
        .collect()
}

pub fn own(candidates: &Ir) -> bool {
    let controller = candidates.get("controller");
    controller.is_null() || controller.kind() == "controllerOf"
}

/// The candidates of a chosen target or object.
pub fn candidates(ref_: &Ir, decisions: &Map<Sym, Ir>) -> Option<Ir> {
    if !matches!(
        ref_.kind(),
        "chosenTarget" | "chosenTargets" | "chosenObject"
    ) {
        return None;
    }
    let candidates = decisions
        .get(&Sym::from(ref_.get("id").py_str()))?
        .get("candidates");
    candidates.is_map().then(|| candidates.clone())
}

pub fn integer(value: &Ir, default: f64) -> f64 {
    let value = if value.is_map() {
        if value.kind() == "integer" {
            value.get("value")
        } else {
            &deepdeck_net::ir::NULL
        }
    } else {
        value
    };
    value.num().unwrap_or(default)
}

/// `dict.fromkeys(a + b for a in out for b in options)`, cut at `MAX_BRANCHES`.
pub fn extended<T: Clone + PartialEq>(out: &[Vec<T>], options: &[Vec<T>]) -> Vec<Vec<T>> {
    let mut made: Vec<Vec<T>> = Vec::new();
    for a in out {
        for b in options {
            let both: Vec<T> = a.iter().chain(b).cloned().collect();
            if made.len() < MAX_BRANCHES && !made.contains(&both) {
                made.push(both);
            }
        }
    }
    made
}

/// `itertools.product`
pub fn product<T: Clone>(pools: &[Vec<T>]) -> Vec<Vec<T>> {
    pools.iter().fold(vec![vec![]], |out, pool| {
        out.iter()
            .flat_map(|head| {
                pool.iter()
                    .map(move |x| head.iter().cloned().chain([x.clone()]).collect())
            })
            .collect()
    })
}

/// `itertools.combinations`
pub fn combinations<T: Copy>(items: &[T], size: usize) -> Vec<Vec<T>> {
    if size == 0 {
        return vec![vec![]];
    }
    (0..items.len())
        .flat_map(|i| {
            combinations(&items[i + 1..], size - 1)
                .into_iter()
                .map(move |rest| (i, rest))
        })
        .map(|(i, rest)| std::iter::once(items[i]).chain(rest).collect())
        .collect()
}

pub fn branches(effects: &[Ir], decisions: &Map<Sym, Ir>) -> Vec<Branch> {
    let read = effects.iter().filter(|e| e.is_map());
    read.fold(vec![vec![]], |out, effect| {
        extended(&out, &options(effect, decisions))
    })
}

/// The ways one IR effect can resolve, as loop effects (an ignored effect: one empty branch).
pub fn options(effect: &Ir, decisions: &Map<Sym, Ir>) -> Vec<Branch> {
    let or_not = |effects: &Ir| {
        let mut out: Vec<Branch> = vec![vec![]];
        out.extend(branches(effects.items(), decisions));
        out
    };
    let one = |effect: Effect| vec![vec![effect]];
    let mine =
        |ref_: &Ir| candidates(ref_, decisions).filter(|c| c.kind() == "permanents" && own(c));
    match effect.kind() {
        "optionalEffects" => return or_not(effect.get("effects")),
        "chooseOneEffect" => {
            let found: Vec<Branch> = effect
                .get("options")
                .items()
                .iter()
                .filter(|o| o.is_map())
                .flat_map(|o| branches(o.get("effects").items(), decisions))
                .collect();
            return if found.is_empty() {
                vec![vec![]]
            } else {
                found
            };
        }
        "simultaneous" => {
            // Goblin Welder swaps: what is sacrificed was there before what enters, so it goes first
            let mut inner: Vec<Ir> = effect
                .get("effects")
                .items()
                .iter()
                .filter(|e| e.is_map())
                .cloned()
                .collect();
            inner.sort_by_key(|e| e.kind() != "sacrificePermanent");
            return branches(&inner, decisions);
        }
        // a modal mode: chosen or not
        "conditional" => return or_not(effect.get("then")),
        "untapPermanent" => {
            if let Some(found) = mine(effect.get("permanent")) {
                return one(Effect::new(Does::Untap, found.get("where").clone(), 1.0));
            }
        }
        "createTokens" if effect.get("token").kind() == "copyOf" => {
            let token = effect.get("token");
            let haste = token
                .get("except")
                .items()
                .iter()
                .any(|x| x.kind() == "grantKeyword" && x.get("keyword").text() == "haste");
            let amount = integer(effect.get("quantity"), 1.0);
            if token.get("object").kind() == "self" {
                return one(Effect {
                    of_self: true,
                    haste,
                    ..Effect::new(Does::Copy, Ir::Null, amount)
                });
            }
            if let Some(found) = mine(token.get("object")) {
                return one(Effect {
                    haste,
                    ..Effect::new(Does::Copy, found.get("where").clone(), amount)
                });
            }
        }
        "moveCards" if effect.get("to").kind() == BATTLEFIELD => {
            if let Some(found) = candidates(effect.get("cards"), decisions) {
                let (zone, player) = (found.get("zone"), found.get("zone").get("player"));
                if zone.kind() == GRAVEYARD && (player.is_null() || player.kind() == "controllerOf")
                {
                    return one(Effect::new(
                        Does::Reanimate,
                        found.get("where").clone(),
                        1.0,
                    ));
                }
            }
        }
        "sacrificePermanent" => {
            if let Some(found) = mine(effect.get("permanent")) {
                return one(Effect::new(
                    Does::Sacrifice,
                    found.get("where").clone(),
                    1.0,
                ));
            }
        }
        "dealDamage" => {
            if candidates(effect.get("recipient"), decisions)
                .is_some_and(|c| matches!(c.kind(), "anyTarget" | "players" | "opponents"))
            {
                return one(Effect::new(
                    Does::Damage,
                    Ir::Null,
                    integer(effect.get("amount"), 0.0),
                ));
            }
        }
        "addMana" if effect.get("mana").truthy() => {
            let amount = effect.get("mana").py_str().matches('{').count();
            if amount > 0 {
                return one(Effect::new(Does::Mana, Ir::Null, amount as f64));
            }
        }
        _ => {}
    }
    vec![vec![]]
}

/// An activated ability, None when a cost is one this model cannot pay (discard, life, X).
pub fn ability(rule: &Ir) -> Option<Ability> {
    let decisions = decisions(rule);
    let (mut taps, mut mana, mut sacrifice) = (false, 0, None);
    for cost in rule.get("costs").items() {
        match cost.kind() {
            "tap" if cost.get("object").kind() == "self" => taps = true,
            "payMana" => {
                mana += parse_cost(cost.get("manaCost"))
                    .get("total")
                    .num()
                    .unwrap_or(0.0) as i64
            }
            "sacrificePermanent" if sacrifice.is_none() => {
                let permanent = cost.get("permanent");
                sacrifice = Some(if permanent.kind() == "self" {
                    Sacrifice::Itself
                } else {
                    let found =
                        candidates(permanent, &decisions).filter(|c| c.truthy() && own(c))?;
                    Sacrifice::Chosen(
                        found.get("where").clone(),
                        found.get("excludeSource").truthy(),
                    )
                });
            }
            _ => return None,
        }
    }
    let branches = branches(rule.get("effects").items(), &decisions);
    branches.iter().any(|b| !b.is_empty()).then_some(Ability {
        taps,
        mana,
        sacrifice,
        branches,
    })
}

/// (`enter`, `leave`): a trigger on this object's own entering, its own leaving.
pub fn events(event: &Ir) -> (bool, bool) {
    if event.kind() == "oneOf" {
        return event
            .get("events")
            .items()
            .iter()
            .map(events)
            .fold((false, false), |a, b| (a.0 || b.0, a.1 || b.1));
    }
    let itself = event.get("object").kind() == "self";
    (
        itself && event.kind() == "enterBattlefield",
        itself && matches!(event.kind(), "permanentLeftBattlefield" | "permanentDied"),
    )
}

pub fn behavior_of(definition: &Ir) -> Behavior {
    let rules = definition.get("rules").items();
    let mut behavior = Behavior {
        definition: definition.clone(),
        abilities: vec![],
        grants: vec![],
        enters: vec![],
        leaves: vec![],
        haste: keywords_of(rules).iter().any(|k| *k == *"haste"),
    };
    for rule in rules.iter().filter(|r| r.is_map()) {
        match rule.kind() {
            "activatedAbility" => behavior.abilities.extend(ability(rule)),
            "staticAbility" => {
                let granted = rule
                    .get("modifiers")
                    .items()
                    .iter()
                    .filter(|m| {
                        m.kind() == "grantActivatedAbility"
                            && m.get("objects").kind() == "attachedPermanent"
                            && m.get("ability").is_map()
                    })
                    .filter_map(|m| ability(m.get("ability")));
                behavior.grants.extend(granted);
            }
            "triggeredAbility" => {
                let (enters, leaves) = events(rule.get("event"));
                let branches = branches(rule.get("effects").items(), &decisions(rule));
                if !branches.iter().any(|b| !b.is_empty()) {
                    continue;
                }
                if enters {
                    behavior.enters.push(branches.clone());
                }
                if leaves {
                    behavior.leaves.push(branches);
                }
            }
            _ => {}
        }
    }
    behavior
}

/// `loops.py:313`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub card: Sym,
    pub zone: &'static str,
    pub count: i64,
}

/// A free, repeatable sequence: the pieces at the start, its gain (`loops.py:320`).
#[derive(Clone, Debug)]
pub struct Loop {
    pub pieces: Vec<Piece>,
    pub gain: Push,
    /// Creatures without haste that tap in the loop: in play since the start of the turn (CR 302.6).
    pub sick: Vec<Sym>,
    /// Spells cast per iteration (`spell_loops`).
    pub casts: f64,
    /// For a spell loop: the deck's storm spells and cast-trigger payoffs (card, cast free inside the loop).
    pub finishers: Vec<(Sym, bool)>,
}

impl Loop {
    pub fn cards(&self) -> Vec<Sym> {
        self.pieces
            .iter()
            .map(|p| p.card)
            .collect::<Set<Sym>>()
            .into_iter()
            .collect()
    }
}

/// `loops.py:362`
#[derive(Clone, Debug)]
struct World {
    /// Per object: (on the battlefield, tapped).
    objects: Vec<(bool, bool)>,
    mana: i64,
    /// Objects that entered during the loop, a bit each.
    fresh: u32,
    gain: Push,
}

type WorldKey = (Vec<(bool, bool)>, i64, u32, bool);

impl World {
    fn key(&self) -> WorldKey {
        (self.objects.clone(), self.mana, self.fresh, self.gain.any())
    }
    fn put(&self, j: usize, state: (bool, bool)) -> World {
        let mut out = self.clone();
        out.objects[j] = state;
        out
    }
}

/// `loops.py:373`
#[derive(Clone, Copy, Debug)]
struct Instance {
    card: Sym,
    /// For an Aura: the object it enchants.
    host: Option<usize>,
}

/// (it enters, else it leaves; card; object index, None for a token copy).
type Event = (bool, Sym, Option<usize>);
type Config = (Vec<Instance>, Vec<bool>);

/// Search the loops of one deck's cards (`loops.py:383`).
pub struct LoopFinder<'a> {
    behaviors: Map<Sym, Behavior>,
    copies: &'a Map<Sym, i64>,
    searched: Cell<i64>,
}

/// One configuration being searched (`self.objects`).
struct Played<'a> {
    behaviors: &'a Map<Sym, Behavior>,
    objects: Vec<Instance>,
}

impl<'a> LoopFinder<'a> {
    pub fn new(definitions: &Map<Sym, Ir>, copies: &'a Map<Sym, i64>) -> Self {
        let mut behaviors: Map<Sym, Behavior> = definitions
            .iter()
            .map(|(name, d)| (*name, behavior_of(d)))
            .filter(|(_, b)| b.relevant())
            .collect();
        behaviors.sort_unstable_keys();
        Self {
            behaviors,
            copies,
            searched: Cell::new(0),
        }
    }

    /// Minimal loops: card sets in increasing size, a superset of a set that loops is skipped.
    pub fn find(&self) -> Vec<Loop> {
        let names: Vec<Sym> = self.behaviors.keys().copied().collect();
        let mut loops: Vec<Loop> = Vec::new();
        let mut looped: Vec<Vec<Sym>> = Vec::new();
        for size in 1..=MAX_PIECES {
            for subset in combinations(&names, size) {
                if looped.iter().any(|s| s.iter().all(|c| subset.contains(c)))
                    || !self.plausible(&subset)
                {
                    continue;
                }
                for config in self.configs(&subset) {
                    if self.searched.get() >= MAX_CONFIGS {
                        return loops;
                    }
                    self.searched.set(self.searched.get() + 1);
                    if let Some(found) = self.search(config) {
                        loops.push(found);
                        looped.push(subset);
                        break;
                    }
                }
            }
        }
        loops
    }

    /// An engine (a tap ability, or an Aura granting one with a creature to enchant) and an untap.
    fn plausible(&self, subset: &[Sym]) -> bool {
        let behaviors: Vec<&Behavior> = subset.iter().map(|n| &self.behaviors[n]).collect();
        let creature = behaviors.iter().any(|b| b.creature());
        behaviors
            .iter()
            .any(|b| b.engine() && !b.aura() || b.aura() && !b.grants.is_empty() && creature)
            && behaviors.iter().any(|b| b.untaps())
    }

    fn returns(&self, subset: &[Sym], card: Sym) -> bool {
        let definition = &self.behaviors[&card].definition;
        subset
            .iter()
            .flat_map(|n| self.behaviors[n].effects())
            .any(|e| e.kind == Does::Reanimate && matches(definition, &e.where_))
    }

    fn gains_on_entering(&self, card: Sym) -> bool {
        self.behaviors[&card]
            .enters
            .iter()
            .flatten()
            .flatten()
            .any(|e| e.kind == Does::Damage)
    }

    /// Start configurations: fewest objects first, then fewest in the graveyard, a piece that gains on entering in the
    /// graveyard first.
    fn configs(&self, subset: &[Sym]) -> Vec<Config> {
        let (auras, plain): (Vec<Sym>, Vec<Sym>) = subset
            .iter()
            .copied()
            .partition(|n| self.behaviors[n].aura());
        let per_card: Vec<Vec<Vec<bool>>> = plain
            .iter()
            .map(|name| {
                let two = !self.behaviors[name].legendary()
                    && self.copies.get(name).copied().unwrap_or(1) >= 2;
                let back = self.returns(subset, *name);
                let mut options = vec![vec![true]];
                if back {
                    options.push(vec![false]);
                }
                if two {
                    options.push(vec![true, true]);
                    if back {
                        options.extend([vec![true, false], vec![false, false]]);
                    }
                }
                options
            })
            .collect();
        type Key = (usize, usize, i64, Vec<bool>, Vec<usize>);
        let mut out: Vec<(Key, Config)> = Vec::new();
        for combo in product(&per_card) {
            let instances: Vec<Instance> = plain
                .iter()
                .zip(&combo)
                .flat_map(|(card, zones)| {
                    zones.iter().map(move |_| Instance {
                        card: *card,
                        host: None,
                    })
                })
                .collect();
            let on: Vec<bool> = combo.into_iter().flatten().collect();
            if instances.len() + auras.len() > MAX_INSTANCES {
                continue;
            }
            let creatures: Vec<usize> = (0..instances.len())
                .filter(|i| on[*i] && self.behaviors[&instances[*i].card].creature())
                .collect();
            for hosts in product(&vec![creatures; auras.len()]) {
                let mut objects = instances.clone();
                objects.extend(auras.iter().zip(&hosts).map(|(card, host)| Instance {
                    card: *card,
                    host: Some(*host),
                }));
                let mut placed = on.clone();
                placed.extend(auras.iter().map(|_| true));
                let buried = placed.iter().filter(|z| !**z).count();
                let gaining = objects
                    .iter()
                    .zip(&placed)
                    .filter(|(x, z)| !**z && self.gains_on_entering(x.card))
                    .count() as i64;
                let key = (
                    objects.len(),
                    buried,
                    -gaining,
                    placed.iter().map(|z| !z).collect(),
                    hosts,
                );
                out.push((key, (objects, placed)));
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out.into_iter().map(|(_, config)| config).collect()
    }

    /// Breadth first from the configuration: the first return to it with a gain, at most `MAX_DEPTH` actions.
    fn search(&self, (objects, zones): Config) -> Option<Loop> {
        let play = Played {
            behaviors: &self.behaviors,
            objects,
        };
        let start = World {
            objects: zones.into_iter().map(|z| (z, false)).collect(),
            mana: 0,
            fresh: 0,
            gain: Push::default(),
        };
        let mut seen: FxHashSet<WorldKey> = FxHashSet::from_iter([start.key()]);
        let mut queue: VecDeque<(World, usize, u32)> = VecDeque::from([(start.clone(), 0, 0)]);
        while let Some((world, depth, tappers)) = queue.pop_front() {
            if depth >= MAX_DEPTH {
                continue;
            }
            for (index, ability) in play.abilities(&world) {
                let taps = tappers | u32::from(ability.taps) << index;
                for after in play.activate(&world, index, ability) {
                    if after.objects == start.objects
                        && after.mana >= start.mana
                        && after.gain.any()
                        && !(0..play.objects.len())
                            .any(|i| (taps & after.fresh) >> i & 1 == 1 && !play.of(i).haste)
                    {
                        return Some(play.found(&start, &after, taps));
                    }
                    if seen.insert(after.key()) {
                        queue.push_back((after, depth + 1, taps));
                    }
                }
            }
        }
        None
    }
}

impl Played<'_> {
    fn of(&self, index: usize) -> &Behavior {
        &self.behaviors[&self.objects[index].card]
    }

    fn found(&self, start: &World, end: &World, tappers: u32) -> Loop {
        let mut counts: Map<(Sym, &'static str), i64> = Map::default();
        for (instance, (on, _)) in self.objects.iter().zip(&start.objects) {
            *counts
                .entry((instance.card, if *on { BATTLEFIELD } else { GRAVEYARD }))
                .or_insert(0) += 1;
        }
        let mut sick: Vec<Sym> = (0..self.objects.len())
            .filter(|i| tappers >> i & 1 == 1 && self.of(*i).creature() && !self.of(*i).haste)
            .map(|i| self.objects[i].card)
            .collect();
        sick.sort_unstable();
        sick.dedup();
        Loop {
            pieces: counts
                .into_iter()
                .map(|((card, zone), count)| Piece { card, zone, count })
                .collect(),
            gain: end.gain,
            sick,
            casts: 0.0,
            finishers: vec![],
        }
    }

    /// Each object's own abilities, and the ones an Aura on it grants (its `self` is the enchanted object).
    fn abilities(&self, world: &World) -> Vec<(usize, &Ability)> {
        let mut out = Vec::new();
        for i in (0..self.objects.len()).filter(|i| world.objects[*i].0) {
            if !self.of(i).aura() {
                out.extend(self.of(i).abilities.iter().map(|a| (i, a)));
            }
            for (j, other) in self.objects.iter().enumerate() {
                if other.host == Some(i) && world.objects[j].0 {
                    out.extend(self.of(j).grants.iter().map(|a| (i, a)));
                }
            }
        }
        out
    }

    fn matches(&self, index: usize, where_: &Ir) -> bool {
        matches(&self.of(index).definition, where_)
    }

    /// Pay the costs (CR 602.2), then resolve the effects, then the triggers.
    fn activate(&self, world: &World, index: usize, ability: &Ability) -> Vec<World> {
        let mut paid = world.clone();
        if ability.taps {
            let sick =
                world.fresh >> index & 1 == 1 && !self.of(index).haste && self.of(index).creature();
            if world.objects[index].1 || sick {
                return vec![];
            }
            paid.objects[index] = (true, true);
        }
        if world.mana < ability.mana {
            return vec![];
        }
        paid.mana -= ability.mana;
        let sacrificed: Vec<Option<usize>> = match &ability.sacrifice {
            None => vec![None],
            Some(Sacrifice::Itself) => vec![Some(index)],
            Some(Sacrifice::Chosen(where_, exclude)) => (0..self.objects.len())
                .filter(|j| {
                    paid.objects[*j].0 && self.matches(*j, where_) && !(*exclude && *j == index)
                })
                .map(Some)
                .collect(),
        };
        let mut out = Vec::new();
        for j in sacrificed {
            let (payer, events, moved) = match j {
                Some(j) => (
                    self.leave(&paid, j),
                    vec![(false, self.objects[j].card, Some(j))],
                    vec![j],
                ),
                None => (paid.clone(), vec![], vec![]),
            };
            for branch in &ability.branches {
                self.run(&payer, branch, Some(index), &events, &[], &moved, &mut out);
            }
        }
        out
    }

    /// One ability's effects in order; then its events trigger, on top of the pending ones (CR 603.3).
    #[allow(clippy::too_many_arguments)]
    fn run(
        &self,
        world: &World,
        effects: &[Effect],
        source: Option<usize>,
        events: &[Event],
        stack: &[Event],
        moved: &[usize],
        out: &mut Vec<World>,
    ) {
        let Some((effect, rest)) = effects.split_first() else {
            return self.stack(world, &[events, stack].concat(), out);
        };
        for (after, new, now) in self.effect(world, effect, source, moved) {
            self.run(
                &after,
                rest,
                source,
                &[events, &new].concat(),
                stack,
                &[moved, &now].concat(),
                out,
            );
        }
    }

    fn stack(&self, world: &World, stack: &[Event], out: &mut Vec<World>) {
        let Some(((enters, card, index), rest)) = stack.split_first() else {
            out.push(world.clone());
            return;
        };
        let none = Vec::new();
        let triggers = self
            .behaviors
            .get(card)
            .map_or(&none, |b| if *enters { &b.enters } else { &b.leaves });
        if triggers.is_empty() {
            return self.stack(world, rest, out);
        }
        for combo in product(triggers) {
            self.run(world, &combo.concat(), *index, &[], rest, &[], out);
        }
    }

    fn leave(&self, world: &World, j: usize) -> World {
        let mut out = world.put(j, (false, false));
        out.fresh &= !(1 << j);
        out
    }

    /// (the world after, the events it causes, the objects it moved); a target that is not there: the effect does nothing.
    fn effect(
        &self,
        world: &World,
        effect: &Effect,
        source: Option<usize>,
        moved: &[usize],
    ) -> Vec<(World, Vec<Event>, Vec<usize>)> {
        let same = || vec![(world.clone(), vec![], vec![])];
        let there = |on: bool| {
            (0..self.objects.len())
                .filter(move |j| world.objects[*j].0 == on && self.matches(*j, &effect.where_))
        };
        let out: Vec<(World, Vec<Event>, Vec<usize>)> = match effect.kind {
            Does::Untap => {
                let mut out = same();
                out.extend(
                    there(true)
                        .filter(|j| world.objects[*j].1)
                        .map(|j| (world.put(j, (true, false)), vec![], vec![])),
                );
                out
            }
            Does::Copy => {
                let targets: Vec<usize> = if effect.of_self {
                    source.into_iter().collect()
                } else {
                    there(true).filter(|j| self.of(*j).creature()).collect()
                };
                targets
                    .into_iter()
                    .map(|j| {
                        let definition = &self.of(j).definition;
                        let mut after = world.clone();
                        if effect.haste {
                            let power = integer(definition.get("power"), 0.0) * effect.amount;
                            let rules = definition.get("rules").items();
                            let infect = keywords_of(rules).iter().any(|k| *k == *"infect");
                            after.gain = after.gain + combat_push(power, infect, toxic_of(rules));
                        }
                        (
                            after,
                            vec![
                                (true, self.objects[j].card, None);
                                (effect.amount as i64).max(0) as usize
                            ],
                            vec![],
                        )
                    })
                    .collect()
            }
            Does::Reanimate => there(false)
                .filter(|j| !moved.contains(j))
                .map(|j| {
                    let mut after = world.put(j, (true, false));
                    after.fresh |= 1 << j;
                    (after, vec![(true, self.objects[j].card, Some(j))], vec![j])
                })
                .collect(),
            Does::Sacrifice => there(true)
                .map(|j| {
                    (
                        self.leave(world, j),
                        vec![(false, self.objects[j].card, Some(j))],
                        vec![j],
                    )
                })
                .collect(),
            Does::Damage => vec![(
                World {
                    gain: world.gain + Push::life(effect.amount),
                    ..world.clone()
                },
                vec![],
                vec![],
            )],
            Does::Mana => {
                let mana = MAX_MANA.min(world.mana + effect.amount as i64);
                vec![(
                    World {
                        mana,
                        ..world.clone()
                    },
                    vec![],
                    vec![],
                )]
            }
        };
        if out.is_empty() { same() } else { out }
    }
}

/// The deck's minimal free loops with a gain: of permanents, then of spells cast from hand.
pub fn find_loops(definitions: &Map<Sym, Ir>, copies: &Map<Sym, i64>) -> Vec<Loop> {
    let mut loops = LoopFinder::new(definitions, copies).find();
    let known: Vec<Vec<Sym>> = loops.iter().map(Loop::cards).collect();
    loops.extend(find_spell_loops(definitions, known));
    loops
}
