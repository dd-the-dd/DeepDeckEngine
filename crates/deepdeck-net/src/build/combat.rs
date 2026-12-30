//! Port of `petri_build_combat.py`: what cards add to combat and damage.

use super::combat_moves::{dies, gains_life, strike_steps, to_graveyard};
use super::core::{Builder, EachDestroyed, card_of, colored, counters_entered_with, name_of};
use super::flags::{counted_entry, reads_places};
use super::legends::is_legendary;
use super::targets::COLOURS;
use super::tools::{none_in, one, parts, some_in, tag, terms_of, text_of, tok, who};
use crate::cards::card_fields::is_digits;
use crate::cards::cast_profile::card_colors;
use crate::cards::graph::other;
use crate::cards::readers::{counted_value, is_type, kind_matches, mana_value, number, x_entering};
use crate::expr::carried_const;
use crate::kinds::{
    EARTH, LIFE_ON_DAMAGE, PROTECTION, UNKNOWN_KINDS, is_model, lasting, lineage, made_token,
    owner_of, power_of, present, protects, toughness_left, toughness_of,
};
use crate::net::{BIG_GUARD, Op};
use crate::zones::{BATTLEFIELD_ZONES, COMBAT_SCRATCH, IDLE_ZONES, sorcery_window};
use crate::{
    Arcs, Expr, Guard, Ir, Kind, Map, Set, Sym, Transition, constant, ir, least, lin, sym,
};

/// The Auras whose controller gains the damage of the creature they enchant, per kind: (Aura side, Aura, link place).
type Foreign = Map<(Sym, Sym), Vec<(Sym, Sym, Sym)>>;

/// `_fight`: a spell's fight between a chosen creature of its caster's and a chosen creature of another player's: the
/// fixed +X/+Y the spell gives the first (0, 0 if none), and the decision that chooses the first.
pub fn fight(definition: &Ir) -> Option<((f64, f64), Sym)> {
    for rule in definition
        .get("rules")
        .items()
        .iter()
        .filter(|r| r.kind() == "spellAbility")
    {
        let effects = rule.get("effects").items();
        let Some(fight) = effects.iter().find(|e| e.kind() == "fightPermanents") else {
            continue;
        };
        let (first, second) = (fight.get("first"), fight.get("second"));
        if first.kind() != "chosenTarget" || second.kind() != "chosenTarget" {
            continue;
        }
        let mut pump = (0.0, 0.0);
        for e in effects.iter().filter(|e| {
            e.kind() == "modifyPowerToughness" && e.get("object").get("id") == first.get("id")
        }) {
            let (power, toughness) = (e.get("power"), e.get("toughness"));
            if power.kind() == "integer" && toughness.kind() == "integer" {
                pump = (number(power.get("value")), number(toughness.get("value")));
            }
        }
        return Some((pump, text_of(first.get("id"))));
    }
    None
}

/// `_deathtouch_mark`: the damage a fighter marks: its power, and for a deathtouch one the other's toughness too (CR
/// 702.2b).
pub fn deathtouch_mark(dealt: Expr, info: &Kind, toughness: Expr) -> Expr {
    if !info.keywords.has("deathtouch") {
        return dealt;
    }
    let (hit, left) = (
        dealt.as_lin().expect("a sum"),
        toughness.as_lin().expect("a sum"),
    );
    lin(
        hit.constant + left.constant,
        hit.terms.iter().chain(&left.terms).copied(),
        hit.floor,
    )
}

/// `Lin(constant, terms of the sum, floor)`.
fn moved(sum: Expr, by: f64, floor: f64) -> Expr {
    let sum = sum.as_lin().expect("a sum");
    lin(sum.constant + by, sum.terms.iter().copied(), floor)
}
/// `Lin(constant, tuple((-1.0, p, False) for p in places), floor)`.
fn minus(constant: f64, places: impl IntoIterator<Item = Sym>, floor: f64) -> Expr {
    lin(
        constant,
        places.into_iter().map(|p| (-1.0, p, false)),
        floor,
    )
}
/// `place.split(":", 3)[3]`: the blockers of a pair place.
fn blockers_of(pair: Sym) -> &'static str {
    crate::zones::pair_blockers(pair.as_str())
}
/// The blockers of a pair place, in a move's name.
fn blockers_tag(pair: Sym) -> String {
    tagged(blockers_of(pair))
}
/// Part of a place in a move's name (a protection keeps its own mark: `shields` finds it).
fn tagged(text: &str) -> String {
    text.replace(':', "@").replace("protection@", PROTECTION)
}
/// Whether two parts of a place in a row name the side and the kind.
fn names(place: Sym, q: Sym, kind: Sym) -> bool {
    // (a kind may have a `:` of its own: `<kind>+protection:R`)
    let named = format!(":{q}:{kind}");
    place
        .as_str()
        .match_indices(&named)
        .any(|(at, _)| matches!(place.as_bytes().get(at + named.len()), None | Some(b':')))
}
/// One of the kind's blocked attackers leaves (`blockedKind`).
fn unblocked(q: Sym, kind: Sym) -> (Sym, Expr) {
    let blocked = sym!("blockedKind:{q}:{kind}");
    (blocked, least(one(), tok(blocked)))
}

/// Whether "X is 5 or more" holds for the X a spell was cast with; None for another condition, or with no X known.
fn on_x(condition: &Ir, x: Option<f64>) -> Option<bool> {
    let (x, right) = (x?, condition.get("right"));
    if *condition.get("left") != ir!({"decisionId": "xValue", "kind": "decisionResult"})
        || right.kind() != "integer"
    {
        return None;
    }
    let least = number(right.get("value"));
    Some(match condition.get("operator").text() {
        ">=" => x >= least,
        ">" => x > least,
        "<=" => x <= least,
        "<" => x < least,
        _ => return None,
    })
}

impl Builder {
    /// `blocked_attacker_shrinks`: -X/-X that kills an attacking creature kills a blocked one too (CR 704.5f): per such
    /// lethal variant, one per pair place of its kind. Run once combat is made.
    pub fn blocked_attacker_shrinks(&mut self) {
        for t in self.net.transitions.all() {
            if t.told("effect").text() != "modifyPowerToughness" {
                continue;
            }
            if !self.target_bases.contains_key(&t.id) {
                continue;
            }
            if t.told("pumpedKind").truthy() {
                continue; // (it stays in combat, and stays blocked: `blocked_grants`)
            }
            let Some(at) = t.inputs.iter().position(|(p, _)| p.starts_with("atk:")) else {
                continue;
            };
            let (_, q, kind) = parts(t.inputs[at].0);
            let (q, kind) = (Sym::new(q), Sym::new(kind));
            for pair in self.pairs_of(q, kind) {
                let mut variant = (*t).clone();
                variant.id = sym!("{}#blocked:{}", t.id, blockers_of(pair));
                variant.label = sym!("{} (blocked)", t.label);
                variant.inputs[at] = (pair, one());
                variant.inputs.push(unblocked(q, kind));
                variant.tell("blocked", pair);
                let id = self.net.add(variant);
                self.same_base(id, t.id);
            }
        }
    }
    /// The pair places of a kind, sorted.
    fn pairs_of(&self, q: Sym, kind: Sym) -> Vec<Sym> {
        let mut pairs: Vec<Sym> = self
            .net
            .pairs
            .iter()
            .filter(|(_, held)| **held == (q, kind))
            .map(|(pair, _)| *pair)
            .collect();
        pairs.sort();
        pairs
    }

    /// `zero_toughness_dies`: a creature with toughness 0 or less is put into its owner's graveyard (CR 704.5f), as a
    /// state-based check: an urgent move from each place of a kind whose printed toughness is 0 or less, or that a shrink
    /// reaches (`shrunk`, `own_shrinks`), while its bonuses leave it there. The copies of a kind die one at a time, and
    /// each one that died counts in `dying:` until none is left (CR 603.10a).
    pub fn zero_toughness_dies(&mut self) {
        for ((q, kind), info) in self.sorted_kinds() {
            let definition = self.definition_of(q, kind, &info);
            let printed = definition
                .find("toughness")
                .map_or(String::new(), |t| text_of(t).to_string());
            let digits = is_digits(printed.trim_start_matches('-'));
            let shrinks = self.shrunk.contains(&(q, kind))
                || self.own_shrinks.contains(&(q, card_of(&info, kind))) && digits;
            let unknown = UNKNOWN_KINDS.contains(&kind.as_str());
            if shrinks && !unknown && !self.zero_dies_done.contains(&(q, kind)) {
                // toughEot <= -(its body's toughness + its lasting bonuses)
                let bonuses =
                    lasting(q, kind, &info, "tough").map(|t| (-t.coef, t.place, t.harmful));
                let rhs = lin(0.0 - info.toughness, bonuses, -1e9);
                self.zero_dies(q, kind, &info, Guard::le(sym!("toughEot:{q}:{kind}"), rhs));
                self.zero_dies_done.insert((q, kind));
                continue;
            }
            let value: f64 = if digits {
                printed.parse().expect("a number")
            } else {
                1.0
            };
            if unknown || !info.parents.is_empty() || !digits || value > 0.0 {
                continue;
            }
            // tough + toughEot <= -printed; a creature entering with X counters, or counted ones (`counted_entries`), has its toughness read over its kind's
            // (`x_variants`, as a live one's is): tough + toughEot <= -kind's
            let entering = !x_entering(&definition, 10).is_empty()
                || !counters_entered_with(&definition, true).is_empty()
                || counted_entry(&definition)
                    .iter()
                    .any(|(count, _)| reads_places(count))
                || self.net.has(sym!("amassReq:{q}:{kind}"));
            let base = if entering { info.toughness } else { value };
            let left = minus(0.0 - base, [sym!("toughEot:{q}:{kind}")], -1e9);
            self.zero_dies(q, kind, &info, Guard::le(sym!("tough:{q}:{kind}"), left));
        }
    }

