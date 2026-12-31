//! The answers of the line a move was chosen for, for the questions it meets on its way: a target, a payment, a "you may", the
//! order of triggers. A question is weighed afresh only when the line holds no answer to it, or when the position is not the one
//! it was chosen in: the opponent did something, a card was drawn. Each of these is counted, by the kind of question.

use super::optional::paying;
use super::{V5, waits};
use crate::agent::decision::{Action, Decision, text};
use crate::agent::stack::ways;
use crate::agent::value::{TreeAgent, me};
use crate::search::scenarios::Line;
use crate::search::step::Step;
use crate::search::turn_tree::TurnTree;
use deepdeck_net::{Ir, Live, Marking, Set, Sym, Transition, ir};

/// The environment variable that turns the check on: each value told is held against the next one.
const CHECK: &str = "DEEPDECK_V5_CHECK";
/// A value that falls by so much with nothing new to be seen is told.
const FALL: f64 = 0.2;

/// What only the opponent, or a card drawn, changes between a move of mine and the questions it asks.
#[derive(Clone, Debug, Default, PartialEq)]
struct Standing {
    turn: i64,
    /// The cards in their hand, and in my library.
    held: usize,
    library: usize,
    /// Their permanents that are tapped, and their objects on the stack.
    tapped: Set<Sym>,
    stacked: Set<Sym>,
}

fn cards(zone: &Ir) -> usize {
    if zone.is_list() {
        zone.items().len()
    } else {
        zone.num().map_or(0, |n| n as usize)
    }
}

impl Standing {
    fn of(decision: &Decision) -> Self {
        let mut out = Self {
            turn: decision.game.turn(),
            ..Self::default()
        };
        for player in decision.game.players() {
            if player.get("id").py_str() == decision.player_id.as_str() {
                out.library = cards(player.get("library"));
                continue;
            }
            let hand = player.get("hand");
            out.held += if hand.is_list() {
                cards(hand)
            } else {
                cards(player.get("handCount").or(player.get("handSize")))
            };
            let board = player.get("battlefield").items().iter();
            let tapped = board.filter(|card| card.get("tapped").truthy());
            out.tapped
                .extend(tapped.map(|card| text(card.get("instanceId"))));
        }
        for item in decision.game.stack() {
            if item.get("controller").py_str() != decision.player_id.as_str() {
                out.stacked.insert(text(item.get("id")));
            }
        }
        out
    }

    /// Whether what I see now is what I saw then: nothing they paid for, cast or drew, and no card of mine drawn. (What a move
    /// of mine did to their board is no surprise.)
    fn is_still(&self, now: &Self) -> bool {
        self.turn == now.turn
            && self.held == now.held
            && self.library == now.library
            && now.tapped.is_subset(&self.tapped)
            && now.stacked.is_subset(&self.stacked)
    }
}

/// The transitions of the line being played that answer what its move asks.
#[derive(Clone, Debug)]
pub struct Carried {
    from: Standing,
    label: Sym,
    answers: Vec<Sym>,
}

/// The value told last, and what was seen then.
#[derive(Clone, Debug)]
pub struct Told {
    from: Standing,
    asked: Sym,
    value: f64,
}

impl TreeAgent {
    /// The line whose first move is played now: that move, and the answers that follow it up to the next one.
    pub(super) fn carries(&self, decision: &Decision, net: &Live, played: Option<&Line>) {
        match played.filter(|line| !waits(net, line)) {
            Some(line) => self.carries_steps(decision, net, line.label, &line.steps),
            None => *self.carried.borrow_mut() = None,
        }
    }

    /// The same for the next move of a plan.
    pub fn carries_steps(&self, decision: &Decision, net: &Live, label: Sym, steps: &[Step]) {
        let steps = steps.iter().map(|s| net.transitions.need(s.transition));
        let mut answers: Vec<Sym> = vec![];
        for t in steps.filter(|t| !t.is("mana")) {
            let plays = ["cast", "activate", "land", "attack", "block", "pass"];
            if plays.iter().any(|kind| t.is(kind)) && !answers.is_empty() {
                break;
            }
            answers.push(t.id);
        }
        *self.carried.borrow_mut() = Some(Carried {
            from: Standing::of(decision),
            label,
            answers,
        });
    }

    /// An answer weighed for a question: what it was chosen for answers those that follow.
    pub(super) fn carries_on(&self, decision: &Decision, label: Sym, way: Sym) {
        let mut held = self.carried.borrow_mut();
        let now = Standing::of(decision);
        match held.as_mut().filter(|held| held.from.is_still(&now)) {
            Some(held) => held.answers.push(way),
            None => {
                *held = Some(Carried {
                    from: now,
                    label,
                    answers: vec![way],
                });
            }
        }
    }

