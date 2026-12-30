//! A creature type chosen as a permanent enters (CR 614.12, 607.2d), the counters it enters with for each creature of that
//! type, and the bonus those counters give the creatures of the type (CR 122.1, 613.4c).
//!
//! A type is a choice of its own only when it takes other creatures than another type does: the types of a side's creatures
//! are grouped by the kinds that have them, and every other type is one choice (`any`), the one of the creatures that are
//! every type (CR 702.73a). The counters are in `typedCounters:side:card:type`: how many there are is fixed as the permanent
//! enters, and the kinds of the type have the bonus as long as it stays, a creature that enters later too.

use super::combat_moves::{dies, to_graveyard};
use super::core::{Builder, card_of, name_of};
use super::tools::{one, some_in, terms_of, tok};
use crate::cards::readers::{controller_of_self, is_type, keyword_abilities};
use crate::kinds::{UNKNOWN_KINDS, in_play_places, lineage, toughness_left};
use crate::net::BIG_GUARD;
use crate::zones::IDLE_ZONES;
use crate::{Arcs, Expr, Guard, Ir, Map, Set, Sym, Transition, ir, least, lin, sym};

/// The choice that stands for every type no creature of the side has printed.
pub const ANY_TYPE: &str = "any";

/// The subtypes of the other card types (CR 205.3g to 205.3j) a creature may have on its line: no creature type.
const NOT_CREATURE_TYPES: [&str; 43] = [
    "Aura",
    "Background",
    "Blood",
    "Bobblehead",
    "Cartouche",
    "Case",
    "Cave",
    "Class",
    "Clue",
    "Contraption",
    "Curse",
    "Desert",
    "Equipment",
    "Food",
    "Forest",
    "Fortification",
    "Gate",
    "Gold",
    "Incubator",
    "Island",
    "Junk",
    "Lair",
    "Lander",
    "Locus",
    "Map",
    "Mine",
    "Mountain",
    "Plains",
    "Planet",
    "Power-Plant",
    "Powerstone",
    "Role",
    "Room",
    "Rune",
    "Saga",
    "Shard",
    "Shrine",
    "Spacecraft",
    "Sphere",
    "Swamp",
    "Tower",
    "Treasure",
    "Vehicle",
];

/// What a permanent of this mechanic does.
#[derive(Clone, Debug, PartialEq)]
pub struct TypedBonus {
    /// The rule that chooses the type.
    pub rule: usize,
    pub counter: Sym,
    /// Whether each counter gives +1 power, and +1 toughness.
    pub power: bool,
    pub toughness: bool,
}

/// The types one choice stands for, and the kinds of the side that have them.
struct Class {
    name: Sym,
    types: Vec<Sym>,
    kinds: Vec<Sym>,
}

/// "Creature of the chosen type", as the choice `chosen` names it.
fn of_chosen_type(where_: &Ir, chosen: &Ir) -> bool {
    let operands = where_.get("operands").items();
    let creature = ir!({"kind": "cardTypeContains", "value": "Creature"});
    where_.kind() == "and"
        && operands.len() == 2
        && operands.contains(&creature)
        && operands
            .iter()
            .any(|o| o.kind() == "chosenCreatureType" && o.get("decisionId") == chosen)
}