    /// `_zero_dies`: the urgent deaths of the copies of `kind` with no toughness (`zero`), one per zone they may be in,
    /// each counted in `dying:` while copies of the kind are left; once none is, the count is cleared.
    pub fn zero_dies(&mut self, q: Sym, kind: Sym, info: &Kind, zero: Guard) {
        let dying = self.net.place_as(
            sym!("dying:{q}:{kind}"),
            "counter",
            Some(q),
            &format!("{kind} dying in this check"),
            true,
        );
        for zone in BATTLEFIELD_ZONES {
            let mut t = Transition::new(
                sym!("zero:{q}:{kind}:dies{}", tag(zone)),
                "die",
                Some(q),
                info.card,
                sym!("{kind} dies with no toughness"),
            );
            t.urgent = true;
            t.guards = vec![zero];
            t.inputs = vec![Self::arc(zone, q, kind)];
            t.inputs.extend(dies(q));
            t.outputs = to_graveyard(q, kind, info);
            t.outputs.push((dying, one()));
            self.net.add(t);
        }
        let others = BATTLEFIELD_ZONES
            .iter()
            .filter(|z| **z != "bf")
            .map(|z| sym!("{z}:{q}:{kind}"));
        let guards = vec![
            some_in(dying),
            Guard::le(sym!("bf:{q}:{kind}"), minus(0.0, others, -1e9)),
        ];
        // an earthbent land that comes back is a new object (CR 400.7): its counters and what they gave are gone with it (one
        // of each land's is in no `tough`, `earthbends`); a lasting bonus written in the same places stays
        let (mut inputs, mut outputs) = (vec![(dying, tok(dying))], vec![]);
        let counters = sym!("ctr:{q}:{kind}");
        if kind.ends_with(EARTH) && self.net.has(counters) {
            inputs.push((counters, tok(counters)));
            let taken = (-1.0, counters, false);
            outputs = vec![
                (sym!("boost:{q}:{kind}"), lin(0.0, [taken], -1e9)),
                (
                    sym!("tough:{q}:{kind}"),
                    lin(0.0, [taken, (1.0, dying, false)], -1e9),
                ),
            ];
        }
        self.net.add(Transition {
            urgent: true,
            guards,
            inputs,
            outputs,
            ..Transition::new(
                sym!("zero:{q}:{kind}:died"),
                "clear",
                Some(q),
                info.card,
                sym!("every {kind} with no toughness died"),
            )
        });
    }

    /// `fights`: a spell that has a creature of its caster's fight a creature of another player's (CR 701.12): one variant
    /// per pair of kinds, both there. Each deals damage equal to its power to the other; the damage is marked on both
    /// kinds with a `fought` token, and a creature whose marked damage reaches its toughness then dies. Run once every
    /// kind is registered.
    pub fn fights(&mut self) {
        let mut fought: Set<(Sym, Sym)> = Set::default();
        let foreign = self.foreign_lifegain();
        for side in [Sym::from("me"), Sym::from("opponent")] {
            let foe = other(side);
            for (name, definition) in self.sorted_definitions(side) {
                let Some((pump, first)) = fight(&definition) else {
                    continue;
                };
                let of = |b: &Self, player: Sym| -> Vec<(Sym, Kind)> {
                    b.sorted_kinds()
                        .into_iter()
                        .filter(|((q, k), _)| *q == player && !UNKNOWN_KINDS.contains(&k.as_str()))
                        .map(|((_, k), info)| (k, info))
                        .collect()
                };
                let (mine, theirs) = (of(self, side), of(self, foe));
                if mine.is_empty() || theirs.is_empty() {
                    continue;
                }
                for t in self
                    .net
                    .transitions
                    .all()
                    .into_iter()
                    .filter(|t| t.is("cast") && t.side == Some(side) && t.card == Some(name))
                {
                    self.net.transitions.remove(t.id);
                    let mut outputs = t.outputs.clone();
                    let pumped = (sym!("powerEot:{side}"), constant(pump.0));
                    if let Some(at) = outputs
                        .iter()
                        .position(|arc| pump.0 != 0.0 && *arc == pumped)
                    {
                        outputs.remove(at); // on the fighter's kind instead
                    }
                    // counters the spell puts on the fighter's target go on the fighter (the same decision): that kind
                    // fights, with them; a variant without them is for the kinds that would not get them
                    let bound = t.told("countersTarget").sym() == Some(first);
                    let on = (bound && t.told("counters").truthy())
                        .then(|| (t.told("countersSide").sym(), t.told("counters").sym()));
                    let unmet: Set<Sym> = if bound {
                        t.told("uncountered").items().iter().map(text_of).collect()
                    } else {
                        Set::default()
                    };
                    let placed = if on.is_some() {
                        t.told("countersPlaced").num().unwrap_or(0.0)
                    } else {
                        0.0
                    };
                    for (a, a_info) in &mine {
                        if on.is_some_and(|on| on != (Some(side), Some(*a)))
                            || unmet.contains(&sym!("{side}:{a}"))
                        {
                            continue;
                        }
                        for (b, b_info) in &theirs {
                            // with its pump and its counters (the counters are put before the fight)
                            let hit_b = lin(
                                a_info.power + pump.0 + placed,
                                power_of(side, *a, a_info)
                                    .as_lin()
                                    .expect("a sum")
                                    .terms
                                    .iter()
                                    .copied(),
                                0.0,
                            );
                            let hit_a = power_of(foe, *b, b_info);
                            let marked_b =
                                deathtouch_mark(hit_b, a_info, toughness_of(foe, *b, b_info));
                            let marked_a =
                                deathtouch_mark(hit_a, b_info, toughness_of(side, *a, a_info));
                            for (a_aura, a_guards) in Self::enchanted_options(&foreign, side, *a) {
                                for (b_aura, b_guards) in Self::enchanted_options(&foreign, foe, *b)
                                {
                                    let suffix: String = [a_aura, b_aura]
                                        .iter()
                                        .flatten()
                                        .map(|(_, aura)| format!("@{aura}"))
                                        .collect();
                                    let mut made = super::tools::variant(
                                        &t,
                                        sym!("{}@fight:{a}:{b}{suffix}", t.id),
                                        sym!("{}: {a} fights {b}", t.label),
                                    );
                                    made.resets = t.resets.clone();
                                    made.guards.extend([present(side, *a), present(foe, *b)]);
                                    made.guards.extend(a_guards.iter().chain(&b_guards));
                                    made.outputs = outputs.clone();
                                    made.outputs.extend([
                                        (sym!("boostEot:{side}:{a}"), carried_const(pump.0)),
                                        (sym!("toughEot:{side}:{a}"), carried_const(pump.1)),
                                        (sym!("dmg:{side}:{a}"), marked_a),
                                        (sym!("dmg:{foe}:{b}"), marked_b),
                                    ]);
                                    let gains = [
                                        gains_life(&a_info.keywords).then_some((side, hit_b)),
                                        gains_life(&b_info.keywords).then_some((foe, hit_a)),
                                        a_aura.map(|(q, _)| (q, hit_b)),
                                        b_aura.map(|(q, _)| (q, hit_a)),
                                    ];
                                    made.outputs.extend(
                                        gains
                                            .into_iter()
                                            .flatten()
                                            .map(|(q, hit)| (sym!("lifeGained:{q}"), hit)),
                                    );
                                    made.outputs.push((
                                        self.rule_place(sym!("fought:{side}:{a}"), side),
                                        one(),
                                    ));
                                    made.outputs.push((
                                        self.rule_place(sym!("fought:{foe}:{b}"), foe),
                                        one(),
                                    ));
                                    made.tell("fight", Ir::list([*a, *b]));
                                    self.net.add(made);
                                }
                            }
                            fought.extend([(side, *a), (foe, *b)]);
                        }
                    }
                }
            }
        }
        fought.sort();
        for (q, kind) in fought {
            // the fight's damage is marked: lethal, the creature dies from the place it is in
            let info = self.net.kinds[&(q, kind)].clone();
            let (mark, marked, toughness) = (
                sym!("fought:{q}:{kind}"),
                sym!("dmg:{q}:{kind}"),
                toughness_left(q, kind, &info),
            );
            for zone in BATTLEFIELD_ZONES {
                let mut inputs = vec![Self::arc(zone, q, kind)];
                inputs.extend(dies(q));
                inputs.extend([(marked, tok(marked)), (mark, tok(mark))]);
                self.net.add(Transition {
                    urgent: true,
                    guards: vec![some_in(mark), Guard::ge(marked, toughness)],
                    inputs,
                    outputs: to_graveyard(q, kind, &info),
                    ..Transition::new(
                        sym!("fought:{q}:{kind}:dies{}", tag(zone)),
                        "die",
                        Some(q),
                        info.card,
                        sym!("{kind} dies of the fight"),
                    )
                });
            }
            self.net.add(Transition {
                urgent: true,
                guards: vec![
                    some_in(mark),
                    Guard::le(marked, moved(toughness, -1.0, -1e9)),
                ],
                inputs: vec![(mark, tok(mark))],
                ..Transition::new(
                    sym!("fought:{q}:{kind}:lives"),
                    "sweep",
                    Some(q),
                    info.card,
                    sym!("{kind} survives the fight"),
                )
            });
        }
    }

    /// `_foreign_lifegain`: the Auras whose controller gains the damage the creature they enchant deals
    /// (`LIFE_ON_DAMAGE`), on another player's creature kinds.
    pub fn foreign_lifegain(&self) -> Foreign {
        let mut out = Foreign::default();
        let mut attached: Vec<Sym> = self
            .attached
            .iter()
            .filter(|(_, a)| {
                a.get("keywords")
                    .items()
                    .iter()
                    .any(|k| k.text() == LIFE_ON_DAMAGE)
            })
            .map(|(key, _)| *key)
            .collect();
        attached.sort();
        for key in attached {
            let Some((side, name)) = key.as_str().split_once(':') else {
                continue;
            };
            let prefix = format!("enchants:{side}:{name}:");
            for place in self.net.places_from(&prefix) {
                let (q, kind) = place.as_str()[prefix.len()..]
                    .split_once(':')
                    .unwrap_or_default();
                if q != side && !kind.is_empty() {
                    out.entry((q.into(), kind.into())).or_default().push((
                        side.into(),
                        name.into(),
                        place,
                    ));
                }
            }
        }
        out
    }

    /// `_enchanted_options`: the creature of a kind a fight takes: one another player's lifegain Aura enchants (that player
    /// gains its damage), or, when one of the kind is not enchanted by any, a plain one.
    pub fn enchanted_options(
        foreign: &Foreign,
        q: Sym,
        kind: Sym,
    ) -> Vec<(Option<(Sym, Sym)>, Vec<Guard>)> {
        let Some(auras) = foreign.get(&(q, kind)) else {
            return vec![(None, vec![])];
        };
        let here = lin(
            -1.0,
            BATTLEFIELD_ZONES
                .iter()
                .map(|zone| (1.0, sym!("{zone}:{q}:{kind}"), false)),
            -1e9,
        );
        let plain = auras
            .iter()
            .map(|(_, _, place)| Guard::le(*place, here))
            .collect();
        [(None, plain)]
            .into_iter()
            .chain(
                auras
                    .iter()
                    .map(|(side, name, place)| (Some((*side, *name)), vec![some_in(*place)])),
            )
            .collect()
    }

