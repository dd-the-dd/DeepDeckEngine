//! Port of `petri_build_stack.py`: spells and abilities waiting on the stack.

use super::core::{Builder, card_of};
use super::tools::{none_in, one, parts, text_of, variant, waits_for, who};
use crate::cards::graph::other;
use crate::cards::readers::{controller_of_self, copies_for_each_target};
use crate::expr::carried_const;
use crate::kinds::UNKNOWN_KINDS;
use crate::net::{BIG_GUARD, Op, arc_difference, guard_difference, summed};
use crate::zones::{BATTLEFIELD_ZONES, instant_window, sorcery_window};
use crate::{Arcs, Guard, Ir, Map, Set, Sym, Transition, ir, least, lin, sym};
use std::sync::Arc;

/// The variants of a targeted move, kept as they were listed.
type Variants = Vec<Arc<Transition>>;
/// Per `held:` mark: the target's side, its kind, the variants and their base.
pub type Groups = Map<Sym, (Sym, Sym, Variants, Arc<Transition>)>;
type Pairs = Map<Sym, (Sym, Sym)>;

/// `_spell_target_sides`: whose creatures a spell's target may be (its `chooseTargets` candidates' controller).
pub fn spell_target_sides(definition: &Ir, caster: Sym) -> Vec<Sym> {
    let decisions = definition
        .get("rules")
        .items()
        .iter()
        .flat_map(|rule| rule.get("declaration").get("decisions").items());
    if let Some(decision) = decisions.into_iter().find(|d| d.kind() == "chooseTargets") {
        let controller = decision.get("candidates").get("controller");
        if matches!(controller.kind(), "opponent" | "opponentsOf") {
            return vec![other(caster)];
        }
        if controller.is_map() && controller_of_self(controller) {
            return vec![caster];
        }
    }
    vec![caster, other(caster)]
}

/// `_no_op`: whether firing `t` leaves every marking as it was: constant inputs and outputs that add up to the same tokens
/// per place, nothing else moved.
pub fn no_op(t: &Transition) -> bool {
    if !t.transfers.is_empty() || !t.resets.is_empty() || t.max_fires.is_some() {
        return false;
    }
    let total = |arcs: &Arcs| -> Option<Map<Sym, f64>> {
        let mut out = Map::default();
        for (p, w) in summed(arcs) {
            out.insert(p, w.constant()?);
        }
        out.retain(|_, n| *n != 0.0);
        Some(out)
    };
    matches!((total(&t.inputs), total(&t.outputs)), (Some(taken), Some(given)) if taken == given)
}

/// `(*_arc_difference(t.inputs, base.inputs), *_arc_difference(t.reads, base.reads))`: what a variant adds to its base.
fn beyond(t: &Transition, base: &Transition) -> Arcs {
    let mut out = arc_difference(&t.inputs, &base.inputs);
    out.extend(arc_difference(&t.reads, &base.reads));
    out
}

/// `_target_zones`: the battlefield places of the target `q:kind` that the variants of a move take or read, a blocked
/// attacker's pair places included.
pub fn target_zones(
    variants: &[Arc<Transition>],
    base: &Transition,
    q: Sym,
    kind: Sym,
    pairs: &Pairs,
) -> Vec<Sym> {
    let mut present: Set<Sym> = BATTLEFIELD_ZONES
        .iter()
        .map(|zone| sym!("{zone}:{q}:{kind}"))
        .collect();
    present.extend(
        pairs
            .iter()
            .filter(|(_, held)| **held == (q, kind))
            .map(|(pair, _)| *pair),
    );
    let mut found: Vec<Sym> = variants
        .iter()
        .flat_map(|t| beyond(t, base))
        .map(|(p, _)| p)
        .filter(|p| present.contains(p))
        .collect();
    found.sort();
    found.dedup();
    found
}

/// `_zone_suffix`: the id suffix of a move on a target found at `place`: none on the battlefield, else its zone, or the
/// blockers of a blocked attacker's pair.
pub fn zone_suffix(place: Sym, pairs: &Pairs) -> String {
    if place.starts_with("bf:") {
        String::new()
    } else if pairs.contains_key(&place) {
        format!(
            "@blocked:{}",
            place.as_str().splitn(4, ':').nth(3).unwrap_or("")
        )
    } else {
        format!("@{}", parts(place).0)
    }
}

