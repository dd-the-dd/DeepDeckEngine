//! What the nets of a game say they do not read, for the report at its end: of my cards, and of the other players' cards seen.
//!
//! `whole::unread` tells the moves offered that the net has none for. An effect the net leaves out of a card it does play (a
//! static, a trigger) is no such move: only the net tells it (`PetriNet::unread`). No decision depends on this.

use crate::agent::decision::text;
use crate::agent::planner::{meet, names};
use deepdeck_net::build::reader::hidden_card;
use deepdeck_net::build::tools::THE_DECKS;
use deepdeck_net::{Ir, Map, PetriNet, Set, Sym, ir};

#[derive(Debug, Default)]
pub struct Ignored {
    /// By card, what any net a decision was read on says it does not read of it.
    said: Map<Sym, Set<Sym>>,
    /// The names of the cards shown: the other players', mine.
    shown: [Set<Sym>; 2],
}

impl Ignored {
    /// A decision of this player is read on this net.
    pub fn read(&mut self, net: &PetriNet, raw: &Ir, player_id: Sym) {
        for (card, effects) in &net.unread {
            let held = self.said.entry(*card).or_default();
            held.extend(effects.iter().copied());
        }
        let zones = raw.get("players").items().iter().flat_map(|player| {
            ["battlefield", "graveyard", "exile", "hand", "commandZone"]
                .into_iter()
                .flat_map(|zone| player.get(zone).items())
                .map(|card| (card, text(player.get("id"))))
        });
        let stack = raw.get("stack").items().iter().map(|held| held.get("card"));
        for (card, whose) in zones.chain(stack.map(|card| (card, Sym::new("")))) {
            if !card.is_map() || hidden_card(card) {
                continue;
            }
            let owner = text(card.get("owner"));
            let owner = if owner.is_empty() { whose } else { owner };
            let name = text(card.get("definition").get("name"));
            self.shown[usize::from(owner == player_id)].extend(names(Some(name)));
        }
    }

    /// `{"mine": {card: [effects]}, "theirs": {card: [effects]}, "net": [effects]}`: the cards of my deck and any other of mine
    /// that was shown, the other players' that were shown, and what the net says of no card.
    pub fn told(&self, deck: &[Ir]) -> Ir {
        let [theirs, mine] = &self.shown;
        let mut mine = mine.clone();
        for card in deck {
            mine.extend(names(Some(text(card.get("name")))));
        }
        let listed = |effects: &Set<Sym>| {
            let mut out: Vec<Sym> = effects.iter().copied().collect();
            out.sort();
            Ir::list(out)
        };
        let of = |whose: &Set<Sym>| {
            let mut out: Vec<(Sym, Ir)> = self
                .said
                .iter()
                .filter(|(card, _)| **card != *THE_DECKS && meet(&names(Some(**card)), whose))
                .map(|(card, effects)| (*card, listed(effects)))
                .collect();
            out.sort_by_key(|(card, _)| *card);
            Ir::map(out)
        };
        let net = self.said.get(&Sym::new(THE_DECKS));
        ir!({"mine": of(&mine), "theirs": of(theirs), "net": listed(net.unwrap_or(&Set::default()))})
    }
}