    /// `damage_leaves`: damage marked on a creature leaves with it (CR 120.6): once no creature of a kind is left on the
    /// battlefield, the kind's marked damage and its -1/-1 counters are spent. Run after the combat net.
    pub fn damage_leaves(&mut self) {
        let mut pairs: Map<(Sym, Sym), Vec<Sym>> = Map::default();
        for (place, owner) in self.net.pairs.iter() {
            pairs.entry(*owner).or_default().push(*place);
        }
        for ((q, kind), info) in self.sorted_kinds() {
            if UNKNOWN_KINDS.contains(&kind.as_str()) {
                continue;
            }
            let zones = BATTLEFIELD_ZONES
                .iter()
                .chain(&["struck", "done"])
                .filter(|z| **z != "bf")
                .map(|zone| sym!("{zone}:{q}:{kind}"));
            let none_there = Guard::le(
                sym!("bf:{q}:{kind}"),
                minus(
                    0.0,
                    zones.chain(pairs.get(&(q, kind)).into_iter().flatten().copied()),
                    -1e9,
                ),
            );
            let leaves = |place: Sym, label: Sym| Transition {
                urgent: true,
                guards: vec![Guard::ge(place, constant(1e-9)), none_there],
                inputs: vec![(place, tok(place))],
                ..Transition::new(sym!("{place}:leaves"), "clear", Some(q), info.card, label)
            };
            let counters = sym!("mctr:{q}:{kind}");
            if self.net.has(counters) {
                // its -1/-1 counters leave with the last creature of the kind (a new object, CR 400.7)
                self.net.add(leaves(
                    counters,
                    sym!("the counters on {kind} leave with it"),
                ));
            }
            // so does the damage on each creature of the kind, with the last one
            let each = self.rule_place(sym!("dmgEach:{q}:{kind}"), q);
            self.net.add(leaves(
                each,
                sym!("the damage on each {kind} leaves with them"),
            ));
            let marked = sym!("dmg:{q}:{kind}");
            if self.net.has(marked) {
                self.net
                    .add(leaves(marked, sym!("the damage on {kind} leaves with it")));
            }
        }
    }

    /// Where a creature of these kinds of `side`'s may be; for the kinds of a card that is a creature only for a while, the
    /// card's own places too: it is the same object when it no longer is one.
    fn places_of(&self, side: Sym, kinds: &[Sym], pairs: &Map<(Sym, Sym), Vec<Sym>>) -> Vec<Sym> {
        let mut out: Vec<Sym> = vec![];
        for kind in kinds {
            let zones = BATTLEFIELD_ZONES.iter().chain(&["struck", "done"]);
            out.extend(zones.map(|zone| sym!("{zone}:{side}:{kind}")));
            let info = self.net.kinds.get(&(side, *kind));
            let card = info.map_or(*kind, |info| card_of(info, *kind));
            if !kind.starts_with("stolen:") && !self.net.kinds.contains_key(&(side, card)) {
                out.extend(IDLE_ZONES.map(|zone| sym!("{zone}:{side}:{card}")));
            }
            out.extend(pairs.get(&(side, *kind)).into_iter().flatten());
        }
        let mut seen: Set<Sym> = Set::default();
        out.retain(|p| self.net.has(*p) && seen.insert(*p));
        out
    }

    /// What the permanents in play give a bonus place all the time (an anthem on a kind), whether a creature of the kind is
    /// there or not: what the reader puts there too. None when a static's amount reads the board.
    fn given_always(&self, place: Sym, pairs: &Map<(Sym, Sym), Vec<Sym>>) -> Option<Expr> {
        let mut terms: Vec<(f64, Sym, bool)> = vec![];
        for (key, held) in self.net.cards.iter() {
            let (side, card) = key.as_str().split_once(':')?;
            let (side, card) = (Sym::from(side), Sym::from(card));
            for (_, weight) in held.presence.iter().filter(|(p, _)| *p == place) {
                let amount = weight.constant()?;
                let mut kinds: Vec<Sym> = self
                    .net
                    .kinds
                    .iter()
                    .filter(|((q, kind), info)| *q == side && card_of(info, *kind) == card)
                    .map(|((_, kind), _)| *kind)
                    .collect();
                let mut there = self.places_of(side, &kinds, pairs);
                if !kinds.contains(&card) {
                    kinds.push(card);
                    there.extend(IDLE_ZONES.map(|zone| sym!("{zone}:{side}:{card}")));
                    there.sort_unstable();
                    there.dedup();
                    there.retain(|p| self.net.has(*p));
                }
                terms.extend(there.into_iter().map(|p| (amount, p, false)));
            }
            for (on, _, arcs) in held.gated.iter().chain(&held.own_size) {
                for (_, weight) in arcs.iter().filter(|(p, _)| *p == place) {
                    terms.push((weight.constant()?, *on, false));
                }
            }
        }
        Some(lin(0.0, terms, -1e9))
    }

    /// `marks_leave`: a creature back on the battlefield, or another one of its name, is a new object (CR 400.7): its
    /// counters and its bonuses go with the last creature of its kind, and what the permanents in play give the kind stays.
    /// A creature exiled and returned at once leaves no moment without one: a mark (`anew:`) says it is new. Of several
    /// creatures of a kind, which one has the marks is not kept: they stay with those left (`marks:oneOfSeveral`). Run once
    /// every bonus, counter and arrival is written.
    pub fn marks_leave(&mut self) {
        const SIZE: [&str; 4] = ["boost", "tough", "boostEot", "toughEot"];
        const LITTLE: f64 = 1e-9;
        let all = self.sorted_kinds();
        let mut pairs: Map<(Sym, Sym), Vec<Sym>> = Map::default();
        for (place, owner) in self.net.pairs.iter() {
            pairs.entry(*owner).or_default().push(*place);
        }
        let mut nobody: Map<(Sym, Sym), Guard> = Map::default();
        let mut roots: Map<(Sym, Sym), Vec<Sym>> = Map::default();
        for ((q, kind), info) in &all {
            if !UNKNOWN_KINDS.contains(&kind.as_str()) {
                let root = *lineage(*kind, info).last().expect("the kind itself");
                roots.entry((*q, root)).or_default().push(*kind);
            }
        }
        let empty = |places: &[Sym]| {
            let others = places[1..].iter().copied();
            Guard::le(places[0], minus(0.0, others, -BIG_GUARD))
        };
        for ((q, kind), info) in &all {
            let (q, kind) = (*q, *kind);
            if UNKNOWN_KINDS.contains(&kind.as_str()) {
                continue;
            }
            let own = self.places_of(q, &[kind], &pairs);
            if own.is_empty() {
                continue;
            }
            for counter in ["ctr", "mctr"] {
                let place = sym!("{counter}:{q}:{kind}");
                let id = sym!("{place}:leaves");
                if self.net.has(place) && self.net.transitions.listed(id).is_none() {
                    self.net.add(Transition {
                        urgent: true,
                        priority: -1,
                        guards: vec![Guard::ge(place, constant(LITTLE)), empty(&own)],
                        inputs: vec![(place, tok(place))],
                        ..Transition::new(
                            id,
                            "clear",
                            Some(q),
                            info.card,
                            sym!("the counters on {kind} leave with it"),
                        )
                    });
                }
            }
            let mut sizes: Vec<(Sym, Expr)> = vec![];
            for place in SIZE.map(|zone| sym!("{zone}:{q}:{kind}")) {
                if !self.net.has(place) {
                    continue;
                }
                match self.given_always(place, &pairs) {
                    Some(stays) => sizes.push((place, stays)),
                    None => self.said("marks:staticReadsTheBoard"),
                }
            }
            if sizes.is_empty() {
                continue;
            }
            let root = *lineage(kind, info).last().expect("the kind itself");
            let line = &roots[&(q, root)];
            // what stays and so much more, less what is there
            let beyond = |stays: Expr, more: f64, less: Option<Sym>| {
                let constant = stays.as_lin().expect("a sum").constant;
                let held = less.map(|p| (-1.0, p, false));
                lin(constant + more, terms_of(stays).chain(held), -BIG_GUARD)
            };
            let clears = |id: Sym, guards: Vec<Guard>, sizes: &[(Sym, Expr)]| Transition {
                urgent: true,
                priority: -1,
                guards,
                resets: sizes.iter().map(|(p, _)| *p).collect(),
                outputs: sizes
                    .iter()
                    .filter(|(_, w)| w.constant() != Some(0.0))
                    .copied()
                    .collect(),
                ..Transition::new(
                    id,
                    "clear",
                    Some(q),
                    info.card,
                    sym!("what {kind} had leaves with it"),
                )
            };
            if kind.contains(PROTECTION) {
                // a state of a creature given a protection, written on demand from a model (`shields`): one place a move, and
                // no creature of the card in any state
                let nobody = *nobody
                    .entry((q, root))
                    .or_insert_with(|| empty(&self.places_of(q, line, &pairs)));
                for (place, stays) in sizes {
                    for (how, off) in [
                        ("more", Guard::ge(place, beyond(stays, LITTLE, None))),
                        ("less", Guard::le(place, beyond(stays, -LITTLE, None))),
                    ] {
                        let id = sym!("{place}:leaves:{how}");
                        let mut t = clears(id, vec![off, nobody], &[(place, stays)]);
                        t.outputs = vec![(place, stays)]; // (nothing too: it names the state the move is about)
                        self.net.add(t);
                    }
                }
                continue;
            }
            // a derived kind reads its parents' bonuses: they stay while one is there
            let held: Vec<Sym> = line
                .iter()
                .copied()
                .filter(|k| lineage(*k, &self.net.kinds[&(q, *k)]).contains(&kind))
                .collect();
            let mut there = self.places_of(q, &held, &pairs);
            if self.net.has(sym!("delveReq:{q}@{kind}")) {
                there.push(self.rule_place(sym!("stack:{q}"), q)); // (what it exiles may count before it is there)
            }
            // one of them is not what it should be: none is there, so the first place holds 0, at least the least of
            // "a little less than how far off" of each
            let off = sizes
                .iter()
                .flat_map(|(place, stays)| {
                    let more = beyond(*stays, LITTLE, Some(*place));
                    let sum = stays.as_lin().expect("a sum");
                    let less = lin(
                        LITTLE - sum.constant,
                        terms_of(*stays)
                            .map(|(c, p, h)| (-c, p, h))
                            .chain([(1.0, *place, false)]),
                        -BIG_GUARD,
                    );
                    [more, less]
                })
                .reduce(least)
                .expect("a size");
            let guards = vec![empty(&there), Guard::ge(there[0], off)];
            let t = clears(sym!("size:{q}:{kind}:leaves"), guards, &sizes);
            self.net.add(t);
        }
        // which of several creatures of a kind has the marks is not kept: said when a player may have several
        let several = all.iter().any(|((q, kind), info)| {
            let card = card_of(info, *kind);
            let marked = |zone: &&str| self.net.has(sym!("{zone}:{q}:{kind}"));
            let copies = || {
                let listed = self.decks.get(q).into_iter().flatten();
                listed.filter(|c| name_of(c) == card).count()
            };
            !UNKNOWN_KINDS.contains(&kind.as_str())
                && ["ctr", "mctr", "boostEot", "toughEot"].iter().any(marked)
                && !is_legendary(&self.card_def(*q, card))
                && (info.token || copies() > 1)
        });
        if several {
            self.said("marks:oneOfSeveral");
        }
        for anew in self.net.places_from("anew:") {
            let (_, side, card) = parts(anew);
            let (side, card) = (Sym::from(side), Sym::from(card));
            let Some(line) = roots.get(&(side, card)) else {
                continue;
            };
            let there = self.places_of(side, line, &pairs);
            let with = Some(sym!("anewWith:{side}:{card}")).filter(|p| self.net.has(*p));
            let mut resets: Vec<Sym> = with.into_iter().collect();
            let mut outputs: Arcs = vec![];
            for kind in line {
                for zone in [
                    "ctr", "mctr", "dmg", "dmgEach", "wilt", "boostEot", "toughEot",
                ] {
                    resets.push(sym!("{zone}:{side}:{kind}"));
                }
                for zone in ["boost", "tough"] {
                    let place = sym!("{zone}:{side}:{kind}");
                    if !self.net.has(place) {
                        continue;
                    }
                    let Some(stays) = self.given_always(place, &pairs) else {
                        self.said("marks:staticReadsTheBoard");
                        continue;
                    };
                    resets.push(place);
                    if stays.constant() != Some(0.0) {
                        outputs.push((place, stays));
                    }
                    if let Some(with) = with.filter(|_| *kind == card) {
                        outputs.push((place, tok(with)));
                    }
                }
            }
            // the counters it enters with by itself are on it again: its kind's size already counts them
            let definition = self.card_def(side, card);
            let mut own: Arcs = vec![];
            for (counter, n) in counters_entered_with(&definition, false) {
                let place = sym!("pctr:{side}:{card}:{counter}");
                own.push((self.net.place(place, "counter", Some(side)), constant(n)));
            }
            for (counter, n) in counters_entered_with(&definition, true) {
                let zone = if counter == "+1/+1" { "ctr" } else { "mctr" };
                own.push((
                    self.rule_place(sym!("{zone}:{side}:{card}"), side),
                    constant(n),
                ));
            }
            let plus = sym!("ctr:{side}:{card}");
            if let Some(with) = with {
                let n: f64 = own
                    .iter()
                    .filter(|(p, _)| *p == plus)
                    .filter_map(|(_, w)| w.constant())
                    .sum();
                outputs.extend(own.iter().filter(|(p, _)| *p != plus).copied());
                outputs.push((plus, lin(n, [(1.0, with, false)], 0.0)));
            } else {
                outputs.extend(own.iter().copied());
            }
            resets.extend(self.net.places_from(&format!("pctr:{side}:{card}:")));
            resets.retain(|p| self.net.has(*p));
            let others = || there[1..].iter().map(|p| (-1.0, *p, false));
            let base = |how: &str| Transition {
                urgent: true,
                priority: 1,
                inputs: vec![(anew, tok(anew))],
                ..Transition::new(
                    sym!("{anew}:{how}"),
                    "clear",
                    Some(side),
                    Some(card),
                    sym!("{card} is a new object"),
                )
            };
            self.net.add(Transition {
                guards: vec![
                    some_in(anew),
                    Guard::le(there[0], lin(1.0, others(), -BIG_GUARD)),
                ],
                resets,
                outputs,
                ..base("alone")
            });
            self.net.add(Transition {
                guards: vec![
                    some_in(anew),
                    Guard::ge(there[0], lin(2.0, others(), -BIG_GUARD)),
                ],
                resets: with.into_iter().collect(),
                outputs: own,
                ..base("others")
            });
        }
    }

