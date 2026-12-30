//! Port of `petri_build_names.py`: a card name chosen as a permanent enters, and what its statics do to that name.
//!
//! "As this enters, choose a card name" (CR 201.4) followed by statics on the sources with that name: their activated
//! abilities can't be activated, or cost more, their spells cost more. Each name one of these changes a move of has a place
//! `named:<side>:<card>:<name>`, the copies of `<card>` that named it. Only the moves of that name read it, of both
//! players when the static says so, and mana abilities are left alone when it spares them. A card with two faces has the
//! name of the one that is cast, or up (`own_names`): the back of a transforming card is never cast, and naming it does
//! nothing to its front. The entering moves carry the names that take something from the opponent (`names`, each with its
//! place).

use crate::build::core::{Builder, card_of, str_or};
use crate::cards::card_fields::is_digits;
use crate::cards::card_fields::symbols;
use crate::cards::readers::{card_called, split_faces};
use crate::net::count;
use crate::zones::BATTLEFIELD_ZONES;
use crate::{Expr, Family, Guard, Ir, Map, Set, Sym, Transition, constant, ir, lin, sym};
use std::sync::Arc;

/// Every mapping inside a rule.
pub fn nodes(value: &Ir) -> Vec<Ir> {
    value
        .walk()
        .into_iter()
        .filter(|n| n.is_map())
        .cloned()
        .collect()
}

/// A filter that is the chosen name alone: `chosenCardName`, or a name equal to the stored decision.
pub fn is_chosen_name(where_: &Ir) -> bool {
    where_.kind() == "chosenCardName"
        || where_.kind() == "nameEquals" && where_.get("value").kind() == "storedDecision"
}

/// The choice of a card name a permanent keeps, made as it enters or by its enter trigger.
pub fn naming(definition: &Ir) -> Option<Ir> {
    definition.get("rules").items().iter().find_map(|rule| {
        let replaces = rule.kind() == "replacementEffect";
        let stored = rule
            .get(if replaces { "decisions" } else { "effects" })
            .items();
        stored
            .iter()
            .find(|d| d.kind() == "chooseCardName" && (replaces || d.get("persistOn").truthy()))
            .cloned()
    })
}

/// What a static does to the sources with the chosen name.
#[derive(Clone)]
pub struct NamedEffect {
    /// "activate" (can't be activated), "activateTax" or "castTax".
    pub kind: Sym,
    /// The players whose moves it reads.
    pub sides: Vec<Sym>,
    pub amount: f64,
    /// Whether it reaches mana abilities too.
    pub mana: bool,
}

/// The effect of a static of `side` on the chosen name, None for another static.
pub fn named_effect(modifier: &Ir, side: Sym, players: &[Sym]) -> Option<NamedEffect> {
    let kind = modifier.kind();
    let sides: Vec<Sym> = match modifier.get("players").or(modifier.get("player")).kind() {
        "opponent" | "opponentsOf" => players.iter().copied().filter(|p| *p != side).collect(),
        "controllerOf" | "you" => vec![side],
        _ => players.to_vec(),
    };
    let abilities = modifier.get("abilities");
    if matches!(kind, "prohibitActivation" | "modifyActivationCost")
        && is_chosen_name(abilities.get("sourceWhere"))
    {
        let spared = abilities.get("excludesManaAbilities").truthy()
            || *abilities.get("where")
                == ir!({"kind": "not", "operand": ir!({"kind": "isManaAbility"})});
        let (kind, amount) = if kind == "prohibitActivation" {
            ("activate", 0.0)
        } else {
            ("activateTax", generic(modifier.get("addManaCost")))
        };
        return Some(NamedEffect {
            kind: kind.into(),
            sides,
            amount,
            mana: !spared,
        });
    }
    if kind == "additionalCastingCost" && is_chosen_name(modifier.get("where")) {
        let amount = generic(modifier.get("cost").get("manaCost"));
        return Some(NamedEffect {
            kind: "castTax".into(),
            sides,
            amount,
            mana: false,
        });
    }
    None
}

pub fn generic(cost: &Ir) -> f64 {
    symbols(&str_or(cost))
        .iter()
        .filter(|n| is_digits(n))
        .filter_map(|n| n.parse::<f64>().ok())
        .fold(0.0, |sum, n| sum + n)
}

