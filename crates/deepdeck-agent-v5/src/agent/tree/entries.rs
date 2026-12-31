//! "You may pay 2 life. If you don't, it enters tapped": both are played out over the next turns, from the position with the land
//! as it would be there. It is asked when no line in progress has decided it: a land a fetch land found, most of the time.

use super::{V5, ranked};
use crate::agent::adversary::{card_name, declines};
use crate::agent::decision::{Action, Decision, attempt, fold, text};
use crate::agent::planner::names;
use crate::agent::stack::read_stack;
use crate::agent::value::{Found, TreeAgent, me, signed};
use crate::search::turn_tree::{Tirage, TurnTree};
use deepdeck_net::cards::readers::{entry_discard, own_entry};
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Ir, Map, Marking, Sym, ir, sym};
use std::rc::Rc;

/// The Engine's name of a payment asked as a permanent would enter.
const ENTRY_COST: &str = "costPayment:entryReplacement:";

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

/// `raw` with these cards, wherever they are, in their owner's graveyard.
fn in_graveyard(raw: &Ir, ids: &[Sym]) -> Ir {
    let is_one = |c: &Ir| ids.iter().any(|id| c.get("instanceId").sym() == Some(*id));
    let seats = raw.get("players").items().iter().map(|seat| {
        let mut out = seat.clone();
        let mut gone: Vec<Ir> = vec![];
        for zone in ["hand", "exile", "battlefield"] {
            let (went, left): (Vec<Ir>, Vec<Ir>) =
                seat.get(zone).items().iter().cloned().partition(is_one);
            if !went.is_empty() {
                out = out.with(zone, Ir::list(left));
                gone.extend(went);
            }
        }
        let there = seat.get("graveyard").items().iter().cloned();
        out.with(
            "graveyard",
            Ir::list(there.chain(gone).collect::<Vec<Ir>>()),
        )
    });
    raw.with("players", Ir::list(seats.collect::<Vec<Ir>>()))
}

impl TreeAgent {
    /// "If this would enter, you may discard a land card instead. If you do, put it onto the battlefield. If you don't, put it
    /// into its owner's graveyard": the card the line played gives up, or each card and none, played out. None for another choice.
    pub(super) fn entry_discarded(&self, decision: &Decision) -> Option<Ir> {
        decision.request_id.as_str().strip_prefix(ENTRY_COST)?;
        let card = decision.raw().get("sourceCard").clone();
        if entry_discard(card.get("definition")).is_null() {
            return None;
        }
        let name = text(card.get("definition").get("name"));
        let actions = decision.actions();
        let none = actions.iter().find(|a| declines(a))?;
        // (two copies of one card are one choice)
        let mut given: Vec<(Sym, Sym, &Action)> = vec![];
        for action in actions.iter().filter(|a| !declines(a)) {
            let id = action.decisions().get("costDiscardCard").sym()?;
            let gives = card_name(decision, id)?;
            if !given.iter().any(|(_, known, _)| *known == gives) {
                given.push((id, gives, action));
            }
        }
        if let Some(planned) = self.planned_entry_discard(name, &given) {
            self.count("entry.discardPlanned");
            self.say(
                decision,
                planned.label(),
                format!("{}: the line played gives it up.", planned.label()),
                ir!({"model": V5}),
            );
            return Some(decision.choose(planned));
        }
        let read = attempt(|| {
            self.entry_discard_weighed(decision, &card, &given, none)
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
            // (a stated rule: nothing is given up without being weighed)
            self.count(&format!("entry.unread.{name}"));
            self.say(
                decision,
                none.label(),
                format!(
                    "{}: the position is not read, and nothing is given up.",
                    none.label()
                ),
                ir!({"model": V5, "unread": name}),
            );
            decision.choose(none)
        }))
    }

    /// The option that gives up the card the line played has for it, once; None when it has none, or not any more.
    fn planned_entry_discard<'a>(
        &self,
        name: Sym,
        given: &[(Sym, Sym, &'a Action)],
    ) -> Option<&'a Action> {
        let mut planned = self.planner.planned.borrow_mut();
        let own = names(Some(name));
        let at = planned
            .discards
            .iter()
            .position(|(by, _, instead)| *instead && by.is_some_and(|by| own.contains(&by)))?;
        let (_, card, _) = planned.discards.remove(at);
        let (.., action) = given
            .iter()
            .find(|(_, gives, _)| fold(gives) == card || names(Some(*gives)).contains(&card))?;
        Some(action)
    }

    fn entry_discard_weighed(
        &self,
        decision: &Decision,
        card: &Ir,
        given: &[(Sym, Sym, &Action)],
        none: &Action,
    ) -> Found<Option<Ir>> {
        self.max_ms.set(self.full_ms); // (as much as a play: the card given up may be the next land)
        self.begins();
        let bare = decision.bare();
        let seat = self.seat(&bare)?;
        let tree = self.turn_tree(&seat, decision);
        let root = Rc::new(seat.marking.clone());
        // (what enters is no object of the stack any more: all the others are still to resolve)
        let source = card.get("instanceId").clone();
        let raw = &decision.game.raw;
        let left = raw.get("stack").items().iter();
        let left = left.filter(|o| {
            o.get("abilityKind").truthy() || *o.get("card").get("instanceId") != source
        });
        let raw = raw.with("stack", Ir::list(left.cloned().collect::<Vec<Ir>>()));
        let under = read_stack(&tree, &root, &raw, decision.player_id, &|what| {
            self.count(what)
        });
        if under.is_none() {
            self.count("entry.stackUnread");
        }
        let under = Rc::new(under.unwrap_or_default());
        let on_table = entered(&bare, card, false, 0.0);
        let no = Sym::new("none");
        let lost = in_graveyard(&on_table, source.sym().as_slice());
        let gone = Sym::new("discarded:me");
        let mut there: Map<Sym, Rc<Marking>> = Map::default();
        let mut labels: Map<Sym, Sym> = Map::default();
        for (id, gives, action) in given {
            let raw = in_graveyard(&on_table, &[*id]);
            let mut m = self.planner.marking(&seat.net, &bare.at(raw));
            if seat.net.has(gone) {
                m.set(gone, m.at(gone) + 1.0);
            }
            let key = sym!("gives {gives}");
            there.insert(key, Rc::new(m));
            labels.insert(key, action.label());
        }
        there.insert(no, Rc::new(self.planner.marking(&seat.net, &bare.at(lost))));
        labels.insert(no, none.label());
        let there = Rc::new(there);
        let after = {
            let (root, there) = (root.clone(), there.clone());
            Rc::new(move |tree: &TurnTree, key: Sym, deal: &Tirage| {
                *tree.root.borrow_mut() = root.clone();
                let (m, mut order) = tree.melange(&there[&key], deal);
                let m = tree.pioche(tree.net.settle(&m), &mut order);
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
        let best = *first_max(prior.keys(), |key| score(key)).expect("none is always possible");
        let action = given
            .iter()
            .find(|(_, gives, _)| best == sym!("gives {gives}"))
            .map_or(none, |(.., action)| *action);
        let shown: Vec<String> = ranked(&found)
            .iter()
            .take(4)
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