    /// `destroy_each` (CR 701.7): every creature of each kind the filter accepts and every copy of each other permanent
    /// card it accepts, on each side it reaches, goes to its owner's graveyard at once, the counts falling with them. A
    /// one-mode spell with such a destroy in more than one mode: one move per mode.
    pub fn destroy_each(&mut self) {
        for t in self.net.transitions.all() {
            let pending: Vec<(Sym, EachDestroyed)> = t
                .outputs
                .iter()
                .filter_map(|(p, _)| Some((*p, self.each_destroys.get(p)?.clone())))
                .collect();
            if pending.is_empty() {
                continue;
            }
            let mut modes: Vec<Option<Sym>> = pending
                .iter()
                .map(|(_, (_, _, mode, _))| *mode)
                .filter(Option::is_some)
                .collect();
            modes.sort();
            modes.dedup();
            if t.told("mode").truthy() || modes.is_empty() {
                modes = vec![None];
            }
            self.net.transitions.remove(t.id);
            for mode in modes {
                let chosen: Vec<&EachDestroyed> = pending
                    .iter()
                    .filter(|(_, (_, _, m, _))| mode.is_none() || m.is_none() || *m == mode)
                    .map(|(_, d)| d)
                    .collect();
                let mut variant = (*t).clone();
                variant
                    .outputs
                    .retain(|(p, _)| !pending.iter().any(|(q, _)| p == q));
                if let Some(mode) = mode {
                    variant.id = sym!("{}#{mode}", t.id);
                    if !mode.is_empty() {
                        variant.tell("mode", mode);
                    }
                }
                if let Some((counter, where_)) = chosen
                    .iter()
                    .find_map(|(_, where_, ..)| counted_value(where_))
                {
                    self.destroy_each_of_value(&variant, &chosen[0].0, counter, &where_);
                    continue;
                }
                for (mut case, destroyed) in self.destroy_cases(variant, &chosen) {
                    for (sides, where_, ..) in destroyed {
                        self.destroy_each_arcs(&mut case, sides, where_, None);
                    }
                    self.net.add(case);
                }
            }
        }
    }

