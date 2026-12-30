//! What an Aura says of the creature it enchants beyond a fixed bonus: the equip abilities and the spells its controller aims
//! at that creature cost less (CR 601.2f, 602.2b), and the creature grows for each Aura and Equipment attached to it (CR
//! 301.5, 303.4, 611.3a).
//!
//! The creature it enchants is known by its link (`enchants:side:Aura:q:kind`), which follows it from kind to kind
//! (`auras_fall`), so the cost and the size read the links. Creatures of one kind share theirs: with several of them, which
//! one is enchanted is said not to be known.

use crate::build::attachments::enchant_filter;
use crate::build::core::Builder;
use crate::build::tools::{none_in, one, terms_of, type_line, who};
use crate::cards::readers::{controller_of_self, is_type, number};
use crate::kinds::{UNKNOWN_KINDS, lineage, present};
use crate::net::BIG_GUARD;
use crate::zones::IDLE_ZONES;
use crate::{Arcs, Expr, Guard, Ir, Sym, Transition, constant, least, lin, sym};

/// What an Aura's controller pays less, aimed at the creature it enchants.
#[derive(Clone, Debug)]
pub struct EnchantedCost {
    side: Sym,
    aura: Sym,
    /// The spells it says it of; None: the equip abilities.
    spells: Option<Ir>,
    less: f64,
}
/// How much a creature grows for each of the attachments this filter accepts.
#[derive(Clone, Debug)]
pub struct EnchantedSize {
    side: Sym,
    aura: Sym,
    where_: Ir,
    power: f64,
    toughness: f64,
}

/// A whole number, written plainly or as an amount.
fn whole(amount: &Ir) -> Option<f64> {
    if amount.kind() == "integer" {
        Some(number(amount.get("value")))
    } else {
        amount.num()
    }
}
/// The fields of a modifier besides these ones that say something.
fn says_more(modifier: &Ir, known: &[&str]) -> bool {
    let mut fields = modifier.entries().iter();
    fields.any(|(key, value)| !known.contains(&key.as_str()) && value.truthy())
}
/// "for each Aura and Equipment attached to it": how much per attachment, and which ones count; None for another amount.
fn per_attachment_of(amount: &Ir) -> Option<(f64, Ir)> {
    if amount.kind() == "multiply" {
        let (left, right) = (amount.get("left"), amount.get("right"));
        let (factor, count) = if left.kind() == "integer" {
            (left, right)
        } else {
            (right, left)
        };
        let (each, where_) = per_attachment_of(count)?;
        return Some((whole(factor)? * each, where_));
    }
    if amount.kind() != "countPermanents"
        || !amount.get("allPlayers").truthy()
        || says_more(amount, &["kind", "allPlayers", "where"])
    {
        return None;
    }
    let where_ = amount.get("where");
    let asked = if where_.kind() == "and" {
        where_.get("operands").items()
    } else {
        std::slice::from_ref(where_)
    };
    let attached = |w: &&Ir| w.kind() == "attachedTo" && w.get("object").kind() == "affectedObject";
    if asked.iter().filter(attached).count() != 1 {
        return None;
    }
    let rest: Vec<Ir> = asked.iter().filter(|w| !attached(w)).cloned().collect();
    if rest.iter().any(|w| w.repr().contains("'affectedObject'")) {
        return None;
    }
    Some((
        1.0,
        Ir::map([("kind", Ir::from("and")), ("operands", Ir::list(rest))]),
    ))
}