fn faces(name: &str, card: Sym) -> bool {
    name.strip_prefix(card.as_str())
        .is_some_and(|rest| rest.starts_with('+'))
}
/// `_card_move_place`: a place an instant's or sorcery's cast moves its own card through, not an effect of it.
pub fn card_move_place(place: Sym, side: Sym, card: Sym) -> bool {
    let (zone, q, name) = parts(place);
    zone == "storm"
        || side == *q
            && (card == *name
                || faces(name, card)
                || name.is_empty() && matches!(zone, "gy" | "exile" | "adventure"))
}
/// `_own_place`: a place of the move's own card (its zone, its counts, storm): what still happens when the move fizzles
/// (CR 608.2b).
pub fn own_place(place: Sym, side: Sym, card: Sym) -> bool {
    let (zone, q, name) = parts(place);
    zone == "storm"
        || side == *q && (name.is_empty() || card == *name || !card.is_empty() && faces(name, card))
}
fn own_outputs(base: &Transition, side: Sym) -> Arcs {
    let card = base.card.unwrap_or_else(|| "".into());
    base.outputs
        .iter()
        .filter(|(p, _)| own_place(*p, side, card))
        .copied()
        .collect()
}
/// `kept:` for the `held:` mark of the same move.
fn kept_mark(mark: Sym) -> Sym {
    mark.as_str().replacen("held:", "kept:", 1).into()
}
/// Whether two lists hold the same arcs, in any order.
fn same_arcs(a: &Arcs, b: &Arcs) -> bool {
    let mut left = b.clone();
    a.len() == b.len()
        && a.iter().all(|arc| {
            left.iter()
                .position(|other| other == arc)
                .map(|at| left.swap_remove(at))
                .is_some()
        })
}

impl Builder {
    /// Every pass waits until nothing is left in `lock`.
    fn passes_wait(&mut self, lock: Sym) {
        for id in self.net.transitions.ids() {
            let t = self.at(id);
            if t.is("pass") {
                t.guards.push(waits_for(lock));
            }
        }
    }
    /// Lists the resolutions of a mark.
    fn resolved_by(&mut self, mark: Sym, steps: Vec<Transition>) {
        let ids = steps.into_iter().map(|step| self.net.add(step)).collect();
        self.net.resolvers.insert(mark, ids);
    }

    /// `held_targets`: a targeted move whose target the other player can take at instant speed waits on the stack (CR
    /// 601.2, 608.2b). Each such variant becomes three transitions, read from the untargeted move it was made from:
    /// `~cast` pays its costs while the target is there and marks `held:{side}:{move}@{target}`; `~resolve` takes the held
    /// mark and does the rest; `~fizzle` takes it once no resolution can reach its target, and only the move's own card
    /// moves. One move waits at a time, and only mine. A target nobody can take stays atomic.
    pub fn held_targets(&mut self) {
        // (the player who answers, the creature's side, its kind)
        let mut savers: Set<(Sym, Sym, Sym)> = Set::default();
        let mut takers: Set<(Sym, Sym, Sym)> = Set::default();
        for u in self.net.transitions.values() {
            let Some(side) = u.side.filter(|_| !u.is("resolve")) else {
                continue;
            };
            let window = instant_window(&side);
            if !u.reads.iter().chain(&u.inputs).any(|(p, _)| *p == window) {
                continue;
            }
            for (place, _) in &u.inputs {
                let (zone, q, kind) = parts(*place);
                if BATTLEFIELD_ZONES.contains(&zone)
                    && !kind.is_empty()
                    && self.net.players.iter().any(|player| *player == *q)
                {
                    takers.insert((side, q.into(), kind.into()));
                }
            }
            // or makes indestructible, which answers a move that would destroy it
            savers.extend(
                u.outputs
                    .iter()
                    .filter(|(p, _)| p.starts_with("indestEot:"))
                    .map(|(p, _)| parts(*p))
                    .map(|(_, q, kind)| (side, q.into(), kind.into())),
            );
        }
        let mut held: Map<(Sym, Sym, Sym), Variants> = Map::default();
        // every targeted variant as built, the held ones included: an enter trigger's new target
        let originals: Variants = self
            .net
            .transitions
            .all()
            .into_iter()
            .filter(|t| self.target_bases.contains_key(&t.id))
            .collect();
        for t in &originals {
            let Some((mark, q, aimed)) = self.held_mark(t) else {
                continue;
            };
            let answer = (other(who(t.side)), q, aimed);
            let destroys = matches!(t.told("effect").text(), "destroyPermanent" | "dealDamage");
            if takers.contains(&answer) || savers.contains(&answer) && destroys {
                held.entry((mark, q, aimed)).or_default().push(t.clone());
            }
        }
        let mut retarget: Map<Sym, (Arc<Transition>, Sym, Sym)> = Map::default();
        let mut locks: Vec<Sym> = vec![];
        for ((mark, q, kind), variants) in held {
            let first = variants[0].clone();
            let base = self.base_of(first.id).expect("a targeted move");
            let side = who(first.side);
            let lock = sym!("stack:{side}");
            locks.push(lock);
            for t in &variants {
                self.net.transitions.remove(t.id);
            }
            // the cast: the costs, the target there now (any zone a variant reads it in)
            let zones = target_zones(&variants, &base, q, kind, &self.net.pairs);
            for place in &zones {
                let mut cast = variant(
                    &base,
                    sym!(
                        "{}@{kind}~cast{}",
                        base.id,
                        zone_suffix(*place, &self.net.pairs)
                    ),
                    sym!("{} -> {kind} (on the stack)", base.label),
                );
                (cast.kind, cast.side, cast.card) = (first.kind, first.side, first.card);
                (cast.urgent, cast.priority) = (first.urgent, first.priority);
                cast.reads.push((*place, one()));
                cast.guards.push(waits_for(lock));
                cast.outputs = vec![(mark, one()), (lock, one())];
                cast.provenance = first.provenance.with("held", mark);
                self.net.add(cast);
            }
            let mut steps = self.resolutions(mark, &variants, &base);
            // once no resolution can take its target: gone, or somewhere the move cannot reach it (its worst case for me,
            // so a proof that holds with it holds)
            let mut fizzle = Transition {
                inputs: vec![(mark, one()), (lock, one())],
                guards: zones.iter().map(|p| none_in(*p)).collect(),
                outputs: own_outputs(
                    &Transition {
                        card: first.card,
                        ..(*base).clone()
                    },
                    side,
                ),
                provenance: first.provenance.with("held", mark).with("fizzle", true),
                ..Transition::new(
                    sym!("{}@{kind}~fizzle", base.id),
                    "resolve",
                    first.side,
                    first.card,
                    sym!("{} -> {kind} (fizzles)", base.label),
                )
            };
            if self.enter_targets.contains(&base.id) {
                let again = sym!("retarget:{side}:{}", base.id);
                fizzle.label = sym!(
                    "{}: it enters, its trigger needs another target",
                    base.label
                );
                fizzle.outputs.push((again, one()));
                retarget.entry(again).or_insert((base, side, first.id));
            }
            steps.push(fizzle);
            self.resolved_by(mark, steps);
        }
        // a step does not end while a move waits on the stack (CR 117.4, 500.2): it resolves or fizzles first
        locks.sort();
        locks.dedup();
        for lock in locks {
            self.passes_wait(lock);
        }
        self.retargets(&retarget, &originals);
    }

