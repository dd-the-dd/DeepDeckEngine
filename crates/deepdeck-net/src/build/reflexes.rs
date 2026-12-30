//! An ability that sacrifices a permanent as it resolves, and the reflexive trigger that follows (CR 603.12: "sacrifice a
//! creature. When you do, ..."): two moves, in the order of the game. The first activates it and sacrifices; the second is
//! the trigger, whose target is chosen then, once the creature is gone. Nobody has priority in between (CR 603.3): only what
//! the state itself does, and the other triggers of that death. The trigger waits on the stack as any other that aims.
//!
//! A pair of choices in one move (`Builder::together`, the reference of the proof) takes as many moves as there are pairs.

use super::core::Builder;
use super::targets::Picks;
use super::tools::{none_in, one, parts, tok, waits_for};
use crate::cards::game_pieces::GIVEN_UP;
use crate::expr::constant;
use crate::net::{MoveKey, bind_arcs, bind_guards, move_key};
use crate::zones::SACRIFICE_ZONES;
use crate::{Arcs, Expr, Guard, Ir, Map, Set, Sym, Transition, ir, sym};
use std::sync::Arc;

/// What every move has, each as many times as all do.
fn shared<T: Clone + PartialEq>(
    moves: &[Arc<Transition>],
    of: impl Fn(&Transition) -> &Vec<T>,
) -> Vec<T> {
    let mut held = of(&moves[0]).clone();
    for t in &moves[1..] {
        let mut left = of(t).clone();
        held.retain(|item| {
            let at = left.iter().position(|other| other == item);
            at.map(|at| left.remove(at)).is_some()
        });
    }
    held
}

/// The items of `held` without those of `known`, each taken once.
fn beyond<T: Clone + PartialEq>(held: &[T], known: &[T]) -> Vec<T> {
    let mut known = known.to_vec();
    let mut held = held.to_vec();
    held.retain(|item| {
        let at = known.iter().position(|other| other == item);
        at.map(|at| known.remove(at)).is_none()
    });
    held
}

fn given_up(rule: &Ir) -> Option<Ir> {
    let decisions = rule.get("declaration").get("decisions");
    let mut held = decisions.items().iter();
    held.find(|d| d.get("id").text() == GIVEN_UP).cloned()
}

impl Builder {
    /// Whether the ability is made in two moves: it sacrifices as it resolves, once, no number is chosen with it, and it is
    /// activated only as a sorcery. One activated in response to itself would change what its first trigger reads.
    pub fn in_two_moves(&self, rule: &Ir) -> bool {
        !self.together
            && given_up(rule).is_some()
            && rule.get("activationCondition").kind() == "sorceryTiming"
            && !rule.repr().contains("decisionResult")
    }

