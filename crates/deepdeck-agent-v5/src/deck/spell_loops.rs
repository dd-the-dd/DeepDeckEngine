//! Port of `spell_loops.py`: an instant or sorcery cast again and again, its card coming back to hand each time.

use crate::deck::loops::{
    Ability, BATTLEFIELD, Does, Effect, GRAVEYARD, HAND, Loop, MAX_CONFIGS, MAX_MANA, MAX_PIECES,
    Piece, ability, candidates, combinations, decisions, events, extended, integer, options, own,
    product, type_line,
};
use crate::deck::win::Push;
use deepdeck_net::cards::cast_profile::{matches, parse_cost};
use deepdeck_net::pynum::pymax;
use deepdeck_net::{Ir, Map, Set, Sym};
use rustc_hash::FxHashSet;
use std::collections::VecDeque;

const STACK: &str = "stack";
pub const MAX_ACTIONS: usize = 6;
pub const MAX_EVENTS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Moves {
    /// Exile and return to the battlefield.
    Blink,
    /// Graveyard to hand.
    Regrow,
}

/// `Step`: an effect `loops` reads, or a zone change of `least` to `most` objects. A move's filter is not compared.
#[derive(Clone, Debug)]
enum Act {
    Effect(Effect),
    Move {
        kind: Moves,
        where_: Ir,
        most: i64,
        least: i64,
    },
}

impl PartialEq for Act {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Effect(a), Self::Effect(b)) => a == b,
            (
                Self::Move {
                    kind, most, least, ..
                },
                Self::Move {
                    kind: k,
                    most: m,
                    least: l,
                    ..
                },
            ) => (kind, most, least) == (k, m, l),
            _ => false,
        }
    }
}

type Branch = Vec<Act>;

struct Permission {
    where_: Ir,
    once: bool,
}

/// What a card does in a spell loop, read from its IR (`spell_loops.py:97`).
struct Reading {
    definition: Ir,
    creature: bool,
    spell: bool,
    cost: i64,
    casts: Vec<Branch>,
    permissions: Vec<Permission>,
    enters: Vec<Vec<Branch>>,
    leaves: Vec<Vec<Branch>>,
    on_cast: Vec<(Ir, Vec<Branch>)>,
    mana: Vec<Ability>,
    storm: bool,
}

impl Reading {
    fn steps(&self) -> impl Iterator<Item = &Act> {
        self.casts
            .iter()
            .chain(self.enters.iter().chain(&self.leaves).flatten())
            .chain(self.on_cast.iter().flat_map(|(_, branches)| branches))
            .flatten()
    }
    fn regrows(&self) -> bool {
        self.steps().any(|s| {
            matches!(
                s,
                Act::Move {
                    kind: Moves::Regrow,
                    ..
                }
            )
        })
    }
    fn relevant(&self) -> bool {
        self.spell && self.casts.iter().any(|b| !b.is_empty())
            || !self.permissions.is_empty()
            || self.steps().next().is_some()
    }
    fn damage_per_cast(&self) -> f64 {
        let damage = |branch: &Branch| {
            branch.iter().fold(0.0, |sum, s| match s {
                Act::Effect(e) if e.kind == Does::Damage => sum + e.amount,
                _ => sum,
            })
        };
        self.on_cast
            .iter()
            .flat_map(|(_, branches)| branches)
            .map(damage)
            .reduce(pymax)
            .unwrap_or(0.0)
    }
}

fn mine(player: &Ir) -> bool {
    player.is_null() || player.kind() == "controllerOf"
}

/// (least, most) objects a chosen reference names.
fn span(ref_: &Ir, decisions: &Map<Sym, Ir>) -> (i64, i64) {
    let decision = decisions
        .get(&Sym::from(ref_.get("id").py_str()))
        .unwrap_or(&deepdeck_net::ir::NULL);
    let most = integer(decision.get("maximum"), 1.0) as i64;
    (integer(decision.get("minimum"), most as f64) as i64, most)
}

