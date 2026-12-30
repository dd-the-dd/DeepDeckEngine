//! "This creature attacks each combat if able" (CR 508.1d), always or while a condition holds (delirium): the declaration of
//! attackers does not end while such a creature could still be declared.

use crate::build::core::{Builder, card_of};
use crate::net::{BIG_GUARD, Family, Op};
use crate::{Expr, Guard, Ir, Sym, lin, sym};

const ATTACKS_IF_ABLE: &str = "attackEachCombatIfAble";

/// How far this guard is from holding, times `scale`: above 0 while it does not hold. None when its amount is no plain count.
fn unmet(guard: &Guard, scale: f64) -> Option<(f64, Vec<(f64, Sym, bool)>)> {
    let asked = guard.rhs.as_lin()?;
    let sign = if guard.op == Op::Ge { scale } else { -scale };
    let mut terms: Vec<(f64, Sym, bool)> = asked
        .terms
        .iter()
        .map(|t| (sign * t.coef, t.place, false))
        .collect();
    terms.push((-sign, guard.place, false));
    Some((sign * asked.constant, terms))
}

impl Builder {
    /// Run once every attack has what forbids it and what it costs.
    pub fn attack_requirements(&mut self) {
        for side in self.net.players.clone() {
            let ends = sym!("pass:{side}:declareAttackers");
            if !self.net.transitions.contains(ends) {
                continue;
            }
            let mut asked: Vec<Guard> = vec![];
            for (name, definition) in self.sorted_definitions(side) {
                for (index, rule) in definition.get("rules").items().iter().enumerate() {
                    let mut modifiers = rule.get("modifiers").items().iter();
                    let Some(modifier) = modifiers.find(|m| m.kind() == ATTACKS_IF_ABLE) else {
                        continue;
                    };
                    self.now_reading(side, name, index as i64);
                    asked.extend(self.required_attack(side, name, rule, modifier));
                    self.reading = None;
                }
            }
            if !asked.is_empty() {
                self.at(ends).guards.extend(asked);
            }
        }
    }

    /// For each kind of this card: none of them ready, or the condition fails, or it is forbidden to attack, or its attack
    /// costs something, which nobody has to pay (CR 508.1d).
    fn required_attack(&mut self, side: Sym, name: Sym, rule: &Ir, modifier: &Ir) -> Vec<Guard> {
        let object = modifier.get("object").or(modifier.get("objects"));
        if object.kind() != "self" {
            self.said("attackRequirement:others");
            return vec![];
        }
        let condition = rule.get("condition");
        let while_ = if condition.truthy() {
            let gate = self.static_gate(side, condition);
            let Some(terms) = gate.and_then(|(holds, _)| unmet(&holds, BIG_GUARD)) else {
                self.said("attackRequirement:condition");
                return vec![];
            };
            terms
        } else {
            (0.0, vec![])
        };
        let mut kinds: Vec<Sym> = self
            .net
            .kinds
            .iter()
            .filter(|((q, kind), info)| *q == side && card_of(info, *kind) == name && !info.blank)
            .map(|((_, kind), _)| *kind)
            .collect();
        kinds.sort_unstable();
        let mut out = vec![];
        for kind in kinds {
            let Some(attack) = self.net.transitions.get(sym!("attack:{side}:{kind}")) else {
                continue;
            };
            // (what forbids it outweighs a condition met with something to spare)
            let (constant, mut terms) = while_.clone();
            let bans = attack
                .guards
                .iter()
                .filter(|g| g.family == Family::Prohibition);
            let mut plain = true;
            for ban in bans {
                let none = ban.op == Op::Le && ban.rhs.constant() == Some(0.0);
                plain &= none;
                terms.push((BIG_GUARD * BIG_GUARD, ban.place, false));
            }
            let cost = attack.generic.map(|(_, w)| w);
            match cost.map(|w: Expr| w.as_lin().map(|l| (l.constant, l.terms.to_vec()))) {
                None => {}
                Some(Some((0.0, taxes))) => {
                    terms.extend(
                        taxes
                            .iter()
                            .map(|t| (BIG_GUARD * BIG_GUARD * t.coef, t.place, false)),
                    );
                }
                Some(_) => plain = false,
            }
            if !plain {
                self.said("attackRequirement:ifAble");
                continue;
            }
            out.push(
                Guard::le(sym!("bf:{side}:{kind}"), lin(constant, terms, 0.0))
                    .family(Family::Order),
            );
        }
        out
    }
}
