//! A planeswalker that is a creature during its controller's turn while it has loyalty (`creature_on_own_turn`), what goes with
//! it on such a card: the emblem that makes creatures of a type larger, and ninjutsu (CR 702.49).

use crate::build::combat_moves::{one, tok};
use crate::build::core::Builder;
use crate::build::statics::IN_PLAY;
use crate::build::tools::{none_in, some_in};
use crate::cards::graph::other;
use crate::cards::readers::{controller_of_self, creature_on_own_turn, number};
use crate::expr::carried_const;
use crate::kinds::{ANIMATED, UNKNOWN_KINDS};
use crate::net::EmblemSize;
use crate::zones::{IN_PLAY_ZONES, instant_window, phase_place};
use crate::{Arcs, Guard, Ir, Sym, Transition, ir, sym};

impl Builder {
    /// It becomes a creature as its controller's turn begins, or as it enters then, and none once it has no loyalty; the
    /// opponent's turn ends it too (`no_longer_animated`). One that left the battlefield leaves no loyalty behind.
    pub fn own_turn_creatures(&mut self) {
        for side in self.net.players.clone() {
            for (name, definition) in self.sorted_definitions(side) {
                let kind = sym!("{name}{ANIMATED} (until {})", other(side));
                let body = creature_on_own_turn(&definition);
                let Some(body) = body.filter(|_| self.net.kinds.contains_key(&(side, kind))) else {
                    continue;
                };
                let (mine, _) = self.turn_gate(side);
                let loyalty = self
                    .net
                    .place(sym!("loyalty:{side}:{name}"), "counter", Some(side));
                let fresh = self
                    .net
                    .place(sym!("fresh:{side}:{name}"), "zone", Some(side));
                let creatures = sym!("creatures:{side}");
                let provenance = ir!({"card": name, "ability": body.rule, "path": format!("rules[{}]", body.rule)});
                let place = |zone: &str, name: Sym| sym!("{zone}:{side}:{name}");
                let turned = |what: &str, zone: &str| Transition {
                    urgent: true,
                    provenance: provenance.clone(),
                    ..Transition::new(
                        sym!("ownTurn:{side}:{name}:{what}:{zone}"),
                        "clear",
                        Some(side),
                        Some(name),
                        sym!("{name} {what} a creature"),
                    )
                };
                for (from, to, sick) in [
                    ("bf", "bf", false),
                    ("bf", "new", true),
                    ("tapped", "tapped", false),
                ] {
                    let mut inputs: Arcs = vec![(place(from, name), one())];
                    let mut guards = vec![mine, some_in(loyalty)];
                    if sick {
                        inputs.push((fresh, one()));
                    } else if from == "bf" {
                        guards.push(none_in(fresh));
                    }
                    self.net.add(Transition {
                        inputs,
                        outputs: vec![(place(to, kind), one()), (creatures, one())],
                        guards,
                        ..turned("becomes", to)
                    });
                }
                for zone in IN_PLAY_ZONES {
                    let base = if zone == "tapped" { "tapped" } else { "bf" };
                    self.net.add(Transition {
                        inputs: vec![(place(zone, kind), one()), (creatures, one())],
                        outputs: vec![(place(base, name), one())],
                        guards: vec![none_in(loyalty)],
                        ..turned("is no longer", zone)
                    });
                }
                let known = self.rule_place(sym!("loyaltyKnown:{side}:{name}"), side);
                self.net.add(Transition {
                    inputs: vec![(loyalty, tok(loyalty)), (known, tok(known))],
                    guards: vec![some_in(loyalty), none_in(sym!("{IN_PLAY}:{side}:{name}"))],
                    ..turned("left as", "gone")
                });
            }
        }
    }

