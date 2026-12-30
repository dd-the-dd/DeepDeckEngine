//! "This creature can only attack alone" (CR 506.5, 508.1c): it is declared as an attacker when no other creature is, and
//! then no other one is declared.
//!
//! It is a keyword of the creature's kind, so an Aura that says it moves the creature to a kind of its own
//! (`attach_variants`), and the creatures of the same card that do not wear it attack as they did.

use crate::build::core::Builder;
use crate::kinds::ATTACKS_ALONE;
use crate::net::{BIG_GUARD, Family};
use crate::{Guard, Sym, lin, sym};

impl Builder {
    /// Each attack beside a creature that attacks alone is forbidden, and its own beside any other. The attacks are declared
    /// together (CR 508.1): until then every attacker is where its attack puts it (`atk:side:kind`). Run once the control net
    /// has the attacks.
    pub fn attacks_alone(&mut self) {
        for side in self.net.players.clone() {
            let mut attackers: Vec<(Sym, bool)> = self
                .net
                .kinds
                .iter()
                .filter(|((q, _), _)| *q == side)
                .map(|((_, kind), info)| {
                    let place = sym!("atk:{side}:{kind}");
                    (place, info.keywords.has(ATTACKS_ALONE))
                })
                .filter(|(place, _)| self.net.has(*place))
                .collect();
            attackers.sort();
            let none_of = |places: Vec<Sym>| -> Option<Guard> {
                let (first, rest) = places.split_first()?;
                let rest = rest.iter().map(|place| (-1.0, *place, false));
                Some(Guard::le(*first, lin(0.0, rest, -BIG_GUARD)).family(Family::Prohibition))
            };
            let alone = attackers.iter().filter(|(_, alone)| *alone);
            let Some(no_lone_one) = none_of(alone.map(|(place, _)| *place).collect()) else {
                continue;
            };
            let nobody = none_of(attackers.iter().map(|(place, _)| *place).collect());
            let nobody = nobody.expect("one of them attacks alone");
            for t in self.net.transitions.all() {
                if !t.is("attack") || t.side != Some(side) {
                    continue;
                }
                let itself = |(place, alone): &(Sym, bool)| {
                    *alone && t.outputs.iter().any(|(p, _)| p == place)
                };
                let asked = if attackers.iter().any(itself) {
                    nobody
                } else {
                    no_lone_one
                };
                self.at(t.id).guards.push(asked);
            }
        }
    }
}