    /// The answers the line has, and what it is called, while the position is the one it was chosen in.
    pub(super) fn in_line(&self, decision: &Decision, kind: &str) -> Option<(Sym, Vec<Sym>)> {
        let held = self.carried.borrow().clone();
        let Some(held) = held else {
            self.count(&format!("line.none.{kind}"));
            return None;
        };
        if !held.from.is_still(&Standing::of(decision)) {
            *self.carried.borrow_mut() = None;
            self.count(&format!("line.surprised.{kind}"));
            return None;
        }
        Some((held.label, held.answers))
    }

    /// The one of these ways that is the line's own answer; what the line does not hold is counted, and weighed.
    pub(super) fn line_answer(
        &self,
        decision: &Decision,
        kind: &str,
        ways: impl Iterator<Item = Sym>,
    ) -> Option<(Sym, Sym)> {
        let (label, answers) = self.in_line(decision, kind)?;
        // (the last one said: a target chosen for what it leads to comes after the move that asked for it)
        let place = |way: &Sym| answers.iter().rposition(|id| id == way);
        let found = ways.filter_map(|way| Some((place(&way)?, way))).max();
        let Some((_, way)) = found else {
            self.count(&format!("line.notInIt.{kind}"));
            return None;
        };
        self.count(&format!("line.followed.{kind}"));
        Some((label, way))
    }

    pub(super) fn says_carried(&self, decision: &Decision, choice: Sym, label: Sym) {
        self.say(
            decision,
            choice,
            format!("{choice}: the answer of the line being played ({label})."),
            ir!({"model": V5, "carried": label}),
        );
    }

    /// The order the line has for these triggers of mine, the first to resolve first. None when it does not hold each of them.
    pub(super) fn carried_order(
        &self,
        decision: &Decision,
        tree: &TurnTree,
        root: &Marking,
        mine: &[&Ir],
    ) -> Option<(Sym, Vec<usize>)> {
        let (label, answers) = self.in_line(decision, "order")?;
        let place = |item: &Ir| {
            let known = ways(tree, root, item, me()).moves;
            answers
                .iter()
                .position(|id| known.iter().any(|(way, _)| way.id == *id))
        };
        let places: Option<Vec<usize>> = mine.iter().map(|item| place(item)).collect();
        let Some(places) = places else {
            self.count("line.notInIt.order");
            return None;
        };
        self.count("line.followed.order");
        let mut order: Vec<usize> = (0..mine.len()).collect();
        order.sort_by_key(|i| places[*i]);
        Some((label, order))
    }

    /// The Engine's yes for a way that takes a card named by the way.
    pub(super) fn yes_for<'a>(
        decision: &Decision,
        actions: &'a [Action],
        way: Option<&Transition>,
        yes: &'a Action,
    ) -> &'a Action {
        way.and_then(|way| paying(decision, actions, way))
            .unwrap_or(yes)
    }

    /// Off unless the check is asked for: the value of this decision held against the one told before it. It is told when it
    /// falls with nothing new to be seen.
    pub(super) fn checks_value(&self, decision: &Decision) {
        let value = self.worth_now.take();
        if !self.checks.get() {
            return;
        }
        let now = Standing::of(decision);
        if let Some(value) = value {
            let before = self.told_last.borrow().clone();
            if let Some(told) = before.filter(|told| told.from.is_still(&now)) {
                self.count("check.compared");
                if told.value - value >= FALL {
                    self.count("check.fell");
                    eprintln!(
                        "[check] {:+.2} -> {value:+.2}: {} then {}",
                        told.value, told.asked, decision.request_id
                    );
                }
            }
            *self.told_last.borrow_mut() = Some(Told {
                from: now,
                asked: decision.request_id,
                value,
            });
        }
    }
}

/// Whether the check is asked for.
pub fn checks() -> bool {
    std::env::var(CHECK).is_ok_and(|on| !on.is_empty() && on != "0")
}

#[cfg(test)]
mod tests {
    use super::Standing;
    use deepdeck_net::Sym;

    #[test]
    fn what_they_do_is_a_surprise_and_what_i_do_to_them_is_none() {
        let mut then = Standing {
            turn: 3,
            held: 4,
            library: 40,
            ..Standing::default()
        };
        then.tapped.insert(Sym::new("their land"));
        // the land that was tapped is gone
        let gone = Standing {
            tapped: Default::default(),
            ..then.clone()
        };
        assert!(then.is_still(&gone));
        // they tapped another one, cast something, or I drew
        let mut paid = then.clone();
        paid.tapped.insert(Sym::new("another"));
        let mut cast = then.clone();
        cast.stacked.insert(Sym::new("stack:9"));
        let drawn = Standing {
            library: 39,
            ..then.clone()
        };
        for other in [paid, cast, drawn] {
            assert!(!then.is_still(&other));
        }
    }
}