impl Builder {
    /// Keep a static on the chosen name for `chosen_names`; its casting tax goes on the casts of each name as they are
    /// built. False for another static.
    pub fn named_static(&mut self, side: Sym, name: Sym, modifier: &Ir) -> bool {
        let Some(effect) = named_effect(modifier, side, &self.net.players) else {
            return false;
        };
        count(&mut self.net.families, sym!("named:{}", effect.kind));
        self.named_effects
            .entry((side, name))
            .or_default()
            .push(effect.clone());
        if effect.kind == "castTax" && effect.amount != 0.0 {
            let asked = naming(&self.definitions[&side][&name]).unwrap_or_default();
            for q in effect.sides {
                let cards: Vec<(Sym, Ir)> = self
                    .definitions
                    .get(&q)
                    .into_iter()
                    .flatten()
                    .map(|(n, d)| (*n, d.clone()))
                    .collect();
                for (card, definition) in cards {
                    let line = str_or(definition.get("typeLine"));
                    if line.split_whitespace().any(|word| word == "Land")
                        || !self.matches(&definition, asked.get("where"))
                    {
                        continue;
                    }
                    // (a card cast for its impending cost is a piece that is cast)
                    if self.is_piece(q, card)
                        && !self.borrowed[&q].contains(&card)
                        && !definition.get("castAs").truthy()
                    {
                        continue; // a token, the back of a transforming card: in play only, never cast
                    }
                    for named in self.own_names(q, card, &definition) {
                        let place = self.named_place(side, name, named);
                        let where_ = ir!({"kind": "nameEquals", "value": card});
                        self.reducers
                            .entry(q)
                            .or_default()
                            .push((where_, (effect.amount, place, true)));
                        self.names_a_move(side, name, named, q);
                    }
                }
            }
        }
        true
    }

    /// The names this card has as it is cast and as it is in play: the front face of a transforming card (CR 712.8a) and of
    /// one with an Adventure (CR 715.4), each half of a fused spell or a Room (CR 709.4). A split or modal double-faced card
    /// is cast and played by its faces, that are here cards of their own.
    fn own_names(&self, side: Sym, card: Sym, definition: &Ir) -> Vec<Sym> {
        if !split_faces(definition).is_empty() {
            return vec![];
        }
        // (without what the net adds to the name of a permanent that is no creature now)
        let card = Sym::new(card_called(&card));
        let mut faces = card.as_str().split(" // ").map(Sym::from);
        let front_only = self.backs[&side].contains_key(&card)
            || self.adventures[&side].values().any(|held| *held == card);
        if front_only {
            faces.next().into_iter().collect()
        } else {
            faces.collect()
        }
    }

    /// The card whose rules a permanent of this kind has: its own when it is one (a back face, a face, a token), else the one
    /// the kind was made from.
    fn printed_as(&self, side: Sym, kind: Sym) -> Sym {
        let own = |name: Sym| self.defined(side, name).is_some_and(Ir::truthy);
        let info = self.net.kinds.get(&(side, kind));
        let made_from = info.into_iter().flat_map(|info| {
            info.base
                .into_iter()
                .chain(info.parents.iter().rev().copied())
        });
        std::iter::once(kind)
            .chain(made_from)
            .find(|name| own(*name))
            .unwrap_or_else(|| info.map_or(kind, |info| card_of(info, kind)))
    }

    /// Naming `named` changes a move of `q`'s.
    fn names_a_move(&mut self, side: Sym, name: Sym, named: Sym, q: Sym) {
        self.named_moves
            .entry((side, name))
            .or_default()
            .entry(named)
            .or_default()
            .insert(q);
    }

    pub fn named_place(&mut self, side: Sym, name: Sym, chosen: Sym) -> Sym {
        self.net.place_as(
            sym!("named:{side}:{name}:{chosen}"),
            "prohibition",
            Some(side),
            "",
            false,
        )
    }

