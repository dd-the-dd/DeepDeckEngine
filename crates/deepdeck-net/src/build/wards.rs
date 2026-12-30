//! Port of `petri_build_wards.py`: a permanent whose opponents pay to target it (ward, CR 702.21; "whenever this creature
//! becomes the target of a spell an opponent controls, counter that spell unless that player discards a card").
//!
//! Its trigger resolves before the spell or ability that targets it: so that move costs the payment as well. A player who
//! cannot pay does not have the move (the Engine offers it, and counters it: a cast for nothing is not in the net). A
//! trigger that must target there and is not paid for does nothing (`~unpaid`). A payment the net does not read is
//! reported, and the moves that would owe it are closed: never a target for free.

use crate::build::combat_moves::{one, tok};
use crate::build::core::{Builder, card_of};
use crate::build::effects::times;
use crate::build::lines::targeting;
use crate::build::tools::{text_of, who};
use crate::build::turn::life_payable;
use crate::cards::graph::other;
use crate::cards::readers::{ACTIVATED, SPELL, TRIGGERED, counter_unless, is_type, number};
use crate::expr::Term;
use crate::kinds::lineage;
use crate::net::BIG_GUARD;
use crate::{Arcs, Expr, Guard, Ir, Set, Sym, Transition, constant, ir, lin, sym};

/// What a payment is: what leaves, the generic mana, what comes, the guards.
type Payment = (Arcs, Option<(Sym, Expr)>, Arcs, Vec<Guard>);

fn any_stack_object() -> Set<Sym> {
    [SPELL, ACTIVATED, TRIGGERED]
        .into_iter()
        .map(Sym::from)
        .collect()
}

/// Each payment a card asks of the opponents who target it, and for which of their spells and abilities.
pub fn wards(definition: &Ir) -> Vec<(Ir, Set<Sym>)> {
    let mut out = Vec::new();
    for rule in definition.get("rules").items() {
        if matches!(rule.kind(), "keywordAbility" | "keywordAbilityGroup")
            && !rule.get("condition").truthy()
        {
            let abilities = rule.get("abilities");
            let abilities = if abilities.truthy() {
                abilities.items()
            } else {
                std::slice::from_ref(rule.get("ability"))
            };
            out.extend(
                abilities
                    .iter()
                    .filter(|a| a.kind() == "ward")
                    .map(|a| (a.get("cost").clone(), any_stack_object())),
            );
        } else if rule.kind() == "triggeredAbility" {
            out.extend(counter_unless(rule));
        }
    }
    out
}

impl Builder {
    /// Run once every targeted move is built, before the discards it asks for are made (`discard_requests`).
    pub fn targeting_paid(&mut self) {
        for side in self.net.players.clone() {
            for (name, definition) in self.sorted_definitions(side) {
                let own = self.kinds_of_card(side, name);
                for (cost, watched) in wards(&definition) {
                    self.ward(side, name, &cost, &watched, &own, one());
                }
            }
        }
        let every = any_stack_object();
        for (side, source, rule) in self.statics.clone() {
            for modifier in rule
                .get("modifiers")
                .items()
                .iter()
                .filter(|m| m.kind() == "grantWard")
            {
                let (objects, cost) = (modifier.get("objects"), modifier.get("cost"));
                if rule.get("condition").truthy() {
                    self.said("ward:condition"); // not read: owed as if it held, never a target for free
                }
                if objects.kind() == "attachedPermanent" {
                    for (q, kinds, there) in self.wearers(side, source) {
                        self.ward(q, source, cost, &every, &kinds, there);
                    }
                    continue;
                }
                let itself = objects.kind() == "self";
                let mine = matches!(objects.get("controller").kind(), "controllerOf" | "you");
                if !itself && !(objects.kind() == "permanents" && mine) {
                    self.said("ward:granted");
                    continue;
                }
                let given: Set<Sym> = if itself {
                    self.kinds_of_card(side, source)
                } else {
                    self.net
                        .kinds
                        .iter()
                        .filter(|((q, kind), info)| {
                            *q == side
                                && !(objects.get("excludeSource").truthy()
                                    && card_of(info, *kind) == source)
                                && self.kind_accepts(
                                    Some(&self.definition_of(side, *kind, info)),
                                    info,
                                    objects.get("where"),
                                )
                        })
                        .map(|((_, kind), _)| *kind)
                        .collect()
                };
                let there = if itself {
                    one()
                } else {
                    self.on_battlefield(side, source)
                };
                self.ward(side, source, cost, &every, &given, there);
            }
        }
    }
    /// The kinds of a side's card.
    fn kinds_of_card(&self, side: Sym, name: Sym) -> Set<Sym> {
        self.net
            .kinds
            .iter()
            .filter(|((q, kind), info)| *q == side && card_of(info, *kind) == name)
            .map(|((_, kind), _)| *kind)
            .collect()
    }