impl Builder {
    /// Is this modifier of `side`'s Aura one the net reads on the creature it enchants? It is kept for the passes below.
    pub fn of_the_enchanted(&mut self, side: Sym, name: Sym, modifier: &Ir) -> bool {
        if !type_line(&self.card_def(side, name)).contains("Aura") {
            return false;
        }
        let on_it = |object: &Ir| {
            object.kind() == "attachedPermanent" && object.get("attachment").kind() == "self"
        };
        match modifier.kind() {
            "modifyActivationCost" => {
                let abilities = modifier.get("abilities");
                let less = whole(modifier.get("reduceGeneric"));
                let (Some(less), "equip") = (less, abilities.get("class").text()) else {
                    return false;
                };
                if !on_it(abilities.get("target"))
                    || !controller_of_self(abilities.get("activators"))
                    || says_more(modifier, &["kind", "abilities", "reduceGeneric"])
                    || says_more(
                        abilities,
                        &["class", "target", "activators", "excludesManaAbilities"],
                    )
                {
                    return false;
                }
                self.family("cost:enchanted:equip");
                self.enchanted_costs.push(EnchantedCost {
                    side,
                    aura: name,
                    spells: None,
                    less,
                });
            }
            "reduceCastingCost" => {
                let Some(less) = whole(modifier.get("amount")) else {
                    return false;
                };
                if !on_it(modifier.get("spellTarget"))
                    || !controller_of_self(modifier.get("player"))
                    || says_more(
                        modifier,
                        &["kind", "player", "where", "amount", "spellTarget"],
                    )
                {
                    return false;
                }
                self.family("cost:enchanted:spell");
                self.enchanted_costs.push(EnchantedCost {
                    side,
                    aura: name,
                    spells: Some(modifier.get("where").clone()),
                    less,
                });
            }
            "modifyPowerToughness" => {
                let known = ["kind", "objects", "object", "power", "toughness"];
                let objects = modifier.get("objects").or(modifier.get("object"));
                if !on_it(objects) || says_more(modifier, &known) {
                    return false;
                }
                let read = |key: &str| {
                    let amount = modifier.get(key);
                    if !amount.truthy() || whole(amount) == Some(0.0) {
                        Some((0.0, None))
                    } else {
                        per_attachment_of(amount).map(|(each, where_)| (each, Some(where_)))
                    }
                };
                let (Some((power, some)), Some((toughness, others))) =
                    (read("power"), read("toughness"))
                else {
                    return false;
                };
                let where_ = match (some, others) {
                    (Some(a), Some(b)) if a == b => a,
                    (Some(a), None) | (None, Some(a)) => a,
                    _ => return false,
                };
                self.family("count:attachments");
                // (its cast names the creature it goes on: `attach_variants`)
                self.give_attached(side, name, |held| held.with("counted", true));
                self.enchanted_sizes.push(EnchantedSize {
                    side,
                    aura: name,
                    where_,
                    power,
                    toughness,
                });
            }
            _ => return false,
        }
        true
    }

    /// The generic mana of a cost less what these Auras take off for a creature of this kind: as much for each that enchants
    /// it. None when the cost is no sum.
    fn less_for(
        &mut self,
        cost: Expr,
        less: &[(Sym, Sym, f64)],
        q: Sym,
        kind: Sym,
    ) -> Option<Expr> {
        let sum = cost.as_lin()?;
        let mut off = vec![];
        for (side, aura, less) in less {
            let link = self.rule_place(sym!("enchants:{side}:{aura}:{q}:{kind}"), *side);
            off.push((-less, link, false));
        }
        let floor = sum.floor.max(0.0);
        Some(lin(sum.constant, terms_of(cost).chain(off), floor))
    }
    /// Whether several creatures of one kind may be there, of which the Aura enchants one.
    fn one_of_several_enchanted(&self) -> bool {
        self.sorted_kinds().iter().any(|((q, kind), info)| {
            !UNKNOWN_KINDS.contains(&kind.as_str())
                && info.parents.is_empty()
                && self.several(*q, *kind, info)
        })
    }

