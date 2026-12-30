//! Which replacement applies first to life I gain, or to damage dealt to me or to a permanent of mine (CR 616.1). The
//! Engine tells what each answer can come to: my life after each amount is played out over the next turns.

use super::{V5, ranked};
use crate::agent::decision::{Action, Decision, attempt};
use crate::agent::stack::read_stack;
use crate::agent::value::{Found, TreeAgent, me, signed};
use crate::search::turn_tree::{Tirage, TurnTree};
use deepdeck_net::pynum::{first_max, round_to};
use deepdeck_net::{Ir, Map, Marking, Sym, ir, sym};
use std::rc::Rc;

/// What an answer can come to: the amount, and what it uses up of my shields.
#[derive(Clone, Copy, PartialEq)]
struct End {
    amount: i64,
    used: i64,
}

/// The question: whose event it is, and where each answer can lead.
struct Asked {
    gains: bool,
    /// My own life, not a permanent's damage nor another player's life.
    mine: bool,
    /// More of it is better for me.
    more: bool,
    ends: Vec<(End, Action)>,
}

impl Asked {
    /// None for another question; no ends when the Engine tells none.
    fn read(decision: &Decision) -> Option<Self> {
        let actions = decision.actions();
        let decided = actions.first()?.decisions().clone();
        let gains = decided.has("lifeGainReplacementId");
        if !gains && !decided.has("damageReplacementId") {
            return None;
        }
        let mut ends: Vec<(End, Action)> = vec![];
        let mut player = None;
        for action in &actions {
            let told = action.decisions().get("replacementOutcomes");
            player = told.find("playerId").map(Ir::py_str).or(player);
            for end in told.get("results").items() {
                let whole = |key: &str| end.get(key).num().unwrap_or(0.0) as i64;
                let end = End {
                    amount: whole("amount"),
                    used: whole("shieldUsed"),
                };
                if !ends.iter().any(|(known, _)| *known == end) {
                    ends.push((end, action.clone()));
                }
            }
        }
        let mine = player.as_deref() == Some(decision.player_id.as_str());
        // (a permanent whose damage I order is mine; another player's life is not)
        let ours = mine || player.is_none();
        Some(Self {
            gains,
            mine,
            more: gains == ours,
            ends,
        })
    }

    /// The best of the ends that come to this amount: the one that keeps the most of the shields.
    fn at(&self, amount: i64) -> &Action {
        let same = self.ends.iter().filter(|(end, _)| end.amount == amount);
        let least = same.min_by_key(|(end, _)| end.used);
        &least.expect("an amount of the question").1
    }

    /// The most, or the least of it: what decides when the turns to come do not.
    fn plain(&self, amount: i64) -> i64 {
        if self.more { amount } else { -amount }
    }
}

/// The position once my life has changed by so much.
fn lives(decision: &Decision, change: i64) -> Ir {
    let raw = &decision.game.raw;
    let seats = raw.get("players").items().iter().map(|seat| {
        if seat.get("id").py_str() != decision.player_id.as_str() {
            return seat.clone();
        }
        let life = seat.get("life").num().unwrap_or(20.0) as i64;
        seat.with("life", life + change)
    });
    raw.with("players", Ir::list(seats.collect::<Vec<Ir>>()))
}

