//! Port of `lines.py`: the lines a deck has, read from its effect graph, on the odds of their pieces alone.
//!
//! v5 only runs `deck_lines._PieceSearch`. So a node keeps what a `DeckLine` is made of: its notes, its timing, its damage and
//! its gain are not kept, a node with a condition is never expanded (`supports`), and the full search (`run`, `finish`,
//! `reason`, the land engine, the odds with mana) is not ported.

use crate::deck::cast_report::{Condition, card_condition, card_effect, card_rider};
use crate::deck::factors::{library_setter, library_win, net_draws};
use crate::deck::lethal::keywords_of;
use crate::deck::line_odds::{
    Alternative, Cost, DeckView, Group, LineModel, Then, ZERO, add_costs, cost_key, cost_total,
    exact_curve,
};
use crate::deck::loops::{GRAVEYARD, HAND, find_loops};
use crate::deck::win::{CLOCK_HITS, Push, WinTargets, combat_push, impact, toxic_of};
use deepdeck_net::cards::cast_profile::{matches, parse_cost};
use deepdeck_net::cards::routes::RouteFinder;
use deepdeck_net::pynum::{pymax, pymin, round_to};
use deepdeck_net::{Ir, Map, Set, Sym, sym};
use rustc_hash::FxHashMap;
use std::cell::RefCell;

pub const HORIZON: i64 = 6;

/// A requirement of a line still to be met.
#[derive(Clone, Debug)]
pub enum Open {
    /// The goal in the graveyard: the cards that put it there.
    Bin(Vec<Ir>),
    /// The same for a loop's piece.
    LoopBin(Sym, Vec<Ir>),
}

/// `lines.py:99`: a partial line.
#[derive(Clone, Debug)]
pub struct Node {
    pub priority: f64,
    pub order: usize,
    pub goal: Vec<Sym>,
    pub family: Sym,
    pub groups: Vec<Group>,
    pub open: Vec<Open>,
    pub impact: f64,
    pub condition: Option<Condition>,
}

/// The card an edge is of, "" for none.
pub(crate) fn card_of(edge: &Ir) -> Sym {
    let card = edge.get("provenance").get("card");
    if card.truthy() {
        card.py_str().into()
    } else {
        Sym::new("")
    }
}

/// `int(value or 0)`
pub(crate) fn whole(value: &Ir) -> i64 {
    value.num().unwrap_or(0.0) as i64
}