fn returns_bound(effect: &Ir, binding: &Ir) -> bool {
    let cards = effect.get("cards");
    effect.kind() == "moveCards"
        && cards.kind() == "boundObjects"
        && cards.get("binding") == binding
        && effect.get("to").kind() == BATTLEFIELD
}

/// The ways a list of IR effects resolves: flickers and regrowths, then what `loops` reads.
fn steps(effects: &Ir, decisions: &Map<Sym, Ir>) -> Vec<Branch> {
    let items: Vec<&Ir> = effects.items().iter().filter(|e| e.is_map()).collect();
    let mut out: Vec<Branch> = vec![vec![]];
    let mut consumed: Set<usize> = Set::default();
    for (i, effect) in items.iter().enumerate() {
        if consumed.contains(&i) {
            continue;
        }
        let mut found: Option<Act> = None;
        let to = effect.get("to");
        if effect.kind() == "exilePermanent" && effect.get("bind").truthy() {
            let back = (i + 1..items.len()).find(|j| returns_bound(items[*j], effect.get("bind")));
            let chosen = candidates(effect.get("permanent"), decisions)
                .filter(|c| c.kind() == "permanents" && own(c));
            if let (Some(back), Some(chosen)) = (back, chosen) {
                let (least, most) = span(effect.get("permanent"), decisions);
                found = Some(Act::Move {
                    kind: Moves::Blink,
                    where_: chosen.get("where").clone(),
                    most,
                    least,
                });
                consumed.insert(back);
            }
        } else if effect.kind() == "moveCards" && to.kind() == HAND && mine(to.get("player")) {
            let chosen = candidates(effect.get("cards"), decisions)
                .filter(|c| c.get("zone").kind() == GRAVEYARD && mine(c.get("zone").get("player")));
            if let Some(chosen) = chosen {
                let (least, most) = span(effect.get("cards"), decisions);
                found = Some(Act::Move {
                    kind: Moves::Regrow,
                    where_: chosen.get("where").clone(),
                    most,
                    least,
                });
            }
        } else if effect.kind() == "dealDamage"
            && matches!(
                effect.get("recipient").kind(),
                "opponentsOf" | "eachOpponent"
            )
        {
            found = Some(Act::Effect(Effect::new(
                Does::Damage,
                Ir::Null,
                integer(effect.get("amount"), 0.0),
            )));
        }
        let ways: Vec<Branch> = match found {
            Some(act) => vec![vec![act]],
            None => options(effect, decisions)
                .into_iter()
                .map(|b| b.into_iter().map(Act::Effect).collect())
                .collect(),
        };
        out = extended(&out, &ways);
    }
    out
}

/// The spell's filter, when the event is my casting a spell from hand.
fn cast_trigger(event: &Ir) -> Option<Ir> {
    let from = event.get("fromZone");
    (event.kind() == "spellCast"
        && mine(event.get("player"))
        && (from.is_null() || from.text() == HAND))
        .then(|| event.get("where").clone())
}