    /// `held_activations`: an activated ability whose own effects can reach its source may be activated again while it
    /// waits on the stack (CR 117.3c), and it resolves even once its source is gone (CR 113.7a). Next to the immediate
    /// move, each such activation of mine (`holdable`) gets `~hold`, which pays the costs and adds a token to
    /// `pending:{side}:{card}:{index}[:n{X}]` and to the `stack:{side}` lock, and `~resolve`, which takes one token and
    /// gives the move's outputs. No step ends, and no sorcery-speed move is made, while one waits.
    pub fn held_activations(&mut self) {
        let mut sources: Map<(Sym, Sym), Set<Sym>> = Map::default(); // each card's kinds
        for ((q, kind), info) in self.net.kinds.iter() {
            sources
                .entry((*q, card_of(info, *kind)))
                .or_default()
                .insert(*kind);
        }
        let mut made: Map<Sym, Vec<(Arc<Transition>, Sym)>> = Map::default();
        for t in self.net.transitions.all() {
            let (Some(side), Some(card), Ir::Int(index)) = (t.side, t.card, t.told("ability"))
            else {
                continue;
            };
            if !t.is("activate")
                || side != "me"
                || !self.holdable.contains(&(side, card, *index))
                || !t.told("target").is_null()
            {
                continue;
            }
            let Some(kinds) = sources.get(&(side, card)) else {
                continue;
            };
            let hits = t.outputs.iter().any(|(p, w)| {
                let (zone, q, kind) = parts(*p);
                matches!(zone, "swept" | "dmg")
                    && side == *q
                    && kinds.contains(&Sym::new(kind))
                    && !w
                        .as_lin()
                        .is_some_and(|l| l.terms.is_empty() && l.constant <= 0.0)
            });
            if !hits {
                continue;
            }
            let chosen = t.told("chosen");
            let how = if chosen.is_null() {
                String::new()
            } else {
                format!(":n{}", text_of(chosen))
            };
            let pending = sym!("pending:{side}:{card}:{index}{how}");
            let group = made.entry(pending).or_default();
            let known = group
                .iter()
                .find(|(u, _)| same_arcs(&u.outputs, &t.outputs))
                .map(|(_, p)| *p);
            // the same activation with other effects (a derived kind's self-pump)
            let known = known.unwrap_or_else(|| {
                if group.is_empty() {
                    pending
                } else {
                    sym!("{pending}#{}", group.len())
                }
            });
            group.push((t.clone(), known));
        }
        let mut held: Option<(Sym, Sym)> = None;
        for group in made.into_values() {
            let mut resolved: Set<Sym> = Set::default();
            for (t, pending) in group {
                let side = who(t.side);
                let lock = sym!("stack:{side}");
                held = Some((side, lock));
                self.rule_place(pending, side);
                self.rule_place(lock, side);
                // on top of one that waits, it is held too (the same as its immediate move, and each step is one the
                // Engine shows: an activation, then a pass that resolves it)
                self.at(t.id).guards.push(waits_for(lock));
                let mut hold = variant(
                    &t,
                    sym!("{}~hold", t.id),
                    sym!("{} (on the stack)", t.label),
                );
                hold.priority = t.priority;
                hold.outputs = vec![(pending, one()), (lock, one())];
                hold.tell("pending", pending);
                hold.tell("hold", true);
                self.net.add(hold);
                if !resolved.insert(pending) {
                    continue;
                }
                self.net.add(Transition {
                    inputs: vec![(pending, one()), (lock, one())],
                    outputs: t.outputs.clone(),
                    transfers: t.transfers.clone(),
                    resets: t.resets.clone(),
                    provenance: t.provenance.with("pending", pending),
                    ..Transition::new(
                        sym!("act:{}~resolve", &pending.as_str()["pending:".len()..]),
                        "resolve",
                        t.side,
                        t.card,
                        sym!("{} (resolves)", t.label),
                    )
                });
            }
        }
        let Some((side, lock)) = held else { return };
        let sorcery = sorcery_window(&side);
        for id in self.net.transitions.ids() {
            // nothing ends the step and no sorcery-speed move is made while an activation waits
            let t = self.at(id);
            if t.side == Some(side)
                && (matches!(t.kind.as_str(), "pass" | "attack" | "land")
                    || t.inputs.iter().chain(&t.reads).any(|(p, _)| *p == sorcery))
                && !t.guards.iter().any(|g| g.place == lock && g.op == Op::Le)
            {
                t.guards.push(waits_for(lock));
            }
        }
    }

