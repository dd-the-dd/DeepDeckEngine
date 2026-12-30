//! What an effect counts among the events of the turn: "the number of other spells you've cast this turn from anywhere other
//! than your hand", "the number of cards target opponent discarded this turn". Every one of them counts, those before the
//! effect was there too (CR 608.2h: counted once, as the effect is applied).

use super::core::Builder;
use super::tools::{one, parts, text_of};
use crate::cards::graph::other;
use crate::expr::Node;
use crate::{Expr, Ir, Sym, least, lin, sym, tokens, unless};

/// The spells a player cast this turn, and those of them cast from the hand.
const CAST: &str = "castThisTurn:";
pub const CAST_FROM_HAND: &str = "castFromHand:";

/// `w` when the event it counts at `place` has happened `n` more times: what `coef` of each term gives.
fn after(w: Expr, more: &impl Fn(Sym) -> f64) -> Expr {
    match w.node() {
        Node::Lin(sum) => {
            let added: f64 = sum.terms.iter().map(|t| t.coef * more(t.place)).sum();
            if added == 0.0 {
                return w;
            }
            lin(sum.constant + added, sum.terms.iter().copied(), sum.floor)
        }
        Node::Unless(place, inner) => unless(*place, after(*inner, more)),
        Node::Least(a, b) => least(after(*a, more), after(*b, more)),
    }
}

impl Builder {
    /// The events of this turn `quantity` counts (`countEventsThisTurn`), of the player it names; None for those the net
    /// counts no event of, or with a condition it cannot ask of each.
    pub fn events_counted(&mut self, quantity: &Ir, side: Sym) -> Option<Expr> {
        let known = ["kind", "event", "player", "where", "fromZone"];
        if quantity.kind() != "countEventsThisTurn"
            || quantity.get("where").truthy()
            || !quantity
                .entries()
                .iter()
                .all(|(key, held)| known.contains(&key.as_str()) || held.is_null())
        {
            return None;
        }
        let q = self.counted_player(quantity.get("player"), side)?;
        let from = quantity.get("fromZone");
        match quantity.get("event").text() {
            "spellCast" if from.is_null() => {
                let place = self.passing_place(sym!("{CAST}{q}"), q);
                self.net.cast_counts.insert(place, (q, false, None));
                Some(tokens(place, 1.0))
            }
            "spellCast" if from.text() == "hand" => Some(tokens(
                self.passing_place(sym!("{CAST_FROM_HAND}{q}"), q),
                1.0,
            )),
            // a cycled card, a cost, an effect: each is a card discarded (CR 701.9a)
            "cardDiscarded" if from.is_null() => {
                let start = self.passing_place(sym!("discardedAtTurn:{q}"), q);
                Some(lin(
                    0.0,
                    [(1.0, sym!("discarded:{q}"), false), (-1.0, start, false)],
                    0.0,
                ))
            }
            _ => None,
        }
    }

    /// The player an amount speaks of: its controller, an opponent, or the target when only an opponent may be chosen.
    fn counted_player(&self, player: &Ir, side: Sym) -> Option<Sym> {
        match player.kind() {
            "controllerOf" | "you" | "opponentsOf" | "opponent" => {
                Some(self.player_side(player, side))
            }
            "chosenTarget" => {
                let (own, name) = self.scope?;
                let definition = self.card_def(own, name);
                let mut choices = definition.get("rules").items().iter().flat_map(|rule| {
                    let made = rule.get("declaration").get("decisions");
                    made.items().iter()
                });
                let choice = choices.find(|d| d.get("id") == player.get("id"))?;
                let asked = choice.get("candidates");
                (asked.kind() == "players" && asked.get("where").kind() == "isOpponentOf")
                    .then(|| other(own))
            }
            _ => None,
        }
    }

    /// Each cast from the hand is counted where a card asks it, and an amount a spell reads as it resolves counts the spell
    /// itself (it was cast this turn: CR 601.2i), which the move that casts it finds not cast yet. Run right after the casts
    /// are counted (`free_cost_gates`), before the moves that hold a spell on the stack are made of them.
    pub fn casts_counted(&mut self) {
        let asked = [CAST, CAST_FROM_HAND]
            .iter()
            .any(|front| !self.net.places_from(front).is_empty());
        if !asked {
            return;
        }
        for t in self.net.transitions.all() {
            let Some(side) = t.side.filter(|_| t.is("cast")) else {
                continue;
            };
            // (what a cast takes first is its own card, where it is cast from: `cast`)
            let from_hand = t.inputs.first().is_some_and(|(p, _)| parts(*p).0 == "hand");
            let (cast, hand) = (sym!("{CAST}{side}"), sym!("{CAST_FROM_HAND}{side}"));
            let more = |place: Sym| {
                let itself = place == cast || place == hand && from_hand;
                f64::from(u8::from(itself))
            };
            let counted = from_hand && self.net.has(hand);
            let t = self.at(t.id);
            for (_, w) in &mut t.outputs {
                *w = after(*w, &more);
            }
            if counted {
                t.outputs.push((hand, one()));
            }
        }
    }
}

/// Of a player's `spellCast` events of the turn, those cast from the hand: where a spell is cast from when it is not said.
pub fn cast_from_hand(event: &Ir) -> bool {
    let from = event.get("detail").get("fromZone");
    from.is_null() || text_of(from) == *"hand"
}
