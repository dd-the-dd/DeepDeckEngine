//! What triggers once for a whole declaration of attackers (CR 508.1, 603.2c): "whenever you attack a player with one or more
//! creatures with power 4 or greater", "whenever you attack with this creature and/or your commander".
//!
//! The net declares its attackers one by one. The attackers of the declaration that count are counted in a place of the
//! trigger, emptied as the step begins: the one that brings the count to the number asked fires it, and no other does.

use super::core::{Builder, worked_out};
use super::statics::IN_PLAY;
use super::tools::{one, parts, tok};
use crate::kinds::{Kind, owner_of, power_of};
use crate::net::BIG_GUARD;
use crate::zones::phase_place;
use crate::{Ir, Sym, constant, least, lin, sym, unless};

/// The attackers a trigger has seen of the declaration going on.
pub const DECLARED: &str = "declaring:";

/// What a creature may be asked that its kind says for good.
const ASKED: [&str; 11] = [
    "and",
    "or",
    "not",
    "any",
    "cardTypeContains",
    "typeLineContains",
    "subtypeContains",
    "nameEquals",
    "isLegendary",
    "hasKeyword",
    "colorContains",
];

/// Which declared attackers such a trigger counts, and how many it asks for.
#[derive(Clone, Debug)]
pub struct Declared {
    filters: Vec<Ir>,
    /// The least power it asks for, read as the attackers are declared.
    power: Option<i64>,
    commander: bool,
    owned: Option<bool>,
    /// "This creature and/or ...": the source counts whatever the rest says.
    itself: bool,
    minimum: i64,
}

/// A trigger that waits for a declaration: (its place, its side, its card, its rule, what it counts).
pub type Waiting = (Sym, Sym, Sym, i64, Declared);

/// The attackers an event counts (`controlledCreaturesAttacked`, `attackersAttackedPlayer`); None for any other event, and
/// for one that asks something the net cannot say of an attacker.
pub fn declared_attack(event: &Ir) -> Option<Declared> {
    let only = |held: &Ir, known: &[&str]| {
        let mut said = held.entries().iter();
        said.all(|(key, value)| known.contains(&key.as_str()) || value.is_null())
    };
    let members = match event.kind() {
        "controlledCreaturesAttacked" => {
            let known = [
                "kind",
                "player",
                "where",
                "minimum",
                "includesSource",
                "ownership",
            ];
            if !only(event, &known) || event.get("player").kind() != "controllerOf" {
                return None;
            }
            event
        }
        "attackersAttackedPlayer" => {
            // (two players: the one attacked is the opponent, whom every attack of the net is declared against)
            let members = event.get("attackers");
            let foe = matches!(event.get("attacked").kind(), "eachPlayer" | "opponentsOf");
            if !only(event, &["kind", "attacked", "attackers"])
                || !only(members, &["controller", "where", "minimum"])
                || !foe
                || members.get("controller").kind() != "controllerOf"
            {
                return None;
            }
            members
        }
        _ => return None,
    };
    let minimum = match members.get("minimum") {
        Ir::Null => 1,
        asked => {
            let number = asked.find("value").unwrap_or(asked);
            number.num().filter(|n| *n >= 1.0)? as i64
        }
    };
    let itself = event.get("includesSource").truthy();
    if itself && minimum != 1 {
        return None;
    }
    let owned = match event.get("ownership") {
        Ir::Null => None,
        whose => Some(whose.text() == "owned"),
    };
    let mut declared = Declared {
        filters: vec![],
        power: None,
        commander: false,
        owned,
        itself,
        minimum,
    };
    let mut left = vec![members.get("where").clone()];
    while let Some(asked) = left.pop() {
        match asked.kind() {
            _ if asked.is_null() => {}
            "and" => left.extend(asked.get("operands").items().iter().cloned()),
            "isCommander" => declared.commander = true,
            "compare" => {
                let (power, number) = (asked.get("left"), asked.get("right"));
                if power.kind() != "powerOf"
                    || power.get("object").kind() != "candidate"
                    || number.kind() != "integer"
                {
                    return None;
                }
                let number = number.get("value").num()? as i64;
                let number = match asked.get("operator").text() {
                    ">=" => number,
                    ">" => number + 1,
                    _ => return None,
                };
                declared.power = Some(declared.power.map_or(number, |held| held.max(number)));
            }
            _ => {
                if !asked.walk().iter().all(|node| ASKED.contains(&node.kind())) {
                    return None;
                }
                declared.filters.push(asked);
            }
        }
    }
    Some(declared)
}

