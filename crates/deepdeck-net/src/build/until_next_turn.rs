//! What a room gives one creature "until your next turn" (Fungi Cavern's -4/-0, Twisted Caverns' "can't attack"): the
//! creature is of a kind of its own until the turn of who ventured begins (CR 611.2a), past the end of this turn.

use super::core::Builder;
use super::tools::{one, tag, variant};
use crate::cards::readers::{node_at, target_pump};
use crate::expr::carried_const;
use crate::kinds::{lineage, register_kind};
use crate::{Arcs, Ir, Kind, PetriNet, Sym, Transition, ir, sym};

const ATTACKS_NOT: &str = "cantAttack";

/// A change of one creature that lasts until the turn of `player` begins.
#[derive(Clone, Copy)]
pub struct Lasting {
    pub player: Sym,
    pump: (f64, f64),
    keyword: Option<Sym>,
}

fn until_next_turn(effect: &Ir) -> bool {
    effect.get("duration").kind() == "untilNextTurn"
}

/// "Target creature can't attack until your next turn" as the change of a body it is read with (`Builder::lasting`).
pub fn as_change(effect: &Ir) -> Ir {
    if effect.kind() != "grantKeyword"
        || effect.get("keyword").text() != ATTACKS_NOT
        || effect.get("object").kind() != "chosenTarget"
        || !until_next_turn(effect)
    {
        return effect.clone();
    }
    let none = ir!({"kind": "integer", "value": 0_i64});
    effect
        .with("kind", "modifyPowerToughness")
        .with("power", none.clone())
        .with("toughness", none)
}

/// The kind a creature of `kind` is in meanwhile.
fn lasting_kind(net: &mut PetriNet, side: Sym, kind: Sym, given: Lasting) -> Sym {
    let info = net.kinds[&(side, kind)].clone();
    let (power, toughness) = given.pump;
    let name = match given.keyword {
        Some(keyword) => sym!("{kind}+{keyword} until {}", given.player),
        None => sym!("{kind}+pump{power:+}{toughness:+} until {}", given.player),
    };
    if net.kinds.contains_key(&(side, name)) {
        return name;
    }
    register_kind(
        net,
        side,
        name,
        info.power + power,
        info.toughness + toughness,
        info.keywords.iter().chain(given.keyword),
        info.card,
    );
    // a kind that ends with this turn: what it is then keeps the change
    let rest = info
        .base
        .filter(|b| net.kinds.contains_key(&(side, *b)))
        .map(|base| lasting_kind(net, side, base, given));
    let made = &mut net.kinds_mut()[&(side, name)];
    *made = Kind {
        power: made.power,
        toughness: made.toughness,
        keywords: made.keywords.clone(),
        parents: lineage(kind, &info),
        base: rest.or(info.base).or(Some(kind)),
        until: info.base.is_none().then_some(given.player),
        ..info
    };
    name
}

/// The kind of a creature the Engine shows such a change on: one of `records`, the rule modifiers that name it, which
/// ends as the turn of `turn_of` begins.
pub fn lasting_seen(
    net: &PetriNet,
    side: Sym,
    kind: Sym,
    records: &[&Ir],
    turn_of: &dyn Fn(f64) -> Sym,
) -> Option<Sym> {
    records.iter().find_map(|record| {
        let player = turn_of(record.get("expiresBeforeTurn").num()?);
        let cannot = record.get("keyword").text() == ATTACKS_NOT;
        let power = record.get("power").num().unwrap_or(0.0);
        net.kinds
            .iter()
            .find(|((q, _), info)| {
                *q == side
                    && info.until == Some(player)
                    && info.base == Some(kind)
                    && info.power == net.kinds[&(side, kind)].power + power
                    && info.keywords.has(ATTACKS_NOT) == cannot
            })
            .map(|((_, name), _)| *name)
    })
}

impl Builder {
    /// The change until next turn a dungeon's room at `path` makes, if it is one.
    pub fn lasting(&self, base: &Transition, source: &Ir, path: Sym) -> Option<Lasting> {
        let player = base.side?;
        if !self.of_a_dungeon(player, base.card?) {
            return None;
        }
        let effect = node_at(source.get("rules"), path);
        let keyword = effect.get("keyword").sym();
        until_next_turn(&effect).then_some(Lasting {
            player,
            pump: target_pump(source, path)?,
            keyword,
        })
    }

    /// The change on one creature of `q`'s `kind`, a variant per place it may be in.
    #[allow(clippy::too_many_arguments)]
    pub fn lasting_variants(
        &mut self,
        base: &Transition,
        q: Sym,
        kind: Sym,
        info: &Kind,
        given: Lasting,
        kept: &Arcs,
        ident: (Sym, Sym),
        provenance: &Ir,
    ) -> Vec<Transition> {
        let mut out = vec![];
        for zone in super::targets::AIMED_ZONES {
            let place = sym!("{zone}:{q}:{kind}");
            if !self.net.has(place) {
                continue;
            }
            let fights = matches!(zone, "atk" | "blocking");
            let mut t = Transition {
                outputs: kept.clone(),
                provenance: provenance.clone(),
                ..variant(
                    base,
                    sym!("{}{}{}", ident.0, tag(zone), ident.1),
                    sym!("{} -> {kind}", base.label),
                )
            };
            let changed_already = self.already_changed(q, kind);
            if changed_already {
                self.once_said("untilNextTurn:twice"); // it stays as the first one left it
            }
            if changed_already || fights && given.keyword.is_some() {
                t.reads.push((place, one())); // (it attacks already, and its next attack comes after that turn begins)
            } else if zone == "blocking" {
                if q != given.player {
                    self.once_said("untilNextTurn:blocker"); // read as until end of turn: past it, it is itself again
                }
                t.reads.push((place, one()));
                t.outputs.extend([
                    (sym!("boostEot:{q}:{kind}"), carried_const(given.pump.0)),
                    (sym!("toughEot:{q}:{kind}"), carried_const(given.pump.1)),
                ]);
                if self.several(q, kind, info) {
                    t.guards
                        .push(self.count_guard(q, kind, crate::net::Op::Le, 1.0));
                }
            } else {
                let into = lasting_kind(&mut self.net, q, kind, given);
                t.inputs.push((place, one()));
                t.outputs.push((sym!("{zone}:{q}:{into}"), one()));
                t.tell("pumpedKind", into);
            }
            out.push(t);
        }
        out
    }

    fn once_said(&mut self, what: &'static str) {
        if !self.net.unclassified.contains_key(&Sym::from(what)) {
            self.said(what);
        }
    }

    /// Whether a kind, or one it comes from, is changed until a next turn.
    fn already_changed(&self, q: Sym, kind: Sym) -> bool {
        let mut at = Some(kind);
        while let Some(info) = at.and_then(|k| self.net.kinds.get(&(q, k))) {
            if info.until.is_some() {
                return true;
            }
            at = info.base;
        }
        false
    }
}

/// As `player`'s turn begins, each creature so changed is itself again: where its places empty to.
pub fn ended(net: &PetriNet, player: Sym) -> Vec<(Sym, Sym)> {
    net.kinds
        .iter()
        .filter(|(_, info)| info.until == Some(player) && !info.animated) // (`no_longer_animated`)
        .filter_map(|((side, kind), info)| Some((*side, *kind, info.base?)))
        .flat_map(|(side, kind, base)| {
            ["bf", "tapped", "new"].map(|zone| {
                let to = if side == player { "bf" } else { zone }; // (it untaps)
                (sym!("{zone}:{side}:{kind}"), sym!("{to}:{side}:{base}"))
            })
        })
        .collect()
}