    /// `copies_for_each_target`: "Whenever a player casts an instant or sorcery spell that targets only this creature, that
    /// player copies that spell for each other creature [a player] controls that the spell could target" (CR 707.10c). A
    /// cast of one target aimed at a creature of a kind with that trigger does the copies too, with it. A change of control
    /// takes every such creature over; any other effect is one copy per other kind, resolved as that kind's variant; a
    /// spell with no variant aimed at any other kind is not built.
    pub fn copies_for_each_target(&mut self) {
        for (side, name, casters, item, rule) in self.target_cast_triggers.clone() {
            let alternatives = copies_for_each_target(&rule).unwrap_or_default();
            let only = item.get("targets");
            if !only.get("only").truthy()
                || !matches!(only.get("anyOf").items(), [one] if one.kind() == "self")
            {
                self.said("trigger:spellCast:targets");
                continue;
            }
            for t in self.net.transitions.all() {
                let (Some(caster), Some(kind)) = (t.side, t.told("target").sym()) else {
                    continue;
                };
                if !t.is("cast") || t.told("targets").truthy() || !casters.contains(&caster) {
                    continue;
                }
                let Some(base) = self.base_of(t.id) else {
                    continue;
                };
                let here: Vec<Sym> = BATTLEFIELD_ZONES
                    .iter()
                    .map(|z| sym!("{z}:{side}:{kind}"))
                    .collect();
                let spell = self.card_of_move(&t);
                if !t
                    .inputs
                    .iter()
                    .chain(&t.reads)
                    .any(|(p, _)| here.contains(p))
                    || self
                        .net
                        .kinds
                        .get(&(side, kind))
                        .map_or(kind, |info| card_of(info, kind))
                        != name
                    || item.get("where").truthy() && !self.matches(&spell, item.get("where"))
                {
                    continue;
                }
                let allowed = spell_target_sides(&spell, caster);
                let mut copies: Vec<(Sym, Sym, Vec<Sym>)> = vec![]; // (side, kind, its battlefield places)
                for alternative in &alternatives {
                    // "each other creature that player controls": the Engine aims the copies at the casting player's
                    // creatures, whatever player the IR names; no controller: either side
                    let holders = if alternative.get("controller").is_map() {
                        vec![caster]
                    } else {
                        vec![side, other(side)]
                    };
                    let where_ = alternative.get("where");
                    for ((q, k), info) in self.sorted_kinds() {
                        // (Python reads the definition with the target's kind, not `k`)
                        let definition = self.definition_of(q, kind, &info);
                        if !holders.contains(&q)
                            || !allowed.contains(&q)
                            || UNKNOWN_KINDS.contains(&k.as_str())
                            || where_.truthy()
                                && !self.kind_accepts(Some(&definition), &info, where_)
                        {
                            continue;
                        }
                        let zones: Vec<Sym> = BATTLEFIELD_ZONES
                            .iter()
                            .map(|z| sym!("{z}:{q}:{k}"))
                            .filter(|p| self.net.has(*p))
                            .collect();
                        if !zones.is_empty() && !copies.iter().any(|c| (c.0, c.1) == (q, k)) {
                            copies.push((q, k, zones));
                        }
                    }
                }
                if copies.is_empty() {
                    continue;
                }
                let effect = text_of(t.told("effect"));
                let mut made = (*t).clone();
                if let Some(pumped) = t
                    .told("pumpedKind")
                    .sym()
                    .filter(|_| copies.iter().any(|c| (c.0, c.1) == (side, kind)))
                {
                    // the other creatures of the target's kind get a copy too: the pump is on each of them, the kind's
                    // bonus (the target stays in its kind)
                    self.pump_on_kind(&mut made, side, kind, pumped);
                    *self.at(t.id) = made.clone();
                }
                if effect == "gainControlPermanent" {
                    self.steal_each(&mut made, caster, &copies);
                } else if !self.copy_each(&mut made, &base, caster, (side, kind), &copies) {
                    self.said(sym!("copyForEach:{effect}"));
                    continue;
                }
                made.tell("copiesForEach", name);
                *self.at(t.id) = made;
            }
        }
    }

