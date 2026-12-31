//! A repetition played on without weighing each of its moves again: "this round trip until one of these cards has come", or a
//! line that wins. Each move and each answer is made through the Engine as any other. Before each of my moves the rest is
//! played in the net from the position the Engine shows: once it is not there any more (they answered, a piece is gone), or a
//! card looked for has come, the repetition is over and the position is weighed as any other.

use super::optional::{Performed, pay_or_not, paying, resolving, yes_and_no};
use super::{REPEAT_SHARE, V5, waits};
use crate::agent::adversary::{Fit, fits_targets};
use crate::agent::decision::{Action, Decision, attempt, text};
use crate::agent::planner::{meet, names};
use crate::agent::value::{TreeAgent, me};
use crate::search::digs::{Found, dig, dig_round, played_through, wins_through};
use crate::search::repeats::{Effort, Played};
use crate::search::scenarios::{Choice, Line};
use crate::search::step::Step;
use crate::search::turn_tree::TurnTree;
use deepdeck_net::pynum::{first_max, round_to};
use deepdeck_net::{Ir, Live, Map, Marking, Set, Sym, Transition, ir, sym};
use std::rc::Rc;
use std::sync::Arc;

/// The part of a decision's time for what a round trip that draws may lead to, once there is one.
const DIG_SHARE: f64 = 0.25;
/// The hands of theirs it is played against, to say how often they stop it.
const HANDS: usize = 12;

/// What the moves of a repetition are for.
#[derive(Clone, Debug)]
enum Aim {
    /// The line wins once it is played to its end; with a card of my hand, the rest of it not looked at.
    Win { kept: Option<Sym> },
    /// The moves from `trip` on are made again until one of these cards has come: the copies of each in my library as it
    /// began, and the last round it may come in.
    Card {
        trip: usize,
        drawn: usize,
        wanted: Map<Sym, (f64, usize)>,
        chance: f64,
    },
}

/// A repetition: what is played, move after move, with the answers to what each asks.
#[derive(Clone, Debug)]
pub struct Script {
    label: Sym,
    turn: i64,
    moves: Vec<Played>,
    aim: Aim,
    /// The next move, the rounds begun, and the answers of the move being made.
    at: usize,
    round: usize,
    answers: Played,
}

impl Script {
    pub(super) fn repeated(decision: &Decision, label: Sym, moves: Vec<Played>) -> Self {
        Self::new(decision, label, moves, Aim::Win { kept: None })
    }

    fn new(decision: &Decision, label: Sym, moves: Vec<Played>, aim: Aim) -> Self {
        Self {
            label,
            turn: decision.game.turn(),
            moves,
            aim,
            at: 0,
            round: 1,
            answers: vec![],
        }
    }

    /// Its next move is made: the one after it is next.
    fn moves_on(&mut self) {
        self.answers = self.moves[self.at][1..].to_vec();
        self.at += 1;
        if let Aim::Card { trip, .. } = self.aim
            && self.at == self.moves.len()
        {
            self.at = trip;
            self.round += 1;
        }
    }

    /// Whether the rest of it is there in this position.
    fn holds(&self, net: &Live, m: &Marking) -> bool {
        let round = &dig_round(net, me());
        match &self.aim {
            Aim::Win { kept: None } => {
                crate::search::repeats::wins_on(net, m, me(), &self.moves[self.at..])
            }
            Aim::Win { kept } => wins_through(net, m, me(), &self.moves[self.at..], round, *kept),
            Aim::Card { trip, wanted, .. } => {
                let last = wanted.values().map(|(_, last)| *last).max();
                let rest = &self.moves[self.at..];
                last.is_some_and(|last| self.round <= last || self.at > *trip)
                    && played_through(net, m, me(), rest, round, None).is_some()
            }
        }
    }

    /// The card looked for that has come.
    fn come(&self, m: &Marking) -> Option<Sym> {
        let Aim::Card { wanted, .. } = &self.aim else {
            return None;
        };
        let gone = |card: &Sym, there: f64| m.at(sym!("lib:me:{card}")) < there;
        let mut come = wanted
            .iter()
            .filter(|(card, (there, _))| gone(card, *there));
        come.next().map(|(card, _)| *card)
    }