    /// The two moves of `t`, whose first `costs_end` arcs (in, out) are the ability's costs and the others its effects.
    #[allow(clippy::too_many_arguments)]
    pub fn reflexive(
        &mut self,
        t: Transition,
        costs_end: (usize, usize),
        side: Sym,
        name: Sym,
        index: i64,
        rule: &Ir,
        picks: &Picks,
    ) {
        let owed = sym!("owed:{side}:reflex:{name}:{index}");
        self.rule_place(owed, side);
        self.reflexes.push((owed, side, name));
        // the sacrifice's own count (the walker's) goes with the sacrifice
        let counts = [sym!("creatures:{side}"), sym!("perms:{side}")];
        let (costs, effects) = t.inputs.split_at(costs_end.0);
        let mut effects_in: Arcs = effects.to_vec();
        let counted = effects_in
            .iter()
            .position(|(p, _)| counts.contains(p))
            .map(|at| effects_in.remove(at));

        // the trigger: every choice of its own, then what it reads of the creature sacrificed, as it last was
        let then = Transition {
            inputs: std::iter::once((owed, one())).chain(effects_in).collect(),
            outputs: t.outputs[costs_end.1..].to_vec(),
            provenance: t.provenance.with("owes", owed),
            ..Transition::new(
                sym!("trigger:{side}:{name}:{index}:then"),
                "trigger",
                Some(side),
                Some(name),
                sym!("{name}: once it is sacrificed ({index})"),
            )
        };
        let mut made = vec![];
        for picked in self.expand_picks(&then, picks) {
            for aimed in self.player_variants(&picked, side, name) {
                made.extend(self.each_target_player(&aimed, side, name, rule));
            }
        }
        let read: Vec<Sym> = ["bound:power", "bound:toughness"]
            .map(Sym::from)
            .into_iter()
            .chain(self.given_up_if.keys().copied())
            .filter(|place| {
                let test = Map::from_iter([(*place, constant(1.0))]);
                let holds = |w: &Expr| w.bound_to(&test) != *w;
                made.iter().any(|t| {
                    let mut arcs = t.inputs.iter().chain(&t.outputs);
                    arcs.any(|(_, w)| holds(w)) || t.guards.iter().any(|g| holds(&g.rhs))
                })
            })
            .collect();
        let gave: Map<Sym, Sym> = read
            .iter()
            .enumerate()
            .map(|(n, place)| {
                let gave = sym!("gave:{side}:{name}:{index}:{n}");
                (*place, self.passing_place(gave, side))
            })
            .collect();
        let stats: Map<Sym, Expr> = gave.iter().map(|(p, gave)| (*p, tok(*gave))).collect();
        let bound = |t: &Transition| Transition {
            inputs: bind_arcs(&t.inputs, &stats),
            outputs: bind_arcs(&t.outputs, &stats),
            guards: bind_guards(&t.guards, &stats),
            ..t.clone()
        };
        let mut bases: Map<*const Transition, Arc<Transition>> = Map::default();
        let mut seen: Set<MoveKey> = Set::default();
        for t in &made {
            let t = bound(t);
            if !seen.insert(move_key(&t)) {
                continue;
            }
            if let Some(base) = self.target_bases.get(&t.id).cloned() {
                let base = bases
                    .entry(Arc::as_ptr(&base))
                    .or_insert_with(|| bound(&base).into())
                    .clone();
                self.target_bases.insert(t.id, base);
            }
            self.net.add(t);
        }

        // the ability: its costs, and the sacrifice
        let mut first = Transition {
            inputs: costs.to_vec(),
            outputs: t.outputs[..costs_end.1].to_vec(),
            ..t.clone()
        };
        let without = rule.with(
            "costs",
            Ir::list(
                rule.get("costs")
                    .items()
                    .iter()
                    .filter(|c| c.get("permanent").get("id").text() != GIVEN_UP)
                    .cloned(),
            ),
        );
        let mut none = first.clone();
        none.id = sym!("{}~none", none.id);
        none.label = sym!("{}, sacrificing nothing", none.label);
        none.tell("exit", owed);
        first.tell("reflex", owed);
        first.inputs.extend(counted);
        first.outputs.push((owed, one()));
        first.resets.extend(gave.values().copied());
        first
            .outputs
            .extend(gave.iter().map(|(p, gave)| (*gave, tok(*p))));
        // The cost is what `t` says it is: what is sacrificed goes as the ability resolves, it is not paid. With another cost
        // to choose, the two are not told apart.
        let told = first.paid.take();
        let alone = self.paid_variants(&none, side, name, &without, false);
        let as_said = |t: &Transition| t.inputs == none.inputs && t.outputs == none.outputs;
        let told = told.filter(|_| alone.iter().all(as_said));
        let mut paid = self.paid_variants(&first, side, name, rule, false);
        paid.iter_mut().for_each(|t| t.paid.clone_from(&told));
        paid.extend(alone);
        for mut t in paid {
            if seen.insert(move_key(&t)) {
                t.resets.clone_from(if t.told("exit").is_null() {
                    &first.resets
                } else {
                    &none.resets
                });
                self.net.add(t);
            }
        }
    }