    /// The creatures an Aura or Equipment of `side`'s may be on: whose, their kinds, and how many of it they wear. Which
    /// creature of a kind wears it is not told apart: each one of the kind is warded while one wears it.
    pub fn wearers(&self, side: Sym, source: Sym) -> Vec<(Sym, Set<Sym>, Expr)> {
        let extra = self
            .net
            .equipment
            .get(&(side, source))
            .map_or(&[][..], |gear| gear.keywords.as_slice());
        let (enchants, carry) = (
            format!("enchants:{side}:{source}:"),
            format!("carry:{side}:{source}:"),
        );
        let mut out = Vec::new();
        for place in self.sorted_places() {
            if let Some(held) = place.as_str().strip_prefix(&enchants) {
                let (q, kind) = held.split_once(':').unwrap_or((held, ""));
                out.push((q.into(), Set::from_iter([Sym::from(kind)]), tok(place)));
            } else if let Some(kind) = place.as_str().strip_prefix(&carry) {
                // kept on the base kind, worn by it with what it gives
                let kind = Sym::from(kind);
                let worn = self
                    .net
                    .kinds
                    .iter()
                    .filter(|((q, k), info)| {
                        *q == side
                            && !info.parents.is_empty()
                            && lineage(*k, info).last() == Some(&kind)
                            && extra.iter().all(|keyword| info.keywords.has(keyword))
                    })
                    .map(|((_, k), _)| *k);
                out.push((
                    side,
                    std::iter::once(kind).chain(worn).collect(),
                    tok(place),
                ));
            }
        }
        out
    }

    /// Every move of `side`'s opponent that targets one of `kinds` pays `cost`, `times` over (the copies in play of the
    /// permanent that gives the ward).
    pub fn ward(
        &mut self,
        side: Sym,
        name: Sym,
        cost: &Ir,
        watched: &Set<Sym>,
        kinds: &Set<Sym>,
        times: Expr,
    ) {
        let q = other(side);
        if self.ward_arcs(q, cost, times).is_none() {
            self.now_reading(side, name, -1);
            self.said(sym!("ward:{}", cost.get("kind").py_str()));
            self.reading = None;
        }
        for t in self.net.transitions.all() {
            let Some(aimed) = Self::aimed_at(&t).into_iter().find(|k| kinds.contains(k)) else {
                continue;
            };
            if t.side != Some(q)
                || !watched.contains(&self.stack_object(&t))
                || !self.aims_at_kind(&t, side, aimed)
            {
                continue;
            }
            let asks: Arcs = t
                .inputs
                .iter()
                .filter(|(p, _)| {
                    let fronts = ["trig:", "retarget:"];
                    fronts.iter().any(|front| p.starts_with(front))
                        || p.starts_with("owed:")
                            && (p.contains(":enters:") || p.contains(":reflex:"))
                })
                .copied()
                .collect();
            let unpaid = sym!("{}~unpaid", t.id);
            if t.is("trigger") && !asks.is_empty() && !self.net.transitions.contains(unpaid) {
                self.net.add(Transition {
                    id: unpaid,
                    label: sym!("{} (countered: {name} is not paid)", t.label),
                    inputs: asks,
                    outputs: vec![],
                    resets: vec![],
                    transfers: vec![],
                    generic: None,
                    provenance: ir!({"card": t.card, "path": t.told("path"), "declined": true}),
                    ..(*t).clone()
                });
            }
            let mut paid = (*t).clone();
            if self.pays_ward(&mut paid, cost, times) {
                *self.at(t.id) = paid;
                continue;
            }
            // not read: closed while the ward is there
            let there = times.as_lin().map_or(&[][..], |sum| &sum.terms);
            let closed = if let [first, rest @ ..] = there {
                Guard::le(
                    first.place,
                    lin(
                        0.0,
                        rest.iter().map(|t| Term {
                            coef: -t.coef,
                            ..*t
                        }),
                        -BIG_GUARD,
                    ),
                )
            } else {
                Guard::le(sym!("perms:{side}"), constant(-1.0))
            };
            self.at(t.id).guards.push(closed);
        }
    }

