//! Cards an effect exiles with time counters and gives suspend (CR 702.62): "exile target creature and put two time
//! counters on it. If it doesn't have suspend, it gains suspend", "copy it, then exile the spell you cast with four time
//! counters on it". Such a card waits as one its owner suspended does: `suspended:side:card:n`, a counter fewer at each of
//! its owner's upkeeps (`Builder::time_counters`), then cast without paying for it (`given_casts`).

use super::core::{Builder, card_of};
use super::tools::{one, rule_at, who};
use crate::cards::readers::{is_type, node_at};
use crate::kinds::owner_of;
use crate::{Arcs, Expr, Ir, Map, Set, Sym, Transition, ir, least, sym};
use std::sync::Arc;

/// A spell exiled by the trigger its own cast fired, its copy left to resolve: `setAside{n}:side:card`, until it leaves the
/// graveyard its cast puts it in for its owner's exile, with n time counters.
const SET_ASIDE: &str = "setAside";

/// A number of counters known from the card alone.
pub fn counters_of(count: &Ir) -> Option<i64> {
    let held = if count.kind() == "integer" {
        count.get("value")
    } else {
        count
    };
    match held {
        Ir::Int(n) if *n >= 1 => Some(*n as i64),
        _ => None,
    }
}

/// The time counters of "whenever you cast your second spell each turn, copy it, then exile the spell you cast with N time
/// counters on it": the trigger's own two effects, on the spell that fired it; None for any other rule.
pub fn sets_aside(rule: &Ir) -> Option<i64> {
    let of_cast = |effect: &Ir| effect.get("object").kind() == "triggeringStackObject";
    let [copied, exiled] = rule.get("effects").items() else {
        return None;
    };
    (rule.kind() == "triggeredAbility"
        && rule.get("event").kind() == "spellCast"
        && matches!(
            rule.get("event").get("player").kind(),
            "controllerOf" | "you"
        )
        && !rule.get("condition").truthy()
        && copied.kind() == "copyStackItem"
        && of_cast(copied)
        && !copied.get("mayChooseNewTargets").truthy()
        && !copied.get("times").truthy()
        && !copied.get("forEachOtherTarget").truthy()
        && exiled.kind() == "suspendStackItem"
        && of_cast(exiled))
    .then(|| counters_of(exiled.get("timeCounters")))
    .flatten()
}

/// The effect at `path` is one of the two of such a trigger.
pub fn in_set_aside(definition: &Ir, path: &str) -> bool {
    rule_at(path).is_some_and(|(_, length)| {
        sets_aside(&node_at(definition.get("rules"), path[..length].into())).is_some()
    })
}

impl Builder {
    /// The cards an effect of these decks may exile with time counters, and the most it puts on each. Run once the creature
    /// kinds are known, before any effect is read: a target's variant asks whether its card is one of them.
    pub fn cards_given_time(&mut self) {
        let (mut exiled, mut aside) = (0, vec![]);
        for side in self.net.players.clone() {
            for (_, definition) in self.sorted_definitions(side) {
                for rule in definition.get("rules").items() {
                    let given = rule.walk().into_iter();
                    exiled = given
                        .filter(|node| node.kind() == "suspendPermanent")
                        .filter_map(|node| counters_of(node.get("timeCounters")))
                        .fold(exiled, i64::max);
                    aside.extend(sets_aside(rule).map(|n| (side, n)));
                }
            }
        }
        if exiled == 0 && aside.is_empty() {
            return;
        }
        let bodies: Set<(Sym, Sym)> = self
            .net
            .kinds
            .iter()
            .filter(|(_, info)| !info.token)
            .map(|((q, kind), info)| (owner_of(*q, *kind), card_of(info, *kind)))
            .collect();
        for side in self.net.players.clone() {
            let cast = aside.iter().filter(|(q, _)| *q == side).map(|(_, n)| *n);
            let cast = cast.max().unwrap_or(0);
            for (card, definition) in self.sorted_definitions(side) {
                // (a land is no spell: it stays in exile, CR 702.62a)
                if is_type(&definition, "Land".into()) || self.is_piece(side, card) {
                    continue;
                }
                let mut most = if bodies.contains(&(side, card)) {
                    exiled
                } else {
                    0
                };
                if one_shot(&definition) {
                    most = most.max(cast);
                }
                if most > 0 {
                    self.given_time.insert((side, card), most);
                }
            }
        }
    }

    /// Those cards are suspended like the cards that have the ability: their places, and the cast once no counter is left
    /// (`given_casts`, which this runs before).
    pub fn given_time_suspends(&mut self) {
        let mut given: Vec<_> = self.given_time.iter().map(|(k, n)| (*k, *n)).collect();
        given.sort();
        for ((side, card), n) in given {
            for left in 1..=n {
                self.rule_place(sym!("suspended:{side}:{card}:{left}"), side);
            }
            let most = self.suspended.entry((side, card)).or_insert(n);
            *most = (*most).max(n);
        }
    }

