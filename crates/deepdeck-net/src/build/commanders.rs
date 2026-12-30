//! Commander (CR 903): the command zone a commander is cast from, the {2} more for each earlier cast from there (903.8), its
//! owner's choice to put it back there when it would be in a graveyard, exile, a hand or a library (903.9), and the loss of a
//! player dealt 21 combat damage by one commander (903.10a). Nothing is added for decks without one.
//!
//! The choice is owed as the card lands (`owed:command:side:card:zone`), as the Engine asks it: nobody has priority before.

use super::core::Builder;
use super::tools::{none_in, one, parts, some_in, tok, waits_for};
use crate::kinds::owner_of;
use crate::net::Op;
use crate::{Expr, Guard, Ir, Kind, Map, Marking, PetriNet, Set, Sym, Transition, constant, ir};
use crate::{lin, sym};

/// In the name of a cast, before its other parts.
pub const FROM_COMMAND: &str = "@fromCommand";
/// The combat damage of one commander that makes a player lose.
pub const COMMANDER_DAMAGE: f64 = 21.0;
const DEALT: &str = "commanderDamage";
/// The choices owed for the commanders, all in one place: one guard on each move of a player, not one for each zone.
const WAITING: &str = "commandersWait";
/// Where a card its owner may put back in the command zone lands; `top`: on top of the library, known there.
const LANDS: [&str; 5] = ["gy", "hand", "top", "lib", "exile"];
/// The places that say what may become of an exiled card, one token a card.
const HELD: [&str; 7] = [
    "until",
    "held",
    "playable",
    "playableNext",
    "recast",
    "adventure",
    "suspended",
];

fn owed(side: Sym, name: Sym, zone: &str) -> Sym {
    sym!("owed:command:{side}:{name}:{zone}")
}
fn casts_of(side: Sym, name: Sym) -> Sym {
    sym!("commandCasts:{side}:{name}")
}

/// Whether a card of a list, or one shown, is its deck's commander.
pub fn is_commander(card: &Ir) -> bool {
    let own = card.get("definition");
    card.get("isCommander").truthy()
        || own.get("isCommander").truthy()
        || card.get("section").text() == "commander"
}

impl Builder {
    /// Whether `name` is a commander of `side`'s own deck.
    pub fn commands(&self, side: Sym, name: Sym) -> bool {
        let held = self.commanders.get(&side);
        held.is_some_and(|held| held.contains(&name))
    }
    /// Whether the cast being made from the hand is made from the command zone too: once, before its own variants are.
    pub fn from_command_too(&self, side: Sym, card: Sym, suffix: Sym) -> bool {
        let whole = self.only_mode.is_none() && self.entry_paid.is_none();
        let first = !self.in_yard && !self.kicked && !self.quiet && whole;
        first && !suffix.starts_with("@free") && self.commands(side, card)
    }
    fn every_commander(&self) -> Vec<(Sym, Sym)> {
        let sides = self.net.players.iter();
        sides
            .flat_map(|side| {
                let held = self.commanders.get(side).into_iter().flatten();
                held.map(|name| (*side, *name))
            })
            .collect()
    }

    /// The command zone, what each commander was cast from it, and what each dealt each player.
    pub fn command_zones(&mut self) {
        for (side, name) in self.every_commander() {
            self.net
                .place(sym!("command:{side}:{name}"), "card", Some(side));
            self.net.place(sym!("command:{side}"), "zone", Some(side));
            self.net
                .place_as(casts_of(side, name), "counter", Some(side), "", false);
            for q in self.net.players.clone() {
                let dealt = sym!("{DEALT}:{q}:{side}:{name}");
                self.net.place_as(dealt, "counter", Some(q), "", false);
            }
        }
    }

    /// What a cast of a commander from the command zone costs more (a term of its generic cost).
    pub fn command_tax(side: Sym, name: Sym) -> (f64, Sym, bool) {
        (2.0, casts_of(side, name), true)
    }
    /// The cast from the command zone counted.
    pub fn command_cast(side: Sym, name: Sym) -> (Sym, Expr) {
        (casts_of(side, name), one())
    }

    /// The choice for a commander put on top of its owner's library. Made before the known cards of a library are followed
    /// (`known_library_order`): the ones under it rise again.
    pub fn commanders_on_top(&mut self) {
        let puts = |t: &Transition, place: Sym| {
            t.told("toTop").truthy() && t.outputs.iter().any(|(p, _)| *p == place)
        };
        for (side, name) in self.every_commander() {
            let own = sym!("lib:{side}:{name}");
            if !self.net.transitions.all().iter().any(|t| puts(t, own)) {
                continue;
            }
            let id = self.back_to_command(side, name, "top", &[]);
            self.at(id).tell("toBottom", side);
            self.commander_stays(side, name, "top", &[]);
        }
    }

