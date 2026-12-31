//! The repetition that wins, looked for again while something waits on the stack: once a move of it was answered, or a trigger
//! of mine resolves. I may let the stack resolve, or play over it first: tapping a creature that a trigger waiting there untaps,
//! before what they did to it resolves. What waits is resolved in the net, my triggers in each way they may, and the win is
//! looked for from the position that leaves. A win that relies on a choice of theirs is none.

use super::digs::Script;
use super::{REPEAT_SHARE, Timed, V5, may_answer};
use crate::agent::decision::{Decision, attempt};
use crate::agent::stack::{Pending, on_targets, read_stack, seen, ways};
use crate::agent::value::{Found, Seat, TreeAgent, me};
use crate::search::repeats::{Effort, Eye, Played, answered, lost, repeated_win, round};
use crate::search::step::Step;
use crate::search::turn_tree::{Objet, TurnTree};
use deepdeck_net::marking::MarkingKey;
use deepdeck_net::stop::catching;
use deepdeck_net::{Ir, Map, Marking, Set, Sym, Transition, ir, sym};
use std::rc::Rc;
use std::sync::Arc;

/// Something waiting on the stack, and each way it may resolve when it is mine and its player chooses.
struct Waits {
    object: Pending,
    ways: Vec<Objet>,
}

/// What to do now, over the stack: a move and its answers, or nothing; the answers of what waits; then the line that wins.
struct Won {
    now: Option<Arc<Transition>>,
    answers: Played,
    line: Vec<Played>,
}

impl TreeAgent {
    /// The marking with the windows this decision has once the stack is empty: what is played at sorcery speed is open again.
    pub(super) fn once_empty(&self, decision: &Decision, seat: &Seat, mut m: Marking) -> Marking {
        let bare = self.planner.marking(&seat.net, &decision.bare());
        let shut: Vec<Sym> = m
            .iter()
            .map(|(p, _)| p)
            .filter(|p| p.starts_with("window:"))
            .collect();
        for place in shut {
            m.set(place, 0.0);
        }
        for (place, n) in bare.iter().filter(|(p, _)| p.starts_with("window:")) {
            m.set(place, n);
        }
        m
    }

    /// The move, or the pass, a repetition that wins goes on with from here. None when there is none, or on their turn.
    pub(super) fn won_over_the_stack(&self, decision: &Decision) -> Found<Option<Ir>> {
        if !decision.game.is_my_turn() || !decision.game.step().contains("Main") {
            return Ok(None);
        }
        let seat = self.seat(&decision.answering(may_answer(decision)))?;
        let tree = self.turn_tree(&seat, decision);
        let root = Rc::new(seat.marking.clone());
        if round(&tree.net, me(), &|_| false).is_empty() {
            return Ok(None); // (nothing gives back what it takes)
        }
        tree.compte(&root);
        tree.c.borrow_mut().clear();
        let read = attempt(|| {
            catching(|| {
                let _timed = Timed(&*tree.e);
                tree.e.sides.begins(self.counted.is_none());
                let until = self.now() + REPEAT_SHARE * self.left().max(0.0);
                tree.e.deadline.set(Some(until));
                let more = || self.counted.is_some() || self.now() < until;
                self.over_the_stack(decision, &seat, &tree, &root, &more)
            })
        });
        let won = match read {
            Ok(Ok(Some(won))) => won,
            Ok(_) => return Ok(None),
            Err(error) => {
                self.note(error);
                return Ok(None);
            }
        };
        let action = match &won.now {
            None => decision.first("passPriority"),
            Some(t) => self
                .offered(decision, &seat.net, &[Step::new(t.id)])
                .and_then(|found| found.into_iter().next()),
        };
        let Some(action) = action else {
            self.count("stackWin.notOffered");
            return Ok(None);
        };
        self.count(if won.now.is_some() {
            "stackWin.answers"
        } else {
            "stackWin.waits"
        });
        let label = sym!("then {} moves until they have lost", won.line.len());
        let script = Script::under_way(decision, label, won.line, won.answers);
        *self.script.borrow_mut() = Some(script);
        *self.plan.borrow_mut() = None;
        self.say(
            decision,
            action.label(),
            format!("{}: {label}, read from this position.", action.label()),
            ir!({"model": V5, "repetition": ir!({"goal": "win", "overTheStack": won.now.is_some()})}),
        );
        Ok(Some(decision.choose(&action)))
    }