    /// The spells and the equip abilities aimed at the creature such an Aura enchants cost less. An equip ability is
    /// activated for the creature it targets, chosen before its cost is known (CR 601.2c, 602.2b): one activation per kind of
    /// creature. Run once every cast is built, before `equipment_moves` answers the activations.
    pub fn enchanted_costs_less(&mut self) {
        let costs = std::mem::take(&mut self.enchanted_costs);
        if costs.is_empty() {
            return;
        }
        if self.one_of_several_enchanted() {
            self.said("cost:enchanted:oneOfSeveral");
        }
        for side in self.net.players.clone() {
            let own: Vec<&EnchantedCost> = costs.iter().filter(|cost| cost.side == side).collect();
            if own.is_empty() {
                continue;
            }
            for t in self.net.transitions.all() {
                if t.side == Some(side) && t.is("cast") {
                    self.enchanted_cast(&t, side, &own);
                }
            }
            let equips: Vec<(Sym, Sym, f64)> = own
                .iter()
                .filter(|cost| cost.spells.is_none())
                .map(|cost| (cost.side, cost.aura, cost.less))
                .collect();
            if !equips.is_empty() {
                self.enchanted_equips(side, &equips);
            }
        }
    }
    fn enchanted_cast(&mut self, t: &Transition, side: Sym, own: &[&EnchantedCost]) {
        let card = who(t.card);
        let definition = self.card_def(side, card);
        let mut less = vec![];
        for cost in own {
            let asked = cost.spells.as_ref();
            if asked.is_some_and(|where_| self.matches(&definition, where_)) {
                less.push((cost.side, cost.aura, cost.less));
            }
        }
        let Some((payer, generic)) = t.generic.filter(|_| !less.is_empty()) else {
            return;
        };
        let front = format!("enchants:{side}:{card}:");
        let link = t.outputs.iter().find(|(p, _)| p.starts_with(&front));
        let aim = link.zip(t.told("enchants").sym());
        let Some(((link, _), kind)) = aim else {
            // a spell whose target its move does not name, or that is no Aura
            self.said("cost:enchanted:spellTarget");
            return;
        };
        let q = Sym::from(link.as_str()[front.len()..].split(':').next().unwrap_or(""));
        if !self.net.kinds.contains_key(&(q, kind)) {
            return; // (a land)
        }
        let reduced = self.less_for(generic, &less, q, kind);
        match reduced.filter(|_| !t.told("convoke").truthy()) {
            Some(cost) => self.at(t.id).generic = Some((payer, cost)),
            None => self.said("cost:enchanted:amount"),
        }
    }
    fn enchanted_equips(&mut self, side: Sym, less: &[(Sym, Sym, f64)]) {
        // the kinds an Equipment moves to (`equipment_moves`)
        let kinds: Vec<Sym> = self
            .sorted_kinds()
            .into_iter()
            .filter(|((q, kind), info)| {
                *q == side
                    && !UNKNOWN_KINDS.contains(&kind.as_str())
                    && info.parents.is_empty()
                    && !kind.starts_with("stolen:")
            })
            .map(|((_, kind), _)| kind)
            .collect();
        let front = format!("equip:{side}:");
        for t in self.net.transitions.all() {
            if !t.is("activate") || !t.id.starts_with(&front) {
                continue;
            }
            let request = sym!("equipReq:{side}:{}", who(t.card));
            if !t.outputs.iter().any(|(p, _)| *p == request) {
                self.said("cost:enchanted:equipTarget"); // (what it gives is not read: it goes nowhere)
                continue;
            }
            if !self.targeted.is_empty() {
                self.said("cost:enchanted:targeted"); // (a request for one kind is read as a trigger's: `targeting`)
            }
            for kind in kinds.iter().copied() {
                let mut aimed = Transition {
                    id: sym!("{}>{kind}", t.id),
                    label: sym!("{} on {kind}", t.label),
                    ..(*t).clone()
                };
                if let Some((payer, generic)) = t.generic {
                    let Some(cost) = self.less_for(generic, less, side, kind) else {
                        self.said("cost:enchanted:amount");
                        continue;
                    };
                    aimed.generic = Some((payer, cost));
                }
                let asked = self.passing_place(sym!("{request}>{kind}"), side);
                for (p, _) in &mut aimed.outputs {
                    if *p == request {
                        *p = asked;
                    }
                }
                aimed.guards.push(present(side, kind));
                self.net.add(aimed);
            }
            // else a creature in another state, which no kind above is
            let known = kinds
                .iter()
                .flat_map(|kind| IDLE_ZONES.map(|zone| (1.0, sym!("{zone}:{side}:{kind}"), false)));
            let another = Guard::ge(sym!("creatures:{side}"), lin(1.0, known, -BIG_GUARD));
            self.at(t.id).guards.push(another);
        }
    }

    /// The attachments that count and whose creature the net does not keep: an Aura its cast puts on no creature, an
    /// Equipment that gives nothing.
    fn untold_attachments(&mut self, where_: &Ir) {
        for owner in self.net.players.clone() {
            for (card, definition) in self.sorted_definitions(owner) {
                if !self.matches(&definition, where_) {
                    continue;
                }
                let untold = if type_line(&definition).contains("Aura") {
                    let on_creatures = enchant_filter(&definition).repr().contains("Creature");
                    let mut all = self.net.transitions.all().into_iter();
                    on_creatures
                        && all.any(|t| {
                            t.is("cast")
                                && t.side == Some(owner)
                                && t.card == Some(card)
                                && !t.outputs.iter().any(|(p, _)| p.starts_with("enchants:"))
                        })
                } else {
                    is_type(&definition, "Equipment".into())
                        && !self.net.equipment.contains_key(&(owner, card))
                };
                if untold {
                    self.said("count:attachments:untold");
                }
            }
        }
    }