    /// The commander goes from `zone` to the command zone; `marks`: what the net holds of it there.
    fn back_to_command(&mut self, side: Sym, name: Sym, zone: &str, marks: &[Sym]) -> Sym {
        let waits = self.rule_place(owed_with(side, name, zone, marks), side);
        let from = if zone == "top" { "lib" } else { zone };
        let waiting = self.net.place(WAITING, "rule", None);
        let mut inputs = vec![(waits, one()), (waiting, one())];
        inputs.push((sym!("{from}:{side}"), one()));
        if zone != "exile" {
            inputs.push((sym!("{from}:{side}:{name}"), one()));
        }
        inputs.extend(marks.iter().map(|mark| (*mark, one())));
        self.net.add(Transition {
            inputs,
            outputs: vec![
                (sym!("command:{side}:{name}"), one()),
                (sym!("command:{side}"), one()),
            ],
            provenance: ir!({"card": name, "edict": true, "owes": waits, "commander": "command"}),
            ..Transition::new(
                sym!("{waits}:command"),
                "trigger",
                Some(side),
                Some(name),
                sym!("{name} goes to the command zone"),
            )
        })
    }
    fn commander_stays(&mut self, side: Sym, name: Sym, zone: &str, marks: &[Sym]) {
        let waits = owed_with(side, name, zone, marks);
        let told = ir!({"card": name, "edict": true, "owes": waits, "commander": "stays"});
        self.net.add(Transition {
            inputs: vec![(waits, one()), (WAITING.into(), one())],
            provenance: told,
            ..Transition::new(
                sym!("{waits}:stays"),
                "trigger",
                Some(side),
                Some(name),
                sym!("{name} stays where it is"),
            )
        });
        let there = match zone {
            "gy" | "hand" => sym!("{zone}:{side}:{name}"),
            _ => return,
        };
        // (exiled instead of buried: that is the zone it is in)
        self.net.add(Transition {
            urgent: true,
            inputs: vec![(waits, tok(waits)), (WAITING.into(), tok(waits))],
            guards: vec![some_in(waits), none_in(there)],
            ..Transition::new(
                sym!("{waits}:gone"),
                "clear",
                Some(side),
                Some(name),
                sym!("{name} has left"),
            )
        });
    }

    /// The commander a creature of this kind is: its owner and its name. A token or another card that copies it is none.
    fn commander_of(&self, side: Sym, kind: Sym, info: &Kind) -> Option<(Sym, Sym)> {
        if info.token || !info.card_copy || info.copy_of.is_some() {
            return None;
        }
        let (owner, name) = (owner_of(side, kind), info.card?);
        self.commands(owner, name).then_some((owner, name))
    }

    /// Combat damage to a player counted by the commander that deals it, and the loss at 21. Run once every move of the
    /// combat is made: what is prevented is off the damage by then.
    pub fn commander_damage(&mut self) {
        let every = self.every_commander();
        if every.is_empty() {
            return;
        }
        let mut dealers: Map<(Sym, Sym), (Sym, Sym)> = Map::default();
        for ((side, kind), info) in self.net.kinds.iter() {
            if let Some(commander) = self.commander_of(*side, *kind, info) {
                dealers.insert((*side, *kind), commander);
            }
        }
        let mut counted = vec![];
        for t in self.net.transitions.all() {
            let Some(side) = t.side.filter(|_| t.is("hit") || t.is("strike")) else {
                continue;
            };
            let attacker = t.inputs.iter().chain(&t.reads).find_map(|(place, _)| {
                let (zone, q, kind) = parts(*place);
                let own = matches!(zone, "atk" | "struck" | "pool") && side == *q;
                let paired = self.net.pairs.get(place).copied();
                paired.or_else(|| own.then(|| (side, kind.into())))
            });
            let Some((owner, name)) = attacker.and_then(|key| dealers.get(&key)).copied() else {
                continue;
            };
            let dealt = t.outputs.iter().find_map(|(place, amount)| {
                let (zone, q, rest) = parts(*place);
                let hits = matches!(zone, "lifeLost" | "poison") && rest.is_empty();
                (hits && side != *q).then(|| (sym!("{DEALT}:{q}:{owner}:{name}"), *amount))
            });
            counted.extend(dealt.map(|arc| (t.id, arc)));
        }
        self.also_gives(counted);
        for (owner, name) in every {
            for q in self.net.players.clone() {
                let Some(base) = self.net.transitions.get(sym!("lose:{q}:poison")) else {
                    continue;
                };
                let (poison, dealt) = (sym!("poison:{q}"), sym!("{DEALT}:{q}:{owner}:{name}"));
                let mut lost = (*base).clone();
                lost.id = sym!("lose:{q}:commander:{owner}:{name}");
                lost.label = sym!("{q} loses ({COMMANDER_DAMAGE} combat damage of {name})");
                for guard in &mut lost.guards {
                    if guard.place == poison && guard.op == Op::Ge {
                        *guard = Guard::ge(dealt, constant(COMMANDER_DAMAGE));
                    }
                }
                self.net.add(lost);
            }
        }
        // (the net adds these pumps to the damage of the attack, whichever creature has them)
        let pumps = |t: &Transition| t.outputs.iter().any(|(p, _)| p.starts_with("powerEot:"));
        if self.net.transitions.values().any(|t| pumps(t)) {
            self.said("commanderDamage:powerUntilEndOfTurn");
        }
    }