    /// `_pump_on_kind`: a move that pumps one creature of `q`'s `kind` alone (it moves to its pumped kind `into`) made a
    /// pump on every creature of the kind: the creature stays where it is and the pump goes on the kind's end-of-turn bonus.
    pub fn pump_on_kind(&self, t: &mut Transition, q: Sym, kind: Sym, into: Sym) {
        let (info, pumped) = (&self.net.kinds[&(q, kind)], &self.net.kinds[&(q, into)]);
        let at = t.inputs.iter().position(|(p, _)| {
            let (zone, side, held) = parts(*p);
            q == *side && kind == *held && BATTLEFIELD_ZONES.contains(&zone)
        });
        let Some(at) = at else { return };
        let (place, _) = t.inputs.remove(at);
        let gone = sym!("{}:{q}:{into}", parts(place).0);
        t.reads.push((place, one()));
        t.outputs.retain(|(p, _)| *p != gone);
        t.outputs.extend([
            (
                sym!("boostEot:{q}:{kind}"),
                carried_const(pumped.power - info.power),
            ),
            (
                sym!("toughEot:{q}:{kind}"),
                carried_const(pumped.toughness - info.toughness),
            ),
        ]);
        t.provenance = t
            .provenance
            .without(&["pumpedKind"])
            .with("targetKind", Ir::tuple([q, kind]));
    }

    /// `_copy_each`: the copies of a cast `t` of one target, each its spell's own effect on one other creature: per other
    /// kind of `copies` that a variant of the same spell is aimed at, `t` puts a pending copy while a creature of that kind
    /// is there (CR 707.10c), which resolves at once as one of those variants does on its target, not the spell's costs nor
    /// its card's moves (CR 707.10). One copy per kind. With its target gone, the copy fizzles (CR 608.2b). False when no
    /// other kind has a variant.
    pub fn copy_each(
        &mut self,
        t: &mut Transition,
        base: &Transition,
        caster: Sym,
        aimed: (Sym, Sym),
        copies: &[(Sym, Sym, Vec<Sym>)],
    ) -> bool {
        let variants: Variants = self
            .net
            .transitions
            .all()
            .into_iter()
            .filter(|v| {
                v.kind == base.kind
                    && self.shares_base(v.id, t.id)
                    && !v.told("targets").truthy()
                    && !v.told("copiesForEach").truthy()
            })
            .collect();
        let mut made = false;
        for (q, k, zones) in copies {
            if (*q, *k) == aimed {
                continue; // the creature it targets, and the others of its kind with it
            }
            let own: Variants = variants
                .iter()
                .filter(|v| {
                    v.told("target").sym() == Some(*k)
                        && beyond(v, base).iter().any(|(p, _)| zones.contains(p))
                })
                .cloned()
                .collect();
            if own.is_empty() {
                continue;
            }
            let pending = sym!("copy:{caster}:{}@{q}:{k}", base.id);
            t.outputs.push((
                pending,
                least(
                    one(),
                    lin(0.0, zones.iter().map(|z| (BIG_GUARD, *z, false)), 0.0),
                ),
            ));
            made = true;
            if self.net.has(pending) {
                continue; // its resolutions made for another variant of the same cast
            }
            self.rule_place(pending, caster);
            for v in own {
                // a pump moves one creature to its pumped kind (`_pump_variants`): every creature of the kind gets a copy,
                // so the copy is the kind's bonus
                let mut v = (*v).clone();
                if let Some(pumped) = v
                    .told("pumpedKind")
                    .sym()
                    .filter(|pumped| !pumped.is_empty())
                {
                    self.pump_on_kind(&mut v, *q, *k, pumped);
                }
                let mut inputs = vec![(pending, one())];
                inputs.extend(arc_difference(&v.inputs, &base.inputs));
                self.net.add(Transition {
                    urgent: true,
                    inputs,
                    reads: arc_difference(&v.reads, &base.reads),
                    guards: guard_difference(&v.guards, &base.guards),
                    outputs: arc_difference(&v.outputs, &base.outputs),
                    transfers: v
                        .transfers
                        .iter()
                        .filter(|m| !base.transfers.contains(m))
                        .copied()
                        .collect(),
                    resets: v
                        .resets
                        .iter()
                        .filter(|r| !base.resets.contains(r))
                        .copied()
                        .collect(),
                    provenance: v.provenance.with("copyOf", base.id),
                    ..Transition::new(
                        sym!("{}~copy", v.id),
                        "resolve",
                        Some(caster),
                        base.card,
                        sym!("{} (a copy)", v.label),
                    )
                });
            }
            self.net.add(Transition {
                urgent: true,
                inputs: vec![(pending, one())],
                guards: zones.iter().map(|z| none_in(*z)).collect(),
                provenance: ir!({"card": base.card, "copyOf": base.id, "fizzle": true}),
                ..Transition::new(
                    sym!("{}@{q}:{k}~copy~fizzle", base.id),
                    "resolve",
                    Some(caster),
                    base.card,
                    sym!("{} -> {k} (a copy fizzles)", base.label),
                )
            });
        }
        made
    }