    /// A creature grows for each of its attachments, once per such Aura on it: a count kept for each kind of creature
    /// (`grown:side:Aura:n:q:kind`, the nth such Aura on it) is brought to its attachments while the Aura is there, and to 0
    /// once it is not. Before anything else happens, since it is no action (CR 611.3a). Run once every link is there.
    pub fn enchanted_sizes_kept(&mut self) {
        let sizes = std::mem::take(&mut self.enchanted_sizes);
        if sizes.is_empty() {
            return;
        }
        if self.one_of_several_enchanted() {
            self.said("count:attachments:oneOfSeveral");
        }
        for size in sizes {
            let (side, aura) = (size.side, size.aura);
            self.untold_attachments(&size.where_);
            let copies = self.counts.get(&side).and_then(|held| held.get(&aura));
            let copies = copies.copied().unwrap_or(1).max(1);
            for ((q, kind), info) in self.sorted_kinds() {
                let link = sym!("enchants:{side}:{aura}:{q}:{kind}");
                if !self.net.has(link) {
                    continue;
                }
                let mut attached: Vec<Sym> = vec![];
                for owner in self.net.players.clone() {
                    for (card, definition) in self.sorted_definitions(owner) {
                        if !self.matches(&definition, &size.where_) {
                            continue;
                        }
                        if type_line(&definition).contains("Aura") {
                            attached.push(sym!("enchants:{owner}:{card}:{q}:{kind}"));
                        } else if is_type(&definition, "Equipment".into()) && owner == q {
                            // (carried by the creature's own kind, whatever state it is in)
                            let line = lineage(kind, &info).into_iter();
                            attached.extend(line.map(|k| sym!("carry:{q}:{card}:{k}")));
                        }
                    }
                }
                attached.retain(|p| self.net.has(*p));
                let there = |constant: f64, floor: f64| {
                    lin(constant, attached.iter().map(|p| (1.0, *p, false)), floor)
                };
                let grows = |sign: f64| -> Arcs {
                    [("boost", size.power), ("tough", size.toughness)]
                        .into_iter()
                        .filter(|(_, each)| *each != 0.0)
                        .map(|(zone, each)| {
                            let place = sym!("{zone}:{q}:{kind}");
                            (place, crate::expr::carried_const(sign * each))
                        })
                        .collect()
                };
                for n in 1..=copies {
                    let n = n as f64;
                    let id = sym!("grown:{side}:{aura}:{n}:{q}:{kind}");
                    let place = self.net.place_as(id, "rule", None, "", false);
                    let on = lin(BIG_GUARD * (1.0 - n), [(BIG_GUARD, link, false)], 0.0);
                    self.net.counted.insert(place, least(there(0.0, 0.0), on));
                    let step = |what: &str, guards: Vec<Guard>| Transition {
                        urgent: true,
                        priority: 3, // (a creature does not die of damage it has not outgrown yet)
                        guards,
                        ..Transition::new(
                            sym!("{place}:{what}"),
                            "count",
                            None,
                            Some(aura),
                            sym!("{kind} has another number of attachments"),
                        )
                    };
                    let grown = Transition {
                        outputs: [(place, one())].into_iter().chain(grows(1.0)).collect(),
                        ..step(
                            "up",
                            vec![
                                Guard::le(place, there(-1.0, -BIG_GUARD)),
                                Guard::ge(link, constant(n)),
                            ],
                        )
                    };
                    let fewer = vec![Guard::ge(place, there(1.0, 0.0))];
                    let gone = if n == 1.0 {
                        none_in(link)
                    } else {
                        Guard::le(link, constant(n - 1.0))
                    };
                    let shrunk =
                        [("down", fewer), ("gone", vec![gone])].map(|(what, guards)| Transition {
                            inputs: vec![(place, one())],
                            outputs: grows(-1.0),
                            ..step(what, guards)
                        });
                    self.net.add(grown);
                    for t in shrunk {
                        self.net.add(t);
                    }
                }
            }
        }
    }
}
