//! "Whenever you pay life, put that many counters on this": the life paid as a cost, or as a part of one, whatever the cost
//! is of (CR 119.4, 118.3b); a loss of life or damage pays nothing.

use super::core::{Builder, worked_out};
use super::tools::text_of;
use crate::expr::Term;
use crate::net::{BIG_GUARD, Op};
use crate::{Expr, Guard, Ir, Sym, constant, least, lin, sym};

/// The listeners of the life a player pays (`Builder::listeners`).
pub fn paid_life(side: Sym) -> Sym {
    sym!("lifePaid:{side}")
}

/// Is it the event of life that is paid, and of nothing else asked?
pub fn pays_life(event: &Ir) -> bool {
    let known = ["kind", "player", "paidOnly"];
    let mut said = event.entries().iter();
    event.kind() == "lifeLost"
        && event.get("paidOnly").truthy()
        && matches!(
            event.get("player").kind(),
            "controllerOf" | "opponentsOf" | "eachPlayer"
        )
        && said.all(|(key, held)| known.contains(&key.as_str()) || held.is_null())
}

/// The life of `side`'s a move asks to be there to pay it (`life_payable`); None when this guard asks something else.
fn payment(guard: &Guard, side: Sym) -> Option<Expr> {
    if guard.op != Op::Le || guard.place != sym!("lifeLost:{side}") {
        return None;
    }
    let left = guard.rhs.as_lin()?;
    let life = [sym!("startLife:{side}"), sym!("lifeGained:{side}")];
    let whole = |place: &Sym| (left.terms.iter()).any(|t| t.place == *place && t.coef == 1.0);
    if !life.iter().all(whole) {
        return None;
    }
    let others = left.terms.iter().filter(|t| !life.contains(&t.place));
    let paid = others.map(|t| Term {
        coef: -t.coef,
        ..*t
    });
    Some(lin(-left.constant, paid, 0.0))
}

impl Builder {
    /// Each move that pays life fires what watches it, once per copy there, and gives it the amount. Read from the guard every
    /// such payment has: a player with less life cannot pay it. Run once every way to pay a cost is a move of its own
    /// (`symbol_ways`, `offers_paid`).
    pub fn life_payments(&mut self) {
        let players = self.net.players.clone();
        let watched: Vec<Sym> = players
            .into_iter()
            .filter(|side| self.listeners.contains_key(&paid_life(*side)))
            .collect();
        if watched.is_empty() {
            return;
        }
        for t in self.net.transitions.all() {
            for side in &watched {
                let paid: Vec<Expr> = t.guards.iter().filter_map(|g| payment(g, *side)).collect();
                for amount in paid.into_iter().filter(|w| w.constant() != Some(0.0)) {
                    self.life_paid(t.id, *side, amount);
                }
            }
        }
    }

    fn life_paid(&mut self, id: Sym, side: Sym, amount: Expr) {
        let listening = self.listeners[&paid_life(side)].clone();
        for (place, owner, card) in listening {
            let Some((place, there)) = self.fed(place, owner, card, None) else {
                continue;
            };
            let mut arcs = vec![(place, there)];
            if let Some(pooled) = self.event_amounts.get(&place).copied() {
                // each copy has the whole amount
                let each = amount.constant().map(constant);
                let shared = (self.counts.get(&owner)).and_then(|held| held.get(&card));
                if each.is_none() && shared.is_some_and(|n| *n > 1) {
                    self.life_paid_unread(owner, card);
                }
                let by = each.unwrap_or_else(|| constant(BIG_GUARD));
                let whole = worked_out("multiply".into(), by, there).unwrap_or(amount);
                let given = if each.is_some() {
                    whole
                } else {
                    least(amount, whole)
                };
                arcs.push((pooled, given));
            }
            self.at(id).outputs.extend(arcs);
        }
    }

    /// An amount read off the board, taken by several copies: one of them has it, the others none.
    fn life_paid_unread(&mut self, side: Sym, card: Sym) {
        let definition = self.card_def(side, card);
        let mut rules = definition.get("rules").items().iter();
        let index = rules.position(|r| text_of(r.get("event").get("kind")) == *"lifeLost");
        let reading = self.reading;
        self.now_reading(side, card, index.unwrap_or(0) as i64);
        self.said("trigger:lifeLost:shared");
        self.reading = reading;
    }
}