    /// What it is, for the record of the decision.
    fn told(&self, m: &Marking) -> Ir {
        match &self.aim {
            Aim::Win { kept } => ir!({
                "goal": "win", "with": Ir::from(*kept),
                "move": self.at as i64, "of": self.moves.len() as i64
            }),
            Aim::Card {
                trip,
                drawn,
                wanted,
                chance,
            } => ir!({
                "goal": "find", "cards": Ir::list(wanted.keys().map(|card| Ir::Str(*card)).collect::<Vec<Ir>>()),
                "round": self.round as i64, "moves": (self.moves.len() - trip) as i64,
                "drawnEachRound": *drawn as i64, "library": m.at(Sym::new("lib:me")),
                "chance": round_to(*chance, 4)
            }),
        }
    }
}

impl TreeAgent {
    /// What a round trip that draws leads to from here, looked for with a part of the time of its own.
    pub(super) fn dig_found(
        &self,
        decision: &Decision,
        tree: &TurnTree,
        root: &Marking,
    ) -> Option<Found> {
        if !decision.is("priority") || decision.game.raw.get("stack").truthy() {
            return None;
        }
        let left = self.left();
        let begins = self.now();
        let in_time = |share: f64| self.counted.is_some() || self.now() < begins + share * left;
        let found = dig(
            &tree.net,
            root,
            me(),
            Effort::default(),
            &|| in_time(REPEAT_SHARE),
            &|| in_time(DIG_SHARE),
        );
        match &found {
            Some(Found::Now(..)) => self.count("dig.wins"),
            Some(Found::Dig(_)) => self.count("dig.found"),
            None => {}
        }
        found
    }

    /// `choice` with the repetition as its best line, when it is worth more. A dig is worth what the card looked for wins, as
    /// often as it comes; as often as they would answer a move of it, no more than waiting.
    pub(super) fn dug_for(
        &self,
        mut choice: Choice,
        found: Option<Found>,
        tree: &Rc<TurnTree>,
        root: &Rc<Marking>,
        decision: &Decision,
    ) -> Choice {
        let Some(found) = found else {
            return choice;
        };
        let net = &tree.net;
        let (moves, kept, chance, aim, what) = match found {
            Found::Now(card, line) => {
                let aim = Aim::Win { kept: Some(card) };
                (
                    line.line,
                    Some(card),
                    1.0,
                    aim,
                    sym!("until they have lost, with {card}"),
                )
            }
            Found::Dig(dig) => {
                let wanted: Map<Sym, (f64, usize)> = dig
                    .wanted
                    .iter()
                    .map(|(card, last)| (*card, (root.at(sym!("lib:me:{card}")), *last)))
                    .collect();
                let cards: Vec<&str> = wanted.keys().map(|card| card.as_str()).collect();
                let what = sym!("again until {} has come", cards.join(" or "));
                let aim = Aim::Card {
                    trip: dig.before.len(),
                    drawn: dig.drawn,
                    wanted,
                    chance: dig.chance,
                };
                let moves = dig
                    .before
                    .into_iter()
                    .chain(dig.trip)
                    .collect::<Vec<Played>>();
                (moves, None, dig.chance, aim, what)
            }
        };
        let Some(first) = moves.first().and_then(|played| played.first()).copied() else {
            return choice;
        };
        let first = net.transitions.need(first);
        let Some(after) = net.try_fire(root, &first).map(|m| net.settle(&m)) else {
            return choice;
        };
        let waiting = choice
            .lines
            .iter()
            .filter(|li| waits(net, li))
            .map(|li| li.value);
        let waiting = first_max(waiting, |v| *v).unwrap_or(choice.standing);
        let mine = crate::search::digs::veiled((**root).clone(), me(), kept);
        let deals = self.deals(decision, root);
        let stopped = attempt(|| {
            let answered = (0..HANDS).filter(|n| {
                let (m, _) = tree.melange(&mine, &deals.get(*n));
                tree.repond(&m, &moves[..moves.len().min(12)], root)
            });
            answered.count() as f64 / HANDS as f64
        })
        .unwrap_or_else(|error| {
            self.note(error);
            1.0
        });
        let won = chance * (1.0 - stopped);
        let value = won + (1.0 - won) * waiting.min(1.0);
        let label = sym!("{}, {what}", first.label);
        let line = Line {
            value,
            plays: 1,
            weighed: true,
            ..Line::new(vec![Step::new(first.id)], after, label)
        };
        if choice.best.as_ref().is_some_and(|best| best.value >= value) {
            self.count("dig.notBest");
            return choice;
        }
        if self.move_of(decision, net, &line).is_none() {
            self.count("dig.notOffered");
            return choice;
        }
        self.scripts
            .borrow_mut()
            .push(Script::new(decision, label, moves, aim));
        choice.lines.push(line.clone());
        choice.best = Some(line);
        choice
    }

