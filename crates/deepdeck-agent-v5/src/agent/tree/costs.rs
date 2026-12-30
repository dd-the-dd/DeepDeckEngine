//! The cards of my graveyard exiled to cast a spell (delve, escape): each set is the position it leaves once the spell resolves,
//! played out over the next turns. What a card would still do from the graveyard, and what the spell counts among the cards
//! exiled with it, are told apart there.

use super::sets::Among;
use super::taken::{After, called};
use super::unless::with_permanents;
use super::{Move, V5, front, py_name};
use crate::agent::adversary::card_name;
use crate::agent::decision::{Action, Decision, attempt};
use crate::agent::stack::ways;
use crate::agent::value::{Found, TreeAgent, me};
use crate::search::turn_tree::{Objet, Tirage, TurnTree};
use deepdeck_net::{Arcs, Ir, Map, Sym, Transition, ir, sym};
use std::rc::Rc;
use std::sync::Arc;

const PAYING: &str = "castingCost:";
const ASKED: [&str; 2] = ["delveCards", "escapeExileCards"];
const REQUEST: &str = "delveReq:";

/// `castingCost:<card>:delveCards`: the card that is cast.
fn paying(decision: &Decision) -> Option<Sym> {
    let rest = decision.request_id.as_str().strip_prefix(PAYING)?;
    let (card, asked) = rest.rsplit_once(':')?;
    ASKED.contains(&asked).then(|| Sym::new(card))
}

/// The observation once the spell is on the stack: it has left its zone, and what pays for it is tapped.
fn announced(raw: &Ir, card: Sym, action: Option<&Action>) -> Ir {
    let sources: Vec<String> = action.map_or(vec![], |action| {
        let sources = action.raw().get("paymentSources").items();
        sources.iter().map(Ir::py_str).collect()
    });
    let raw = with_permanents(raw, |held| {
        let taps = sources.contains(&held.get("instanceId").py_str());
        Some(if taps {
            held.with("tapped", true)
        } else {
            held.clone()
        })
    });
    let seats = raw.get("players").items().iter().map(|seat| {
        let mut seat = seat.clone();
        for zone in ["hand", "graveyard", "exile"] {
            let there = seat.get(zone).items();
            if there.iter().any(|c| *c.get("instanceId") == *card) {
                let left = there.iter().filter(|c| *c.get("instanceId") != *card);
                let left = Ir::list(left.cloned().collect::<Vec<Ir>>());
                seat = seat.with(zone, left);
            }
        }
        seat
    });
    raw.with("players", Ir::list(seats.collect::<Vec<Ir>>()))
}

/// The place of a card of mine in this zone, as the net names it.
fn place(tree: &TurnTree, zone: &str, name: Sym) -> Sym {
    let whole = sym!("{zone}:me:{name}");
    if tree.net.has(whole) {
        return whole;
    }
    let known = tree.cartes.get(&me());
    let mut known = known.into_iter().flat_map(|cards| cards.keys());
    let same = known.find(|c| front(c) == front(&name));
    same.map_or(whole, |c| sym!("{zone}:me:{c}"))
}

/// What the spell gains for each card exiled with it, by its name in the net.
fn gained(tree: &TurnTree, requests: &[Sym]) -> Map<Sym, Arcs> {
    let mut out: Map<Sym, Arcs> = Map::default();
    for t in tree.net.transitions.values().filter(|t| t.is("delve")) {
        let asked = t.told("request").sym();
        let (Some(card), Some(_)) = (
            t.told("delves").sym(),
            asked.filter(|r| requests.contains(r)),
        ) else {
            continue;
        };
        let more = t.outputs.iter().filter(|(p, _)| !p.starts_with("exile:"));
        out.insert(card, more.copied().collect());
    }
    out
}

impl TreeAgent {
    /// The cards to exile. None for any other question.
    pub(super) fn exiled_for_a_cost(&self, decision: &Decision) -> Option<Ir> {
        let cast = paying(decision)?;
        let choice = decision.choice();
        if choice.kind() != "cardSelection" {
            return None;
        }
        let among = super::picks::among(decision, &choice);
        let name = py_name(card_name(decision, cast));
        let read = attempt(|| self.exile_weighed(decision, cast, name, &among));
        let set = match read {
            Ok(Ok(set)) => set,
            Ok(Err(_)) => {
                self.note("exiled for a cost: no net".into());
                None
            }
            Err(error) => {
                self.note(error);
                None
            }
        };
        let set = set.or_else(|| {
            // the stated rule: the cards that cost the least
            self.count(&format!("costs.unread.{name}"));
            let cheap = |id: Sym| {
                let card = decision.game.card(Some(id));
                -card.map_or(0.0, |c| {
                    deepdeck_net::cards::readers::mana_value(c.definition())
                })
            };
            let set = among.dearest(&cheap)?;
            self.say(
                decision,
                called(decision, &set),
                format!("{name}: what it exiles is not read; the cheapest cards go."),
                ir!({"model": V5, "unread": name}),
            );
            Some(set)
        })?;
        Some(decision.choose_cards(&set))
    }