    /// `_steal_each`: the copies of a change of control: each other creature of `copies` not the caster's goes to the
    /// caster's stolen kind, where the cast puts its own target.
    pub fn steal_each(&mut self, t: &mut Transition, caster: Sym, copies: &[(Sym, Sym, Vec<Sym>)]) {
        let arrived = t
            .outputs
            .iter()
            .map(|(p, _)| parts(*p))
            .find(|(zone, q, kind)| {
                BATTLEFIELD_ZONES.contains(zone) && caster == **q && kind.starts_with("stolen:")
            })
            .map_or("bf", |(zone, _, _)| zone);
        let mut taken: Vec<(f64, Sym, bool)> = vec![];
        let mut from = None;
        for (q, k, zones) in copies.iter().filter(|(q, _, _)| *q != caster) {
            from.get_or_insert(*q);
            let stolen = self.stolen_kind(caster, *q, *k);
            let there = self
                .net
                .place(sym!("{arrived}:{caster}:{stolen}"), "zone", Some(caster));
            t.transfers.extend(zones.iter().map(|z| (*z, there)));
            taken.extend(zones.iter().map(|z| (1.0, *z, false)));
        }
        let Some(q) = from.filter(|_| !taken.is_empty()) else {
            return;
        };
        // the counts of the others: all of them, but the target the cast takes itself
        let others = lin(-1.0, taken, 0.0);
        t.inputs
            .extend([(sym!("creatures:{q}"), others), (sym!("perms:{q}"), others)]);
        t.outputs.extend([
            (sym!("creatures:{caster}"), others),
            (sym!("perms:{caster}"), others),
        ]);
    }

    /// `_held_mark`: the `held:` mark of a targeted move of mine that may wait on the stack: (the mark, the target's side,
    /// its kind), or None.
    pub fn held_mark(&self, t: &Transition) -> Option<(Sym, Sym, Sym)> {
        if t.side.is_none_or(|side| side != "me")
            || !matches!(t.kind.as_str(), "cast" | "activate" | "trigger")
        {
            return None;
        }
        let aimed = t.told("target");
        let base = self.base_of(t.id).filter(|_| !aimed.is_null())?;
        let aimed = text_of(aimed);
        let target = beyond(t, &base).into_iter().map(|(p, _)| p).find(|p| {
            let (zone, _, kind) = parts(*p);
            aimed == *kind && BATTLEFIELD_ZONES.contains(&zone)
                || self
                    .net
                    .pairs
                    .get(p)
                    .is_some_and(|(_, kind)| *kind == aimed)
        })?; // (or a blocked attacker)
        let q = Sym::new(parts(target).1);
        Some((
            sym!("held:{}:{}@{q}:{aimed}", who(t.side), base.id),
            q,
            aimed,
        ))
    }

    /// `_resolutions`: a waiting move's resolutions, one per variant: the held mark and the stack's lock taken, then what
    /// the variant does beyond its base (its target), and all it outputs.
    pub fn resolutions(
        &self,
        mark: Sym,
        variants: &[Arc<Transition>],
        base: &Transition,
    ) -> Vec<Transition> {
        let lock = sym!("stack:{}", who(base.side));
        variants
            .iter()
            .map(|t| {
                let mut inputs = vec![(mark, one()), (lock, one())];
                inputs.extend(arc_difference(&t.inputs, &base.inputs));
                Transition {
                    inputs,
                    reads: arc_difference(&t.reads, &base.reads),
                    guards: guard_difference(&t.guards, &base.guards),
                    outputs: t.outputs.clone(),
                    transfers: t.transfers.clone(),
                    resets: t.resets.clone(),
                    provenance: t.provenance.with("held", mark),
                    ..Transition::new(
                        sym!("{}~resolve", t.id),
                        "resolve",
                        t.side,
                        t.card,
                        sym!("{} (resolves)", t.label),
                    )
                }
            })
            .collect()
    }

    /// `keepable_spells`: the targeted casts of mine a copy effect of mine may copy (`stack_copies`). Read before
    /// `held_targets` takes the variants whose target the opponent may answer.
    pub fn keepable_spells(&self) -> Groups {
        let mut groups = Groups::default();
        for t in if self.stack_copies.is_empty() {
            vec![]
        } else {
            self.net.transitions.all()
        } {
            if !t.is("cast") {
                continue;
            }
            let Some((mark, q, aimed)) = self.held_mark(&t) else {
                continue;
            };
            let base = self.base_of(t.id).expect("a targeted move");
            if self.enter_targets.contains(&base.id)
                || self
                    .copy_sources(who(t.side), &self.card_of_move(&t))
                    .is_empty()
            {
                continue;
            }
            groups
                .entry(mark)
                .or_insert_with(|| (q, aimed, vec![], base))
                .2
                .push(t);
        }
        groups
    }

    /// `_copy_sources`: the copy trigger places (`stack_copies`) of `side` whose filter accepts a spell of `definition`.
    pub fn copy_sources(&self, side: Sym, definition: &Ir) -> Vec<Sym> {
        let mut places: Vec<Sym> = self
            .stack_copies
            .iter()
            .filter(|(_, (s, _, where_, _))| {
                *s == side && (!where_.truthy() || self.matches(definition, where_))
            })
            .map(|(place, _)| *place)
            .collect();
        places.sort();
        places
    }