    /// The line chosen is a repetition: it is played on from its first move.
    pub(super) fn begins_script(&self, played: Option<&Line>) {
        let found = std::mem::take(&mut *self.scripts.borrow_mut());
        let mut held = found
            .into_iter()
            .find(|script| played.is_some_and(|line| line.label == script.label));
        if let Some(script) = &mut held {
            self.count("script.begun");
            script.moves_on();
        }
        *self.script.borrow_mut() = held;
    }

    /// The next move of the repetition being played, or the answer it has for this question. None: it has none.
    pub(super) fn script_goes_on(&self, decision: &Decision) -> Option<Ir> {
        let script = self.script.borrow().clone()?;
        let ends = |why: &str| {
            self.count(&format!("script.{why}"));
            *self.script.borrow_mut() = None;
            None
        };
        if decision.game.turn() != script.turn {
            return ends("turned");
        }
        if decision.is("resolutionChoice") {
            return attempt(|| self.scripted(decision, &script)).unwrap_or_else(|error| {
                self.note(error);
                None
            });
        }
        if !decision.is("priority") {
            return None;
        }
        if let Some(top) = decision.game.stack().last() {
            if top.get("controller").py_str() != decision.player_id.as_str() {
                return ends("answered"); // (they did something: it is weighed)
            }
            let passing = decision.first("passPriority")?;
            self.count("script.waits");
            self.tells(decision, &script, passing.label(), &Marking::new());
            return Some(decision.choose(&passing));
        }
        let read = attempt(|| {
            let seat = self.seat(decision).ok()?;
            let m = &seat.marking;
            if let Some(card) = script.come(m) {
                return Some(Err(format!("come.{card}")));
            }
            let holds = script.at < script.moves.len() && script.holds(&seat.net, m);
            if !holds {
                return Some(Err("gone".to_owned()));
            }
            let step = Step::new(script.moves[script.at][0]);
            let actions = self.offered(decision, &seat.net, &[step]);
            let actions = actions.filter(|a| !a.is_empty());
            Some(match actions {
                Some(actions) => Ok((actions, m.clone())),
                None => Err("notOffered".to_owned()),
            })
        });
        let (actions, m) = match read {
            Ok(Some(Ok(found))) => found,
            Ok(Some(Err(why))) => return ends(&why),
            Ok(None) => return ends("noNet"),
            Err(error) => {
                self.note(error);
                return ends("error");
            }
        };
        let mut script = script;
        self.tells(decision, &script, actions[0].label(), &m);
        script.moves_on();
        *self.script.borrow_mut() = Some(script);
        *self.plan.borrow_mut() = None;
        *self.performed.borrow_mut() = None;
        self.count("script.played");
        Some(decision.choose(&actions[0]))
    }

    fn tells(&self, decision: &Decision, script: &Script, choice: Sym, m: &Marking) {
        self.say(
            decision,
            choice,
            format!("{choice}: {}.", script.label),
            ir!({"model": V5, "repetition": script.told(m)}),
        );
    }