    /// The guards and costs a chosen name puts on the activations of its sources, then the names each entering move may
    /// choose that take something from the opponent. Run once every activation is built.
    pub fn chosen_names(&mut self) {
        if self.named_effects.is_empty() {
            return;
        }
        let mut moves: Map<(Sym, Sym), Vec<(Sym, bool)>> = Map::default();
        for t in self.net.transitions.values() {
            if let (true, Some(side), Some(named)) =
                (t.is("activate") || t.is("mana"), t.side, t.card)
            {
                let kind = [t.told("grantedTo"), t.told("sourceKind")]
                    .into_iter()
                    .find(|v| v.truthy());
                let kind = kind.map_or(named, |v| v.py_str().into());
                let card = self.printed_as(side, kind);
                moves
                    .entry((side, card))
                    .or_default()
                    .push((t.id, t.is("mana")));
            }
        }
        moves.sort_by(|a, _, b, _| a.cmp(b));
        for ((side, name), effects) in self.named_effects.clone() {
            let asked = naming(&self.definitions[&side][&name]).unwrap_or_default();
            for effect in effects.iter().filter(|e| e.kind != "castTax") {
                for ((q, card), found) in &moves {
                    let (q, card) = (*q, *card);
                    let reached: Vec<Sym> = found
                        .iter()
                        .filter(|(_, mana)| effect.mana || !mana)
                        .map(|(id, _)| *id)
                        .collect();
                    if !effect.sides.contains(&q) || reached.is_empty() {
                        continue;
                    }
                    let definition = self
                        .defined(q, card)
                        .filter(|d| d.truthy())
                        .cloned()
                        .unwrap_or_else(|| ir!({"name": card}));
                    if !self.matches(&definition, asked.get("where")) {
                        continue;
                    }
                    let places: Vec<Sym> = self
                        .own_names(q, card, &definition)
                        .into_iter()
                        .map(|named| {
                            self.names_a_move(side, name, named, q);
                            self.named_place(side, name, named)
                        })
                        .collect();
                    // the untargeted move of a targeted one too: what it does not have is asked again as the ability
                    // resolves (`held_targets`), and one activated before the name was chosen resolves
                    let mut each: Set<Sym> = reached.iter().copied().collect();
                    each.extend(
                        reached
                            .iter()
                            .filter_map(|id| self.target_bases.get(id))
                            .map(|base| base.id),
                    );
                    let change = |t: &mut Transition| {
                        for place in &places {
                            if effect.kind == "activate" {
                                let none = Guard::le(*place, constant(0.0));
                                t.guards.push(none.family(Family::Prohibition));
                            } else {
                                t.generic = Self::taxed(t, effect.amount, *place);
                            }
                        }
                    };
                    for id in each {
                        if let Some(t) = self.net.transitions.get_mut(id) {
                            change(t);
                        }
                        // (Python holds one object in both tables)
                        for base in self.target_bases.values_mut().filter(|base| base.id == id) {
                            change(Arc::make_mut(base));
                        }
                    }
                }
            }
        }
        for ((side, name), mut cards) in self.named_moves.clone() {
            cards.sort_keys();
            let chosen: Vec<Sym> = cards
                .iter()
                .filter(|(_, sides)| sides.iter().any(|s| *s != side))
                .map(|(card, _)| *card)
                .collect();
            let useful: Vec<Ir> = chosen
                .into_iter()
                .map(|card| {
                    let place = self.named_place(side, name, card);
                    Ir::tuple([Ir::from(card), place.into()])
                })
                .collect();
            if useful.is_empty() {
                continue;
            }
            let useful = Ir::tuple(useful);
            for id in self.net.transitions.ids() {
                if self
                    .net
                    .transitions
                    .listed(id)
                    .is_some_and(|t| Self::enters(t, side, name))
                    && let Some(t) = self.net.transitions.get_mut(id)
                {
                    t.tell("names", useful.clone());
                }
            }
        }
    }

    /// The generic cost of a move with `amount` more per token of `place`.
    pub fn taxed(t: &Transition, amount: f64, place: Sym) -> Option<(Sym, Expr)> {
        let (side, cost) = t
            .generic
            .unwrap_or_else(|| (t.side.unwrap_or_else(|| "None".into()), constant(0.0)));
        // (a cost no sum of the marking tells: left as it is)
        let Some(sum) = cost.as_lin() else {
            return t.generic;
        };
        Some((
            side,
            lin(
                sum.constant,
                sum.terms
                    .iter()
                    .copied()
                    .chain([(amount, place, true).into()]),
                sum.floor,
            ),
        ))
    }

    /// Whether `t` puts a copy of `name` onto the battlefield under `side`'s control.
    pub fn enters(t: &Transition, side: Sym, name: Sym) -> bool {
        let there = BATTLEFIELD_ZONES.map(|zone| sym!("{zone}:{side}:{name}"));
        t.outputs.iter().any(|(p, _)| there.contains(p))
            && !t.inputs.iter().any(|(p, _)| there.contains(p))
    }

    /// The names a permanent chose go with it, whatever took it away (CR 611.3a). Two copies that named two cards share
    /// the kind: both names lose a token.
    pub fn chosen_names_leave(&mut self) {
        if self.named_moves.is_empty() {
            return;
        }
        for id in self.net.transitions.ids() {
            let gone = self
                .net
                .transitions
                .listed(id)
                .map_or(vec![], |t| self.leaving(t));
            for (side, kind, _) in gone {
                let card = self
                    .net
                    .kinds
                    .get(&(side, kind))
                    .map_or(kind, |info| card_of(info, kind));
                let mut names: Vec<Sym> = self
                    .named_moves
                    .get(&(side, card))
                    .into_iter()
                    .flat_map(|m| m.keys().copied())
                    .collect();
                names.sort();
                for chosen in names {
                    let place = self.named_place(side, card, chosen);
                    if let Some(t) = self.net.transitions.get_mut(id)
                        && !t.outputs.iter().any(|(p, _)| *p == place)
                    {
                        t.outputs
                            .push((place, lin(0.0, [(-1.0, place, false)], -1.0)));
                    }
                }
            }
        }
    }
}