impl Declared {
    /// Whether an attacker of this kind counts, its power apart.
    fn counts(&self, b: &Builder, side: Sym, kind: Sym, info: &Kind) -> bool {
        let definition = b.definition_of(side, kind, info);
        // the designation is the card's own (CR 903.3): no token and no copy has it
        let commander =
            || definition.get("isCommander").truthy() && !info.token && info.copy_of.is_none();
        let mine = owner_of(side, kind) == side;
        self.owned.is_none_or(|owned| owned == mine)
            && (!self.commander || commander())
            && (self.filters.iter()).all(|asked| b.kind_accepts(Some(&definition), info, asked))
    }
}

impl Builder {
    /// Each attack that counts for a trigger of the declaration fires it, or not, once per copy of its source in play. Run
    /// once every attack exists, before what reads a source in play is told where its copies are (`sources_in_play`).
    pub fn attack_declarations(&mut self) {
        for (place, side, card, index, declared) in std::mem::take(&mut self.attack_declared) {
            let seen = self.passing_place(sym!("{DECLARED}{side}:{card}:{index}"), side);
            let itself = declared
                .itself
                .then(|| self.passing_place(sym!("{DECLARED}{side}:{card}:{index}:itself"), side));
            let watching = tok(sym!("{IN_PLAY}:{side}:{card}"));
            let begins = phase_place(&side, "declareAttackers");
            for t in self.net.transitions.all() {
                if t.is("pass") && t.outputs.iter().any(|(p, _)| *p == begins) {
                    let t = self.at(t.id);
                    t.resets.push(seen);
                    t.resets.extend(itself);
                    continue;
                }
                if t.side != Some(side) || !t.is("attack") {
                    continue;
                }
                let mut attacking = t.outputs.iter().map(|(p, _)| parts(*p));
                let Some((_, _, kind)) = attacking.find(|(zone, _, _)| *zone == "atk") else {
                    continue;
                };
                let kind = Sym::new(kind);
                let Some(info) = self.net.kinds.get(&(side, kind)).cloned() else {
                    continue;
                };
                let source = itself.filter(|_| t.card == Some(card));
                if !declared.counts(self, side, kind, &info) {
                    if let Some(source) = source {
                        // a copy of the source: it is the one that sees itself, unless it saw another that counts first
                        let t = self.at(t.id);
                        t.outputs
                            .extend([(place, unless(seen, one())), (source, one())]);
                    }
                    continue;
                }
                let sees = match itself {
                    // (those of its copies that attacked before have fired already)
                    Some(itself) => {
                        let copies = lin(
                            0.0,
                            [
                                (1.0, sym!("{IN_PLAY}:{side}:{card}"), false),
                                (-1.0, itself, false),
                            ],
                            0.0,
                        );
                        unless(seen, copies)
                    }
                    None => least(watching, Self::nth(seen, declared.minimum)),
                };
                // its power as it is declared, asked beside
                let (fires, counted) = match declared.power {
                    Some(asked) => {
                        let sum = "a power is a sum";
                        let power = power_of(side, kind, &info);
                        let over =
                            worked_out("subtract".into(), power, constant((asked - 1) as f64))
                                .expect(sum);
                        let open = worked_out("multiply".into(), constant(BIG_GUARD), over);
                        (least(sees, open.expect(sum)), least(one(), over))
                    }
                    None => (sees, one()),
                };
                let t = self.at(t.id);
                t.outputs.extend([(place, fires), (seen, counted)]);
                if let Some(source) = source {
                    t.outputs.push((source, one()));
                }
            }
        }
    }
}