    pub fn aimed_at(t: &Transition) -> Vec<Sym> {
        if !matches!(t.kind.as_str(), "cast" | "activate" | "trigger") {
            return vec![];
        }
        let targets = t.told("targets");
        if targets.truthy() {
            targets.items().iter().map(text_of).collect()
        } else {
            vec![text_of(t.told("target"))]
        }
    }

    /// What targets: the spell, an activated ability, or a triggered one (a permanent spell's enter trigger).
    pub fn stack_object(&self, t: &Transition) -> Sym {
        let kind = if t.is("trigger") || targeting(t) == "triggered" {
            TRIGGERED
        } else if t.is("activate") {
            ACTIVATED
        } else {
            let definition = self.card_of_move(t);
            let spell = ["Instant", "Sorcery", "Aura"]
                .iter()
                .any(|a| is_type(&definition, (*a).into()));
            if spell { SPELL } else { TRIGGERED }
        };
        kind.into()
    }

    /// (what leaves, the generic mana, what comes, the guards) of the payment by `q`, or None when it is not read.
    pub fn ward_arcs(&mut self, q: Sym, cost: &Ir, by: Expr) -> Option<Payment> {
        match cost.kind() {
            "payMana" if !cost.get("manaCost").py_str().contains("{X}") => {
                let (arcs, generic) = self.mana_cost_arcs(q, cost.get("manaCost"), &[], false);
                let asked = generic.and_then(|(_, w)| w.constant()).unwrap_or(0.0);
                let arcs = arcs
                    .into_iter()
                    .map(|(p, w)| (p, times(by, w.constant().unwrap_or(0.0))))
                    .collect();
                Some((
                    arcs,
                    (asked != 0.0).then(|| (q, times(by, asked))),
                    vec![],
                    vec![],
                ))
            }
            "payLife" if cost.get("amount").kind() == "integer" => {
                let amount = times(by, number(cost.get("amount").get("value")));
                Some((
                    vec![],
                    None,
                    vec![(sym!("lifeLost:{q}"), amount)],
                    life_payable(q, &[amount]),
                ))
            }
            "discardCard" if !cost.get("where").truthy() && by == one() => {
                let request = self.net.place(sym!("discardReq:{q}"), "rule", Some(q));
                Some((vec![], None, vec![(request, one())], vec![]))
            }
            "costSequence" => {
                let costs = cost.get("costs").items();
                let read: Vec<Payment> = costs
                    .iter()
                    .filter(|c| matches!(c.kind(), "payMana" | "payLife"))
                    .filter_map(|c| self.ward_arcs(q, c, by))
                    .collect();
                let mana: Vec<(Sym, Expr)> = read.iter().filter_map(|part| part.1).collect();
                if read.is_empty() || read.len() != costs.len() || mana.len() > 1 {
                    return None;
                }
                let mut whole: Payment = (vec![], mana.first().copied(), vec![], vec![]);
                for (inputs, _, outputs, guards) in read {
                    whole.0.extend(inputs);
                    whole.2.extend(outputs);
                    whole.3.extend(guards);
                }
                Some(whole)
            }
            _ => None,
        }
    }

    /// The payment added to `t`; false, and nothing added, when it is not read.
    pub fn pays_ward(&mut self, t: &mut Transition, cost: &Ir, times: Expr) -> bool {
        let q = who(t.side);
        let Some((inputs, generic, outputs, guards)) = self.ward_arcs(q, cost, times) else {
            return false;
        };
        if let Some((_, asked)) = generic {
            let own = t.generic.map_or_else(|| constant(0.0), |(_, w)| w);
            let (Some(own), Some(asked)) = (own.as_lin(), asked.as_lin()) else {
                self.said("ward:cost");
                return false;
            };
            t.generic = Some((
                q,
                lin(
                    own.constant + asked.constant,
                    own.terms.iter().chain(&asked.terms).copied(),
                    own.floor + asked.constant,
                ),
            ));
        }
        t.inputs.extend(inputs);
        t.outputs.extend(outputs);
        t.guards.extend(guards);
        if cost.kind() == "discardCard" {
            // one more card in hand than the move takes from it
            let hand = sym!("hand:{q}");
            let taken = t
                .inputs
                .iter()
                .filter(|(p, _)| *p == hand)
                .fold(0.0, |sum, (_, w)| sum + w.constant().unwrap_or(0.0));
            t.guards.push(Guard::ge(hand, constant(taken + 1.0)));
        }
        t.tell("warded", cost.get("kind").py_str());
        true
    }
}