fn read(definition: &Ir) -> Reading {
    let line = type_line(definition);
    let spell = line.contains("Instant") || line.contains("Sorcery");
    let cost = if spell {
        parse_cost(definition.get("manaCost"))
            .get("total")
            .num()
            .unwrap_or(0.0) as i64
    } else {
        0
    };
    let mut reading = Reading {
        definition: definition.clone(),
        creature: line.contains("Creature"),
        spell,
        cost,
        casts: vec![],
        permissions: vec![],
        enters: vec![],
        leaves: vec![],
        on_cast: vec![],
        mana: vec![],
        storm: false,
    };
    for rule in definition
        .get("rules")
        .items()
        .iter()
        .filter(|r| r.is_map())
    {
        let decisions = decisions(rule);
        let ways = || {
            steps(rule.get("effects"), &decisions)
                .into_iter()
                .filter(|b| !b.is_empty())
                .collect::<Vec<Branch>>()
        };
        match rule.kind() {
            "spellAbility" if spell => {
                for branch in ways() {
                    if !reading.casts.contains(&branch) {
                        reading.casts.push(branch);
                    }
                }
            }
            "keywordAbility" if rule.get("ability").kind() == "storm" => reading.storm = true,
            "staticAbility" => {
                let allowed = rule.get("modifiers").items().iter().filter(|m| {
                    m.kind() == "castingPermission"
                        && m.get("withoutPayingManaCost").truthy()
                        && m.get("sourceZone").text() == HAND
                        && mine(m.get("players"))
                });
                reading.permissions.extend(allowed.map(|m| Permission {
                    where_: m.get("where").clone(),
                    once: m.get("onceEachTurn").truthy(),
                }));
            }
            // A condition may not hold for an object that was flickered rather than cast.
            "triggeredAbility" if !rule.get("condition").truthy() => {
                let branches = ways();
                if branches.is_empty() {
                    continue;
                }
                let (enters, leaves) = events(rule.get("event"));
                if enters {
                    reading.enters.push(branches.clone());
                }
                if leaves {
                    reading.leaves.push(branches.clone());
                }
                if let Some(where_) = cast_trigger(rule.get("event")) {
                    reading.on_cast.push((where_, branches));
                }
            }
            "activatedAbility" => reading.mana.extend(ability(rule).filter(|a| {
                a.sacrifice.is_none() && a.branches.iter().flatten().all(|e| e.kind == Does::Mana)
            })),
            _ => {}
        }
    }
    reading
}