/// The mechanic on this card, whole: one creature type chosen as it enters, one counter for each creature its controller has
/// of that type, +1 for each of those counters to the creatures of the type. None when another part of the card reads the
/// type or the counters, or changes them.
pub fn typed_bonus(definition: &Ir) -> Option<TypedBonus> {
    let rules = definition.get("rules");
    let (rule, enters) = rules.items().iter().enumerate().find(|(_, rule)| {
        rule.kind() == "replacementEffect"
            && rule
                .get("decisions")
                .items()
                .iter()
                .any(|d| d.kind() == "chooseCreatureType")
    })?;
    let event = enters.get("event");
    let [choice] = enters.get("decisions").items() else {
        return None;
    };
    let [first, second] = enters.get("replacement").items() else {
        return None;
    };
    let (put, stored) = if first.kind() == "putEnteringCounters" {
        (first, second)
    } else {
        (second, first)
    };
    let (chosen, count) = (choice.get("id"), put.get("count"));
    let counter = put.get("counter").sym()?;
    let yours = |player: &Ir| player.is_null() || controller_of_self(player);
    if event.kind() != "wouldEnterBattlefield"
        || event.get("object").kind() != "self"
        || enters.get("condition").truthy()
        || choice.get("options").truthy()
        || !chosen.truthy()
        || !yours(choice.get("player"))
        || put.kind() != "putEnteringCounters"
        || stored.kind() != "storeDecision"
        || stored.get("decisionId") != chosen
        || count.kind() != "countPermanents"
        || !controller_of_self(count.get("player"))
        || count.get("excludeSource").truthy()
        || !of_chosen_type(count.get("where"), chosen)
        || matches!(counter.as_str(), "+1/+1" | "-1/-1")
        || is_type(definition, "Creature".into())
    {
        return None;
    }
    let each = |rule: &Ir| {
        let [bonus] = rule.get("modifiers").items() else {
            return None;
        };
        let objects = bonus.get("objects");
        // one for each counter on it, or nothing
        let of = |amount: &Ir| match amount.kind() {
            "countCounters"
                if amount.get("object").kind() == "self"
                    && amount.get("counter").sym() == Some(counter) =>
            {
                Some(true)
            }
            "integer" if *amount.get("value") == Ir::Int(0) => Some(false),
            _ => None,
        };
        let while_ = rule.get("activeWhile");
        (rule.kind() == "staticAbility"
            && !rule.get("condition").truthy()
            && (while_.is_null()
                || while_.get("object").kind() == "self"
                    && while_.get("zone").kind() == "battlefield")
            && bonus.kind() == "modifyPowerToughness"
            && objects.kind() == "permanents"
            && controller_of_self(objects.get("controller"))
            && !objects.get("excludeSource").truthy()
            && of_chosen_type(objects.get("where"), chosen))
        .then(|| Some((of(bonus.get("power"))?, of(bonus.get("toughness"))?)))
        .flatten()
    };
    let (power, toughness) = rules.items().iter().find_map(each)?;
    // nothing else reads or changes the type or the counters
    let nodes = rules.walk();
    let asked = nodes
        .iter()
        .filter(|n| n.get("decisionId") == chosen || n.get("id") == chosen);
    let counted = nodes
        .iter()
        .filter(|n| n.get("counter").sym() == Some(counter));
    let read = 1 + usize::from(power) + usize::from(toughness);
    (asked.count() == 4 && counted.count() == read && read > 1).then_some(TypedBonus {
        rule,
        counter,
        power,
        toughness,
    })
}

/// The creature types a card has, and whether it is every one (changeling, CR 702.73a).
fn creature_types(definition: &Ir) -> (Vec<Sym>, bool) {
    let every = keyword_abilities(definition)
        .iter()
        .any(|ability| ability.kind() == "changeling");
    let line = definition.get("typeLine").py_str();
    let front = line.split(" // ").next().unwrap_or_default();
    let mut words = front
        .split_once('—')
        .map_or("", |(_, own)| own)
        .split_whitespace()
        .peekable();
    let mut types = vec![];
    while let Some(word) = words.next() {
        if word == "Time" && words.peek() == Some(&"Lord") {
            words.next();
            types.push("Time Lord".into()); // the only one of two words (CR 205.3m)
        } else if !NOT_CREATURE_TYPES.contains(&word) {
            types.push(word.into());
        }
    }
    (types, every)
}

/// Whether an effect may change the creature types of something (CR 205.1, 613.1d).
fn changes_types(node: &Ir) -> bool {
    let kind = node.kind();
    let given = |keyword: &Ir| keyword.kind() == "changeling" || keyword.text() == "changeling";
    let changes = [
        "add",
        "all",
        "anchor",
        "modify",
        "remove",
        "replace",
        "set",
        "temporary",
    ];
    changes.iter().any(|verb| kind.starts_with(verb))
        && (kind.contains("Subtype") || kind.contains("CreatureType"))
        && kind != "setLandSubtype"
        || kind.starts_with("grant") && node.walk().into_iter().any(given)
        || given(node.get("keyword"))
}

/// Whether an effect may put counters of this name on another permanent, or take them off it.
fn changes_counters(node: &Ir, counter: Sym) -> bool {
    let kind = node.kind();
    if matches!(kind, "proliferate" | "counterPlacement") {
        let named = node.get("counter");
        return !named.truthy() || named.sym() == Some(counter);
    }
    let changes = ["double", "move", "prevent", "put", "remove"];
    let itself = node.get("permanent").or(node.get("object")).kind() == "self";
    let named = node.get("counter");
    changes.iter().any(|verb| kind.starts_with(verb))
        && (kind.contains("Counters") || kind.ends_with("Counter"))
        && !kind.contains("Player")
        && kind != "putEnteringCounters"
        && !itself
        && (!named.truthy() || named.sym() == Some(counter))
}