impl TreeAgent {
    /// The replacement to apply next to life gained or damage dealt. None for another choice.
    pub(super) fn replaced(&self, decision: &Decision) -> Option<Ir> {
        let asked = Asked::read(decision)?;
        let mut amounts: Vec<i64> = asked.ends.iter().map(|(end, _)| end.amount).collect();
        amounts.sort_by_key(|amount| -asked.plain(*amount));
        amounts.dedup();
        let Some(&plain) = amounts.first() else {
            self.count("replaced.untold");
            let first = decision.actions().into_iter().next()?;
            return Some(decision.choose(&first));
        };
        if asked.mine {
            let life = decision
                .game
                .raw
                .get("players")
                .items()
                .iter()
                .find(|seat| seat.get("id").py_str() == decision.player_id.as_str())
                .and_then(|seat| seat.get("life").num())
                .unwrap_or(20.0) as i64;
            let lived: Vec<i64> = amounts
                .iter()
                .copied()
                .filter(|amount| asked.gains || life > *amount)
                .collect();
            if !lived.is_empty() {
                amounts = lived; // (an order that kills me is not one of two to compare)
            }
        }
        if !asked.mine || amounts.len() < 2 {
            // (a stated rule: the least damage to what is mine)
            let action = asked.at(plain);
            self.count("replaced.plain");
            self.say(
                decision,
                action.label(),
                format!("{}: it comes to {plain}.", action.label()),
                ir!({"model": V5}),
            );
            return Some(decision.choose(action));
        }
        let read = attempt(|| {
            self.replaced_weighed(decision, &asked, &amounts)
                .unwrap_or_else(|_| {
                    self.note("replaced: no net".into());
                    None
                })
        });
        let own = read.unwrap_or_else(|error| {
            self.note(error);
            None
        });
        Some(own.unwrap_or_else(|| {
            self.count("replaced.unread");
            decision.choose(asked.at(plain))
        }))
    }

    fn replaced_weighed(
        &self,
        decision: &Decision,
        asked: &Asked,
        amounts: &[i64],
    ) -> Found<Option<Ir>> {
        let bare = decision.bare();
        let there = amounts.iter().map(|amount| {
            let change = if asked.gains { *amount } else { -amount };
            (sym!("{amount}"), lives(&bare, change))
        });
        let found = self.positions_weighed(decision, &there.collect(), "replaced")?;
        let worth = |amount: &i64| {
            let value = found.get(&sym!("{amount}")).copied();
            (
                round_to(value.unwrap_or(f64::NEG_INFINITY), 6),
                asked.plain(*amount),
            )
        };
        let best = *first_max(amounts.iter(), |amount| worth(amount)).expect("two amounts");
        let action = asked.at(best);
        let shown: Vec<String> = ranked(&found)
            .iter()
            .map(|(key, v)| format!("{} ({key})", signed(*v)))
            .collect();
        self.say(
            decision,
            action.label(),
            format!(
                "{}: it comes to {best}; {} over the next turns.",
                action.label(),
                shown.join(", ")
            ),
            ir!({"model": V5}),
        );
        Ok(Some(decision.choose(action)))
    }

    /// What each of these positions, the ones my answers leave, is worth over the next turns, the stack resolved first.
    pub(super) fn positions_weighed(
        &self,
        decision: &Decision,
        there: &Map<Sym, Ir>,
        what: &str,
    ) -> Found<Map<Sym, f64>> {
        self.begins();
        let bare = decision.bare();
        let seat = self.seat(&bare)?;
        let tree = self.turn_tree(&seat, decision);
        let root = Rc::new(seat.marking.clone());
        // (what asks has left the stack: all that is there is still to resolve)
        let under = read_stack(
            &tree,
            &root,
            &decision.game.raw,
            decision.player_id,
            &|key| self.count(key),
        );
        if under.is_none() {
            self.count(&format!("{what}.stackUnread"));
        }
        let under = Rc::new(under.unwrap_or_default());
        let there: Map<Sym, Rc<Marking>> = there
            .iter()
            .map(|(key, raw)| {
                let marking = self.planner.marking(&seat.net, &bare.at(raw.clone()));
                (*key, Rc::new(marking))
            })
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
        let prior: Map<Sym, f64> = there
            .keys()
            .map(|key| (*key, tree.note(&root, &after(&tree, *key, &first).0, me())))
            .collect();
        let labels: Map<Sym, Sym> = there.keys().map(|key| (*key, *key)).collect();
        let play = |key: Sym, deal: &Rc<Tirage>| {
            let (after, held, deal) = (after.clone(), tree.clone(), deal.clone());
            self.game_of(&tree, &root, move || after(&held, key, &deal))
        };
        self.count(&format!("{what}.weighed"));
        Ok(self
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
            .unwrap_or_else(|| prior.clone()))
    }
}