    /// `kept_spells`: a spell of mine I keep on the stack while I go on acting (CR 117.3c), so that a copy effect of mine
    /// copies it. `~keep` pays its costs with its target there and marks `kept:{side}:{move}@{target}` and the lock
    /// `kept:{side}`; `~release` turns it into the `held:` mark of the same move. No step ends while it is kept. The bound:
    /// only a targeted spell of mine that a copy effect of mine accepts, only while a card with that copy effect is in my
    /// hand or on the battlefield, and one spell kept at a time.
    pub fn kept_spells(&mut self, groups: &Groups) {
        for (mark, (q, kind, variants, base)) in groups {
            let side = who(base.side);
            let (kept, lock, stack) = (kept_mark(*mark), sym!("kept:{side}"), sym!("stack:{side}"));
            self.rule_place(kept, side);
            self.rule_place(lock, side);
            let zones = target_zones(variants, base, *q, *kind, &self.net.pairs);
            if !self.net.resolvers.contains_key(mark) {
                // its target nobody answers: atomic casts as before, and the resolutions of the kept one once released
                let mut steps = self.resolutions(*mark, variants, base);
                steps.push(Transition {
                    inputs: vec![(*mark, one()), (stack, one())],
                    guards: zones.iter().map(|p| none_in(*p)).collect(),
                    outputs: own_outputs(base, side),
                    provenance: variants[0]
                        .provenance
                        .with("held", *mark)
                        .with("fizzle", true),
                    ..Transition::new(
                        sym!("{}@{kind}~fizzle", base.id),
                        "resolve",
                        Some(side),
                        base.card,
                        sym!("{} -> {kind} (fizzles)", base.label),
                    )
                });
                self.resolved_by(*mark, steps);
            }
            let mut cards: Vec<Sym> = self
                .copy_sources(side, &self.card_of_move(base))
                .iter()
                .map(|place| self.stack_copies[place].1)
                .collect();
            cards.sort();
            cards.dedup();
            let near: Vec<Sym> = cards
                .iter()
                .flat_map(|card| {
                    ["hand"]
                        .iter()
                        .chain(&BATTLEFIELD_ZONES)
                        .map(move |zone| sym!("{zone}:{side}:{card}"))
                })
                .filter(|p| self.net.has(*p))
                .collect();
            let Some(nearest) = near.first() else {
                continue;
            };
            let source = Guard::ge(
                *nearest,
                lin(1.0, near[1..].iter().map(|p| (-1.0, *p, false)), -BIG_GUARD),
            );
            for place in zones {
                let mut keep = variant(
                    base,
                    sym!(
                        "{}@{kind}~keep{}",
                        base.id,
                        zone_suffix(place, &self.net.pairs)
                    ),
                    sym!("{} -> {kind} (kept on the stack)", base.label),
                );
                keep.reads.push((place, one()));
                keep.guards.extend([waits_for(lock), source]);
                keep.outputs = vec![(kept, one()), (lock, one())];
                keep.provenance = variants[0].provenance.with("kept", kept);
                self.net.add(keep);
            }
            self.rule_place(stack, side);
            self.net.add(Transition {
                inputs: vec![(kept, one()), (lock, one())],
                guards: vec![waits_for(stack)],
                outputs: vec![(*mark, one()), (stack, one())],
                provenance: ir!({"card": base.card, "release": kept, "held": *mark}),
                ..Transition::new(
                    sym!("{}@{kind}~release", base.id),
                    "activate",
                    Some(side),
                    base.card,
                    sym!("{} -> {kind} (let it resolve)", base.label),
                )
            });
        }
        let mut locks: Vec<Sym> = groups
            .values()
            .map(|(_, _, _, base)| sym!("kept:{}", who(base.side)))
            .collect();
        locks.sort();
        locks.dedup();
        for lock in locks {
            self.passes_wait(lock);
        }
    }