fn idle(side: Sym, card: Sym) -> [Sym; 3] {
    IDLE_ZONES.map(|zone| sym!("{zone}:{side}:{card}"))
}

impl Builder {
    /// The cards of the mechanic, with their side.
    fn typed_cards(&self) -> Vec<(Sym, Sym, TypedBonus)> {
        let mut found = vec![];
        for side in self.net.players.iter().copied() {
            for (name, definition) in self.definitions.get(&side).into_iter().flatten() {
                found.extend(typed_bonus(definition).map(|typed| (side, *name, typed)));
            }
        }
        found.sort_by_key(|(side, name, _)| (*side, *name));
        found
    }

    /// The choices that differ for a side, `any` the last, and whether the types of a creature of its are not known.
    fn typed_classes(&self, side: Sym) -> (Vec<Class>, bool) {
        let mut unknown = false;
        let mut every: Vec<Sym> = vec![];
        let mut having: Map<Sym, Vec<Sym>> = Map::default();
        for ((q, kind), info) in self.sorted_kinds() {
            if q != side || UNKNOWN_KINDS.contains(&kind.as_str()) {
                continue;
            }
            let definition = self.definition_of(q, kind, &info);
            let vehicle = is_type(&definition, "Vehicle".into());
            if info.animated && !vehicle || !is_type(&definition, "Creature".into()) {
                // a creature for a while: the types an effect gives it are not on its card (a Vehicle is given none)
                unknown |= !vehicle;
                continue;
            }
            let (types, all) = creature_types(&definition);
            if all {
                every.push(kind);
            } else {
                for of in types {
                    let held = having.entry(of).or_default();
                    if !held.contains(&kind) {
                        held.push(kind);
                    }
                }
            }
        }
        let mut types: Vec<(Sym, Vec<Sym>)> = having.into_iter().collect();
        types.sort_unstable();
        let mut out: Vec<Class> = vec![];
        for (of, mut kinds) in types {
            kinds.extend(&every);
            kinds.sort_unstable();
            match out.iter_mut().find(|class| class.kinds == kinds) {
                Some(class) => class.types.push(of),
                None => out.push(Class {
                    name: of,
                    types: vec![of],
                    kinds,
                }),
            }
        }
        out.sort_by_key(|class| (std::cmp::Reverse(class.kinds.len()), class.name));
        out.push(Class {
            name: ANY_TYPE.into(),
            types: vec![ANY_TYPE.into()],
            kinds: every,
        });
        (out, unknown)
    }

    /// When the bonus goes, a creature whose marked damage is now lethal is destroyed (CR 704.5g): a mark (`faded:side`) has
    /// each kind the bonus may reach looked at once. Run once combat exists, before what follows a death is written; no
    /// toughness left is `zero_toughness_dies`.
    pub fn typed_bonus_fades(&mut self) {
        let cards = self.typed_cards();
        let mut sides: Vec<Sym> = cards
            .iter()
            .filter(|(_, _, typed)| typed.toughness)
            .map(|(side, _, _)| *side)
            .collect();
        sides.dedup();
        for side in sides {
            let faded = self.net.place_as(
                sym!("faded:{side}"),
                "event",
                Some(side),
                "a bonus creatures had is gone",
                true,
            );
            let kinds: Set<Sym> = self
                .typed_classes(side)
                .0
                .into_iter()
                .flat_map(|class| class.kinds)
                .collect();
            let mut kinds: Vec<Sym> = kinds.into_iter().collect();
            kinds.sort_unstable();
            for kind in kinds {
                let info = self.net.kinds[&(side, kind)].clone();
                let marked = sym!("dmg:{side}:{kind}");
                if !self.net.has(marked) && !self.net.has(sym!("dmgEach:{side}:{kind}")) {
                    continue; // (nothing damages it)
                }
                let toughness = toughness_left(side, kind, &info);
                for (place, suffix, leaves) in self.whereabouts(side, kind) {
                    let mut inputs = vec![(place, one())];
                    inputs.extend(dies(side));
                    inputs.push((marked, tok(marked)));
                    inputs.extend(leaves);
                    self.net.add(Transition {
                        urgent: true,
                        guards: vec![some_in(faded), Guard::ge(marked, toughness)],
                        inputs,
                        outputs: to_graveyard(side, kind, &info),
                        ..Transition::new(
                            sym!("faded:{side}:{kind}:dies{suffix}"),
                            "die",
                            Some(side),
                            info.card,
                            sym!("{kind} dies of its damage without the bonus"),
                        )
                    });
                }
            }
            // after every death (the lowest priority)
            self.net.add(Transition {
                urgent: true,
                priority: -3,
                guards: vec![some_in(faded)],
                inputs: vec![(faded, tok(faded))],
                ..Transition::new(
                    sym!("faded:{side}:over"),
                    "clear",
                    Some(side),
                    None,
                    "the others live without the bonus",
                )
            });
        }
    }