    /// Where the card of an exiled permanent waits with its time counters; nothing for a card that is never cast.
    pub fn exiled_with_time(&mut self, edge: &Ir, owner: Sym, card: Sym) -> Arcs {
        let counters = counters_of(edge.get("timeCounters"));
        match counters.filter(|_| self.given_time.contains_key(&(owner, card))) {
            Some(n) => {
                let place = self.rule_place(sym!("suspended:{owner}:{card}:{n}"), owner);
                vec![(place, one())]
            }
            None => vec![],
        }
    }

    /// An instant or a sorcery whose cast fires such a trigger: its effects happen once, those of the copy with the same
    /// choices (CR 707.10), and the card goes to exile with its time counters instead of the graveyard. Run once the casts
    /// are made and counted, before the moves that hold a spell on the stack are made of them. What it leaves out is said:
    /// a permanent spell, whose copy is a token (CR 707.10f), and a card that would not go to the graveyard.
    pub fn spells_set_aside(&mut self) {
        let mut watching: Vec<(Sym, Sym, Sym, i64, i64)> = vec![];
        for side in self.net.players.clone() {
            for (name, definition) in self.sorted_definitions(side) {
                for (index, rule) in definition.get("rules").items().iter().enumerate() {
                    if let Some(n) = sets_aside(rule) {
                        let place = sym!("trig:{side}:{name}:{index}");
                        watching.push((place, side, name, index as i64, n));
                    }
                }
            }
        }
        if watching.is_empty() {
            return;
        }
        let mut waiting: Map<Sym, (Sym, Sym, Sym, i64)> = Map::default();
        for (rank, (place, side, name, index, n)) in watching.iter().copied().enumerate() {
            let (mut permanent, mut elsewhere) = (false, false);
            let aside = |t: &Transition| -> Option<(Sym, Sym)> {
                let card = who(t.card);
                let gone = |p: Sym| t.outputs.contains(&(p, one()));
                (gone(sym!("gy:{side}")) && gone(sym!("gy:{side}:{card}")))
                    .then(|| (sym!("{SET_ASIDE}{n}:{side}:{card}"), card))
            };
            let moved = |t: &mut Transition, to: Sym| {
                for (p, w) in &mut t.outputs {
                    if *p == place {
                        // (once, however many of them are in play)
                        (*p, *w) = (to, least(*w, one()));
                    }
                }
            };
            let fires = |t: &Transition| {
                t.is("cast") && t.side == Some(side) && t.outputs.iter().any(|(p, _)| *p == place)
            };
            for t in self.net.transitions.all() {
                if !fires(&t) {
                    continue;
                }
                let spell = self.card_of_move(&t);
                match aside(&t).filter(|(_, card)| {
                    one_shot(&spell) && self.given_time.contains_key(&(side, *card))
                }) {
                    Some((to, card)) => {
                        self.rule_place(to, side);
                        waiting.insert(to, (side, card, name, n));
                        moved(self.at(t.id), to);
                    }
                    None if one_shot(&spell) => elsewhere = true,
                    None => permanent = true,
                }
            }
            // (the untargeted moves the targeted ones were made from: the same places, or they would differ by them)
            for base in self.target_bases.values_mut().filter(|t| fires(t)) {
                if let Some((to, _)) = aside(base).filter(|(to, _)| waiting.contains_key(to)) {
                    moved(Arc::make_mut(base), to);
                }
            }
            self.now_reading(side, name, index);
            if permanent {
                self.said("suspendStackItem:permanentSpell");
            }
            if elsewhere {
                self.said("suspendStackItem:leavesElsewhere");
            }
            let legendary = self
                .card_def(side, name)
                .get("typeLine")
                .text()
                .contains("Legendary");
            if !legendary || watching[..rank].iter().any(|(_, q, ..)| *q == side) {
                self.said("suspendStackItem:several"); // each copies the spell, one alone exiles it
            }
            self.reading = None;
        }
        let mut waiting: Vec<_> = waiting.into_iter().collect();
        waiting.sort_by_key(|(place, _)| *place);
        for (place, (side, card, name, n)) in waiting {
            let exile = self.net.place(sym!("exile:{side}"), "zone", Some(side));
            let timed = self.rule_place(sym!("suspended:{side}:{card}:{n}"), side);
            let taken: [Sym; 3] = [place, sym!("gy:{side}"), sym!("gy:{side}:{card}")];
            let once = |p: Sym| -> (Sym, Expr) { (p, one()) };
            self.net.add(Transition {
                urgent: true,
                inputs: taken.into_iter().map(once).collect(),
                outputs: vec![once(exile), once(timed)],
                provenance: ir!({"card": name, "suspended": true}),
                ..Transition::new(
                    sym!("setAside:{side}:{card}:{n}"),
                    "clear",
                    Some(side),
                    Some(card),
                    sym!("{card} is exiled with {n} time counters"),
                )
            });
        }
    }
}

/// An instant or a sorcery: a spell that leaves no permanent.
fn one_shot(definition: &Ir) -> bool {
    is_type(definition, "Instant".into()) || is_type(definition, "Sorcery".into())
}