/// `spell_loops.py:245`
#[derive(Clone, Debug)]
struct State {
    /// Per object: (zone, tapped, its once-each-turn permission used).
    objects: Vec<(&'static str, bool, bool)>,
    mana: i64,
    /// Objects that entered during the loop, a bit each.
    fresh: u32,
    gain: Push,
    casts: i64,
}

type StateKey = (Vec<(&'static str, bool, bool)>, i64, u32, bool);

impl State {
    fn key(&self) -> StateKey {
        (self.objects.clone(), self.mana, self.fresh, self.casts > 0)
    }
}

/// (it enters, else it leaves; object index).
type Event = (bool, usize);

/// Search the spell loops of one deck's cards (`spell_loops.py:259`).
struct SpellLoopFinder {
    /// Every card's reading, by name.
    deck: Map<Sym, Reading>,
}

/// The cards being searched (`self.cards`).
struct Played<'a> {
    cards: Vec<Sym>,
    readings: Vec<&'a Reading>,
}

impl SpellLoopFinder {
    /// Minimal loops: card sets in increasing size, a superset of a set that loops (or of `skip`) is skipped.
    fn find(&self, skip: Vec<Vec<Sym>>) -> Vec<Loop> {
        let names: Vec<Sym> = self
            .deck
            .iter()
            .filter(|(_, r)| r.relevant() && !type_line(&r.definition).contains("Land"))
            .map(|(n, _)| *n)
            .collect();
        let mut loops: Vec<Loop> = Vec::new();
        let mut looped = skip;
        let mut searched = 0;
        for size in 1..=MAX_PIECES {
            for subset in combinations(&names, size) {
                let readings: Vec<&Reading> = subset.iter().map(|n| &self.deck[n]).collect();
                // a spell, and a way back to hand for it
                let plausible =
                    readings.iter().any(|r| r.spell) && readings.iter().any(|r| r.regrows());
                if !plausible || looped.iter().any(|s| s.iter().all(|c| subset.contains(c))) {
                    continue;
                }
                if searched >= MAX_CONFIGS {
                    return loops;
                }
                searched += 1;
                if let Some(found) = self.search(Played {
                    cards: subset.clone(),
                    readings,
                }) {
                    loops.push(found);
                    looped.push(subset);
                }
            }
        }
        loops
    }

    fn search(&self, play: Played) -> Option<Loop> {
        let start = State {
            objects: play
                .readings
                .iter()
                .map(|r| (if r.spell { HAND } else { BATTLEFIELD }, false, false))
                .collect(),
            mana: 0,
            fresh: 0,
            gain: Push::default(),
            casts: 0,
        };
        let mut seen: FxHashSet<StateKey> = FxHashSet::from_iter([start.key()]);
        let mut queue: VecDeque<(State, usize)> = VecDeque::from([(start.clone(), 0)]);
        while let Some((state, depth)) = queue.pop_front() {
            if depth >= MAX_ACTIONS {
                continue;
            }
            for after in play.actions(&state) {
                if after.objects == start.objects && after.mana >= start.mana && after.casts > 0 {
                    let pieces = play
                        .cards
                        .iter()
                        .zip(&start.objects)
                        .map(|(card, (zone, _, _))| Piece {
                            card: *card,
                            zone,
                            count: 1,
                        })
                        .collect();
                    let finishers = self.finishers(&play);
                    return Some(Loop {
                        pieces,
                        gain: after.gain,
                        sick: vec![],
                        casts: after.casts as f64,
                        finishers,
                    });
                }
                if seen.insert(after.key()) {
                    queue.push_back((after, depth + 1));
                }
            }
        }
        None
    }

    /// The deck's cards that turn unbounded casts into a win: (card, castable free inside the loop).
    fn finishers(&self, play: &Played) -> Vec<(Sym, bool)> {
        self.deck
            .iter()
            .filter(|(_, r)| r.storm || r.damage_per_cast() > 0.0)
            .map(|(name, r)| {
                let mut permissions = play.readings.iter().flat_map(|own| &own.permissions);
                (
                    *name,
                    r.spell && permissions.any(|p| matches(&r.definition, &p.where_)),
                )
            })
            .collect()
    }
}

impl Played<'_> {
    fn actions(&self, state: &State) -> Vec<State> {
        let mut out = Vec::new();
        for (i, reading) in self.readings.iter().enumerate() {
            let (zone, tapped, used) = state.objects[i];
            if zone == HAND && reading.spell {
                if state.mana >= reading.cost {
                    self.cast(state, i, None, reading.cost, &mut out);
                }
                for (j, (there, _, used)) in state.objects.iter().enumerate() {
                    if *there != BATTLEFIELD {
                        continue;
                    }
                    let permit = self.readings[j]
                        .permissions
                        .iter()
                        .find(|p| (!p.once || !used) && matches(&reading.definition, &p.where_));
                    if let Some(permit) = permit {
                        self.cast(state, i, Some((j, permit.once)), 0, &mut out);
                    }
                }
            } else if zone == BATTLEFIELD && !tapped {
                if reading.creature && state.fresh >> i & 1 == 1 {
                    continue;
                }
                for ability in reading
                    .mana
                    .iter()
                    .filter(|a| a.mana <= state.mana && a.taps)
                {
                    let made = ability
                        .branches
                        .iter()
                        .map(|b| b.iter().fold(0.0, |s, e| s + e.amount))
                        .reduce(pymax);
                    let mut after = state.clone();
                    after.objects[i] = (BATTLEFIELD, true, used);
                    after.mana =
                        MAX_MANA.min(state.mana - ability.mana + made.unwrap_or(0.0) as i64);
                    out.push(after);
                }
            }
        }
        out
    }

    /// Cast from hand (CR 601.2), its cast triggers resolve, then it (CR 608.2n: to the graveyard), then the triggers of what
    /// it moved.
    fn cast(
        &self,
        state: &State,
        index: usize,
        permit: Option<(usize, bool)>,
        cost: i64,
        out: &mut Vec<State>,
    ) {
        let mut paid = state.clone();
        paid.objects[index] = (STACK, false, false);
        if let Some((j, once)) = permit {
            paid.objects[j].2 |= once;
        }
        paid.mana -= cost;
        paid.casts += 1;
        let definition = &self.readings[index].definition;
        let triggers: Vec<Vec<Branch>> = (0..self.cards.len())
            .filter(|j| paid.objects[*j].0 == BATTLEFIELD)
            .flat_map(|j| &self.readings[j].on_cast)
            .filter(|(where_, _)| matches(definition, where_))
            .map(|(_, branches)| branches.clone())
            .collect();
        let nothing = vec![vec![]];
        let casts = &self.readings[index].casts;
        let casts = if casts.is_empty() { &nothing } else { casts };
        for combo in product(&triggers) {
            for (triggered, events) in self.run(&paid, &combo.concat()) {
                for branch in casts {
                    for (mut landed, moved) in self.run(&triggered, branch) {
                        if landed.objects[index].0 == STACK {
                            landed.objects[index] = (GRAVEYARD, false, false);
                        }
                        self.stack(&landed, &[&events[..], &moved].concat(), 0, out);
                    }
                }
            }
        }
    }

    fn run(&self, state: &State, steps: &[Act]) -> Vec<(State, Vec<Event>)> {
        let Some((step, rest)) = steps.split_first() else {
            return vec![(state.clone(), vec![])];
        };
        let mut out = Vec::new();
        for (after, events) in self.step(state, step) {
            out.extend(
                self.run(&after, rest)
                    .into_iter()
                    .map(|(last, more)| (last, [&events[..], &more].concat())),
            );
        }
        out
    }

    fn stack(&self, state: &State, events: &[Event], depth: usize, out: &mut Vec<State>) {
        let Some(((enters, index), rest)) = events.split_first().filter(|_| depth < MAX_EVENTS)
        else {
            out.push(state.clone());
            return;
        };
        let reading = self.readings[*index];
        let triggers = if *enters {
            &reading.enters
        } else {
            &reading.leaves
        };
        if triggers.is_empty() {
            return self.stack(state, rest, depth + 1, out);
        }
        for combo in product(triggers) {
            for (after, new) in self.run(state, &combo.concat()) {
                self.stack(&after, &[rest, &new].concat(), depth + 1, out);
            }
        }
    }

    /// (the state after, the events it causes); with no legal object it does nothing.
    fn step(&self, state: &State, step: &Act) -> Vec<(State, Vec<Event>)> {
        let there = |zone: &str, where_: &Ir| {
            (0..self.cards.len())
                .filter(|j| {
                    state.objects[*j].0 == zone && matches(&self.readings[*j].definition, where_)
                })
                .collect::<Vec<usize>>()
        };
        let mut out = Vec::new();
        match step {
            Act::Move {
                kind,
                where_,
                most,
                least,
            } => {
                let found = there(
                    if *kind == Moves::Blink {
                        BATTLEFIELD
                    } else {
                        GRAVEYARD
                    },
                    where_,
                );
                for size in ((*least).max(1)..=(*most).min(found.len() as i64)).rev() {
                    for chosen in combinations(&found, size as usize) {
                        let mut after = state.clone();
                        let mut events: Vec<Event> = Vec::new();
                        for j in &chosen {
                            if *kind == Moves::Blink {
                                after.objects[*j] = (BATTLEFIELD, false, false);
                                after.fresh |= 1 << j;
                                events.push((false, *j));
                            } else {
                                after.objects[*j] = (HAND, false, false);
                            }
                        }
                        if *kind == Moves::Blink {
                            events.extend(chosen.iter().map(|j| (true, *j)));
                        }
                        out.push((after, events));
                    }
                }
                if out.is_empty() {
                    out.push((state.clone(), vec![]));
                }
            }
            Act::Effect(effect) => {
                let mut after = state.clone();
                match effect.kind {
                    Does::Damage => after.gain = after.gain + Push::life(effect.amount),
                    Does::Mana => after.mana = MAX_MANA.min(state.mana + effect.amount as i64),
                    _ => {}
                }
                out.push((after, vec![]));
                if effect.kind == Does::Untap {
                    for j in there(BATTLEFIELD, &effect.where_)
                        .into_iter()
                        .filter(|j| state.objects[*j].1)
                    {
                        let mut after = state.clone();
                        after.objects[j].1 = false;
                        out.push((after, vec![]));
                    }
                }
            }
        }
        out
    }
}

/// The deck's minimal free spell loops.
pub fn find_spell_loops(definitions: &Map<Sym, Ir>, skip: Vec<Vec<Sym>>) -> Vec<Loop> {
    let mut deck: Map<Sym, Reading> = definitions
        .iter()
        .map(|(name, d)| (*name, read(d)))
        .collect();
    deck.sort_unstable_keys();
    SpellLoopFinder { deck }.find(skip)
}