    /// Once every guard is known: nothing is left owed. The ability that finds nothing to sacrifice only costs, the trigger
    /// that has no target leaves the stack (CR 603.3d), and nobody has priority before the one owed is there.
    pub fn reflexes_end(&mut self) {
        for (made, left) in std::mem::take(&mut self.paid_first) {
            for t in self.net.transitions.all() {
                if t.takes(made) {
                    self.at(t.id).guards.push(waits_for(left));
                }
            }
        }
        let mut made = std::mem::take(&mut self.once_paid);
        made.sort();
        made.dedup();
        for (place, side, name) in made {
            self.no_target(sym!("{place}~none"), place, side, name);
        }
        let mut reflexes = std::mem::take(&mut self.reflexes);
        reflexes.sort();
        reflexes.dedup();
        let mut waits = vec![];
        for (owed, side, name) in reflexes {
            waits.push(waits_for(owed));
            let all = self.net.transitions.all();
            let told = |t: &Transition, key: &str| t.told(key).sym() == Some(owed);
            let mut given: Vec<Sym> = all
                .iter()
                .filter(|t| told(t, "reflex"))
                .flat_map(|t| t.inputs.iter().map(|(p, _)| *p))
                .filter(|p| p.matches(':').count() >= 2 && SACRIFICE_ZONES.contains(&parts(*p).0))
                .collect();
            given.sort();
            given.dedup();
            for t in all.iter().filter(|t| told(t, "exit")) {
                let rule = self.rules_of_move(t).into_iter().next().unwrap_or_default();
                if given_up(&rule).is_some_and(|choice| choice.get("optional").truthy()) {
                    continue; // it may be declined
                }
                let costs: Vec<Sym> = t.inputs.iter().map(|(p, _)| *p).collect();
                let empty = given.iter().filter(|p| !costs.contains(p));
                let guards: Vec<Guard> = empty.map(|p| none_in(*p)).collect();
                self.at(t.id).guards.extend(guards);
            }
            let follow: Vec<&Arc<Transition>> = all
                .iter()
                .filter(|t| told(t, "owes") && t.inputs.iter().any(|(p, _)| *p == owed))
                .collect();
            // The same ability activated again before its trigger has resolved would change what the trigger reads: it takes
            // no legal move from an ability used only as a sorcery (CR 606.3), the only ones made in two moves.
            let mut held: Vec<Guard> = follow
                .iter()
                .filter_map(|t| t.told("held").sym())
                .map(waits_for)
                .collect();
            held.dedup();
            for t in all.iter().filter(|t| told(t, "reflex")) {
                self.at(t.id).guards.extend(&held);
            }
            let id = &owed.as_str()[format!("owed:{side}:reflex:").len()..];
            self.no_target(sym!("trigger:{side}:{id}:then~none"), owed, side, name);
        }
        for owed in std::mem::take(&mut self.entered) {
            waits.push(waits_for(owed));
            let guards = self.awaited(owed);
            for t in self.net.transitions.all() {
                if t.last_resort == Some(owed) {
                    self.at(t.id).guards.extend(guards.iter().copied());
                }
            }
        }
        self.nobody_before(&waits);
    }