    /// These moves give one more thing each. (Once nothing else holds them: each is changed where it is, not copied.)
    fn also_gives(&mut self, arcs: Vec<(Sym, (Sym, Expr))>) {
        for (id, arc) in arcs {
            let outputs = &mut self.at(id).outputs;
            outputs.reserve_exact(1);
            outputs.push(arc);
        }
    }

    /// Each move that puts a commander in a graveyard, exile, a hand or a library asks its owner. Run once every move that
    /// moves cards is made.
    pub fn commanders_leave(&mut self) {
        let every = self.every_commander();
        let mut written: Set<(Sym, Sym, &'static str, Vec<Sym>)> = Set::default();
        let mut asked = vec![];
        for t in if every.is_empty() {
            vec![]
        } else {
            self.net.transitions.all()
        } {
            if t.told("commander").truthy() {
                continue;
            }
            for (side, name) in &every {
                for (zone, amount, marks) in self.landings(&t, *side, *name) {
                    let place = owed_with(*side, *name, zone, &marks);
                    self.rule_place(place, *side);
                    asked.push((t.id, (place, amount)));
                    asked.push((t.id, (WAITING.into(), amount)));
                    written.insert((*side, *name, zone, marks));
                }
            }
        }
        self.also_gives(asked);
        for (side, name, zone, marks) in written {
            if zone != "top" {
                self.back_to_command(side, name, zone, &marks);
                self.commander_stays(side, name, zone, &marks);
            }
        }
        if self.net.has(WAITING.into()) {
            self.nobody_before(&[waits_for(WAITING)]);
        }
    }

    /// Where this move puts the commander: the zone, how many times, and what else holds the exiled card.
    fn landings(
        &self,
        t: &Transition,
        side: Sym,
        name: Sym,
    ) -> Vec<(&'static str, Expr, Vec<Sym>)> {
        let mut out = vec![];
        let named = |zone: &str| sym!("{zone}:{side}:{name}");
        let takes = |place: Sym| t.inputs.iter().any(|(p, _)| *p == place);
        for zone in ["gy", "hand", "lib"] {
            let place = named(zone);
            if takes(place) {
                continue; // (it was there)
            }
            let known = zone == "lib" && t.told("toTop").truthy();
            let zone = if known { "top" } else { zone };
            let zone = LANDS.into_iter().find(|z| *z == zone).expect("a zone");
            let given = t.outputs.iter().filter(|(p, _)| *p == place);
            out.extend(given.map(|(_, w)| (zone, *w, vec![])));
            let moved = t.transfers.iter().filter(|(_, to)| *to == place);
            out.extend(moved.map(|(from, _)| (zone, tok(*from), vec![])));
        }
        let exile = sym!("exile:{side}");
        let lands = |place: Sym| t.outputs.iter().any(|(p, _)| *p == place);
        if lands(exile) {
            let left = self.leaving(t).into_iter().any(|(q, kind, to)| {
                let info = self.net.kinds.get(&(q, kind));
                let own = match info {
                    Some(info) => self.commander_of(q, kind, info) == Some((side, name)),
                    None => q == side && kind == name,
                };
                own && to == "exile"
            });
            let left = left || self.exiled_as_another_enters(t, side, name);
            let from = ["gy", "hand", "lib"].into_iter().any(|z| takes(named(z)))
                && !["gy", "hand", "lib", "bf", "tapped", "new"]
                    .into_iter()
                    .any(|z| lands(named(z)));
            if left || from {
                let own = format!(":{side}:{name}");
                let marks = t.outputs.iter().map(|(p, _)| *p).filter(|p| {
                    let held = self.delayed_flickers.get(p);
                    let zone = parts(*p).0;
                    held.is_some_and(|(q, card, ..)| (*q, *card) == (side, name))
                        || p.ends_with(&own) && HELD.contains(&zone)
                        || zone == "suspended" && p.contains(&format!("{own}:"))
                        || zone == "adventure" && lands(sym!("adventure:{side}:{name}"))
                });
                let mut marks: Vec<Sym> = marks.collect();
                marks.sort();
                marks.dedup();
                out.push(("exile", one(), marks));
            }
        }
        let whole = (sym!("gy:{side}"), exile);
        if t.resets.contains(&named("gy")) && t.transfers.contains(&whole) {
            out.push(("exile", tok(named("gy")), vec![]));
        }
        out
    }

    /// A permanent enters and exiles the commander in one move (Oblivion Ring): as many permanents as before, which
    /// `leaving` reads only when the card has a named zone to go to.
    fn exiled_as_another_enters(&self, t: &Transition, side: Sym, name: Sym) -> bool {
        let is_it = |place: Sym| {
            let (q, kind) = self.in_combat(place).unwrap_or_else(|| {
                let (_, q, kind) = parts(place);
                (q.into(), kind.into())
            });
            let info = self.net.kinds.get(&(q, kind));
            info.is_some_and(|info| self.commander_of(q, kind, info) == Some((side, name)))
        };
        let on = |place: Sym| place.on_battlefield() || self.in_combat(place).is_some();
        let taken = |(p, w): &(Sym, Expr)| w.constant().unwrap_or(0.0) > 0.0 && on(*p) && is_it(*p);
        let elsewhere = |p: Sym| {
            let mut named = ["gy", "hand", "lib"].into_iter();
            is_it(p) || named.any(|z| p == sym!("{z}:{side}:{name}"))
        };
        t.inputs.iter().any(taken) && !t.outputs.iter().any(|(p, _)| elsewhere(*p))
    }

    /// The abilities of a commander that work in the command zone, which no move of the net plays, said unread.
    pub fn command_abilities(&mut self) {
        for (side, name) in self.every_commander() {
            let rules = self.card_def(side, name).get("rules").clone();
            for (index, rule) in rules.items().iter().enumerate() {
                let zone = |text: &str| {
                    matches!(text, "command" | "commandZone" | "commandZoneOrBattlefield")
                };
                let there = |node: &&Ir| {
                    zone(node.kind()) || node.entries().iter().any(|(_, held)| zone(held.text()))
                };
                if rule.walk().iter().any(there) {
                    self.now_reading(side, name, index as i64);
                    self.said("commandZone:ability");
                    self.reading = None;
                }
            }
        }
    }
}

fn owed_with(side: Sym, name: Sym, zone: &str, marks: &[Sym]) -> Sym {
    let place = owed(side, name, zone);
    if marks.is_empty() {
        return place;
    }
    let marks: Vec<&str> = marks.iter().map(|mark| mark.as_str()).collect();
    sym!("{place}@{}", marks.join("&"))
}

/// The commanders of a player in the command zone, what each was cast from there and what each dealt this player.
pub fn read_commanders(
    net: &PetriNet,
    marking: &mut Marking,
    observation: &Ir,
    side: Sym,
    player: &Ir,
    side_of: &dyn Fn(&Ir) -> Sym,
) {
    let named = |card: &Ir| super::reader::card_name(card);
    let zone = sym!("command:{side}");
    if !net.has(zone) && !net.places.keys().any(|p| p.starts_with(DEALT)) {
        return;
    }
    for card in player.get("commandZone").items() {
        let place = sym!("{zone}:{}", named(card));
        if net.has(place) {
            marking.add(place, 1.0);
            marking.add(zone, 1.0);
        }
    }
    let number = |value: &Ir| value.num().unwrap_or(0.0);
    for held in observation.get("commanders").items() {
        let place = casts_of(side, held.get("name").sym().unwrap_or_else(|| "".into()));
        if side_of(held.get("ownerId")) == side && net.has(place) {
            marking.add(place, number(held.get("castsFromCommandZone")));
        }
    }
    for dealt in player.get("commanderDamage").items() {
        let (owner, name) = (side_of(dealt.get("ownerId")), dealt.get("commanderName"));
        let place = sym!("{DEALT}:{side}:{owner}:{}", name.py_str());
        if net.has(place) {
            marking.add(place, number(dealt.get("amount")));
        }
    }
}

/// The generic cost of a cast from the command zone once one mana of it is paid, and what has to hold for one to be due.
pub fn one_less(amount: Expr) -> Option<(Expr, Option<Guard>)> {
    let sum = amount.as_lin()?;
    let [tax] = &sum.terms[..] else {
        return None;
    };
    if tax.coef < 1.0 || !tax.place.starts_with("commandCasts:") {
        return None;
    }
    let left = lin(sum.constant - 1.0, sum.terms.iter().copied(), sum.floor);
    Some((left, (sum.constant < 1.0).then(|| some_in(tax.place))))
}
