//! What the net reads of a card, one file per rule: each builds the net of a few public cards (`tests/fixtures`: the
//! Engine's compiled rules) and plays its moves.

mod attacked_this_turn;
mod convoke_delve;
mod costs_apart;
mod counters_then_counted;
mod enabled_moves;
mod enter_target;
mod escape;
mod free_spells;
mod graveyard_permission;
mod hand_exile;
mod land_mana;
mod legend_arrivals;
mod life_this_turn;
mod mana_condition;
mod may_put_from_hand;
mod net_prints;
mod one_spell;
mod optional_actions;
mod protections;
mod reflexes;
mod refused_casts;
mod relaxed_count;
#[path = "../shared/same_moves.rs"]
mod same_moves;
mod stack_target;
mod static_conditions;
mod suspend;
mod sweep_condition;
mod tax_per_spell;
mod token_names;

use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::build::turn::set_phase;
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Live, Map, Marking, PetriNet, Sym, Transition, ir, sym};
use std::sync::Arc;

/// A player and the other one, both ways.
pub const SEATS: [(&str, &str); 2] = [("me", "opponent"), ("opponent", "me")];

/// `put!(marking; "bf:{side}:Forest" => 1, ...)`: the marking with these places.
macro_rules! put {
    ($marking:expr; $($place:literal => $value:expr),* $(,)?) => {{
        let mut marking = $marking;
        $(marking.set(deepdeck_net::sym!($place), f64::from($value));)*
        marking
    }};
}
pub(crate) use put;

/// The cards of a fixture, by name.
pub struct Cards(Map<Sym, Ir>);

impl Cards {
    pub fn read(text: &str) -> Self {
        let held = Ir::parse(text).expect("a fixture is JSON");
        Self(held.get("cards").entries().iter().cloned().collect())
    }
    pub fn with(mut self, card: Ir) -> Self {
        self.0.insert(card.get("name").text().into(), card);
        self
    }
    pub fn get(&self, name: &str) -> &Ir {
        self.0
            .get(&Sym::new(name))
            .unwrap_or_else(|| panic!("no card {name}"))
    }
    pub fn names(&self) -> Vec<Sym> {
        self.0.keys().copied().collect()
    }
    /// Four of each.
    pub fn four(&self, names: &[&str]) -> Vec<Ir> {
        names
            .iter()
            .flat_map(|n| vec![self.get(n).clone(); 4])
            .collect()
    }
    pub fn four_of_all(&self) -> Vec<Ir> {
        self.0.values().flat_map(|c| vec![c.clone(); 4]).collect()
    }
}

pub fn basic(name: &str) -> Ir {
    ir!({"name": name, "typeLine": format!("Basic Land — {name}"), "manaCost": "", "rules": nothing()})
}

pub fn creature(name: &str, size: &str) -> Ir {
    ir!({"name": name, "typeLine": format!("Creature — {name}"), "manaCost": "{G}", "power": size, "toughness": size,
         "rules": nothing()})
}

pub fn nothing() -> Ir {
    Ir::list(Vec::<Ir>::new())
}

pub fn built(mine: &[Ir], theirs: &[Ir]) -> Live {
    Live::new(Arc::new(build_petri_net(
        mine,
        theirs,
        false,
        0,
        None,
        &Breath::default(),
    )))
}

/// A plain position: both players at 20, the phase at `active`'s `step`, its land drop unused.
pub fn initial(net: &PetriNet, active: &str, step: &str) -> Marking {
    let mut marking = Marking::new();
    for p in &net.players {
        for (place, value) in [
            ("Alive", 1.0),
            ("startLife", 20.0),
            ("libSize", 53.0),
            ("lib", 53.0),
            ("handLimit", 7.0),
        ] {
            marking.set(sym!("{place}:{p}"), value);
        }
        if net.has(sym!("startTotal:{p}")) {
            marking.set(sym!("startTotal:{p}"), 20.0);
        }
    }
    set_phase(&mut marking, &net.players, active.into(), step.into());
    marking.set(sym!("landDrops:{active}"), 1.0);
    marking
}

/// `side` with four mana of each colour.
pub fn with_mana(marking: Marking, side: &str) -> Marking {
    put!(marking; "mana:{side}" => 20, "mana:{side}:W" => 4, "mana:{side}:U" => 4, "mana:{side}:B" => 4, "mana:{side}:R" => 4,
         "mana:{side}:G" => 4)
}

pub fn go(net: &Live, marking: &Marking, t: &Transition) -> Marking {
    net.settle(&net.fire(marking, t))
}

pub fn go_by_id(net: &Live, marking: &Marking, id: Sym) -> Marking {
    go(net, marking, &net.transitions.need(id))
}

/// The enabled moves of a kind, by `side` with `card`.
pub fn moves(
    net: &Live,
    marking: &Marking,
    kind: &str,
    side: &str,
    card: &str,
) -> Vec<Arc<Transition>> {
    net.enabled_transitions(marking)
        .into_iter()
        .filter(|t| t.is(kind) && t.of(side) && of_card(t, card))
        .collect()
}

pub fn of_card(t: &Transition, card: &str) -> bool {
    t.card.is_some_and(|c| c == *card)
}

pub fn gives(t: &Transition, place: Sym) -> bool {
    t.outputs.iter().any(|(p, _)| *p == place)
}

/// The position once what waits on the stack has resolved: nobody answers.
pub fn resolved(net: &Live, marking: &Marking) -> Marking {
    if net.waiting(marking).is_empty() {
        marking.clone()
    } else {
        net.settle(&net.resolve_held(marking))
    }
}

pub fn reported(net: &PetriNet, key: &str) -> i64 {
    net.unclassified.get(&Sym::new(key)).copied().unwrap_or(0)
}

/// The places held whose name starts so.
pub fn held(marking: &Marking, prefix: &str) -> Vec<Sym> {
    marking
        .iter()
        .filter(|(p, v)| *v != 0.0 && p.starts_with(prefix))
        .map(|(p, _)| p)
        .collect()
}

/// A player of an observation with nothing but a name.
pub fn player(id: &str) -> Ir {
    ir!({"id": id, "life": 20_i64, "hand": nothing(), "library": nothing(), "battlefield": nothing(), "exile": nothing(),
         "graveyard": nothing()})
}

/// The marking of an observation of `viewer`'s.
pub fn seen(net: &PetriNet, viewer: &str, observation: Ir) -> Marking {
    marking_from_decision(
        net,
        &ir!({"playerId": viewer, "observation": observation}),
        None,
    )
}