    /// The answer the move being made has for what an ability of mine asks as it is put on the stack or resolves.
    fn scripted(&self, decision: &Decision, script: &Script) -> Option<Ir> {
        let asked = decision.request_id;
        let actions = decision.actions();
        if asked.starts_with("triggerOrder:") {
            let given = actions.first()?; // (each was read by itself: any order)
            self.tells(decision, script, given.label(), &Marking::new());
            return Some(decision.choose(given));
        }
        let card = names(Some(text(
            decision
                .raw()
                .get("sourceCard")
                .get("definition")
                .get("name"),
        )));
        let seat = self.seat(&decision.bare()).ok()?;
        let net = &seat.net;
        let ways: Vec<Arc<Transition>> = script
            .answers
            .iter()
            .map(|id| net.transitions.need(*id))
            .filter(|t| t.is("trigger") && meet(&card, &names(t.card)))
            .collect();
        if asked.starts_with("triggerTargets:") {
            let fit = |wanted: Fit| {
                let fits = |a: &&Action| {
                    let mut ways = ways.iter();
                    ways.any(|way| fits_targets(decision, net, way, a) == wanted)
                };
                actions.iter().find(fits)
            };
            let aimed = fit(Fit::Exact).or_else(|| fit(Fit::ByName))?;
            self.count("script.aimed");
            self.tells(decision, script, aimed.label(), &Marking::new());
            return Some(decision.choose(aimed));
        }
        let pays = decision.request_id.starts_with("optionalPayment:");
        let (yes, no) = if pays {
            pay_or_not(&actions)
        } else {
            yes_and_no(&actions)
        }?;
        let way = ways.first()?;
        if way.told("declined").truthy() {
            self.count("script.declined");
            self.tells(decision, script, no.label(), &Marking::new());
            return Some(decision.choose(no));
        }
        let taken = paying(decision, &actions, way)
            .or_else(|| self.given_away(decision, script, &seat.marking, &actions))
            .unwrap_or(yes);
        *self.performed.borrow_mut() = resolving(decision).map(|stack| Performed {
            stack,
            way: way.clone(),
        });
        self.count("script.performed");
        self.tells(decision, script, taken.label(), &Marking::new());
        Some(decision.choose(taken))
    }

    /// Of the cards that may be discarded for it, none the repetition is for: the one that leaves the best position.
    fn given_away<'a>(
        &self,
        decision: &Decision,
        script: &Script,
        m: &Marking,
        actions: &'a [Action],
    ) -> Option<&'a Action> {
        let kept: Set<Sym> = match &script.aim {
            Aim::Win { kept } => kept.iter().copied().collect(),
            Aim::Card { wanted, .. } => wanted.keys().copied().collect(),
        };
        let kept: Vec<Set<Sym>> = kept.iter().map(|card| names(Some(*card))).collect();
        let seat = self.seat(&decision.bare()).ok()?;
        let tree = self.turn_tree(&seat, decision);
        let root = Rc::new(m.clone());
        let options: Vec<(&Action, bool, f64)> = actions
            .iter()
            .filter_map(|action| {
                let id = action.decisions().get("costDiscardCard").sym()?;
                let card = names(Some(decision.game.card(Some(id))?.name()));
                let is = |p: Sym| {
                    let held = p.strip_prefix("hand:me:").map(Sym::new);
                    held.is_some_and(|held| meet(&card, &names(Some(held))))
                };
                let (place, _) = m.iter().find(|(p, _)| is(*p))?;
                let name = place.strip_prefix("hand:me:")?;
                let mut after = m.clone();
                for (p, n) in [
                    (place, -1.0),
                    (Sym::new("hand:me"), -1.0),
                    (sym!("gy:me:{name}"), 1.0),
                    (Sym::new("gy:me"), 1.0),
                ] {
                    after.add(p, n);
                }
                let free = !kept.iter().any(|kept| meet(kept, &card));
                Some((action, free, tree.note(&root, &after, me())))
            })
            .collect();
        let best = first_max(options, |(_, free, value)| (*free, *value))?;
        Some(best.0)
    }
}