    /// A permanent spell whose enter trigger has a target was one move per pair of a payment and a target. The target is
    /// chosen once the permanent is there and the trigger goes on the stack (CR 603.3d); the payment came with the cast (CR
    /// 601.2h), and the trigger knows nothing of it. So the cast pays, enters and owes the trigger; the trigger's moves are
    /// written once for every payment that leads to the same ones. Run just before `held_targets`, which puts the trigger on
    /// the stack where it can be answered.
    pub fn enters_then_aims(&mut self) {
        if self.aimed_as_cast {
            return;
        }
        let mut casts: Map<(Sym, Option<u32>), Vec<Arc<Transition>>> = Map::default();
        for t in self.net.transitions.all() {
            let Some(base) = self.target_bases.get(&t.id).filter(|_| t.is("cast")) else {
                continue;
            };
            if self.enter_targets.contains(&base.id) {
                let own = self.own_bases.get(&t.id).copied();
                casts.entry((base.id, own)).or_default().push(t);
            }
        }
        let mut triggers: Map<(Sym, Sym, Vec<MoveKey>), Sym> = Map::default();
        let (mut gone, mut made): (Set<Sym>, Vec<Transition>) = Default::default();
        for ((id, _), aimed) in casts {
            let base = self.base_of(aimed[0].id).expect("a targeted move");
            let (Some(side), Some(name)) = (base.side, base.card) else {
                continue;
            };
            // the cast that aims at nothing: the untargeted move, or the one there is when nothing can be aimed at
            let untargeted = sym!("{id}@untargeted");
            let mut lone = [id, untargeted].into_iter();
            let Some(lone) = lone.find_map(|id| self.net.transitions.listed(id).cloned()) else {
                self.said("enters:targetNotRead");
                continue;
            };
            let forced = lone.id == untargeted;
            let mut every = vec![lone.clone()];
            every.extend(aimed.iter().cloned());
            // what is done whatever the target is done by the cast
            let (inputs, reads, outputs) = (
                shared(&every, |t| &t.inputs),
                shared(&every, |t| &t.reads),
                shared(&every, |t| &t.outputs),
            );
            let guards = shared(&every, |t| &t.guards);
            let (resets, transfers) = (
                shared(&every, |t| &t.resets),
                shared(&every, |t| &t.transfers),
            );
            let rest = |t: &Transition| Transition {
                kind: "trigger".into(),
                inputs: beyond(&t.inputs, &inputs),
                reads: beyond(&t.reads, &reads),
                outputs: beyond(&t.outputs, &outputs),
                guards: beyond(&t.guards, &guards),
                resets: beyond(&t.resets, &resets),
                transfers: beyond(&t.transfers, &transfers),
                generic: None,
                urgent: false,
                ..t.clone()
            };
            let after: Vec<Transition> = aimed.iter().map(|t| rest(t)).collect();
            let mut none = rest(&lone);
            if forced {
                none.guards = vec![]; // (the last resort)
            }
            let key: Vec<MoveKey> = after.iter().chain([&none]).map(move_key).collect();
            let (key, count) = ((side, name, key), triggers.len());
            let known = triggers.get(&key).copied();
            let owed = known.unwrap_or_else(|| {
                let owed = self.rule_place(sym!("owed:{side}:enters:{name}:{count}"), side);
                let stem = sym!("enters:{side}:{name}:{count}");
                let origin = Arc::new(Transition {
                    inputs: vec![(owed, one())],
                    provenance: base.provenance.clone(),
                    ..Transition::new(
                        stem,
                        "trigger",
                        Some(side),
                        Some(name),
                        sym!("{name} enters"),
                    )
                });
                for (t, from) in after.iter().zip(&aimed) {
                    let how = from
                        .id
                        .as_str()
                        .strip_prefix(id.as_str())
                        .unwrap_or(&from.id);
                    let mut t = t.clone();
                    t.id = sym!("{stem}{how}");
                    t.inputs.insert(0, (owed, one()));
                    t.tell("owes", owed);
                    let id = self.net.add(t);
                    self.target_bases.insert(id, origin.clone());
                }
                let mut none = none.clone();
                none.id = sym!("{stem}~none");
                none.label = sym!("{name} enters: no target");
                none.inputs.insert(0, (owed, one()));
                none.last_resort = forced.then_some(owed);
                none.tell("owes", owed);
                none.tell("noTarget", true);
                self.net.add(none);
                self.entered.push(owed);
                owed
            });
            triggers.insert(key, owed);
            gone.extend(every.iter().map(|t| t.id));
            let mut cast = Transition {
                id,
                label: base.label,
                inputs,
                reads,
                outputs,
                guards,
                resets,
                transfers,
                ..(*lone).clone()
            };
            cast.outputs.push((owed, one()));
            cast.provenance = base.provenance.with("enters", owed);
            made.push(cast);
        }
        self.net.transitions.retain(|id| !gone.contains(&id));
        self.target_bases.retain(|id, _| !gone.contains(id));
        self.own_bases.retain(|id, _| !gone.contains(id));
        for cast in made {
            self.net.add(cast);
        }
    }

    /// What every move that takes what is owed waits for: a turn on the stack, the end of a draw.
    fn awaited(&self, owed: Sym) -> Vec<Guard> {
        let all = self.net.transitions.all();
        let takers: Vec<_> = all.into_iter().filter(|t| t.is_other_taker(owed)).collect();
        if takers.is_empty() {
            vec![]
        } else {
            shared(&takers, |t| &t.guards)
        }
    }

    /// The trigger owed leaves the stack once none of its moves can be made (CR 603.3d). What they all wait for, it does too.
    fn no_target(&mut self, id: Sym, owed: Sym, side: Sym, name: Sym) {
        let guards = self.awaited(owed);
        self.net.add(Transition {
            inputs: vec![(owed, one())],
            guards,
            last_resort: Some(owed),
            provenance: ir!({"card": name, "owes": owed, "noTarget": true}),
            ..Transition::new(
                id,
                "trigger",
                Some(side),
                Some(name),
                sym!("{name}: nothing to aim at"),
            )
        });
    }
}
