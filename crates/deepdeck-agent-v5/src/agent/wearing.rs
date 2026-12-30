//! The Equipment on the creature a move names. Two creatures of one card are two kinds when only one of them wears an Equipment
//! (`Kind::worn`): the Engine's permanent is the one that wears the same.

use crate::agent::decision::{Decision, cards_of, fold, text};
use crate::agent::planner::{meet, names};
use crate::agent::tree::front;
use deepdeck_net::{PetriNet, Set, Sym};
use std::rc::Rc;

/// Whose Equipment, and its front face.
type Gear = (Sym, Sym);

/// What a creature of a kind wears.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wearing {
    /// One entry per copy, sorted.
    worn: Vec<Gear>,
    /// The Equipment the net has: another one on a creature is in none of its kinds.
    read: Rc<Set<Gear>>,
}

fn gear(side: Sym, name: Sym) -> Gear {
    (side, fold(front(&name)))
}

/// What a creature of this kind wears; None when the net does not tell it.
pub fn wearing(net: &PetriNet, side: Sym, kind: Sym) -> Option<Wearing> {
    let info = net.kinds.get(&(side, kind)).filter(|_| net.worn_told)?;
    let mut worn: Vec<Gear> = info.worn.iter().map(|(q, name)| gear(*q, *name)).collect();
    worn.sort_unstable();
    let read = net.equipment.keys().map(|(q, name)| gear(*q, *name));
    Some(Wearing {
        worn,
        read: Rc::new(read.collect()),
    })
}

/// Whether this permanent wears that; any does when the net does not tell.
pub fn wears(decision: &Decision, wanted: Option<&Wearing>, id: Sym) -> bool {
    let Some(wanted) = wanted else { return true };
    let mut worn: Vec<Gear> = vec![];
    for player in decision.game.players() {
        let mine = text(player.get("id")) == decision.player_id;
        let side = Sym::new(if mine { "me" } else { "opponent" });
        for card in cards_of(player, "battlefield") {
            let on = ["attachedTo", "attachedToId"].map(|key| card.raw().get(key));
            if on.into_iter().any(|to| *to == *id) {
                worn.extend(Some(gear(side, card.name())).filter(|g| wanted.read.contains(g)));
            }
        }
    }
    worn.sort_unstable();
    worn == wanted.worn
}

/// Whether a creature has an Aura on it: no kind of the net tells it.
pub fn enchanted(decision: &Decision) -> bool {
    let mut field = decision
        .game
        .players()
        .flat_map(|p| cards_of(p, "battlefield"));
    field.any(|card| {
        let to = card.raw().get("attachedTo").sym();
        card.type_line().contains("Aura")
            && decision
                .game
                .permanent(to)
                .is_some_and(|on| on.type_line().contains("Creature"))
    })
}

/// A creature the best line attacks or blocks with, or blocks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fighter {
    /// None for a token or a creature no list names.
    pub card: Option<Sym>,
    pub wearing: Option<Wearing>,
}

impl Fighter {
    pub fn of(net: &PetriNet, side: Sym, kind: Sym) -> Self {
        Self {
            card: crate::agent::planner::kind_card(net, side, kind),
            wearing: wearing(net, side, kind),
        }
    }
    pub fn wears(&self, decision: &Decision, id: Option<Sym>) -> bool {
        id.is_none_or(|id| wears(decision, self.wearing.as_ref(), id))
    }
    fn named(&self, name: Option<Sym>, listed: &Set<Sym>) -> bool {
        match self.card {
            Some(_) => crate::agent::planner::same_card(self.card, name),
            None => !meet(&names(name), listed),
        }
    }
    /// Whether this permanent is that creature. One that wears something else is taken for it only when none on the battlefield
    /// wears what the plan says: the net has not read what is on it.
    pub fn is(&self, decision: &Decision, id: Option<Sym>, listed: &Set<Sym>) -> bool {
        let Some(card) = decision.game.card(id) else {
            return false;
        };
        let there = |id: Sym| wears(decision, self.wearing.as_ref(), id);
        self.named(Some(card.name()), listed)
            && (there(card.id())
                || !decision
                    .game
                    .players()
                    .flat_map(|p| cards_of(p, "battlefield"))
                    .any(|c| {
                        c.type_line().contains("Creature")
                            && c.controller() == card.controller()
                            && self.named(Some(c.name()), listed)
                            && there(c.id())
                    }))
    }
}
