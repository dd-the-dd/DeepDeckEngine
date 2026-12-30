//! Whether my commander goes to the command zone when it would be in a graveyard, exile, a hand or a library (CR 903.9): both
//! positions are played out over the next turns.

use super::{V5, ranked};
use crate::agent::decision::{Action, Decision, attempt};
use crate::agent::value::{TreeAgent, signed};
use deepdeck_net::{Ir, Map, Sym, ir};

/// The two answers, by the zone each leaves the card in.
const COMMAND: &str = "commandZone";
const ZONES: [&str; 4] = ["graveyard", "exile", "hand", "library"];

/// The position once the commander is in the command zone. None when its card is shown nowhere.
fn put_there(raw: &Ir, id: &str, zone: &str, card: &Ir, owner: &str) -> Option<Ir> {
    let its = |held: &Ir| held.get("instanceId").py_str() == id;
    let mut moved = None;
    let seats: Vec<Ir> = raw
        .get("players")
        .items()
        .iter()
        .map(|seat| {
            if seat.get("id").py_str() != owner {
                return seat.clone();
            }
            let mut seat = seat.clone();
            for from in ZONES {
                let held = seat.get(from).items().to_vec();
                // (my library is hidden: one card fewer, whichever it is)
                let hidden = from == zone && zone == "library" && !held.is_empty();
                let at = held.iter().position(its);
                let Some(at) = at.or(hidden.then(|| held.len() - 1)) else {
                    continue;
                };
                moved.get_or_insert_with(|| {
                    if its(&held[at]) {
                        held[at].clone()
                    } else {
                        card.clone()
                    }
                });
                let left = held.iter().enumerate().filter(|(i, _)| *i != at);
                let left: Vec<Ir> = left.map(|(_, c)| c.clone()).collect();
                let count = left.len() as i64;
                seat = seat.with(from, Ir::list(left));
                for number in match from {
                    "library" => ["libraryCount", "librarySize"],
                    "hand" => ["handCount", "handSize"],
                    _ => continue,
                } {
                    if seat.has(number) {
                        seat = seat.with(number, count);
                    }
                }
            }
            let there = seat.get(COMMAND).items().iter().cloned();
            let there: Vec<Ir> = there.chain(moved.clone()).collect();
            seat.with(COMMAND, Ir::list(there))
        })
        .collect();
    moved?;
    Some(raw.with("players", Ir::list(seats)))
}

impl TreeAgent {
    /// The zone my commander goes to. None for another choice.
    pub(super) fn commander_zone(&self, decision: &Decision) -> Option<Ir> {
        let actions = decision.actions();
        let of = |kind: &str| actions.iter().find(|a| a.is(kind)).cloned();
        let back = of("moveCommanderToCommandZone")?;
        let stays = of("leaveCommanderInZone")?;
        let read = attempt(|| self.commander_weighed(decision, &back, &stays));
        let own = read.unwrap_or_else(|error| {
            self.note(error);
            None
        });
        Some(own.unwrap_or_else(|| {
            // (no net to read it on: where it can be cast from again)
            self.count("commanderZone.unread");
            decision.choose(&back)
        }))
    }

    fn commander_weighed(&self, decision: &Decision, back: &Action, stays: &Action) -> Option<Ir> {
        let bare = decision.bare();
        let id = back.card_instance_id()?;
        let zone = stays.id().to_string();
        let zone = ZONES
            .into_iter()
            .find(|z| zone.ends_with(&format!(":{z}")))?;
        let asked = decision.raw();
        let (raw, owner) = (&bare.game.raw, decision.player_id.as_str());
        let there = put_there(raw, id.as_str(), zone, asked.get("sourceCard"), owner)?;
        let positions: Map<Sym, Ir> = [(COMMAND, there), (zone, bare.game.raw.clone())]
            .into_iter()
            .map(|(key, raw)| (Sym::new(key), raw))
            .collect();
        let Ok(found) = self.positions_weighed(decision, &positions, "commanderZone") else {
            self.note("commanderZone: no net".into());
            return None;
        };
        let ranked = ranked(&found);
        let best = ranked.first()?.0;
        let action = if best == *COMMAND { back } else { stays };
        let shown: Vec<String> = ranked
            .iter()
            .map(|(key, v)| format!("{} ({key})", signed(*v)))
            .collect();
        self.say(
            decision,
            action.label(),
            format!(
                "{}: {} over the next turns.",
                action.label(),
                shown.join(", ")
            ),
            ir!({"model": V5}),
        );
        Some(decision.choose(action))
    }
}