/// A printed power that is a number.
fn printed(card: &Ir) -> Option<i64> {
    let power = card.get("power");
    let text = if power.truthy() {
        power.py_str()
    } else {
        String::new()
    };
    (!text.is_empty() && text.chars().all(|c| c.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

/// `lines.py:151` and `deck_lines.py:175`: the line search on the odds of the pieces alone (every cost waived).
pub struct PieceSearch {
    pub graph: Ir,
    pub side: Sym,
    pub nodes: Map<Sym, Ir>,
    pub cards: Map<Sym, Ir>,
    pub definitions: Map<Sym, Ir>,
    pub deck: DeckView,
    pub win: WinTargets,
    routes: Map<Sym, Vec<Ir>>,
    max_land_mana: i64,
    fast_mana: i64,
    curves: RefCell<FxHashMap<Vec<Group>, Vec<f64>>>,
}

/// The threats and the routes of one cheat line.
type Family = (Map<Sym, f64>, Vec<Ir>);

impl PieceSearch {
    pub fn new(graph: Ir, side: Sym, definitions: &[Ir]) -> Self {
        let of_side = |x: &&Ir| x.get("side").sym() == Some(side);
        let nodes = graph
            .get("nodes")
            .items()
            .iter()
            .map(|n| (n.get("id").py_str().into(), n.clone()))
            .collect();
        let cards: Map<Sym, Ir> = graph
            .get("cards")
            .items()
            .iter()
            .filter(of_side)
            .map(|c| (c.get("name").py_str().into(), c.clone()))
            .collect();
        let deck = DeckView::from_graph_cards(&cards.values().cloned().collect::<Vec<Ir>>());
        let mut known: Map<Sym, Ir> = Map::default();
        for card in definitions {
            let name: Sym = card.get("name").py_str().into();
            if !card.get("isSideboard").truthy() && cards.contains_key(&name) {
                known.entry(name).or_insert_with(|| card.clone());
            }
        }
        let mut routes: Map<Sym, Vec<Ir>> = Map::default();
        for node in graph
            .get("nodes")
            .items()
            .iter()
            .filter(of_side)
            .filter(|n| n.get("type").text() == "route")
        {
            routes
                .entry(node.get("card").py_str().into())
                .or_default()
                .push(node.clone());
        }
        let max_land_mana = deck
            .lands
            .values()
            .map(|u| u.len() as i64)
            .max()
            .unwrap_or(1)
            .max(1);
        let fast_mana = deck
            .oneshot
            .iter()
            .map(|(n, u)| u.len() as i64 * deck.copies[n])
            .sum::<i64>()
            + 2 * deck.rituals.iter().map(|n| deck.copies[n]).sum::<i64>();
        let win = WinTargets::for_deck(deck.size());
        Self {
            side,
            nodes,
            cards,
            definitions: known,
            deck,
            win,
            routes,
            max_land_mana,
            fast_mana,
            curves: RefCell::default(),
            graph,
        }
    }

    pub(crate) fn edges(&self) -> &[Ir] {
        self.graph.get("edges").items()
    }

    fn mine<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a Ir> {
        self.edges()
            .iter()
            .filter(move |e| e.get("side").sym() == Some(self.side) && e.get("type").text() == kind)
    }

    pub(crate) fn rules(&self, name: Sym) -> &[Ir] {
        self.definitions
            .get(&name)
            .map_or(&[], |d| d.get("rules").items())
    }

    pub(crate) fn is_land(&self, name: Sym) -> bool {
        self.cards[&name].get("profile").get("isLand").truthy()
    }

    // -- goals and first steps

    /// (what the card does to the opponent's axes the turn it lands, what it does each turn after).
    pub fn push(&self, name: Sym) -> (Push, Push) {
        let effect = card_effect(&self.graph, &self.nodes, self.side, name);
        let rules = self.rules(name);
        let infect = keywords_of(rules).iter().any(|k| *k == *"infect");
        let attack = combat_push(effect.power, infect, toxic_of(rules));
        let extra = Push {
            life: 0.0,
            poison: effect.poison,
            mill: effect.mill,
        };
        let line = self
            .cards
            .get(&name)
            .map(|c| c.get("typeLine"))
            .filter(|l| l.truthy())
            .map_or(String::new(), Ir::py_str);
        let spell = line.contains("Instant") || line.contains("Sorcery");
        let nothing = Push::default();
        let once = Push::life(effect.damage) + if spell { extra } else { nothing };
        (once, attack + if spell { nothing } else { extra })
    }

    fn impact(&self, once: Push, per_turn: Push) -> f64 {
        impact(&once, &per_turn, &self.win, CLOCK_HITS)
    }

    /// Every card that moves an axis of the win, with its absolute impact.
    fn threats(&self) -> Map<Sym, f64> {
        self.cards
            .keys()
            .map(|name| {
                let (once, per_turn) = self.push(*name);
                (*name, self.impact(once, per_turn))
            })
            .filter(|(_, size)| *size > 0.0)
            .collect()
    }

    /// A creature that loses itself as it enters, with a piece that keeps it, turns its death into damage or flings it.
    fn rider_lines(&self) -> Vec<Node> {
        let side = self.side;
        let died = sym!("event:{side}:permanentDied");
        let converting: Set<Sym> = self
            .edges()
            .iter()
            .filter(|e| e.get("type").text() == "triggersOn" && e.get("from").sym() == Some(died))
            .filter_map(|e| e.get("to").sym())
            .collect();
        let (enters, hand) = (
            sym!("perm:{side}:stopsEnterTriggers"),
            sym!("res:{side}:hand"),
        );
        let mut stoppers: Map<Sym, Cost> = Map::default();
        let mut converters = stoppers.clone();
        let mut flings = stoppers.clone();
        let mut drawers = stoppers.clone();
        for edge in self.edges() {
            let card = card_of(edge);
            if edge.get("side").sym() != Some(side) || !self.cards.contains_key(&card) {
                continue;
            }
            let (kind, power_of, to) = (
                edge.get("type").text(),
                edge.get("powerOf").text(),
                edge.get("to").sym(),
            );
            if kind == "enables"
                && edge.get("stops").text() == "enterTriggers"
                && to == Some(enters)
            {
                stoppers.insert(card, self.cost(card));
            } else if kind == "targets"
                && power_of == "triggering"
                && edge
                    .get("from")
                    .sym()
                    .is_some_and(|from| converting.contains(&from))
            {
                converters.insert(card, self.cost(card));
            } else if kind == "targets" && matches!(power_of, "ownCreature" | "sacrificed") {
                flings.insert(card, self.cost(card));
            } else if kind == "produces" && to == Some(hand) && power_of == "sacrificed" {
                drawers.insert(card, self.cost(card));
            }
        }
        let none = Map::default();
        let mut nodes = Vec::new();
        for name in self.cards.keys().copied() {
            let value = card_effect(&self.graph, &self.nodes, side, name).rider_power;
            let Some(rider) = card_rider(&self.nodes, side, name).filter(|_| value > 0.0) else {
                continue;
            };
            let kept = self.impact(Push::default(), Push::life(value));
            let dealt = self.impact(Push::life(value), Push::default());
            let threat = Group::new(
                "threat",
                name,
                vec![Alternative::new(name, self.cost(name))],
            );
            let options = [
                (
                    "stopper",
                    if rider.get("when").text() == "enters" {
                        &stoppers
                    } else {
                        &none
                    },
                    "setup",
                ),
                ("deathTrigger", &converters, "setup"),
                ("fling", &flings, "deploy"),
                ("powerToCards", &drawers, "deploy"),
            ];
            for (family, pieces, phase) in options {
                let mut pieces: Vec<Alternative> = pieces
                    .iter()
                    .filter(|(c, _)| **c != name)
                    .map(|(c, cost)| Alternative::new(*c, cost.clone()))
                    .collect();
                if pieces.is_empty() {
                    continue;
                }
                pieces.sort_by_key(|a| a.card);
                let group = Group {
                    phase,
                    ..Group::new(family, family.into(), pieces)
                };
                // Cards are an advantage, not a win: half the weight of a clock of the same size.
                let weight = match family {
                    "powerToCards" => 0.5 * pymin(1.0, value / 12.0),
                    "stopper" => kept,
                    _ => dealt,
                };
                nodes.push(self.node(
                    vec![name],
                    family,
                    vec![group.clone(), threat.clone()],
                    vec![],
                    weight,
                ));
                if family == "stopper" {
                    // The same line with the threat searched onto the battlefield (Urza's Saga, chapter III).
                    let mut tutors: Vec<(Sym, i64)> = self.tutors(name).into_iter().collect();
                    tutors.sort_unstable();
                    for (tutor, delay) in tutors {
                        let alternatives = vec![Alternative::new(tutor, self.cost(tutor))];
                        let searched = Group {
                            land: self.is_land(tutor),
                            delay,
                            ..Group::new("threat", sym!("{tutor} (searches {name})"), alternatives)
                        };
                        nodes.push(self.node(
                            vec![name],
                            family,
                            vec![group.clone(), searched],
                            vec![],
                            weight,
                        ));
                    }
                }
            }
        }
        nodes
    }

    /// A creature that deals its power as it dies, with a pump whose X is the mana value of a card exiled from hand.
    fn pump_lines(&self) -> Vec<Node> {
        let side = self.side;
        let mut dying: Map<Sym, Cost> = Map::default();
        for edge in self
            .mine("targets")
            .filter(|e| e.get("powerOf").text() == "self")
        {
            let card = card_of(edge);
            if self
                .cards
                .get(&card)
                .is_some_and(|c| c.get("typeLine").py_str().contains("Creature"))
            {
                dying.insert(card, self.cost(card));
            }
        }
        let mut nodes = Vec::new();
        if dying.is_empty() {
            return nodes;
        }
        // One that sacrifices itself when it deals combat damage to a player spends its power twice.
        let hits = |e: &&Ir| {
            e.get("from")
                .sym()
                .and_then(|from| self.nodes.get(&from))
                .is_some_and(|n| n.get("event").text() == "combatDamageToPlayer")
        };
        let hit_abilities: Set<Sym> = self
            .mine("triggersOn")
            .filter(hits)
            .filter_map(|e| e.get("to").sym())
            .collect();
        let bodies = [sym!("res:{side}:permanents"), sym!("res:{side}:creatures")];
        let mut attackers: Vec<Sym> = self
            .mine("consumes")
            .filter(|e| {
                e.get("to")
                    .sym()
                    .is_some_and(|to| hit_abilities.contains(&to))
                    && e.get("from")
                        .sym()
                        .is_some_and(|from| bodies.contains(&from))
            })
            .map(card_of)
            .filter(|card| dying.contains_key(card))
            .collect();
        attackers.sort_unstable();
        attackers.dedup();
        let mut creatures: Vec<Sym> = dying.keys().copied().collect();
        creatures.sort_unstable();
        let most = |cards: &[Sym]| {
            cards
                .iter()
                .map(|c| printed(&self.cards[c]).unwrap_or(0) as f64)
                .reduce(pymax)
                .unwrap_or(0.0)
        };
        let body = |cards: &[Sym], delay: i64| {
            let alternatives = cards
                .iter()
                .map(|c| Alternative::new(*c, dying[c].clone()))
                .collect();
            Group {
                delay,
                ..Group::new("dyingCreature", "creature".into(), alternatives).setup()
            }
        };
        for (pump, info) in &self.cards {
            let pumps = self.mine("produces").any(|e| {
                e.get("to").sym() == Some(bodies[1])
                    && e.get("provenance").get("card").sym() == Some(*pump)
                    && e.get("quantity").kind() == "decisionResult"
            });
            let costs = info.get("profile").get("alternativeCosts").items();
            let Some(alt) = costs
                .iter()
                .find(|a| a.get("pitchX").text() == "manaValue")
                .filter(|_| pumps)
            else {
                continue;
            };
            let mut fodder: Vec<(Sym, i64)> = self
                .cards
                .iter()
                .map(|(name, card)| {
                    (
                        *name,
                        card,
                        whole(parse_cost(card.get("manaCost")).get("total")),
                    )
                })
                .filter(|(name, card, value)| {
                    *value > 0
                        && matches(card, alt.get("exileFromHand"))
                        && (name != pump || self.deck.copies[name] > 1)
                })
                .map(|(name, _, value)| (name, value))
                .collect();
            let Some(best) = fodder.iter().map(|(_, v)| *v).max() else {
                continue;
            };
            // The pitch worth making: within half of the biggest one.
            fodder.retain(|(_, v)| v * 2 >= best);
            fodder.sort_unstable();
            let value = fodder.iter().map(|(_, v)| *v).min().unwrap_or(0) as f64;
            let rest = [
                Group::new("pump", *pump, vec![Alternative::new(*pump, ZERO)]),
                Group::new(
                    "pitch",
                    "card to exile".into(),
                    fodder
                        .iter()
                        .map(|(n, _)| Alternative::new(*n, ZERO))
                        .collect(),
                ),
            ];
            let size = self.impact(Push::life(value + most(&creatures)), Push::default());
            let groups = [&[body(&creatures, 0)][..], &rest[..]].concat();
            nodes.push(self.node(creatures.clone(), "pumpToDamage", groups, vec![], size));
            if !attackers.is_empty() {
                // Cast on one turn, attack on the next: pumped in combat, the hit triggers its own sacrifice.
                let twice = self.impact(
                    Push::life(2.0 * (value + most(&attackers))),
                    Push::default(),
                );
                let groups = [&[body(&attackers, 1)][..], &rest[..]].concat();
                nodes.push(self.node(attackers.clone(), "pumpToDamage", groups, vec![], twice));
            }
        }
        nodes
    }

    /// A land whose threat waits for its own counters to go, with a land that becomes a copy of it without entering.
    fn copy_lines(&self, threats: &Map<Sym, f64>) -> Vec<Node> {
        let side = self.side;
        let mana = sym!("res:{side}:mana");
        let costs: Map<Sym, Cost> = self
            .mine("consumes")
            .filter(|e| e.get("from").sym() == Some(mana) && e.get("manaCost").truthy())
            .map(|e| {
                (
                    e.get("to").py_str().into(),
                    cost_key(&parse_cost(e.get("manaCost"))),
                )
            })
            .collect();
        let mut enablers: Map<Sym, Cost> = Map::default();
        for edge in self.mine("copies").filter(|e| !e.get("entering").truthy()) {
            let card = card_of(edge);
            if self.cards.contains_key(&card) && self.is_land(card) {
                // Its activation, once both lands are there.
                let activation = edge
                    .get("from")
                    .sym()
                    .and_then(|from| costs.get(&from))
                    .cloned()
                    .unwrap_or(ZERO);
                enablers.insert(card, activation);
            }
        }
        if enablers.is_empty() {
            return vec![];
        }
        enablers.sort_unstable_keys();
        let copies: Vec<Alternative> = enablers
            .into_iter()
            .map(|(c, activation)| Alternative::used(c, ZERO, activation))
            .collect();
        self.cards
            .keys()
            .copied()
            .filter(|name| card_condition(&self.graph, side, *name) == Some(Condition::CounterGate))
            .map(|name| {
                let size = threats.get(&name).copied().unwrap_or_else(|| {
                    let power = card_effect(&self.graph, &self.nodes, side, name).power;
                    self.impact(Push::default(), Push::life(power))
                });
                let gate = Group {
                    land: true,
                    ..Group::new("land", name, vec![Alternative::new(name, ZERO)])
                };
                let copy = Group {
                    land: true,
                    ..Group::new("copy", "copy".into(), copies.clone())
                };
                self.node(vec![name], "copy", vec![gate, copy], vec![], size)
            })
            .collect()
    }

    /// Cards that put `name` onto the battlefield from the library, with the turns before it arrives.
    fn tutors(&self, name: Sym) -> Map<Sym, i64> {
        let side = self.side;
        let library = sym!("res:{side}:library");
        let battlefield =
            ["permanents", "artifacts", "creatures", "lands"].map(|r| sym!("res:{side}:{r}"));
        let mut found: Map<Sym, i64> = Map::default();
        for edge in self.mine("moves") {
            let tutor = card_of(edge);
            if edge.get("from").sym() != Some(library)
                || !edge
                    .get("to")
                    .sym()
                    .is_some_and(|to| battlefield.contains(&to))
                || tutor == name
                || !self.cards.contains_key(&tutor)
                || !edge.get("filter").truthy()
                || !matches(&self.cards[&name], edge.get("filter"))
            {
                continue;
            }
            let rule = match edge.get("provenance").get("ability") {
                Ir::Int(index) => usize::try_from(*index)
                    .ok()
                    .and_then(|i| self.rules(tutor).get(i)),
                _ => None,
            };
            let delay = rule
                .and_then(|rule| chapters(rule.get("event")).first().map(|first| first - 1))
                .unwrap_or(0);
            let known = found.entry(tutor).or_insert(delay);
            *known = delay.min(*known);
        }
        found
    }

    pub fn cost(&self, name: Sym) -> Cost {
        self.cards
            .get(&name)
            .map_or(ZERO, |card| cost_key(card.get("profile").get("cost")))
    }

    pub fn starts(&self) -> Vec<Node> {
        let threats = self.threats();
        let mut nodes = self.rider_lines();
        nodes.extend(self.copy_lines(&threats));
        nodes.extend(self.pump_lines());
        let mut families: Map<(Sym, Sym, i64, u64), Family> = Map::default();
        for (threat, size) in &threats {
            for route in self.routes.get(threat).into_iter().flatten() {
                let kind = route.get("routeKind").text();
                let mut deploy = cost_key(route.get("deploy"));
                match kind {
                    "alternativeCost" if route.get("pitch").truthy() => {}
                    "hardCast" | "delve" | "alternativeCost" => {
                        if kind == "delve" {
                            deploy.0 = (deploy.0 - (HORIZON - 1)).max(0);
                        }
                        nodes.push(self.cast_node(*threat, kind, &deploy, *size));
                    }
                    "landDrop" => {
                        let group = Group {
                            land: true,
                            ..Group::new("land", *threat, vec![Alternative::new(*threat, ZERO)])
                        };
                        let condition = card_condition(&self.graph, self.side, *threat);
                        if condition == Some(Condition::CounterGate) {
                            continue; // never online by itself: see copy_lines
                        }
                        nodes.push(Node {
                            condition,
                            ..self.node(vec![*threat], kind, vec![group], vec![], *size)
                        });
                    }
                    "reanimation" | "fromHand" | "permission" if route.get("enabler").truthy() => {
                        // Put onto the battlefield or cast for free: X is 0, it enters with its most counters.
                        let delay = self.enter_options(*threat).first().map_or(0, enter_delay);
                        let key = (
                            kind.into(),
                            route.get("enabler").py_str().into(),
                            delay,
                            round_to(*size, 2).to_bits(),
                        );
                        let family = families.entry(key).or_default();
                        family.0.insert(*threat, *size);
                        family.1.push(route.clone());
                    }
                    _ => {}
                }
            }
        }
        let mut merged: Map<(Sym, Vec<Sym>, i64), Vec<Family>> = Map::default();
        for ((kind, _, delay, _), family) in families {
            let mut goal: Vec<Sym> = family.0.keys().copied().collect();
            goal.sort_unstable();
            merged.entry((kind, goal, delay)).or_default().push(family);
        }
        for ((kind, goal, delay), parts) in merged {
            let best = parts
                .iter()
                .flat_map(|(threats, _)| threats.values().copied())
                .reduce(pymax)
                .unwrap_or(0.0);
            let alternatives = parts
                .iter()
                .map(|(_, routes)| {
                    let (route, setup) = (&routes[0], routes[0].get("setup"));
                    let (card, deploy) = (
                        route.get("enabler").py_str().into(),
                        cost_key(route.get("deploy")),
                    );
                    if setup.truthy() {
                        Alternative::used(card, cost_key(setup.get("mana")), deploy)
                    } else {
                        Alternative::new(card, deploy)
                    }
                })
                .collect();
            let phase = if kind == *"permission" {
                "setup"
            } else {
                "deploy"
            };
            let mut groups = vec![Group {
                phase,
                delay,
                ..Group::new(&kind, kind, alternatives)
            }];
            let mut open = vec![];
            if kind == *"reanimation" {
                let binners: Map<Sym, Ir> = parts
                    .iter()
                    .flat_map(|(_, routes)| routes)
                    .flat_map(|r| r.get("binners").items())
                    .map(|b| (b.get("card").py_str().into(), b.clone()))
                    .collect();
                open.push(Open::Bin(binners.into_values().collect()));
            } else {
                groups.push(in_hand(&goal));
            }
            nodes.push(self.node(goal, &kind, groups, open, best));
        }
        nodes.extend(self.loop_lines());
        nodes.extend(self.library_lines());
        nodes
    }

    /// Free repeatable loops: unbounded on an axis, impact 1, a kill the turn the pieces are in place.
    fn loop_lines(&self) -> Vec<Node> {
        if self.definitions.is_empty() {
            return vec![];
        }
        let loops = find_loops(&self.definitions, &self.deck.copies);
        let binned = loops
            .iter()
            .flat_map(|l| &l.pieces)
            .any(|p| p.zone == GRAVEYARD);
        let binners = if binned {
            RouteFinder::new(&self.graph).binners(self.side)
        } else {
            vec![]
        };
        let mut nodes = Vec::new();
        for found in loops {
            let mut groups: Vec<Group> = Vec::new();
            let mut open: Vec<Open> = Vec::new();
            for piece in &found.pieces {
                let times = piece.count.max(0) as usize;
                if piece.zone == GRAVEYARD {
                    let usable: Vec<Ir> = binners
                        .iter()
                        .filter(|b| {
                            b.get("card").sym() != Some(piece.card)
                                && cost_total(&cost_key(b.get("mana"))) < HORIZON
                                && matches(&self.definitions[&piece.card], b.get("filter"))
                        })
                        .cloned()
                        .collect();
                    open.extend(std::iter::repeat_n(
                        Open::LoopBin(piece.card, usable),
                        times,
                    ));
                    continue;
                }
                let group = if piece.zone == HAND {
                    Group::new(
                        "inHand",
                        piece.card,
                        vec![Alternative::new(piece.card, ZERO)],
                    )
                } else {
                    let phase = if found.sick.contains(&piece.card) {
                        "setup"
                    } else {
                        "deploy"
                    };
                    let alternatives = vec![Alternative {
                        sick: phase == "setup",
                        ..Alternative::new(piece.card, self.cost(piece.card))
                    }];
                    Group {
                        phase,
                        ..Group::new("loopPiece", piece.card, alternatives)
                    }
                };
                groups.extend(std::iter::repeat_n(group, times));
            }
            if found.casts != 0.0 && !found.gain.any() {
                // A spell loop only counts spells: it kills with a finisher, seen by the turn it runs.
                let finish: Vec<Alternative> = found
                    .finishers
                    .iter()
                    .filter(|(card, _)| self.cards.contains_key(card))
                    .map(|(card, free)| {
                        Alternative::new(*card, if *free { ZERO } else { self.cost(*card) })
                    })
                    .collect();
                if finish.is_empty() {
                    continue;
                }
                groups.push(Group::new("loopFinisher", "finisher".into(), finish));
            }
            nodes.push(self.node(found.cards(), "loop", groups, open, 1.0));
        }
        nodes
    }

    /// Alternate wins gated on my library size, with a card that leaves N cards in it (Doomsday).
    fn library_lines(&self) -> Vec<Node> {
        let mut wins: Vec<(Sym, i64)> = Vec::new();
        let mut setters: Vec<(Sym, i64)> = Vec::new();
        let mut drawers: Vec<Sym> = Vec::new();
        for name in self.cards.keys() {
            let Some(definition) = self.definitions.get(name) else {
                continue;
            };
            wins.extend(library_win(definition).map(|most| (*name, most)));
            setters.extend(library_setter(definition).map(|left| (*name, left)));
            if net_draws(definition) > 0 {
                drawers.push(*name);
            }
        }
        wins.sort_unstable();
        setters.sort_unstable();
        drawers.sort_unstable();
        let mut nodes = Vec::new();
        for (win, floor) in &wins {
            for (setter, left) in &setters {
                let both = Alternative {
                    then: self.cost(*win),
                    does: Then::Cast(*win),
                    ..Alternative::new(*setter, self.cost(*setter))
                };
                let mut groups = vec![Group::new("librarySetter", *setter, vec![both])];
                if left > floor {
                    let draws: Vec<Alternative> = drawers
                        .iter()
                        .filter(|c| *c != setter && *c != win)
                        .map(|c| Alternative::new(*c, self.cost(*c)))
                        .collect();
                    if draws.is_empty() {
                        continue;
                    }
                    groups.push(Group::new("draw", "draw".into(), draws));
                }
                nodes.push(self.node(vec![*win, *setter], "altWin", groups, vec![], 1.0));
            }
        }
        nodes
    }

    /// How the threat enters (`cast_profile.entering_options`): counters, tapped, X.
    fn enter_options(&self, name: Sym) -> &[Ir] {
        self.cards
            .get(&name)
            .map_or(&[], |card| card.get("profile").get("enters").items())
    }

    /// Cast the threat itself; with entering counters that depend on X, the X whose line scores best.
    fn cast_node(&self, threat: Sym, kind: &str, deploy: &Cost, impact: f64) -> Node {
        let options = self.enter_options(threat);
        let powers = options.iter().map(|o| whole(o.get("power")));
        let Some(best_power) = powers.max() else {
            let group = Group::new(
                "threat",
                threat,
                vec![Alternative::new(threat, deploy.clone())],
            );
            return self.node(vec![threat], kind, vec![group], vec![], impact);
        };
        let base = printed(&self.cards[&threat]).unwrap_or(0);
        let mut best: Option<(f64, Node)> = None;
        for option in options {
            let cost = add_costs(&[deploy.clone(), (whole(option.get("x")), vec![])]);
            let group = Group {
                delay: enter_delay(option),
                ..Group::new("threat", threat, vec![Alternative::new(threat, cost)])
            };
            let size = (base + whole(option.get("power"))).max(0);
            let top = (base + best_power).max(0);
            let weight = impact
                * if top != 0 {
                    size as f64 / top as f64
                } else {
                    1.0
                };
            let groups = vec![group];
            let score =
                weight * self.curve(&groups).iter().fold(0.0, |sum, p| sum + p) / HORIZON as f64;
            if best.as_ref().is_none_or(|(known, _)| score > *known) {
                best = Some((score, self.node(vec![threat], kind, groups, vec![], weight)));
            }
        }
        best.expect("an option of entering").1
    }

    // -- expansion

    pub fn expand(&self, node: &Node) -> Vec<Node> {
        let Some((first, rest)) = node.open.split_first() else {
            return vec![];
        };
        let (binners, roles, label) = match first {
            Open::Bin(binners) => (binners, ["binner", "outlet"], None),
            Open::LoopBin(piece, binners) => (binners, ["loopBinner", "loopOutlet"], Some(*piece)),
        };
        let of = |kind: &str| -> Vec<Alternative> {
            binners
                .iter()
                .filter(|b| b.get("kind").text() == kind)
                .map(|b| self.binner(b.get("card").py_str().into(), cost_key(b.get("mana"))))
                .filter(|a| label.is_some() || a.mana() < HORIZON)
                .collect()
        };
        let mut children = Vec::new();
        let mut child = |more: Vec<Group>| {
            let groups = [&node.groups[..], &more].concat();
            children.push(self.node(
                node.goal.clone(),
                &node.family,
                groups,
                rest.to_vec(),
                node.impact,
            ));
        };
        let (search, outlet) = (of("search"), of("outlet"));
        if !search.is_empty() {
            child(vec![
                Group::new(
                    roles[0],
                    label.unwrap_or("card that fills the graveyard".into()),
                    search,
                )
                .setup(),
            ]);
        }
        if !outlet.is_empty() {
            let held = match label {
                Some(piece) => Group::new("inHand", piece, vec![Alternative::new(piece, ZERO)]),
                None => in_hand(&node.goal),
            };
            child(vec![
                Group::new(roles[1], label.unwrap_or("discard outlet".into()), outlet).setup(),
                held.setup(),
            ]);
        }
        children
    }

    /// A card that fills the graveyard: a permanent's ability costs what is asked beyond the card itself.
    fn binner(&self, card: Sym, all: Cost) -> Alternative {
        let own = self.cost(card);
        let rest: Vec<(Sym, i64)> = all
            .1
            .iter()
            .map(|(c, n)| {
                let printed = own.1.iter().find(|(known, _)| known == c);
                (*c, n - printed.map_or(0, |(_, n)| *n))
            })
            .filter(|(_, n)| *n != 0)
            .collect();
        let then = (all.0 - own.0, rest);
        let permanent = self
            .cards
            .get(&card)
            .is_some_and(|c| c.get("profile").get("permanent").truthy());
        let more = then.0 >= 0 && then.1.iter().all(|(_, n)| *n > 0);
        if !permanent || !more || cost_total(&then) == 0 {
            return Alternative::new(card, all);
        }
        Alternative::used(card, own, then)
    }

    /// Whether the abilities of `card` that cost this much mana take it away from its other uses that turn (they tap it, or give
    /// it up), and whether they wait for a creature to be able to tap.
    pub(crate) fn uses(&self, card: Sym, mana: &Cost) -> (bool, bool) {
        let rules = self.rules(card);
        let own = |cost: &&Ir, kinds: &[&str]| {
            kinds.contains(&cost.kind())
                && cost.get("permanent").or(cost.get("object")).kind() == "self"
        };
        let priced: Vec<&[Ir]> = rules
            .iter()
            .filter(|r| r.kind() == "activatedAbility")
            .map(|r| r.get("costs").items())
            .filter(|costs| {
                let paid: Vec<Cost> = costs
                    .iter()
                    .filter(|c| c.kind() == "payMana")
                    .map(|c| cost_key(&parse_cost(c.get("manaCost"))))
                    .collect();
                add_costs(&paid) == *mana
            })
            .collect();
        let all = |kinds: &[&str]| {
            !priced.is_empty()
                && priced
                    .iter()
                    .all(|costs| costs.iter().any(|c| own(&c, kinds)))
        };
        let creature = self
            .cards
            .get(&card)
            .is_some_and(|c| c.get("typeLine").py_str().contains("Creature"));
        let haste = keywords_of(rules).iter().any(|k| *k == *"haste");
        (
            all(&["tap", "sacrificePermanent", "exileSource"]),
            creature && !haste && all(&["tap"]),
        )
    }

    fn node(
        &self,
        goal: Vec<Sym>,
        family: &str,
        groups: Vec<Group>,
        open: Vec<Open>,
        impact: f64,
    ) -> Node {
        let mut node = Node {
            priority: 0.0,
            order: 0,
            goal,
            family: family.into(),
            groups,
            open,
            impact,
            condition: None,
        };
        node.priority = -self.bound(&node);
        node
    }

    // -- odds

    /// Lower bound on the turn: all the line's mana, with every land the best and all fast mana.
    fn earliest_turn(&self, node: &Node) -> i64 {
        let mut need: i64 = node
            .groups
            .iter()
            .map(|g| {
                g.alternatives
                    .iter()
                    .map(Alternative::mana)
                    .min()
                    .unwrap_or(0)
            })
            .sum();
        let delay = node.groups.iter().map(|g| g.delay).max().unwrap_or(0);
        for open in &node.open {
            if let Open::Bin(binners) = open {
                need += binners
                    .iter()
                    .map(|b| cost_total(&cost_key(b.get("mana"))))
                    .min()
                    .unwrap_or(0);
            }
        }
        let mut turn = 1;
        while turn < HORIZON && turn * self.max_land_mana + self.fast_mana < need {
            turn += 1;
        }
        HORIZON.min(turn + delay)
    }

    /// `piece_curve`: exact odds of holding the pieces, every cost waived.
    fn curve(&self, groups: &[Group]) -> Vec<f64> {
        if let Some(known) = self.curves.borrow().get(groups) {
            return known.clone();
        }
        let curve = exact_curve(&LineModel::pieces_only(groups, &self.deck), HORIZON);
        self.curves
            .borrow_mut()
            .insert(groups.to_vec(), curve.clone());
        curve
    }

    fn bound(&self, node: &Node) -> f64 {
        let first = self.earliest_turn(node);
        let curve = self.curve(&node.groups);
        let total = curve
            .iter()
            .zip(1..)
            .filter(|(_, t)| *t >= first)
            .fold(0.0, |sum, (p, _)| sum + p);
        node.impact * total / curve.len() as f64
    }
}

fn enter_delay(option: &Ir) -> i64 {
    whole(option.get("delay"))
}

fn in_hand(goal: &[Sym]) -> Group {
    Group::new(
        "inHand",
        "threat in hand".into(),
        goal.iter().map(|t| Alternative::new(*t, ZERO)).collect(),
    )
}

/// The chapters a Saga's ability fires at, none for any other event.
pub(crate) fn chapters(event: &Ir) -> Vec<i64> {
    if event.kind() != "sagaChapterReached" {
        return vec![];
    }
    event
        .get("chapters")
        .items()
        .iter()
        .filter_map(|c| match c.get("value") {
            Ir::Int(n) => Some(*n),
            _ => None,
        })
        .collect()
}