    /// The destructions of a move behind a condition of the board ("if you gained life this turn, destroy all creatures
    /// instead"): one move where it holds and one where it does not (CR 608.2c), each with what it destroys. X is known as the
    /// spell is cast. A condition the net does not read is reported, and what is behind it is not destroyed.
    fn destroy_cases<'a>(
        &mut self,
        t: Transition,
        each: &[&'a EachDestroyed],
    ) -> Vec<(Transition, Vec<&'a EachDestroyed>)> {
        let mut asked: Map<String, (Ir, i64)> = Map::default();
        for (condition, _, index) in each.iter().filter_map(|e| e.3.as_ref()) {
            asked
                .entry(condition.repr())
                .or_insert_with(|| (condition.clone(), *index));
        }
        let (side, card, x) = (who(t.side), who(t.card), t.told("x").num());
        let mut cases = vec![(
            t,
            each.iter()
                .copied()
                .filter(|e| e.3.is_none())
                .collect::<Vec<_>>(),
        )];
        for (key, (condition, index)) in asked {
            let when = |wanted: bool| -> Vec<&'a EachDestroyed> {
                each.iter()
                    .copied()
                    .filter(|e| {
                        e.3.as_ref()
                            .is_some_and(|(c, holds, _)| *holds == wanted && c.repr() == key)
                    })
                    .collect()
            };
            if let Some(known) = on_x(&condition, x) {
                cases
                    .iter_mut()
                    .for_each(|(_, held)| held.extend(when(known)));
                continue;
            }
            let Some((holds, fails)) = self.condition_read(&condition, side, card, index) else {
                self.said(sym!(
                    "destroyEach:condition:{}",
                    condition.get("kind").py_str()
                ));
                continue;
            };
            cases = cases
                .into_iter()
                .flat_map(|(case, held)| {
                    [("", true, &holds), ("@else", false, &fails)].map(|(tag, wanted, guards)| {
                        let mut split = Transition {
                            id: sym!("{}{tag}", case.id),
                            ..case.clone()
                        };
                        split.guards.extend(guards.iter().copied());
                        (split, held.iter().copied().chain(when(wanted)).collect())
                    })
                })
                .collect();
        }
        cases
    }

    /// `_destroy_each_of_value`: "Destroy each nonland permanent with mana value equal to the number of charge counters on
    /// this": one move per mana value a permanent of either deck has.
    pub fn destroy_each_of_value(
        &mut self,
        t: &Transition,
        sides: &[Sym],
        counter: Sym,
        where_: &Ir,
    ) {
        let counters = self.net.place(
            sym!("pctr:{}:{}:{counter}", who(t.side), who(t.card)),
            "counter",
            t.side,
        );
        let mut values = vec![0.0];
        for definition in sides
            .iter()
            .filter_map(|q| self.definitions.get(q))
            .flat_map(|cards| cards.values())
        {
            if !is_type(definition, "Instant".into())
                && !is_type(definition, "Sorcery".into())
                && self.matches(definition, where_)
            {
                values.push(mana_value(definition));
            }
        }
        values.sort_by(f64::total_cmp);
        values.dedup();
        for value in values {
            let mut variant = t.clone();
            // (`{value:g}`)
            variant.id = sym!("{}:mv{value}", t.id);
            variant.guards.extend([
                Guard::ge(counters, constant(value)),
                Guard::le(counters, constant(value)),
            ]);
            variant.tell("manaValue", value);
            self.destroy_each_arcs(&mut variant, sides, where_, Some(value));
            self.net.add(variant);
        }
    }

    /// `_destroy_each_arcs`: the permanents the filter `where_` accepts leave (those of mana value `value` alone, when
    /// given).
    pub fn destroy_each_arcs(
        &self,
        t: &mut Transition,
        sides: &[Sym],
        where_: &Ir,
        value: Option<f64>,
    ) {
        for q in sides.iter().copied() {
            let mut gone: Map<Sym, Vec<Sym>> = Map::default(); // count place -> the places that leave
            let mut cards: Set<Sym> = Set::default();
            for ((k_side, kind), info) in self.sorted_kinds() {
                // a token a card makes with no kind of its own (`token:card:i`) is a creature token, not its maker
                let made = kind.starts_with("token:");
                if k_side != q || UNKNOWN_KINDS.contains(&kind.as_str()) {
                    continue;
                }
                let definition = if made {
                    made_token()
                } else {
                    self.definition_of(q, kind, &info)
                };
                if definition.is_null() || !self.kind_accepts(Some(&definition), &info, where_)
                    || value.is_some_and(|value| if made || info.token { 0.0 } else { mana_value(&definition) } != value)
                {
                    continue;
                }
                for zone in BATTLEFIELD_ZONES {
                    let place = sym!("{zone}:{q}:{kind}");
                    if !self.net.has(place) {
                        continue;
                    }
                    gone.entry("creatures".into()).or_default().push(place);
                    if made || info.token || !info.card_copy {
                        t.resets.push(place);
                        let mut tokens = t.told("destroysTokens").items().to_vec();
                        tokens.push(place.into());
                        t.tell("destroysTokens", Ir::list(tokens));
                        if !made && !info.token {
                            // a face-down card: one more in the graveyard, no name known
                            let count = sym!("gy:{}", owner_of(q, kind));
                            gone.entry(count).or_default().push(place);
                        }
                    } else {
                        let owner = owner_of(q, kind);
                        gone.entry(sym!("gy:{owner}")).or_default().push(place);
                        t.transfers
                            .push((place, sym!("gy:{owner}:{}", who(info.card))));
                    }
                }
                t.resets.push(sym!("dmg:{q}:{kind}"));
                if !made {
                    cards.insert(who(info.card));
                }
            }
            for (card, definition) in self.sorted_definitions(q) {
                let is = |card_type: &str| is_type(&definition, card_type.into());
                if cards.contains(&card)
                    || is("Creature")
                    || is("Instant")
                    || is("Sorcery")
                    || !self.matches(&definition, where_)
                    || value.is_some_and(|value| mana_value(&definition) != value)
                {
                    continue;
                }
                let there: Vec<Sym> = ["bf", "tapped"]
                    .iter()
                    .map(|zone| sym!("{zone}:{q}:{card}"))
                    .filter(|p| self.net.has(*p))
                    .collect();
                for place in &there {
                    gone.entry(sym!("gy:{q}")).or_default().push(*place);
                    t.transfers.push((*place, sym!("gy:{q}:{card}")));
                    for (card_type, count) in [("Land", "lands"), ("Artifact", "artifacts")] {
                        if is(card_type) {
                            gone.entry(count.into()).or_default().push(*place);
                        }
                    }
                }
                // a destroyed Aura's links stay: `auras_leave` sees it gone and undoes its bonus
                gone.entry("noncreature".into()).or_default().extend(there);
            }
            // what the move itself takes (its source, sacrificed to pay for it) is gone before
            let taken: Map<Sym, f64> = t
                .inputs
                .iter()
                .map(|(p, w)| (*p, w.constant().unwrap_or(0.0)))
                .collect();
            let counts: Vec<(Sym, Expr)> = gone
                .into_iter()
                .filter(|(_, places)| !places.is_empty())
                .map(|(key, places)| {
                    let before: f64 = places.iter().filter_map(|p| taken.get(p)).sum();
                    (
                        key,
                        lin(
                            0.0 - before,
                            places.into_iter().map(|p| (1.0, p, false)),
                            0.0,
                        ),
                    )
                })
                .collect();
            if counts.is_empty() {
                continue;
            }
            let (mut before, mut terms) = (0.0, vec![]);
            for part in ["creatures", "noncreature"] {
                if let Some((_, w)) = counts.iter().find(|(key, _)| key == part) {
                    before += w.as_lin().expect("a sum").constant;
                    terms.extend(terms_of(*w));
                }
            }
            t.inputs.push((sym!("perms:{q}"), lin(before, terms, 0.0)));
            t.inputs.extend(
                counts
                    .iter()
                    .filter(|(key, _)| matches!(key.as_str(), "creatures" | "lands" | "artifacts"))
                    .map(|(key, w)| (sym!("{key}:{q}"), *w)),
            );
            t.outputs.extend(
                counts
                    .iter()
                    .filter(|(key, _)| key.starts_with("gy:"))
                    .copied(),
            );
        }
    }

    /// `_same_object_moved`: whether a creature leaving kind `a` for kind `b` is the same object changing kind: moved along
    /// its lineage (either way), or a change of control to or from a stolen kind.
    pub fn same_object_moved(&self, a: (Sym, Sym), b: (Sym, Sym)) -> bool {
        let (Some(first), Some(second)) = (self.net.kinds.get(&a), self.net.kinds.get(&b)) else {
            return false;
        };
        if a == b
            || first.card.is_none()
            || first.card != second.card
            || [a.1, b.1]
                .iter()
                .any(|k| UNKNOWN_KINDS.contains(&k.as_str()))
        {
            return false;
        }
        if self.shed_kinds.contains(&(a, b)) {
            return true; // an Aura fell off it
        }
        if a.0 == b.0 {
            return lineage(b.1, second).contains(&a.1) || lineage(a.1, first).contains(&b.1);
        }
        a.1.starts_with("stolen:") != b.1.starts_with("stolen:")
    }

    /// `marks_follow`: a creature that changes kind stays the same object (CR 613): its damage (`dmg`, `wilt`) and its
    /// counters (`ctr`, `mctr`) leave its old kind for its new one. A move of one creature (arcs) takes the damage one
    /// creature of the old kind can hold alive, at most its toughness less 1 (CR 704.5g), and its share of the damage on
    /// each (`dmgEach`) as its own; a move of every creature of a kind (transfers) takes all of it. Run once every move is
    /// made.
    pub fn marks_follow(&mut self) {
        let pairs = self.net.pairs.clone();
        let kind_of = |place: Sym| -> Option<(Sym, Sym)> {
            if let Some(attacker) = pairs.get(&place) {
                return Some(*attacker); // a blocked attacker
            }
            let (zone, q, kind) = parts(place);
            ((place.on_battlefield() || matches!(zone, "struck" | "done")) && place.colons() >= 2)
                .then(|| (q.into(), kind.into()))
        };
        // the same as text (no name is looked up)
        let seat_of = |place: Sym| -> Option<(&'static str, &'static str)> {
            if let Some((q, kind)) = pairs.get(&place) {
                return Some((q.as_str(), kind.as_str()));
            }
            let (zone, q, kind) = parts(place);
            ((place.on_battlefield() || matches!(zone, "struck" | "done")) && place.colons() >= 2)
                .then_some((q, kind))
        };
        for t in self.net.transitions.all() {
            if t.is("die") {
                continue;
            }
            if t.transfers.is_empty() && t.told(crate::shields::GIVES).is_null() {
                // nothing taken, nothing put, or one kind taken and put back: no creature changes kind
                let mut taken = t.inputs.iter().filter_map(|(p, _)| seat_of(*p));
                let mut put = t.outputs.iter().filter_map(|(p, _)| seat_of(*p));
                let (Some(one), Some(back)) = (taken.next(), put.next()) else {
                    continue;
                };
                if one == back && taken.chain(put).all(|k| k == one) {
                    continue;
                }
            }
            let taken: Set<(Sym, Sym)> = t.inputs.iter().filter_map(|(p, _)| kind_of(*p)).collect();
            let put: Set<(Sym, Sym)> = t.outputs.iter().filter_map(|(p, _)| kind_of(*p)).collect();
            if (taken.is_empty() || put.is_empty()) && t.transfers.is_empty() {
                continue; // (nothing changes kind)
            }
            let touched: Set<Sym> = t
                .inputs
                .iter()
                .chain(&t.outputs)
                .map(|(p, _)| *p)
                .chain(t.resets.iter().copied())
                .chain(t.transfers.iter().flat_map(|(a, b)| [*a, *b]))
                .collect();
            let (mut inputs, mut outputs, mut transfers): (Arcs, Arcs, Vec<(Sym, Sym)>) =
                (vec![], vec![], vec![]);
            // how many of each kind come (more than leave), so that a creature that only taps to pay is not the one that
            // changes kind
            let more = |k: &(Sym, Sym)| -> f64 {
                let count = |arcs: &Arcs| -> f64 {
                    arcs.iter()
                        .filter(|(p, _)| kind_of(*p) == Some(*k))
                        .map(|(_, w)| w.constant().unwrap_or(1.0))
                        .sum()
                };
                count(&t.outputs) - count(&t.inputs)
            };
            // one more protection for a creature in a model kind: its state changes, not its kind (`shields`)
            let again: Option<(Sym, Sym)> = taken
                .iter()
                .find(|k| {
                    !t.told(crate::shields::GIVES).is_null()
                        && t.told("kind").sym() == Some(k.1)
                        && put.contains(*k)
                        && self.net.kinds.get(*k).is_some_and(is_model)
                })
                .copied();
            let mut paired: Set<(Sym, Sym)> = Set::default();
            for a in &taken {
                let b = if again == Some(*a) {
                    Some(*a)
                } else if more(a) < 0.0 {
                    put.iter()
                        .find(|k| {
                            more(k) > 0.0 && !paired.contains(*k) && self.same_object_moved(*a, **k)
                        })
                        .copied()
                } else {
                    None
                };
                let Some(b) = b else { continue };
                paired.insert(b);
                let ((q, kind), (to_q, to_kind)) = (*a, b);
                let (marked, carried_to) = (sym!("dmg:{q}:{kind}"), sym!("dmg:{to_q}:{to_kind}"));
                if touched.contains(&marked) || touched.contains(&carried_to) {
                    continue;
                }
                let alive = moved(toughness_of(q, kind, &self.net.kinds[a]), -1.0, 0.0);
                for (place, to_place) in [
                    (marked, carried_to),
                    (sym!("wilt:{q}:{kind}"), sym!("wilt:{to_q}:{to_kind}")),
                ] {
                    if self.net.has(place) {
                        let weight = least(tok(place), alive);
                        self.place_like(place, to_place, to_q);
                        inputs.push((place, weight));
                        outputs.push((to_place, weight));
                    }
                }
                let each = sym!("dmgEach:{q}:{kind}");
                if self.net.has(each) && !touched.contains(&each) {
                    // its share of the damage on each creature of the kind goes with it as damage on it alone; the others
                    // of the kind keep theirs (`dmgEach` stays). Bounded with what `dmg` carries: at most its toughness
                    // less 1 in all
                    let left = lin(
                        alive.as_lin().expect("a sum").constant,
                        terms_of(alive).chain([(-1.0, marked, false)]),
                        0.0,
                    );
                    self.place_like(marked, carried_to, to_q);
                    outputs.push((carried_to, least(tok(each), left)));
                }
                for counter in ["ctr", "mctr", "indestEot"] {
                    let (place, to_place) = (
                        sym!("{counter}:{q}:{kind}"),
                        sym!("{counter}:{to_q}:{to_kind}"),
                    );
                    if self.net.has(place)
                        && !touched.contains(&place)
                        && !touched.contains(&to_place)
                    {
                        self.rule_place(to_place, to_q);
                        inputs.push((place, tok(place)));
                        outputs.push((to_place, tok(place)));
                    }
                }
            }
            let mut followed: Map<(Sym, Sym), (Sym, Sym)> = Map::default();
            for (source, target) in &t.transfers {
                if let (Some(left), Some(entered)) = (kind_of(*source), kind_of(*target))
                    && self.same_object_moved(left, entered)
                {
                    followed.entry(left).or_insert(entered);
                }
            }
            for ((q, kind), (to_q, to_kind)) in followed {
                for mark in ["dmg", "dmgEach", "wilt", "ctr", "mctr"] {
                    let (place, to_place) =
                        (sym!("{mark}:{q}:{kind}"), sym!("{mark}:{to_q}:{to_kind}"));
                    if self.net.has(place)
                        && !t.transfers.iter().any(|(p, _)| *p == place)
                        && !t.resets.contains(&place)
                    {
                        self.place_like(place, to_place, to_q);
                        transfers.push((place, to_place));
                    }
                }
            }
            if !inputs.is_empty() || !outputs.is_empty() || !transfers.is_empty() {
                let t = self.at(t.id);
                t.inputs.extend(inputs);
                t.outputs.extend(outputs);
                t.transfers.extend(transfers);
            }
        }
    }
    /// `to` as a place of the kind `place` is ("rule" when the net has none).
    fn place_like(&mut self, place: Sym, to: Sym, side: Sym) {
        let kind = self
            .net
            .places
            .get(&place)
            .map_or("rule", |held| held.kind.as_str());
        self.net.place(to, kind, Some(side));
    }

    /// `sweeps`: damage to each creature a filter accepts (CR 120.3): the pending amount of a move (`swept:side:card:n`)
    /// goes to each creature kind of that side that the filter accepts, as `swept:side:kind`. The fates are added once
    /// combat exists (`sweep_fates`).
    pub fn sweeps(&mut self) {
        let mut spread: Set<(Sym, Sym)> = Set::default();
        for t in self.net.transitions.all() {
            if !t
                .outputs
                .iter()
                .any(|(p, _)| self.sweep_filters.contains_key(p))
            {
                continue;
            }
            let (pending, mut kept): (Arcs, Arcs) = t
                .outputs
                .iter()
                .copied()
                .partition(|(p, _)| self.sweep_filters.contains_key(p));
            let known = t.side.is_some() && t.card.is_some();
            let colors = match (t.side, t.card) {
                (Some(side), Some(card)) => card_colors(&self.card_def(side, card)),
                _ => Set::default(),
            };
            for (place, weight) in pending {
                let (q, where_) = (Sym::new(parts(place).1), self.sweep_filters[&place].clone());
                for ((side, kind), info) in self.sorted_kinds() {
                    if side != q || UNKNOWN_KINDS.contains(&kind.as_str()) {
                        continue;
                    }
                    if known && protects(&info.keywords, colors.iter().map(|c| c.as_str())) {
                        continue; // its damage is prevented (CR 702.16e)
                    }
                    let card = card_of(&info, kind);
                    let definition = self
                        .defined(q, card)
                        .filter(|d| d.truthy())
                        .or_else(|| self.defined(other(q), card));
                    if !definition.is_some_and(|d| {
                        let d = colored(d, &info);
                        kind_matches(&d, &info.keywords, &where_, &|d, w| self.matches(d, w))
                    }) {
                        continue;
                    }
                    kept.push((self.rule_place(sym!("swept:{q}:{kind}"), q), weight));
                    spread.insert((q, kind));
                }
            }
            // (a model kind takes it but for the creatures protected from one of these: `shields`)
            let modeled = kept
                .iter()
                .any(|(p, _)| p.starts_with("swept:") && p.contains(crate::kinds::ANY));
            let t = self.at(t.id);
            t.outputs = kept;
            if modeled {
                // (a source whose colours are not known: nothing is protected from it)
                let from = if known {
                    crate::shields::letters(&colors)
                } else {
                    "".into()
                };
                t.tell(crate::shields::SWEEPS, from);
            }
        }
        spread.sort();
        self.swept_kinds = spread.into_iter().collect();
    }

    /// `sweep_fates`: the fates of the damage a sweep marks on each kind (`sweeps`): a creature of the kind takes it
    /// wherever it is on the battlefield: a battlefield zone, an unblocked attacker between or after its strikes, or a
    /// blocked attacker in its pair place (CR 506.4). Run once combat exists.
    pub fn sweep_fates(&mut self) {
        for (q, kind) in self.swept_kinds.clone() {
            let info = self.net.kinds[&(q, kind)].clone();
            let (swept, marked) = (sym!("swept:{q}:{kind}"), sym!("dmg:{q}:{kind}"));
            let each = self.rule_place(sym!("dmgEach:{q}:{kind}"), q);
            let toughness = toughness_left(q, kind, &info);
            let whole = toughness.as_lin().expect("a sum").constant;
            let under = moved(toughness, -1.0, -1e9); // the amount, not lethal alone
            let rest = |by: f64| {
                lin(
                    whole + by,
                    terms_of(toughness).chain([(-1.0, swept, false)]),
                    -1e9,
                )
            };
            let mut wheres: Vec<(Sym, String, Arcs)> = BATTLEFIELD_ZONES
                .iter()
                .map(|zone| (sym!("{zone}:{q}:{kind}"), tag(zone), vec![]))
                .collect();
            wheres.extend(
                ["struck", "done"]
                    .iter()
                    .map(|zone| (sym!("{zone}:{q}:{kind}"), format!("@{zone}"), vec![]))
                    .filter(|(place, _, _)| self.net.has(*place)),
            );
            wheres.extend(self.pairs_of(q, kind).into_iter().map(|pair| {
                (
                    pair,
                    format!("@blocked:{}", blockers_of(pair)),
                    vec![unblocked(q, kind)],
                )
            }));
            let some = Guard::ge(swept, constant(1e-9));
            let clear = |how: &str, kind_of: &str, label: Sym| Transition {
                urgent: true,
                ..Transition::new(
                    sym!("swept:{q}:{kind}:{how}"),
                    kind_of,
                    Some(q),
                    info.card,
                    label,
                )
            };
            for (place, suffix, leaves) in &wheres {
                // the amount stays for the others once the creature with the kind's damage died
                for (fate, guards) in [
                    ("dies", vec![Guard::ge(swept, toughness), some]),
                    (
                        "finished",
                        vec![Guard::le(swept, under), some, Guard::ge(marked, rest(0.0))],
                    ),
                ] {
                    let mut inputs = vec![(*place, one())];
                    inputs.extend(dies(q));
                    inputs.push((marked, tok(marked)));
                    inputs.extend(leaves.iter().copied());
                    let t = clear(
                        &format!("{fate}{suffix}"),
                        "die",
                        sym!("{kind} dies of the damage to each creature"),
                    );
                    self.net.add(Transition {
                        guards,
                        inputs,
                        outputs: to_graveyard(q, kind, &info),
                        ..t
                    });
                }
            }
            let gone = |n: f64| {
                minus(
                    n,
                    wheres
                        .iter()
                        .filter(|(_, suffix, _)| !suffix.is_empty())
                        .map(|(place, _, _)| *place),
                    -1e9,
                )
            };
            let here = sym!("bf:{q}:{kind}");
            self.net.add(Transition {
                guards: vec![
                    Guard::le(swept, under),
                    some,
                    Guard::le(marked, rest(-1.0)),
                    Guard::ge(here, gone(1.0)),
                ],
                inputs: vec![(swept, tok(swept))],
                outputs: vec![(each, tok(swept))],
                ..clear("marked", "sweep", sym!("{kind} survives the damage"))
            });
            self.net.add(Transition {
                guards: vec![some, Guard::le(here, gone(0.0))],
                inputs: vec![(swept, tok(swept))],
                ..clear("spent", "sweep", sym!("no {kind} left to take the damage"))
            });
        }
    }

    /// `blocked_grants`: a keyword until end of turn, or +X/+Y on it alone (`pumpedKind`), on an attacker once it is blocked:
    /// it stays blocked (CR 509.1h). Each grant made on an attacker gets a variant per block pair of the kind, which moves the pair to the derived kind's pair with the same
    /// blockers, and the attacker's combat bookkeeping with it. That bookkeeping is shared by the kind's blocked
    /// attackers, so with two of one kind blocked it moves with the first; a pair the derived kind has no place for gets
    /// no variant (flying given to an attacker blocked by a creature that cannot block one with flying): it is said. Run right after the combat net.
    /// The same for the colours given to an attacker, between its strikes and after them too, and for a blocker
    /// (`coloured_blockers`).
    pub fn blocked_grants(&mut self) {
        let mut places: Vec<Sym> = self
            .net
            .places
            .keys()
            .copied()
            .filter(|p| COMBAT_SCRATCH.contains(&parts(*p).0) || parts(*p).0 == "pair")
            .collect();
        places.sort();
        // per `{side}:{kind}` their names go on with after the prefix, those places in order: what follows it
        let mut named: Map<&'static str, Vec<(Sym, &'static str)>> = Map::default();
        for place in &places {
            let tail = place.as_str().split_once(':').map_or("", |(_, tail)| tail);
            let ends = tail.match_indices(':').map(|(at, _)| at);
            for at in ends.chain([tail.len()]) {
                named
                    .entry(&tail[..at])
                    .or_default()
                    .push((*place, &tail[at..]));
            }
        }
        for t in self.net.transitions.all() {
            let coloured = t.told(COLOURS).truthy();
            let grown = t.told("pumpedKind").truthy() || coloured;
            let from = |p: &Sym| p.starts_with("atk:").then(|| Sym::new(parts(*p).2));
            let kind = if grown {
                t.inputs.iter().find_map(|(p, _)| from(p))
            } else {
                t.told("kind").sym().filter(|_| t.told("grant").truthy())
            };
            let Some(kind) = kind else {
                continue;
            };
            let stem = t.id.as_str().strip_suffix("@atk");
            let Some(stem) = stem.or(grown.then_some(t.id.as_str())) else {
                continue;
            };
            let attacking = t
                .inputs
                .iter()
                .map(|(p, _)| *p)
                .find(|p| p.starts_with("atk:") && kind == *parts(*p).2);
            let ending = t
                .outputs
                .iter()
                .map(|(p, _)| *p)
                .find(|p| p.starts_with("atk:") && (coloured || Some(*p) != attacking))
                // one more protection for a model kind: the kind stays (`shields`)
                .or(attacking.filter(|_| !t.told(crate::shields::GIVES).is_null()));
            let (Some(attacking), Some(ending)) = (attacking, ending) else {
                continue;
            };
            let (_, q, derived) = parts(ending);
            let base = format!("{q}:{kind}");
            let of_base = named.get(base.as_str()).map_or(&[][..], Vec::as_slice);
            if coloured {
                let twice = strike_steps(&self.net.kinds[&(Sym::new(q), kind)].keywords).len() > 1;
                for zone in ["struck", "done"].iter().skip(usize::from(!twice)) {
                    let mut variant = super::tools::variant(
                        &t,
                        sym!("{stem}@{zone}"),
                        sym!("{} ({zone})", t.label),
                    );
                    variant.resets = t.resets.clone();
                    variant.transfers = t.transfers.clone();
                    let moved = |arcs: &mut Arcs, from: Sym, to: Sym| {
                        arcs.iter_mut()
                            .filter(|(p, _)| *p == from)
                            .for_each(|arc| arc.0 = to);
                    };
                    moved(&mut variant.inputs, attacking, sym!("{zone}:{base}"));
                    moved(&mut variant.outputs, ending, sym!("{zone}:{q}:{derived}"));
                    let id = self.net.add(variant);
                    if self.target_bases.contains_key(&t.id) {
                        self.same_base(id, t.id);
                    }
                }
            }
            for (pair, ends) in of_base {
                let Some(rest) = ends.strip_prefix(':').filter(|_| pair.starts_with("pair:"))
                else {
                    continue;
                };
                let moved = sym!("pair:{q}:{derived}:{rest}");
                if !self.net.has(moved) {
                    self.said("blockedGrants:noSuchPair");
                    continue;
                }
                let mut variant = super::tools::variant(
                    &t,
                    sym!("{stem}@blocked@{}", tagged(rest)),
                    sym!("{} (blocked)", t.label),
                );
                variant.resets = t.resets.clone();
                variant.transfers = t.transfers.clone();
                for (place, ends) in of_base.iter().filter(|_| ending != attacking) {
                    let prefix = parts(*place).0;
                    if matches!(prefix, "pair" | "blockedKind") {
                        continue;
                    }
                    let after = ends.strip_prefix(':').unwrap_or("");
                    if matches!(prefix, "owedA" | "owedB")
                        && !(after == rest
                            || after
                                .strip_prefix(rest)
                                .is_some_and(|more| more.starts_with(':')))
                    {
                        continue; // another pair's strikes
                    }
                    let target = sym!("{prefix}:{q}:{derived}{ends}");
                    if self.net.has(target) {
                        variant.transfers.push((*place, target));
                    }
                }
                variant.inputs.retain(|(p, _)| *p != attacking);
                variant
                    .inputs
                    .extend([(*pair, one()), (sym!("blockedKind:{base}"), one())]);
                variant.outputs.retain(|(p, _)| *p != ending);
                variant
                    .outputs
                    .extend([(moved, one()), (sym!("blockedKind:{q}:{derived}"), one())]);
                variant.tell("blocked", rest);
                let id = self.net.add(variant);
                if self.target_bases.contains_key(&t.id) {
                    self.same_base(id, t.id);
                }
            }
        }
        self.coloured_blockers();
    }

    /// `coloured_blockers`: a blocker given other colours blocks the same attacker (CR 509.1h): a variant per pair it may be
    /// in, and per attacker it helps to block, which moves the pair to the one of its new kind, its strikes left and its
    /// share of the damage with it. The move itself is left for a blocker whose attacker is gone. A block the net has no
    /// place for is said.
    fn coloured_blockers(&mut self) {
        let half = |place: Sym| lin(0.0, [(0.5, place, false)], 0.0);
        for t in self.net.transitions.all() {
            if !t.told(COLOURS).truthy() {
                continue;
            }
            let blocking = |arcs: &Arcs| {
                let mut there = arcs.iter().map(|(p, _)| *p);
                there.find(|p| p.starts_with("blocking:"))
            };
            let (Some(from), Some(to)) = (blocking(&t.inputs), blocking(&t.outputs)) else {
                continue;
            };
            if from == to {
                continue; // (nothing of the block changes)
            }
            let (_, q, kind) = parts(from);
            let (_, _, into) = parts(to);
            let p = other(q);
            let strikes = |b: &Self, side: &str, kind: &str| {
                let info = &b.net.kinds[&(Sym::new(side), Sym::new(kind))];
                constant(strike_steps(&info.keywords).len() as f64)
            };
            let mine = strikes(self, q, kind);
            // per block: its name, the place it is held in, and the arcs that move: from, to, how many
            type Moved = Vec<(Sym, Sym, Expr)>;
            let mut blocks: Vec<(String, Sym, Option<Moved>)> = vec![];
            let mut pairs: Vec<(Sym, Sym)> = (self.net.pairs.iter())
                .filter(|(_, (side, _))| *side == *p)
                .map(|(pair, (_, a))| (*pair, *a))
                .collect();
            pairs.sort();
            for (pair, a) in pairs {
                let front = format!("pair:{p}:{a}:{q}:");
                let Some(label) = pair.as_str().strip_prefix(&front) else {
                    continue;
                };
                // alone, or one of two (menace)
                let known = |k: &str| self.net.kinds.contains_key(&(Sym::new(q), Sym::new(k)));
                let beside = if label == kind {
                    None
                } else {
                    let first = label.strip_prefix(kind).and_then(|l| l.strip_prefix('+'));
                    let second = label.strip_suffix(kind).and_then(|l| l.strip_suffix('+'));
                    let whole = known(label);
                    let Some(other) = first.or(second).filter(|k| known(k) && !whole) else {
                        continue;
                    };
                    Some(other)
                };
                let labels = match beside {
                    None => vec![into.to_string()],
                    Some(other) => vec![format!("{into}+{other}"), format!("{other}+{into}")],
                };
                let place = |zone: &str, label: &str| sym!("{zone}:{p}:{a}:{q}:{label}");
                let new = labels
                    .iter()
                    .find(|label| self.net.has(place("pair", label)));
                let moved = new.map(|new| {
                    let mut moved: Moved = vec![
                        (pair, place("pair", new), one()),
                        (
                            place("owedA", label),
                            place("owedA", new),
                            strikes(self, p, &a),
                        ),
                        (place("firstB", kind), place("firstB", into), one()),
                    ];
                    let owed = place("owedB", &format!("{label}:{kind}"));
                    let after = |k: &str| place("owedB", &format!("{new}:{k}"));
                    if beside == Some(kind) {
                        // (two of the kind: each has half of the strikes left)
                        moved.push((owed, after(into), half(owed)));
                        moved.push((owed, after(kind), half(owed)));
                    } else {
                        moved.push((owed, after(into), mine));
                        if let Some(other) = beside {
                            let theirs = place("owedB", &format!("{label}:{other}"));
                            moved.push((theirs, after(other), strikes(self, q, other)));
                        }
                    }
                    moved.extend(self.shares_of(p, &a, q, kind, into));
                    moved
                });
                blocks.push((blockers_tag(pair) + "@" + &tagged(&a), pair, moved));
            }
            let attackers: Vec<Sym> = (self.sorted_kinds().into_iter())
                .filter(|((side, _), _)| *side == *p)
                .map(|((_, a), _)| a)
                .collect();
            for a in attackers {
                let [help, helps] = [kind, into].map(|b| sym!("help:{p}:{a}:{q}:{b}"));
                if !self.net.has(help) {
                    continue;
                }
                let moved = self.net.has(helps).then(|| {
                    let [owed, owes] = [kind, into].map(|b| sym!("owedH:{p}:{a}:{q}:{b}"));
                    let mut moved: Moved = vec![(help, helps, one()), (owed, owes, mine)];
                    moved.extend(self.shares_of(p, &a, q, kind, into));
                    moved
                });
                blocks.push((format!("help@{}", tagged(&a)), help, moved));
            }
            let Some((_, first, _)) = blocks.first() else {
                continue;
            };
            let rest = blocks[1..].iter().map(|(_, held, _)| (-1.0, *held, false));
            let nothing = Guard::le(*first, lin(0.0, rest, -BIG_GUARD));
            for (how, _, moved) in &blocks {
                let Some(moved) = moved else {
                    self.said("colour:noSuchBlock");
                    continue;
                };
                let mut variant = super::tools::variant(
                    &t,
                    sym!("{}@{how}", t.id),
                    sym!("{} (blocking)", t.label),
                );
                (variant.resets, variant.transfers) = (t.resets.clone(), t.transfers.clone());
                for (from, to, n) in moved {
                    let n = if n.constant() == Some(1.0) && from.starts_with("pair:")
                        || from.starts_with("help:")
                    {
                        *n
                    } else {
                        least(*n, tok(*from))
                    };
                    variant.inputs.push((*from, n));
                    variant.outputs.push((*to, n));
                }
                let id = self.net.add(variant);
                if self.target_bases.contains_key(&t.id) {
                    self.same_base(id, t.id);
                }
            }
            self.at(t.id).guards.push(nothing);
        }
    }

    /// What a blocker of `kind` has of the damage an attacker divides, to be moved to its new kind: its share assigned, and
    /// the damage marked as the step began.
    fn shares_of(
        &self,
        p: &str,
        a: &str,
        q: &str,
        kind: &str,
        into: &str,
    ) -> Vec<(Sym, Sym, Expr)> {
        let mut moved: Vec<(Sym, Sym, Expr)> = [
            ("assigned", ""),
            ("takeLethal", ":firstStrikeDamage"),
            ("takeLethal", ":combatDamage"),
            ("takeRest", ":firstStrikeDamage"),
            ("takeRest", ":combatDamage"),
        ]
        .map(|(zone, step)| {
            let at = |b: &str| sym!("{zone}:{p}:{a}:{q}:{b}{step}");
            (at(kind), at(into), one())
        })
        .to_vec();
        moved.extend(["marked", "carried"].map(|zone| {
            let at = |b: &str| sym!("{zone}:{p}:{q}:{b}");
            (at(kind), at(into), tok(at(kind)))
        }));
        moved.retain(|(from, to, _)| self.net.has(*from) && self.net.has(*to));
        moved
    }

    /// The combat places that name a creature kind.
    fn combat_places(&self, q: Sym, kind: Sym) -> Vec<Sym> {
        let scratch = |p: Sym| COMBAT_SCRATCH.contains(&parts(p).0) || parts(p).0 == "pair";
        self.net
            .places
            .keys()
            .copied()
            .filter(|p| scratch(*p) && names(*p, q, kind))
            .collect()
    }

    /// `regenerations`: destruction of a creature whose kind has a regeneration shield (CR 701.15b): the shield is used up
    /// and the creature stays, tapped, its damage removed and out of combat; a plain destruction of that kind waits for no
    /// shield. Read on targeted destroy moves; run once combat exists.
    pub fn regenerations(&mut self) {
        let shielded: Set<(Sym, Sym)> = self
            .net
            .places
            .keys()
            .filter(|p| p.starts_with("shield:"))
            .map(|p| parts(*p))
            .map(|(_, q, kind)| (q.into(), kind.into()))
            .collect();
        if shielded.is_empty() {
            return;
        }
        // a blocked attacker sits in its pair place: a shield may go on it there too
        for t in self.net.transitions.all() {
            let Some(kind) = t.told("shield").sym() else {
                continue;
            };
            let Some(stem) = t.id.as_str().strip_suffix("@atk") else {
                continue;
            };
            let attacking = t
                .reads
                .iter()
                .map(|(p, _)| *p)
                .find(|p| p.starts_with("atk:") && kind == *parts(*p).2);
            let Some(attacking) = attacking else { continue };
            let front = format!("pair:{}:{kind}:", parts(attacking).1);
            let pairs: Vec<Sym> = self
                .net
                .places
                .keys()
                .copied()
                .filter(|p| p.starts_with(&front))
                .collect();
            for place in pairs {
                let mut variant = (*t).clone();
                variant.id = sym!("{stem}@{}", blockers_tag(place));
                variant
                    .reads
                    .iter_mut()
                    .filter(|(p, _)| *p == attacking)
                    .for_each(|arc| arc.0 = place);
                self.net.add(variant);
            }
        }
        let mut done: Set<(Sym, Sym, Sym)> = Set::default();
        for t in self.net.transitions.all() {
            if t.told("effect").text() != "destroyPermanent" {
                continue;
            }
            let (Some(kind), Some(base)) = (t.told("target").sym(), self.base_of(t.id)) else {
                continue;
            };
            let q = t
                .inputs
                .iter()
                .map(|(p, _)| parts(*p))
                .find(|(zone, _, k)| BATTLEFIELD_ZONES.contains(zone) && kind == **k);
            let Some(q) = q
                .map(|(_, q, _)| Sym::new(q))
                .filter(|q| shielded.contains(&(*q, kind)))
            else {
                continue;
            };
            let shield = sym!("shield:{q}:{kind}");
            self.at(t.id).guards.push(none_in(shield));
            if !done.insert((base.id, q, kind)) {
                continue;
            }
            let out = self.combat_places(q, kind);
            // where the creature is: a battlefield zone, or a blocked attacker's pair place
            let front = format!("pair:{q}:{kind}:");
            let mut wheres: Vec<(String, Sym)> = BATTLEFIELD_ZONES
                .iter()
                .map(|zone| (zone.to_string(), sym!("{zone}:{q}:{kind}")))
                .collect();
            wheres.extend(
                out.iter()
                    .filter(|p| p.starts_with(&front))
                    .map(|p| (blockers_tag(*p), *p)),
            );
            for (zone, place) in wheres {
                let mut made = super::tools::variant(
                    &base,
                    sym!("{}@{kind}:regenerated{}", base.id, tag(&zone)),
                    sym!("{} -> {kind} (regenerates)", base.label),
                );
                made.inputs.extend([(shield, one()), (place, one())]);
                made.outputs.push((sym!("tapped:{q}:{kind}"), one()));
                made.resets = base.resets.clone();
                made.resets.push(sym!("dmg:{q}:{kind}"));
                if !IDLE_ZONES.contains(&zone.as_str()) {
                    made.resets.extend(&out);
                }
                made.transfers = base.transfers.clone();
                if place.starts_with("pair:") {
                    // the attacker leaves combat: its blocker no longer blocks and returns to the battlefield, untapped
                    // (the Engine's reading)
                    let blocker = blockers_of(place);
                    made.transfers
                        .push((sym!("blocking:{blocker}"), sym!("bf:{blocker}")));
                }
                made.provenance = t.provenance.with("regenerated", true);
                let id = self.net.add(made);
                self.same_base(id, t.id);
            }
        }
    }

    /// `_regenerate`: `t` where a regeneration shield replaces the creature's destruction (CR 701.15b): the shield is used,
    /// the creature (taken from `where_`) stays, tapped, its damage removed and out of combat, instead of dying.
    pub fn regenerate(&self, t: &Transition, q: Sym, kind: Sym, where_: Sym) -> Transition {
        let doom = sym!("doom:{q}:{kind}");
        let mut made = t.clone();
        made.id = sym!("{}#regenerated", t.id);
        made.label = sym!("{} (regenerates)", t.label);
        made.inputs
            .retain(|(p, _)| *p == where_ || *p == doom || p.starts_with("blockedKind:"));
        made.inputs.push((sym!("shield:{q}:{kind}"), one()));
        made.outputs = vec![(sym!("tapped:{q}:{kind}"), one())];
        made.guards.retain(|g| !g.place.starts_with("shield:"));
        made.resets.push(sym!("dmg:{q}:{kind}"));
        if !IDLE_ZONES.contains(&parts(where_).0) {
            made.resets.extend(self.combat_places(q, kind));
        }
        made.tell("regenerated", kind);
        made
    }

    /// `damage_regenerations`: a creature that dies of lethal damage (CR 704.5g) is destroyed: a regeneration shield on its
    /// kind replaces that, the damage removed.
    pub fn damage_regenerations(&mut self) {
        for t in self.net.transitions.all() {
            if !t.is("die") || !t.urgent {
                continue;
            }
            let Some(marked) = t
                .inputs
                .iter()
                .map(|(p, _)| *p)
                .find(|p| p.starts_with("dmg:"))
            else {
                continue;
            };
            let (_, q, kind) = parts(marked);
            let (q, kind) = (Sym::new(q), Sym::new(kind));
            let shield = sym!("shield:{q}:{kind}");
            let there = |p: Sym| {
                let zone = parts(p).0;
                (zone == "pair" || BATTLEFIELD_ZONES.contains(&zone))
                    && p.as_str()[zone.len()..]
                        .strip_prefix(&*format!(":{q}:{kind}"))
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
            };
            let where_ = t.inputs.iter().map(|(p, _)| *p).find(|p| there(*p));
            let Some(where_) = where_.filter(|_| self.net.has(shield)) else {
                continue;
            };
            self.at(t.id).guards.push(none_in(shield));
            let made = self.regenerate(&t, q, kind, where_);
            self.net.add(made);
        }
    }

    /// `dooms`: a pending destruction (`doom:side:kind`, a `DESTROYS_DAMAGED` strike): once the combat damage and its
    /// deaths are done, the creature hit is destroyed (a shield regenerates it); one already gone owes nothing.
    pub fn dooms(&mut self) {
        for place in self.net.places_from("doom:") {
            let (_, q, kind) = parts(place);
            let (q, kind) = (Sym::new(q), Sym::new(kind));
            let Some(info) = self.net.kinds.get(&(q, kind)).cloned() else {
                continue;
            };
            let shield = sym!("shield:{q}:{kind}");
            let shielded = self.net.has(shield);
            let front = format!("pair:{q}:{kind}:");
            let mut wheres: Vec<Sym> = BATTLEFIELD_ZONES
                .iter()
                .map(|zone| sym!("{zone}:{q}:{kind}"))
                .collect();
            wheres.extend(
                self.net
                    .places
                    .keys()
                    .copied()
                    .filter(|p| p.starts_with(&front)),
            );
            for where_ in wheres.iter().copied() {
                let mut inputs = vec![(place, one()), (where_, one())];
                let at = if where_.starts_with("pair:") {
                    inputs.push(unblocked(q, kind));
                    format!("pair:{}", blockers_of(where_))
                } else {
                    parts(where_).0.to_string()
                };
                inputs.extend(dies(q));
                let destroyed = Transition {
                    urgent: true,
                    priority: -1,
                    inputs,
                    guards: if shielded {
                        vec![none_in(shield)]
                    } else {
                        vec![]
                    },
                    outputs: to_graveyard(q, kind, &info),
                    provenance: ir!({"card": kind, "doom": true}),
                    ..Transition::new(
                        sym!("{place}@{at}"),
                        "die",
                        Some(q),
                        info.card,
                        sym!("{kind} is destroyed (the damage it was dealt)"),
                    )
                };
                let id = self.net.add(destroyed.clone());
                if shielded {
                    let made = self.regenerate(&Transition { id, ..destroyed }, q, kind, where_);
                    self.net.add(made);
                }
            }
            let none_left = Guard::le(
                wheres[0],
                minus(0.0, wheres[1..].iter().copied(), -BIG_GUARD),
            );
            self.net.add(Transition {
                urgent: true,
                priority: -1,
                guards: vec![some_in(place), none_left],
                inputs: vec![(place, tok(place))],
                ..Transition::new(
                    sym!("{place}:gone"),
                    "clear",
                    Some(q),
                    info.card,
                    sym!("no {kind} left to destroy"),
                )
            });
        }
    }

    /// `walkers_die`: a planeswalker with no loyalty goes to its owner's graveyard (CR 704.5i), as a state-based check,
    /// once its loyalty is known.
    pub fn walkers_die(&mut self) {
        for side in self.net.players.clone() {
            for (name, definition) in self.sorted_definitions(side) {
                let loyalty = sym!("loyalty:{side}:{name}");
                if !is_type(&definition, "Planeswalker".into()) || !self.net.has(loyalty) {
                    continue;
                }
                let known = self.rule_place(sym!("loyaltyKnown:{side}:{name}"), side);
                let yard = self.net.place(sym!("gy:{side}:{name}"), "card", Some(side));
                self.net.add(Transition {
                    urgent: true,
                    guards: vec![some_in(known), none_in(loyalty)],
                    inputs: vec![
                        (sym!("bf:{side}:{name}"), one()),
                        (sym!("perms:{side}"), one()),
                        (known, one()),
                    ],
                    outputs: vec![(yard, one()), (sym!("gy:{side}"), one())],
                    ..Transition::new(
                        sym!("walkerDies:{side}:{name}"),
                        "die",
                        Some(side),
                        Some(name),
                        sym!("{name} has no loyalty left"),
                    )
                });
            }
        }
    }

    /// `attacks_declared_first`: attackers are declared as the declare-attackers step begins, before any player gets
    /// priority (CR 508.1, 508.2): a move made at instant speed in that step ends the attacks its player has left
    /// (`attacks:<side>`). Mana abilities need no priority and keep them.
    pub fn attacks_declared_first(&mut self) {
        let players = self.net.players.clone();
        for id in self.net.transitions.ids() {
            let t = self.net.transitions.need(id);
            let Some(side) = t
                .side
                .filter(|side| (t.is("cast") || t.is("activate")) && players.contains(side))
            else {
                continue;
            };
            let (window, place) = (sorcery_window(&side), sym!("attacks:{side}"));
            if t.inputs.iter().chain(&t.reads).any(|(p, _)| *p == window)
                || t.resets.contains(&place)
            {
                continue;
            }
            self.at(id).resets.push(place);
        }
    }

    /// `blocked_targets`: a move aimed at an attacking creature may aim at it once blocked (its pair place), between its
    /// strikes (`struck`) or once it has struck (`done`): it is still an attacking creature (CR 506.4) until combat ends.
    /// Taken from its pair, it leaves its blockers blocking nothing. Run once combat exists.
    pub fn blocked_targets(&mut self) {
        for t in self.net.transitions.all() {
            if !t.id.contains(":attacking") {
                continue;
            }
            let Some(target) = t
                .told("target")
                .sym()
                .filter(|_| self.target_bases.contains_key(&t.id))
            else {
                continue;
            };
            let found = t
                .inputs
                .iter()
                .chain(&t.reads)
                .enumerate()
                .find_map(|(i, (p, _))| {
                    let (zone, q, kind) = parts(*p);
                    (zone == "atk"
                        && target == *kind
                        && self.net.players.iter().any(|player| *player == *q))
                    .then(|| (i, Sym::new(q)))
                });
            let Some((index, q)) = found else { continue };
            let struck = ["struck", "done"].map(|zone| sym!("{zone}:{q}:{target}"));
            for where_ in struck.into_iter().chain(self.pairs_of(q, target)) {
                if !self.net.has(where_) {
                    continue;
                }
                let paired = self.net.pairs.contains_key(&where_);
                let how = if paired {
                    blockers_tag(where_)
                } else {
                    parts(where_).0.to_string()
                };
                let mut variant = (*t).clone();
                variant.id = sym!("{}@{how}", t.id);
                variant.label = sym!("{} ({how})", t.label);
                let at = if index < t.inputs.len() {
                    &mut variant.inputs[index]
                } else {
                    &mut variant.reads[index - t.inputs.len()]
                };
                at.0 = where_;
                if paired {
                    variant.inputs.push(unblocked(q, target));
                }
                let id = self.net.add(variant);
                self.same_base(id, t.id);
            }
        }
    }
}
