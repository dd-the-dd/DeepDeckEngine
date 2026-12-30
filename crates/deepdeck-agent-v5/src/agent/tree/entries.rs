//! "You may pay 2 life. If you don't, it enters tapped": both are played out over the next turns, from the position with the land
//! as it would be there. It is asked when no line in progress has decided it: a land a fetch land found, most of the time.

use super::{V5, ranked};
use crate::agent::decision::{Action, Decision, attempt, text};
use crate::agent::stack::read_stack;
use crate::agent::value::{Found, TreeAgent, me, signed};
use crate::search::turn_tree::{Tirage, TurnTree};
use deepdeck_net::cards::readers::own_entry;
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Ir, Map, Marking, Sym, ir};
use std::rc::Rc;

/// The observation once `card` is on my side of the battlefield, `life` paid.
pub(super) fn entered(decision: &Decision, card: &Ir, tapped: bool, life: f64) -> Ir {
    let raw = &decision.game.raw;
    let id = card.get("instanceId").py_str();
    let seats = raw.get("players").items().iter().map(|seat| {
        let mut out = seat.clone();
        for zone in ["library", "hand", "graveyard", "exile", "battlefield"] {
            let held = seat.get(zone).items();
            let is_it = |c: &Ir| c.get("instanceId").py_str() == id;
            if held.iter().any(is_it) {
                let left = held.iter().filter(|c| !is_it(c)).cloned();
                out = out.with(zone, Ir::list(left.collect::<Vec<Ir>>()));
            }
        }
        if seat.get("id").py_str() != decision.player_id.as_str() {
            return out;
        }
        let mut there = out.get("battlefield").items().to_vec();
        there.push(
            card.with("controller", decision.player_id)
                .with("tapped", tapped),
        );
        let left = seat.get("life").num().unwrap_or(20.0) - life;
        out.with("battlefield", Ir::list(there))
            .with("life", left as i64)
    });
    raw.with("players", Ir::list(seats.collect::<Vec<Ir>>()))
}

impl TreeAgent {
    /// Whether to pay life for a land to enter untapped. None for another choice.
    pub(super) fn entry_paid(&self, decision: &Decision) -> Option<Ir> {
        let actions = decision.actions();
        let pay = actions.iter().find(|a| a.is("payLife"))?;
        let keep = actions.iter().find(|a| !a.is("payLife"))?;
        let source = decision.raw().get("sourceCard").clone();
        let card = if source.is_map() {
            source
        } else {
            decision.game.card(pay.card_instance_id())?.raw().clone()
        };
        let (kind, life) = own_entry(card.get("definition"))?;
        let life = life.num().filter(|_| kind == *"life")?;
        let name = text(card.get("definition").get("name"));
        let read = attempt(|| {
            self.entry_weighed(decision, &card, life, pay, keep)
                .unwrap_or_else(|_| {
                    self.note("entry: no net".into());
                    None
                })
        });
        let own = read.unwrap_or_else(|error| {
            self.note(error);
            None
        });
        Some(own.unwrap_or_else(|| {
            // (a stated rule: the life is kept)
            self.count(&format!("entry.unread.{name}"));
            self.say(
                decision,
                keep.label(),
                format!(
                    "{}: the position is not read, and the life is kept.",
                    keep.label()
                ),
                ir!({"model": V5, "unread": name}),
            );
            decision.choose(keep)
        }))
    }

    fn entry_weighed(
        &self,
        decision: &Decision,
        card: &Ir,
        life: f64,
        pay: &Action,
        keep: &Action,
    ) -> Found<Option<Ir>> {
        self.begins();
        let bare = decision.bare();
        let seat = self.seat(&bare)?;
        let tree = self.turn_tree(&seat, decision);
        let root = Rc::new(seat.marking.clone());
        // (what it entered with has left the stack: all that is there is still to resolve)
        let under = read_stack(
            &tree,
            &root,
            &decision.game.raw,
            decision.player_id,
            &|what| self.count(what),
        );
        if under.is_none() {
            self.count("entry.stackUnread");
        }
        let under = Rc::new(under.unwrap_or_default());
        let of = |tapped: bool, life: f64| {
            let raw = entered(&bare, card, tapped, life);
            Rc::new(self.planner.marking(&seat.net, &bare.at(raw)))
        };
        let there: Map<Sym, Rc<Marking>> = [
            (Sym::new("pay"), of(false, life)),
            (Sym::new("tapped"), of(true, 0.0)),
        ]
        .into_iter()
        .collect();
        let there = Rc::new(there);
        let after = {
            let (root, there) = (root.clone(), there.clone());
            Rc::new(move |tree: &TurnTree, key: Sym, deal: &Tirage| {
                *tree.root.borrow_mut() = root.clone();
                let (m, mut order) = tree.melange(&there[&key], deal);
                let left = under.iter().map(|object| &*object.obj);
                (tree.pile(m, left, &root, &mut order), order)
            })
        };
        let deals = self.deals(&bare, &root);
        let first = deals.get(0);
        let mut prior: Vec<(Sym, f64)> = there
            .keys()
            .map(|key| (*key, tree.note(&root, &after(&tree, *key, &first).0, me())))
            .collect();
        prior.sort_by(|a, b| b.1.total_cmp(&a.1));
        let prior: Map<Sym, f64> = prior.into_iter().collect();
        let labels: Map<Sym, Sym> = [
            (Sym::new("pay"), pay.label()),
            (Sym::new("tapped"), keep.label()),
        ]
        .into_iter()
        .collect();
        let play = |key: Sym, deal: &Rc<Tirage>| {
            let (after, held, deal) = (after.clone(), tree.clone(), deal.clone());
            self.game_of(&tree, &root, move || after(&held, key, &deal))
        };
        self.count("entry.weighed");
        let found = self
            .explore(
                &tree,
                &prior,
                &play,
                &bare,
                &root,
                &labels,
                None,
                Some(&deals),
            )
            .unwrap_or_else(|| prior.clone());
        let score = |key: &Sym| found.get(key).copied().unwrap_or(f64::NEG_INFINITY);
        let best = *first_max(prior.keys(), |key| score(key)).expect("two answers");
        let action = if best == *"pay" { pay } else { keep };
        let shown: Vec<String> = ranked(&found)
            .iter()
            .map(|(key, v)| format!("{} ({})", signed(*v), labels[key]))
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
        Ok(Some(decision.choose(action)))
    }
}