    fn over_the_stack(
        &self,
        decision: &Decision,
        seat: &Seat,
        tree: &TurnTree,
        root: &Rc<Marking>,
        more: &dyn Fn() -> bool,
    ) -> Option<Won> {
        let raw = &decision.game.raw;
        let net = &tree.net;
        let objects = read_stack(tree, root, raw, decision.player_id, &|what| {
            self.count(what)
        })?;
        let cards = seen(raw, decision.player_id);
        let items = raw.get("stack").items().iter().rev();
        let waits: Vec<Waits> = items
            .zip(objects)
            .map(|(item, object)| {
                let mine = object.side == me() && object.obj.coup().is("trigger");
                let known = mine.then(|| ways(tree, root, item, me()).moves);
                let known = known.and_then(|known| on_targets(tree, root, known, item, &cards));
                let known = known.unwrap_or_default().into_iter();
                let ways = known.map(|(way, effect)| Objet::Effet(way, effect));
                Waits {
                    ways: ways.collect(),
                    object,
                }
            })
            .collect();
        if waits.iter().any(|w| !w.object.read && w.ways.is_empty()) {
            return None; // (what it does is not read)
        }
        let every = |_: Sym| false;
        let known = &round(net, me(), &every);
        let veil = &|m: Marking| m;
        let eye = &Eye { round: known, veil };
        let foe = net.players.iter().copied().find(|q| *q != me())?;
        let quick = net.enabled_transitions(root).into_iter();
        let quick = quick.filter(|t| t.side == Some(me()) && (t.is("cast") || t.is("activate")));
        let mut tried: Set<MarkingKey> = Set::default();
        for now in [None].into_iter().chain(quick.map(Some)) {
            if !more() {
                self.count("stackWin.outOfTime");
                break;
            }
            let starts = match &now {
                None => vec![(vec![], (**root).clone())],
                Some(t) => match net.try_fire(root, t) {
                    Some(next) => answered(net, next, me(), vec![], eye),
                    None => continue,
                },
            };
            for (said, m) in starts {
                for (more_said, m) in left_by(tree, &waits, m, eye) {
                    let m = self.once_empty(decision, seat, m);
                    if !tried.insert(m.key()) {
                        continue;
                    }
                    let answers: Played = said.iter().chain(&more_said).copied().collect();
                    let line = if lost(&m, foe) {
                        Some(vec![])
                    } else {
                        repeated_win(net, &m, me(), Effort::default(), more).map(|won| won.line)
                    };
                    if let Some(line) = line {
                        return Some(Won { now, answers, line });
                    }
                }
            }
        }
        None
    }
}

/// The positions the stack may leave, the first to resolve first, with the answers my triggers were given.
fn left_by(tree: &TurnTree, waits: &[Waits], m: Marking, eye: &Eye) -> Vec<(Played, Marking)> {
    let net = &tree.net;
    let mut open: Vec<(Played, Marking, Vec<usize>)> =
        vec![(vec![], m, (0..waits.len()).collect())];
    let mut out: Map<MarkingKey, (Played, Marking)> = Map::default();
    let mut met: Set<(usize, MarkingKey)> = Set::default();
    while let Some((said, m, left)) = open.pop() {
        if left.is_empty() {
            out.entry(m.key()).or_insert((said, m));
            continue;
        }
        if !met.insert((left.len(), m.key())) {
            continue;
        }
        let top = &waits[left[0]];
        let mut next: Vec<(Option<Sym>, Marking, Vec<usize>)> = vec![];
        if top.ways.is_empty() {
            let all: Vec<&Objet> = left.iter().map(|at| &*waits[*at].object.obj).collect();
            let (after, countered) = tree.premier(&m, &all);
            let rest = left.iter().enumerate().skip(1);
            let rest = rest.filter(|(at, _)| Some(*at) != countered);
            next.push((None, after, rest.map(|(_, at)| *at).collect()));
        } else {
            for way in &top.ways {
                if let Some(after) = tree.resout_si(&m, way) {
                    next.push((Some(way.coup().id), after, left[1..].to_vec()));
                }
            }
        }
        for (id, after, rest) in next {
            // (what it asks in its turn is answered before the next object resolves)
            for (more, m) in answered(net, after, me(), vec![], eye) {
                let said = said.iter().copied().chain(id).chain(more).collect();
                open.push((said, m, rest.clone()));
            }
        }
    }
    out.into_values().collect()
}