    /// The choice, the counters and the bonus on every move that puts such a permanent onto the battlefield, one move per
    /// choice, and on every move that takes it off. Run once those moves are all written with what they ask, and before
    /// `marks_leave`, which gives a kind back what the permanents in play give it.
    pub fn typed_counters(&mut self) {
        let cards = self.typed_cards();
        if cards.is_empty() {
            return;
        }
        let everything: Vec<Ir> = self
            .definitions
            .values()
            .flat_map(|cards| cards.values())
            .map(|definition| definition.get("rules").clone())
            .collect();
        let some = |is: &dyn Fn(&Ir) -> bool| {
            let mut nodes = everything.iter().flat_map(Ir::walk);
            nodes.any(|node| node.is_map() && is(node))
        };
        let types_change = some(&changes_types);
        for (side, name, typed) in cards {
            let (classes, unknown) = self.typed_classes(side);
            let copies = self.decks.get(&side).into_iter().flatten();
            let copies = copies.filter(|card| name_of(card) == name).count();
            self.now_reading(side, name, typed.rule as i64);
            for (not_exact, why) in [
                (types_change, "typesChange"),
                (unknown, "animated"),
                (some(&|n| changes_counters(n, typed.counter)), "counters"),
                // which of two has how many counters is not kept
                (copies > 1, "oneOfSeveral"),
            ] {
                if not_exact {
                    self.said(sym!("typedCounters:{why}"));
                }
            }
            self.typed_moves(side, name, &typed, &classes);
            self.reading = None;
        }
        self.typed_bonus_stays();
    }

    fn typed_moves(&mut self, side: Sym, name: Sym, typed: &TypedBonus, classes: &[Class]) {
        // the counters of the ones that chose each class, and the bonuses they are
        let mut pools: Vec<(Option<Sym>, Vec<Sym>)> = vec![];
        let mut told: Map<Sym, Sym> = Map::default();
        for class in classes {
            if class.kinds.is_empty() {
                pools.push((None, vec![])); // (no creature of its has such a type)
                continue;
            }
            let pool = self.rule_place(sym!("typedCounters:{side}:{name}:{}", class.name), side);
            told.extend(class.types.iter().map(|of| (*of, pool)));
            let mut bonuses = vec![];
            for kind in &class.kinds {
                let line = lineage(*kind, &self.net.kinds[&(side, *kind)]);
                if line[1..].iter().any(|parent| class.kinds.contains(parent)) {
                    continue; // a derived kind reads its parents' lasting bonus (`power_of`): not twice
                }
                for (zone, on) in [("boost", typed.power), ("tough", typed.toughness)] {
                    if on {
                        let place = sym!("{zone}:{side}:{kind}");
                        bonuses.push(place);
                        self.typed_pools.entry(place).or_default().push(pool);
                        // (the marking reads it for a kind with no creature there)
                        let holder = sym!("{side}:{kind}");
                        self.net.count_unborn.push((pool, holder, place, 1.0));
                    }
                }
            }
            pools.push((Some(pool), bonuses));
        }
        self.net
            .chosen_types
            .insert((side, name), (typed.counter, told));
        let (here, perms) = (idle(side, name), sym!("perms:{side}"));
        let faded = sym!("faded:{side}");
        for t in self.net.transitions.all() {
            let held = |arcs: &Arcs| arcs.iter().any(|(p, _)| here.contains(p));
            if t.transfers
                .iter()
                .any(|(from, to)| here.contains(to) && !here.contains(from))
            {
                self.said("typedCounters:transfers"); // (many cards at once: no move for each choice)
            }
            let counted = |arcs: &Arcs| arcs.iter().any(|(p, _)| *p == perms);
            if held(&t.inputs) && held(&t.outputs) && counted(&t.inputs) && counted(&t.outputs) {
                self.said("typedCounters:returns"); // (it leaves and is back in one move: no new choice)
            }
            if held(&t.outputs) && !held(&t.inputs) && counted(&t.outputs) {
                for (class, (pool, bonuses)) in classes.iter().zip(&pools) {
                    let mut more: Arcs = vec![];
                    if let Some(pool) = pool {
                        let n = self.typed_count(side, &class.kinds, &t);
                        more.extend([*pool].iter().chain(bonuses).map(|place| (*place, n)));
                    }
                    if class.name == *ANY_TYPE {
                        // the move itself
                        let t = self.at(t.id);
                        t.outputs.extend(more);
                        t.tell("chosenType", class.name);
                        continue;
                    }
                    let mut made = (*t).clone();
                    made.id = sym!("{}~of:{}", t.id, class.name);
                    made.label = sym!("{}, {} chosen", t.label, class.name);
                    made.outputs.extend(more);
                    made.tell("chosenType", class.name);
                    let id = self.net.add(made);
                    self.stands_beside(id, t.id);
                    if t.told("held").truthy() {
                        // the net has every choice, but a spell that waited resolves by the first one (`resolve_held`)
                        self.said("typedCounters:chosenAsItResolves");
                    }
                }
                continue;
            }
            let leaves = self.leaving(&t).into_iter().any(|(q, kind, _)| {
                let info = self.net.kinds.get(&(q, kind));
                q == side && info.map_or(kind, |info| card_of(info, kind)) == name
            });
            if !leaves {
                continue;
            }
            // its counters go with it (CR 122.2), and what they gave
            let listed = self.at(t.id);
            for (pool, bonuses) in &pools {
                let Some(pool) = *pool else { continue };
                listed.inputs.push((pool, tok(pool)));
                let less = lin(0.0, [(-1.0, pool, false)], -BIG_GUARD);
                listed.outputs.extend(bonuses.iter().map(|p| (*p, less)));
                if typed.toughness {
                    listed.outputs.push((faded, least(one(), tok(pool))));
                }
            }
        }
    }

