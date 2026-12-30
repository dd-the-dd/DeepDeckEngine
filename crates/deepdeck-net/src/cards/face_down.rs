//! A card put onto the battlefield face down (cloak, manifest: CR 701.58a, 701.40a): a 2/2 creature with no name, cost or
//! type. It is a card, so it goes to a zone when it leaves, but the net does not know which one.

use super::game_pieces::popped;
use crate::{Arcs, Ir, Sym, constant, ir, sym};

/// Its name, as the Engine gives it.
pub const FACE_DOWN: &str = "Face-down creature";

/// The top cards of its controller's library an effect puts onto the battlefield face down.
pub fn turned_down(effect: &Ir) -> bool {
    let (cards, to) = (effect.get("cards"), effect.get("to"));
    let own =
        |player: &Ir| player.kind() == "controllerOf" && player.get("object").kind() == "self";
    effect.kind() == "moveCards"
        && to.kind() == "battlefield"
        && to.get("faceDown").truthy()
        && !to.get("tapped").truthy()
        && own(to.get("player"))
        && cards.kind() == "libraryTopCards"
        && own(cards.get("zone").get("player"))
}

/// What such a card is there, with the abilities the effect gives it (ward).
pub fn face_down_card(rules: &Ir) -> Option<Ir> {
    let effect = popped(rules).into_iter().find(|node| turned_down(node))?;
    let given = effect.get("to").get("faceDownAbilities").items();
    Some(ir!({
        "name": FACE_DOWN, "typeLine": "Creature", "manaCost": "", "power": "2", "toughness": "2",
        "rules": Ir::list(given.iter().cloned())
    }))
}

/// What a permanent that leaves adds to its owner's `zone` (`gy`, `hand`): nothing for a token (CR 111.7), one more card for
/// one that was face down, the card itself otherwise.
pub fn gone_to(zone: &str, owner: Sym, card: Sym, token: bool) -> Arcs {
    let mut out = vec![];
    if !token {
        out.push((sym!("{zone}:{owner}"), constant(1.0)));
        if card != *FACE_DOWN {
            out.push((sym!("{zone}:{owner}:{card}"), constant(1.0)));
        }
    }
    out
}