    fn exile_weighed(
        &self,
        decision: &Decision,
        cast: Sym,
        name: Sym,
        among: &Among,
    ) -> Found<Option<Vec<Sym>>> {
        self.max_ms.set(self.full_ms); // (as much as a play: the spell is one)
        self.begins();
        let playing = self.playing.borrow().clone();
        let playing = playing.filter(|a| a.card_instance_id() == Some(cast));
        let source = decision.raw().get("sourceCard").clone();
        let raw = announced(&decision.game.raw, cast, playing.as_ref());
        let bare = decision.bare().at(raw);
        let seat = self.seat(&bare)?;
        let (tree, root) = (
            self.turn_tree(&seat, decision),
            Rc::new(seat.marking.clone()),
        );
        // the net's casts that exile as many cards, each with what it does once it is paid
        let item = ir!({"card": source, "controller": decision.player_id, "targets": Ir::empty()});
        let asks = |t: &Transition| -> Vec<Sym> {
            let asked = t.outputs.iter().map(|(p, _)| *p);
            asked.filter(|p| p.starts_with(REQUEST)).collect()
        };
        let count = |t: &Transition| -> f64 {
            let asked = t.outputs.iter().filter(|(p, _)| p.starts_with(REQUEST));
            asked.map(|(_, w)| w.value(&*root)).sum()
        };
        let exact = among.least() == among.most();
        let casts: Vec<(Move, Move)> = ways(&tree, &root, &item, me())
            .moves
            .into_iter()
            .filter(|(t, _)| {
                let n = count(t);
                n > 0.0 && (!exact || n == among.most() as f64)
            })
            .collect();
        if casts.is_empty() {
            self.count(&format!("costs.spellUnread.{name}"));
        }
        let requests: Vec<Sym> = casts.iter().flat_map(|(t, _)| asks(t)).collect();
        let gained = gained(&tree, &requests);
        let under = self.under(decision, &tree, &root, "costs");
        let names: Map<Sym, Sym> = among
            .cards()
            .map(|id| (id, py_name(card_name(decision, id))))
            .collect();
        let after: After = {
            let (tree, root) = (tree.clone(), root.clone());
            Rc::new(move |ids: &[Sym], deal: &Tirage, _| {
                let (mut m, mut order) = tree.melange(&root, deal);
                *tree.root.borrow_mut() = root.clone();
                let mut more: Arcs = vec![];
                let mut step = |place: Sym, by: f64| {
                    if tree.net.has(place) {
                        let there = m.at(place) + by;
                        m.set(place, there.max(0.0));
                    }
                };
                for name in ids.iter().map(|id| names[id]) {
                    let from = place(&tree, "gy", name);
                    step("gy:me".into(), -1.0);
                    step(from, -1.0);
                    step("exile:me".into(), 1.0);
                    let called = Sym::from(from.trim_start_matches("gy:me:"));
                    more.extend(gained.get(&called).into_iter().flatten().copied());
                }
                let m = tree.net.settle(&m);
                // (what it exiles is chosen already: the spell asks for no card any more)
                let told: Vec<&str> = ids.iter().map(|id| names[id].as_str()).collect();
                let resolves = casts.iter().map(|(t, does)| {
                    let outputs = does.outputs.iter();
                    let mut outputs: Arcs = outputs
                        .filter(|(p, _)| !p.starts_with(REQUEST))
                        .copied()
                        .collect();
                    outputs.extend(more.iter().copied());
                    let does = Transition {
                        id: sym!("{}~{}", does.id, told.join("+")),
                        outputs,
                        ..Transition::clone(does)
                    };
                    (t.clone(), Arc::new(does))
                });
                let resolves: Vec<(Move, Move)> = resolves.collect();
                let spell = (!resolves.is_empty()).then(|| Objet::Choix(resolves));
                let left = spell.iter().chain(under.iter().map(|p| &*p.obj));
                (tree.pile(m, left, &root, &mut order), order)
            })
        };
        self.count("costs.weighed");
        self.sets_played(decision, name, among, &bare, (&tree, &root), after)
    }
}
