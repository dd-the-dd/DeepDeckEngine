//! A player's speed (CR 702.179). "Start your engines!" sets it to 1 for a player who has none; it then goes up by 1, once on
//! each of their turns, when an opponent loses life; it never passes 4, the "max speed" some abilities ask for.
//!
//! `speed:side` holds it. `speedUp:side` is there on their turn until their speed went up, and `speedLost:side:q` is the life
//! `q` had lost when the count began: at the start of the turn, or when their speed was set.

use super::core::Builder;
use super::tools::{one, terms_of, text_of};
use crate::cards::readers::number;
use crate::{Guard, Ir, Map, Marking, PetriNet, Sym, Transition, constant, lin, sym, tokens};

pub const SPEED: &str = "speed";
const MOST: f64 = 4.0;

fn starts_engines(rule: &Ir) -> bool {
    let named = |ability: &Ir| ability.kind() == "startYourEngines";
    match rule.kind() {
        "keywordAbility" => named(rule.get("ability")),
        "keywordAbilityGroup" => rule.get("abilities").items().iter().any(named),
        _ => false,
    }
}

fn lost_place(side: Sym, q: Sym) -> Sym {
    sym!("speedLost:{side}:{q}")
}

impl Builder {
    /// The moves of each player's speed, where a card asks for one. Run before the turn's passes are written
    /// (`speed_of_the_turn`).
    pub fn speeds(&mut self) {
        let players = self.net.players.clone();
        let mut starts: Vec<(Sym, Sym)> = vec![];
        for side in players.iter().copied() {
            let starting = |d: &Ir| d.get("rules").items().iter().any(starts_engines);
            starts.extend(
                self.sorted_definitions(side)
                    .into_iter()
                    .filter(|(_, d)| starting(d))
                    .map(|(name, _)| (side, name)),
            );
        }
        for side in players.iter().copied() {
            let speed = sym!("{SPEED}:{side}");
            if starts.iter().all(|(q, _)| *q != side) {
                continue;
            }
            self.net.place_as(speed, "counter", Some(side), "", false);
            let up = self
                .net
                .place_as(sym!("speedUp:{side}"), "rule", Some(side), "", false);
            let foes: Vec<Sym> = players.iter().copied().filter(|q| *q != side).collect();
            for q in &foes {
                self.net
                    .place_as(lost_place(side, *q), "rule", Some(side), "", false);
            }
            for (_, name) in starts.iter().filter(|(q, _)| *q == side) {
                let there = terms_of(self.on_battlefield(side, *name));
                for (_, place, _) in there {
                    // (life lost before their speed is set raises nothing)
                    self.net.add(Transition {
                        guards: vec![Guard::le(speed, constant(0.0)), Guard::ge(place, one())],
                        resets: foes.iter().map(|q| lost_place(side, *q)).collect(),
                        outputs: std::iter::once((speed, one()))
                            .chain(
                                foes.iter().map(|q| {
                                    (lost_place(side, *q), tokens(sym!("lifeLost:{q}"), 1.0))
                                }),
                            )
                            .collect(),
                        urgent: true,
                        ..Transition::new(
                            sym!("{SPEED}:{side}:starts:{place}"),
                            "static",
                            Some(side),
                            Some(*name),
                            sym!("{side} has speed 1"),
                        )
                    });
                }
            }
            for q in &foes {
                let lost = lin(1.0, [(1.0, lost_place(side, *q), false)], 0.0);
                self.net.add(Transition {
                    inputs: vec![(up, one())],
                    guards: vec![
                        Guard::ge(speed, one()),
                        Guard::le(speed, constant(MOST - 1.0)),
                        Guard::ge(sym!("lifeLost:{q}"), lost),
                    ],
                    outputs: vec![(speed, one())],
                    urgent: true,
                    ..Transition::new(
                        sym!("{SPEED}:{side}:up:{q}"),
                        "static",
                        Some(side),
                        None,
                        sym!("the speed of {side} goes up"),
                    )
                });
            }
        }
    }
}

/// A turn of `active` starts: their speed may go up once, by the life lost from here.
pub fn speed_of_the_turn(net: &PetriNet, pass: &mut Transition, active: Sym) {
    for side in net.players.iter().copied() {
        let up = sym!("speedUp:{side}");
        if !net.has(up) {
            continue;
        }
        pass.resets.push(up);
        if side == active {
            pass.outputs.push((up, one()));
        }
        for q in net.players.iter().copied().filter(|q| *q != side) {
            let lost = lost_place(side, q);
            pass.resets.push(lost);
            pass.outputs.push((lost, tokens(sym!("lifeLost:{q}"), 1.0)));
        }
    }
}

/// The speeds of a decision, from the Engine's players and the events of the turn. A rise still on the stack is counted as
/// done: nothing in the net answers it.
pub fn speed_marks(
    net: &PetriNet,
    marking: &mut Marking,
    turn_events: &[&Ir],
    active: Sym,
    sides: &Map<Sym, Ir>,
) {
    let player = |side: Sym| sides.get(&side).unwrap_or(&Ir::Null);
    for side in net.players.iter().copied() {
        let up = sym!("speedUp:{side}");
        let speed = player(side).get("counters").get(SPEED);
        if net.has(sym!("{SPEED}:{side}")) {
            marking.set(sym!("{SPEED}:{side}"), number(speed));
        }
        if !net.has(up) {
            continue;
        }
        let id = text_of(player(side).get("id"));
        let theirs = |e: &Ir, kind: &str| e.kind() == kind && text_of(e.get("playerId")) == id;
        let rose = turn_events.iter().any(|e| theirs(e, "speedIncreased"));
        marking.set(up, if side == active && !rose { 1.0 } else { 0.0 });
        let set = turn_events.iter().position(|e| theirs(e, "speedSet"));
        // (`lifeLost` counts from this decision: what was lost before it is below 0, as in `lostAtTurn`)
        let since = &turn_events[set.map_or(0, |at| at + 1)..];
        for q in net.players.iter().copied().filter(|q| *q != side) {
            let foe = text_of(player(q).get("id"));
            let lost: f64 = since.iter().map(|e| life_gone(e, &foe)).sum();
            marking.set(lost_place(side, q), -lost);
        }
    }
}

/// The life the player `id` lost in this event: paid or lost, or by damage to them without infect.
fn life_gone(event: &Ir, id: &Sym) -> f64 {
    let detail = event.get("detail");
    let loses = event.kind() == "lifeLost"
        || event.kind() == "damageDealt"
            && !event.get("cardInstanceId").truthy()
            && !detail.get("infect").truthy();
    if loses && text_of(event.get("playerId")) == *id {
        number(detail.get("amount"))
    } else {
        0.0
    }
}
