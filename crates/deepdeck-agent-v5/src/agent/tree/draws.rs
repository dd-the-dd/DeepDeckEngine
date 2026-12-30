//! A draw that a card of my graveyard may replace (dredge): the card drawn, or the cards milled and the one that comes back,
//! each played out over the next turns in the same deals.

use super::{V5, py_name, ranked};
use crate::agent::adversary::card_name;
use crate::agent::decision::{Action, Decision, attempt};
use crate::agent::value::{Found, TreeAgent, me, signed};
use crate::search::turn_tree::{Ordre, Tirage};
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Ir, Map, Marking, Sym, ir, sym};
use std::rc::Rc;

/// The card that replaces the draw, none for the draw itself.
const SOURCE: &str = "dredgeSource";

impl TreeAgent {
    /// To draw, or which card comes back instead. None for any other question.
    pub(super) fn draw_replaced(&self, decision: &Decision) -> Option<Ir> {
        let actions = decision.actions();
        let asked = |a: &Action| a.decisions().find(SOURCE).is_some();
        if actions.is_empty() || !actions.iter().all(asked) {
            return None;
        }
        let read = attempt(|| self.draw_weighed(decision, &actions));
        let own = match read {
            Ok(Ok(own)) => own,
            Ok(Err(_)) => {
                self.note("a replaced draw: no net".into());
                None
            }
            Err(error) => {
                self.note(error);
                None
            }
        };
        let taken = own.unwrap_or_else(|| {
            // the stated rule: the draw is not replaced
            self.count("draws.unread");
            let draws = actions
                .iter()
                .position(|a| a.decisions().get(SOURCE).is_null());
            let taken = draws.unwrap_or(0);
            self.say(
                decision,
                actions[taken].label(),
                format!(
                    "{}: what replaces the draw is not read, and it is not replaced.",
                    actions[taken].label()
                ),
                ir!({"model": V5, "unread": true}),
            );
            taken
        });
        Some(decision.choose(&actions[taken]))
    }

    /// The answer worth the most. None when the net reads no way to replace the draw.
    fn draw_weighed(&self, decision: &Decision, actions: &[Action]) -> Found<Option<usize>> {
        // one answer of each name: two copies of a card replace a draw alike
        let mut ways: Map<Sym, (usize, Option<Sym>)> = Map::default();
        for (i, action) in actions.iter().enumerate() {
            let source = action.decisions().get(SOURCE).sym();
            let card = source.map(|id| py_name(card_name(decision, id)));
            let key = card.map_or(Sym::new("draw"), |card| sym!("dredge {card}"));
            ways.entry(key).or_insert((i, card));
        }
        self.max_ms.set(self.full_ms); // (as much as a play: a whole graveyard may follow from it)
        self.begins();
        let bare = decision.bare();
        let seat = self.seat(&bare)?;
        let (tree, root) = (
            self.turn_tree(&seat, decision),
            Rc::new(seat.marking.clone()),
        );
        let under = self.under(decision, &tree, &root, "draws");
        let after = {
            let (tree, root) = (tree.clone(), root.clone());
            Rc::new(
                move |card: Option<Sym>, deal: &Tirage| -> Option<(Marking, Ordre)> {
                    let (mut m, mut order) = tree.melange(&root, deal);
                    *tree.root.borrow_mut() = root.clone();
                    m.add("drawReq:me".into(), 1.0);
                    let m = tree.pige_ou_drague(&m, me(), card, &mut order)?;
                    let m = tree.pioche(m, &mut order);
                    let left = under.iter().map(|p| &*p.obj);
                    Some((tree.pile(m, left, &root, &mut order), order))
                },
            )
        };
        let deals = self.deals(&bare, &root);
        let first = deals.get(0);
        let mut prior: Map<Sym, f64> = Map::default();
        for (key, (_, card)) in &ways {
            match after(*card, &first) {
                Some((m, _)) => {
                    prior.insert(*key, tree.note(&root, &m, me()));
                }
                None => self.count(&format!("draws.partly.{key}")),
            }
        }
        if prior.is_empty() || prior.keys().all(|key| ways[key].1.is_none()) {
            return Ok(None);
        }
        self.count("draws.weighed");
        let labels: Map<Sym, Sym> = prior.keys().map(|key| (*key, *key)).collect();
        let found = if prior.len() < 2 {
            None
        } else {
            let play = |key: Sym, deal: &Rc<Tirage>| {
                let (after, deal, card) = (after.clone(), deal.clone(), ways[&key].1);
                self.game_of(&tree, &root, move || {
                    after(card, &deal).expect("the same cards are there in every deal")
                })
            };
            self.explore(
                &tree,
                &prior,
                &play,
                &bare,
                &root,
                &labels,
                None,
                Some(&deals),
            )
        };
        let found = found.unwrap_or_else(|| prior.clone());
        let best = *first_max(found.keys(), |key| found[*key]).expect("there is an answer");
        let shown: Vec<String> = ranked(&found)
            .iter()
            .map(|(key, v)| format!("{} ({key})", signed(*v)))
            .collect();
        let taken = ways[&best].0;
        self.say(
            decision,
            actions[taken].label(),
            format!(
                "{}: {} over the next turns.",
                actions[taken].label(),
                shown.join(", ")
            ),
            ir!({"model": V5}),
        );
        Ok(Some(taken))
    }
}