    /// How many creatures of these kinds the side has as `t` puts the permanent there: those `t` itself takes do not count
    /// (a cost), nor those it brings.
    fn typed_count(&self, side: Sym, kinds: &[Sym], t: &Transition) -> Expr {
        let mut places: Vec<Sym> = kinds
            .iter()
            .flat_map(|kind| in_play_places(&self.net, side, *kind))
            .filter(|place| self.net.has(*place))
            .collect();
        places.sort_unstable();
        places.dedup();
        let moved = |arcs: &Arcs| -> f64 {
            let arcs = arcs.iter().filter(|(p, _)| places.contains(p));
            arcs.fold(0.0, |sum, (_, w)| sum + w.constant().unwrap_or(0.0))
        };
        let gone = (moved(&t.inputs) - moved(&t.outputs)).max(0.0);
        lin(-gone, places.iter().map(|p| (1.0, *p, false)), 0.0)
    }

    /// A move made from another one, for another choice, is where that one is listed, before it: what resolves by itself takes
    /// the first (`Live::resolve_held`), and `any` is the last choice.
    fn stands_beside(&mut self, made: Sym, from: Sym) {
        self.same_base(made, from);
        for steps in self.net.resolvers.values_mut() {
            if let Some(at) = steps.iter().position(|step| *step == from) {
                steps.insert(at, made);
            }
        }
        for listed in [&mut self.net.aimless, &mut self.net.needs_stack] {
            if listed.contains(&from) {
                listed.insert(made);
            }
        }
        if let Some(asked) = self.net.asks.get(&from).cloned() {
            self.net.asks.insert(made, asked);
        }
    }

    /// A creature another player gains control of takes its lasting bonuses along, but not this one: it is for the creatures
    /// of the permanent's controller (CR 611.3a).
    fn typed_bonus_stays(&mut self) {
        for t in self.net.transitions.all() {
            let mut less: Arcs = vec![];
            for (place, weight) in &t.outputs {
                let zone = place.parts().0;
                if !matches!(zone, "boost" | "tough") || weight.as_lin().is_none() {
                    continue;
                }
                let carried = terms_of(*weight)
                    .filter(|(_, from, _)| from != place && from.parts().0 == zone)
                    .flat_map(|(c, from, _)| {
                        let pools = self.typed_pools.get(&from).into_iter().flatten();
                        pools.map(move |pool| (-c, *pool, false))
                    })
                    .collect::<Vec<_>>();
                if !carried.is_empty() {
                    less.push((*place, lin(0.0, carried, -BIG_GUARD)));
                }
            }
            if !less.is_empty() {
                self.at(t.id).outputs.extend(less);
            }
        }
    }
}