    /// "You get an emblem with 'Ninjas you control get +1/+1'": what the move adds to the size of each kind of that player
    /// (CR 114). Kept for the reader of a position (`PetriNet::emblems`); another reach or amount is said.
    pub fn emblem_sizes(&mut self, side: Sym, rule: &Ir) -> Arcs {
        let mut out = Arcs::new();
        let effects = rule.get("effects").items().iter();
        for ability in effects
            .filter(|e| e.kind() == "createEmblem")
            .flat_map(|e| e.get("abilities").items())
        {
            let modifiers = ability.get("modifiers").items();
            if !modifiers.iter().any(|m| m.kind() == "modifyPowerToughness") {
                continue;
            }
            let read = !ability.get("condition").truthy()
                && modifiers.iter().all(|m| {
                    let objects = m.get("objects");
                    m.kind() == "modifyPowerToughness"
                        && objects.kind() == "permanents"
                        && controller_of_self(objects.get("controller"))
                        && !objects.get("excludeSource").truthy()
                        && m.get("power").kind() == "integer"
                        && m.get("toughness").kind() == "integer"
                });
            if !read {
                self.said("emblem:modifyPowerToughness");
                continue;
            }
            let mut sizes: Vec<EmblemSize> = vec![];
            for ((q, kind), info) in self.sorted_kinds() {
                if q != side || UNKNOWN_KINDS.contains(&kind.as_str()) {
                    continue;
                }
                let definition = self.definition_of(q, kind, &info);
                let (mut power, mut toughness) = (0.0, 0.0);
                for modifier in modifiers {
                    let where_ = modifier.get("objects").get("where");
                    if self.kind_accepts(Some(&definition), &info, where_) {
                        power += number(modifier.get("power").get("value"));
                        toughness += number(modifier.get("toughness").get("value"));
                    }
                }
                if (power, toughness) != (0.0, 0.0) {
                    sizes.push((kind, power, toughness));
                }
            }
            for (kind, power, toughness) in &sizes {
                out.push((sym!("boost:{side}:{kind}"), carried_const(*power)));
                out.push((sym!("tough:{side}:{kind}"), carried_const(*toughness)));
            }
            let held = self.net.emblems.entry(side).or_default();
            let modifiers = ability.get("modifiers").clone();
            if !held.iter().any(|(known, _)| *known == modifiers) {
                held.push((modifiers, sizes));
            }
        }
        out
    }

    /// Ninjutsu (CR 702.49): the card enters from the hand attacking in the place of an unblocked attacker returned to its
    /// owner's hand, once blockers are declared. Read in the declare blockers step, before damage.
    pub fn ninjutsu(&mut self, side: Sym, name: Sym, index: i64, rule: &Ir) {
        let definition = self.card_def(side, name);
        let own_turn = sym!("{name}{ANIMATED} (until {})", other(side));
        let kinds = &self.net.kinds;
        let kind = [name, own_turn]
            .into_iter()
            .find(|kind| kinds.contains_key(&(side, *kind)));
        let triggers = sym!("{side}:{name}");
        if self.etb.contains_key(&triggers) || self.etb_if.contains_key(&triggers) {
            self.said("ninjutsu:enters");
        }
        let Some(kind) = kind else {
            return self.said("ninjutsu:notACreature");
        };
        let (mut inputs, mut outputs, mut reads, generic, _) = self.costs(side, name, rule);
        let hand = sym!("hand:{side}:{name}");
        reads.retain(|(p, _)| *p != hand);
        inputs.extend([(hand, one()), (sym!("hand:{side}"), one())]);
        let ready = ["bf", "new", "tapped"].map(|zone| sym!("{zone}:{side}:{name}"));
        let entered = self.enter_arcs(side, name, &definition, false);
        outputs.extend(entered.into_iter().filter(|(p, _)| !ready.contains(p)));
        outputs.push((sym!("atk:{side}:{kind}"), one()));
        if kind != name {
            outputs.push((sym!("creatures:{side}"), one()));
        }
        reads.push((instant_window(&side), one()));
        reads.push((phase_place(&side, "declareBlockers"), one()));
        let mut guards = self.prohibitions(sym!("activate:{side}"));
        guards.extend(self.life_costs(side, rule));
        let t = Transition {
            inputs,
            outputs,
            reads,
            generic,
            guards,
            provenance: ir!({"card": name, "ability": index, "path": format!("rules[{index}]")}),
            ..Transition::new(
                sym!("act:{side}:{name}:{index}"),
                "activate",
                Some(side),
                Some(name),
                sym!("{side} activates {name} ({index})"),
            )
        };
        let attacking = format!("atk:{side}:");
        let creature = ir!({"kind": "cardTypeContains", "value": "Creature"});
        for way in self.given_as_cost(&t, side, &creature, None, false) {
            let takes = way.inputs.iter().any(|(p, _)| p.starts_with(&attacking));
            if takes {
                self.net.add(way);
            }
        }
    }
}