    /// `copy_stack_items`: "Copy target instant or sorcery spell you control" (`copyStackItem`): it copies a spell of mine
    /// kept on the stack (`kept_spells`), which stays there. One move per kept mark it may read and per variant of that
    /// spell: the variant's target arcs and the spell's effects, not its card's own moves (CR 707.10, 707.12). With no kept
    /// spell it accepts, the trigger does nothing (CR 603.3d).
    pub fn copy_stack_items(&mut self, groups: &Groups) {
        let mut copies: Vec<_> = self
            .stack_copies
            .iter()
            .map(|(place, spec)| (*place, spec.clone()))
            .collect();
        copies.sort_by_key(|(place, _)| *place);
        let mut ordered: Vec<_> = groups.iter().collect();
        ordered.sort_by_key(|(mark, _)| **mark);
        for (place, (side, card, where_, new_targets)) in copies {
            let mut marks: Vec<Sym> = vec![];
            for (mark, (_, _, variants, base)) in &ordered {
                if base.side != Some(side)
                    || where_.truthy()
                        && !self.matches(&self.card_def(side, who(base.card)), &where_)
                {
                    continue;
                }
                let kept = kept_mark(**mark);
                marks.push(kept);
                let cast: Set<Sym> = self
                    .listeners
                    .get(&sym!("spellCast:{side}"))
                    .into_iter()
                    .flatten()
                    .map(|(p, _, _)| *p)
                    .collect();
                let effects: Arcs = base
                    .outputs
                    .iter()
                    .filter(|(p, _)| {
                        !cast.contains(&Sym::new(p.as_str().split('@').next().unwrap_or("")))
                            && !card_move_place(*p, side, who(base.card))
                    })
                    .copied()
                    .collect();
                let mut choices: Map<Sym, Arc<Transition>> = Map::default();
                let others = groups
                    .values()
                    .filter(|(_, _, _, b)| new_targets && b.id == base.id)
                    .flat_map(|(_, _, vs, _)| vs);
                for v in others.chain(if new_targets { &[][..] } else { &variants[..] }) {
                    choices.insert(v.id, v.clone());
                }
                for v in choices.into_values() {
                    let (mut inputs, mut reads, mut outputs) =
                        (vec![(place, one())], vec![(kept, one())], effects.clone());
                    inputs.extend(arc_difference(&v.inputs, &base.inputs));
                    reads.extend(arc_difference(&v.reads, &base.reads));
                    outputs.extend(arc_difference(&v.outputs, &base.outputs));
                    let copy = Transition {
                        inputs,
                        reads,
                        outputs,
                        guards: guard_difference(&v.guards, &base.guards),
                        transfers: v.transfers.clone(),
                        resets: v.resets.clone(),
                        provenance: v
                            .provenance
                            .with("card", card)
                            .with("copies", kept)
                            .with("path", "copyStackItem"),
                        ..Transition::new(
                            sym!("trigger:{side}:{card}:copy~{}~{kept}", v.id),
                            "trigger",
                            Some(side),
                            Some(card),
                            sym!("{card} copies {}", v.label),
                        )
                    };
                    if !no_op(&copy) {
                        // a copy that gives back all it takes (its own source flickered from where it is, for nothing): a
                        // cycle
                        self.net.add(copy);
                    }
                }
            }
            self.net.add(Transition {
                inputs: vec![(place, one())],
                guards: marks.into_iter().map(none_in).collect(),
                provenance: ir!({"card": card, "path": "copyStackItem", "declined": true}),
                ..Transition::new(
                    sym!("trigger:{side}:{card}:copy~none~{place}"),
                    "trigger",
                    Some(side),
                    Some(card),
                    sym!("{card} has no spell to copy"),
                )
            });
        }
    }

    /// `stack_waits`: no step ends while a move of a player waits on the stack (CR 117.4, 500.2), whatever put it there.
    /// Each `stack:{side}` lock guards every pass, so a waiting move none of whose resolutions can fire is a line that
    /// cannot go on.
    pub fn stack_waits(&mut self) {
        let locks = self.net.places_from("stack:");
        for id in if locks.is_empty() {
            vec![]
        } else {
            self.net.transitions.ids()
        } {
            let t = self.at(id);
            if t.is("pass") {
                let guarded: Set<Sym> = t
                    .guards
                    .iter()
                    .filter(|g| g.op == Op::Le)
                    .map(|g| g.place)
                    .collect();
                t.guards.extend(
                    locks
                        .iter()
                        .filter(|lock| !guarded.contains(*lock))
                        .map(|lock| waits_for(*lock)),
                );
            }
        }
    }

    /// `_retargets`: an enter trigger whose first target left before it was put on the stack takes another (CR 603.3d): one
    /// choice of mine per target its card's variants name, the permanent already there. It is not optional while one is
    /// left; with none left, it is removed from the stack.
    pub fn retargets(
        &mut self,
        retarget: &Map<Sym, (Arc<Transition>, Sym, Sym)>,
        originals: &[Arc<Transition>],
    ) {
        for (again, (base, side, first)) in retarget {
            let mut places: Vec<Sym> = vec![];
            for t in originals {
                if !self.shares_base(t.id, *first) {
                    continue;
                }
                let (taken, reads) = (
                    arc_difference(&t.inputs, &base.inputs),
                    arc_difference(&t.reads, &base.reads),
                );
                let target = text_of(t.told("target"));
                places.extend(taken.iter().chain(&reads).map(|(p, _)| *p).filter(|p| {
                    let (zone, _, kind) = parts(*p);
                    BATTLEFIELD_ZONES.contains(&zone) && target == *kind
                }));
                let mut inputs = vec![(*again, one())];
                inputs.extend(taken);
                self.net.add(Transition {
                    inputs,
                    reads,
                    guards: guard_difference(&t.guards, &base.guards),
                    outputs: arc_difference(&t.outputs, &base.outputs),
                    transfers: t.transfers.clone(),
                    resets: t.resets.clone(),
                    provenance: t.provenance.with("retarget", *again),
                    ..Transition::new(
                        sym!("{}~retarget", t.id),
                        "trigger",
                        t.side,
                        t.card,
                        sym!("{} (its trigger's new target)", t.label),
                    )
                });
            }
            places.sort();
            places.dedup();
            self.net.add(Transition {
                inputs: vec![(*again, one())],
                guards: places.into_iter().map(none_in).collect(),
                provenance: ir!({"retarget": *again}),
                ..Transition::new(
                    sym!("{}~notarget", base.id),
                    "trigger",
                    Some(*side),
                    base.card,
                    sym!("{}: its trigger has no target", base.label),
                )
            });
            for id in self.net.transitions.ids() {
                let t = self.at(id);
                if t.is("pass") && t.side == Some(*side) {
                    t.guards.push(none_in(*again));
                }
            }
        }
    }
}
