//! Port of `petri_build_mana.py`: mana and payments.
//!
//! Owns mana costs and their reducers, convoke, delve, the generic part of a cost, life and tap costs, mana abilities, and
//! the lands an effect untaps.

use crate::build::combat_moves::{one, tok};
use crate::build::core::{Builder, card_of, parts_of, str_or};
use crate::build::counters::{decision_of, decisions_of, type_counts};
use crate::build::player_amounts::pays_x_counters;
use crate::build::tools::{node, none_in, part, some_in, text_of, text_or, waits_for, who};
use crate::build::turn::life_payable;
use crate::cards::card_fields::symbols;
use crate::cards::cast_profile::{
    card_colors, color_letter, land_color_of, matches, parse_cost, subtypes,
};
use crate::cards::graph::other;
use crate::cards::readers::{
    X_DECISION, creatures_may_match, exiled_for_mana, graveyard_cast, imprint, is_type,
    keyword_abilities, keywords, land_color, mana_added, mana_value, number, own_counter,
    unpayable_cost, with_bound,
};
use crate::cards::walker::types_in;
use crate::kinds::{UNKNOWN_KINDS, counted_kind, in_play_places};
use crate::net::{BIG_GUARD, count};
use crate::zones::{COLORS, IDLE_ZONES, SACRIFICE_ZONES, WUBRG, phase_place};
use crate::{
    Arcs, Expr, Family, Guard, Ir, Kind, Map, Op, Set, Sym, Transition, constant, ir, least, lin,
    sym,
};
use std::sync::Arc;

/// Places of a card that is not on the battlefield.
const OUT_OF_PLAY: [&str; 7] = [
    "hand",
    "gy",
    "lib",
    "libSeen",
    "exile",
    "known",
    "discarded",
];

/// What an ability's costs are: inputs, outputs, reads, the generic mana, and where the card is.
pub type Costs = (Arcs, Arcs, Arcs, Option<(Sym, Expr)>, Sym);

/// A mana cost as the net pays it.
pub struct NetCost {
    pub generic: i64,
    pub pips: Map<Sym, i64>,
}

/// The choices of `k` of these, in the order given (`combinations`, or `combinations_with_replacement` when `again`).
pub fn picks(items: &[Sym], k: usize, again: bool) -> Vec<Vec<Sym>> {
    if k == 0 {
        return vec![vec![]];
    }
    items
        .iter()
        .enumerate()
        .flat_map(|(at, item)| {
            picks(&items[if again { at } else { at + 1 }..], k - 1, again)
                .into_iter()
                .map(move |rest| std::iter::once(*item).chain(rest).collect::<Vec<Sym>>())
        })
        .collect()
}
/// `Counter(items)`.
pub fn tallied(items: impl IntoIterator<Item = Sym>) -> Map<Sym, i64> {
    let mut out: Map<Sym, i64> = Map::default();
    for item in items {
        count(&mut out, item);
    }
    out
}
pub fn joined(items: &[Sym], by: &str) -> String {
    items
        .iter()
        .map(|s| s.as_str())
        .collect::<Vec<_>>()
        .join(by)
}
/// `"".join(c * n for c, n in counts)`.
fn spelled(counts: impl IntoIterator<Item = (Sym, i64)>) -> String {
    counts
        .into_iter()
        .map(|(c, n)| c.repeat(usize::try_from(n).unwrap_or(0)))
        .collect()
}
/// The colours of a way to add mana, each as many times as it adds.
fn way_name(way: &Map<Sym, Expr>) -> String {
    spelled(
        way.iter()
            .map(|(c, w)| (*c, w.as_lin().map_or(0, |sum| sum.constant as i64))),
    )
}
fn colors_of(text: &str) -> Vec<Sym> {
    text.chars().map(|c| Sym::from(c.to_string())).collect()
}
/// `provenance.get("ability")` when it is a number.
fn ability_of(t: &Transition) -> Option<i64> {
    match t.told("ability") {
        Ir::Int(index) => Some(*index),
        _ => None,
    }
}
/// The copies of `name` that chose this creature type.
pub fn typed_place(side: Sym, name: Sym, kind: Sym) -> Sym {
    sym!("typed:{side}:{name}:{kind}")
}
fn sorted(names: impl IntoIterator<Item = Sym>) -> Vec<Sym> {
    let mut names: Vec<Sym> = names.into_iter().collect();
    names.sort();
    names
}
/// A new move from `base`: its side, card, arcs and limits; no transfers, not urgent.
fn made_from(base: &Transition, id: Sym, label: Sym) -> Transition {
    Transition {
        id,
        label,
        transfers: vec![],
        urgent: false,
        priority: 0,
        batch: false,
        ..base.clone()
    }
}

/// The amount of an "add X mana of any one colour" (`chooseColor` with an amount), or Null.
pub fn chosen_color_amount(rule: &Ir) -> Ir {
    rule.get("effects")
        .walk()
        .into_iter()
        .filter(|n| n.kind() == "addMana")
        .map(|n| n.get("mana"))
        .find(|mana| mana.kind() == "chooseColor" && mana.get("amount").is_map())
        .map_or(Ir::Null, |mana| mana.get("amount").clone())
}

/// The sum of two amounts of mana.
pub fn plus(a: Option<Expr>, b: Option<Expr>) -> Expr {
    let of = |e: Option<Expr>| e.unwrap_or_else(|| constant(0.0)).as_lin().expect("a sum");
    let (a, b) = (of(a), of(b));
    lin(
        a.constant + b.constant,
        a.terms.iter().chain(&b.terms).copied(),
        0.0,
    )
}

/// Is this player the controller of the object the effect is on?
pub fn to_controller(player: &Ir) -> bool {
    player.kind() == "controllerOf" && player.get("object").kind() == "self"
}

/// A count of the cards of one name in graveyards, the caster's own among them.
pub fn own_graveyard_name(amount: &Ir) -> bool {
    let zone = amount.get("zone");
    amount.kind() == "countCards"
        && amount.get("where").kind() == "nameEquals"
        && zone.kind() == "graveyard"
        && to_controller(zone.get("player"))
}

/// The counts of the +1/+1 counters a card enters with, of a kind, by its `replacementEffect`s.
fn entering_count(rule: &Ir, kind: &str) -> Option<Ir> {
    if rule.kind() != "replacementEffect" {
        return None;
    }
    rule.get("replacement")
        .walk()
        .into_iter()
        .find(|n| {
            n.kind() == "putEnteringCounters"
                && n.get("counter").text() == "+1/+1"
                && n.get("count").kind() == kind
                && (kind != "countDecisionCardsMatching"
                    || n.get("count").get("decisionId").text() == "delveCards")
        })
        .map(|n| n.get("count").clone())
}

/// Does the card enter with a +1/+1 counter per colour of mana spent to cast it?
pub fn counts_colors_spent(definition: &Ir) -> bool {
    definition.get("rules").items().iter().any(|r| {
        r.get("event").kind() == "wouldEnterBattlefield"
            && entering_count(r, "colorsOfManaSpentToCastSource").is_some()
    })
}

/// A mana cost as the net pays it: {C} is one colourless mana and nothing else (CR 107.4c), a hybrid symbol its first
/// colour and a Phyrexian one its colour (the other ways to pay them: `symbol_ways`).
pub fn net_cost(mana_cost: &Ir) -> NetCost {
    let cost = parse_cost(mana_cost);
    let whole = |value: &Ir| value.num().unwrap_or(0.0) as i64;
    let mut pips: Map<Sym, i64> = cost
        .get("pips")
        .entries()
        .iter()
        .map(|(c, n)| (*c, whole(n)))
        .collect();
    let mut generic = whole(cost.get("generic"));
    for symbol in symbols(&str_or(mana_cost)) {
        if symbol == "C" {
            count(&mut pips, "C");
            generic -= 1;
        } else if symbol.ends_with("/P") && COLORS.contains(&symbol[..1]) {
            count(&mut pips, &symbol[..1]);
        }
    }
    NetCost { generic, pips }
}

/// Each symbol of a cost with several ways to pay it: (the colour `net_cost` pays it with, the other ways: a colour, "2"
/// generic, or "life").
pub fn symbol_choices(mana_cost: &Ir) -> Vec<(Sym, Vec<Sym>)> {
    symbols(&str_or(mana_cost))
        .into_iter()
        .filter_map(|symbol| {
            let parts: Vec<&str> = symbol.split('/').collect();
            if parts.len() < 2 || !COLORS.contains(parts[0]) {
                return None;
            }
            let others = parts[1..]
                .iter()
                .filter(|p| COLORS.contains(**p) || matches!(**p, "P" | "2"))
                .map(|p| Sym::from(if *p == "P" { "life" } else { p }))
                .collect();
            Some((parts[0].into(), others))
        })
        .collect()
}

/// The filter of the cards exiled with delve that a creature enters with a +1/+1 counter for (`{}` without one), or Null.
pub fn delve_counted(definition: &Ir) -> Ir {
    definition
        .get("rules")
        .items()
        .iter()
        .find_map(|r| entering_count(r, "countDecisionCardsMatching"))
        .map_or(Ir::Null, |count| {
            if count.get("where").truthy() {
                count.get("where").clone()
            } else {
                Ir::empty()
            }
        })
}

/// "Exile target player's graveyard": an effect that moves every card of a graveyard to exile, none named.
fn exiles_a_whole_graveyard(effect: &Ir) -> bool {
    let cards = effect.get("cards");
    effect.kind() == "moveCards"
        && effect.get("to").kind() == "exile"
        && cards.kind() == "cardsInZone"
        && cards.get("zone").kind() == "graveyard"
        && !cards.get("where").truthy()
}

/// No mana may be spent to cast this card (`prohibitManaPayment` on itself).
fn no_mana_spent(definition: &Ir) -> bool {
    definition
        .get("rules")
        .items()
        .iter()
        .filter(|r| r.kind() == "staticAbility")
        .flat_map(|r| r.get("modifiers").items())
        .any(|m| m.kind() == "prohibitManaPayment" && m.get("object").kind() == "self")
}

impl Builder {
    /// The arcs of a mana cost: each colour's pips, the pool they come out of, and the generic part (less the
    /// `reducers`). With `convoke` (CR 702.51a), the creatures tapped for the spell (`convoke_taps`) pay first: each
    /// colour's pips less the creatures of that colour tapped for it (`cvk:side:C`), the generic part less the ones tapped
    /// for {1} (`cvk:side`). The cast spends them all (`convoke_resets`): a creature tapped for more than the cost needs
    /// pays nothing.
    pub fn mana_cost_arcs(
        &mut self,
        side: Sym,
        mana_cost: &Ir,
        reducers: &[(f64, Sym, bool)],
        convoke: bool,
    ) -> (Vec<(Sym, Expr)>, Option<(Sym, Expr)>) {
        let cost = net_cost(mana_cost);
        let generic = cost.generic as f64;
        let mut arcs = Arcs::new();
        if convoke {
            for (c, n) in &cost.pips {
                let credit = self.net.place(sym!("cvk:{side}:{c}"), "mana", Some(side));
                let left = lin(*n as f64, [(-1.0, credit, false)], 0.0);
                arcs.extend([(sym!("mana:{side}:{c}"), left), (sym!("mana:{side}"), left)]);
            }
            let others = symbol_choices(mana_cost)
                .into_iter()
                .flat_map(|(_, others)| others)
                .filter(|c| COLORS.contains(c.as_str()));
            let colors = self.convoke_colors.entry(side).or_default();
            colors.extend(cost.pips.keys().copied().chain(others));
            for c in colors.clone() {
                // set order
                self.net.place(sym!("cvk:{side}:{c}"), "mana", Some(side));
            }
            let credit = (
                -1.0,
                self.net.place(sym!("cvk:{side}"), "mana", Some(side)),
                false,
            );
            return (
                arcs,
                Some((
                    side,
                    lin(generic, reducers.iter().copied().chain([credit]), 0.0),
                )),
            );
        }
        arcs.extend(
            cost.pips
                .iter()
                .map(|(c, n)| (sym!("mana:{side}:{c}"), constant(*n as f64))),
        );
        let pips: i64 = cost.pips.values().sum();
        if pips != 0 {
            arcs.push((sym!("mana:{side}"), constant(pips as f64)));
        }
        let asked = cost.generic != 0 || !reducers.is_empty();
        (
            arcs,
            asked.then(|| (side, lin(generic, reducers.iter().copied(), 0.0))),
        )
    }

    /// What the creatures tapped for a convoke cast may pay, as the Engine counts them (CR 702.51a): each creature one
    /// mana of the cost, {1} or a pip of its colour. So no more credit for {1} (`cvk:side`) than the generic part the
    /// `reducers` leave, and no more for a colour (`cvk:side:C`) than the spell's pips of it: a creature tapped for a mana
    /// the cost no longer asks is no payment the Engine offers (its `convokeCount` is at most the cost's symbols, each
    /// creature it taps paying one), and the follower would ask it for a cast with more creatures than the plan's mana
    /// leaves to pay. `order` guards: the relaxation, where credits only grow, ignores them.
    pub fn convoke_guards(
        &self,
        side: Sym,
        mana_cost: &Ir,
        reducers: &[(f64, Sym, bool)],
    ) -> Vec<Guard> {
        let cost = net_cost(mana_cost);
        let left = lin(cost.generic as f64, reducers.iter().copied(), 0.0);
        std::iter::once(Guard::le(sym!("cvk:{side}"), left))
            .chain(colors_of(WUBRG).into_iter().map(|c| {
                Guard::le(
                    sym!("cvk:{side}:{c}"),
                    constant(cost.pips.get(&c).copied().unwrap_or(0) as f64),
                )
            }))
            .map(|guard| guard.family(Family::Order))
            .collect()
    }

    /// The convoke places of a side (`mana_cost_arcs`): what a convoke cast spends, and what a step's end empties like the
    /// mana pool.
    pub fn convoke_resets(&mut self, side: Sym) -> Vec<Sym> {
        let colors = sorted(self.convoke_colors.entry(side).or_default().iter().copied());
        std::iter::once(sym!("cvk:{side}"))
            .chain(colors.into_iter().map(|c| sym!("cvk:{side}:{c}")))
            .collect()
    }

    /// Convoke (CR 702.51a): tapping an untapped creature while casting a convoke spell pays {1} or one mana of the
    /// creature's colour. Each creature kind of a side with a convoke spell gets a tap (kind `mana`, `convoke` in its
    /// provenance: a payment of the convoke cast only, `Mover.with_mana`) per way it pays: for {1} (`cvk:side`), and for
    /// each of its colours a convoke spell of the side has pips of (`cvk:side:C`). A summoning-sick creature may be tapped
    /// (convoke is not a {T} ability, CR 302.6). The credit empties with the mana pool, at each step's end.
    pub fn convoke_taps(&mut self) {
        for side in sorted(self.convoke_colors.keys().copied()) {
            let places = self.convoke_resets(side);
            for id in self.net.transitions.ids() {
                if self
                    .net
                    .transitions
                    .listed(id)
                    .is_some_and(|t| t.is("pass"))
                {
                    self.at(id).resets.extend(&places);
                }
            }
            for ((q, kind), info) in self.sorted_kinds() {
                if q != side || UNKNOWN_KINDS.contains(&kind.as_str()) {
                    continue;
                }
                let definition = self.definition_of(side, kind, &info);
                let shown = definition.get("colors");
                let colors: Set<Sym> = if shown.is_list() {
                    shown
                        .items()
                        .iter()
                        .map(|c| {
                            let name = text_of(c);
                            let letter = color_letter(&name);
                            if letter.is_empty() {
                                name
                            } else {
                                letter.into()
                            }
                        })
                        .collect()
                } else {
                    card_colors(&definition)
                };
                let asked = &self.convoke_colors[&side];
                let ways: Vec<(Option<Sym>, Sym)> = std::iter::once((None, sym!("cvk:{side}")))
                    .chain(
                        sorted(colors.into_iter().filter(|c| asked.contains(c)))
                            .into_iter()
                            .map(|c| (Some(c), sym!("cvk:{side}:{c}"))),
                    )
                    .collect();
                for zone in ["bf", "new"] {
                    for (color, credit) in &ways {
                        let tag = color.map_or_else(String::new, |c| format!(":{c}"));
                        let paid: Sym = color.unwrap_or_else(|| "1".into());
                        self.net.add(Transition {
                            inputs: vec![(sym!("{zone}:{side}:{kind}"), one())],
                            outputs: vec![(sym!("tapped:{side}:{kind}"), one()), (*credit, one())],
                            provenance: ir!({
                                "convoke": kind, "pays": color.unwrap_or_else(|| "generic".into()), "path": "rules.keywordAbility"
                            }),
                            ..Transition::new(sym!("convoke:{side}:{kind}{tag}@{zone}"), "mana", Some(side), Some(card_of(&info, kind)),
                                              sym!("{kind} is tapped for convoke ({paid})"))
                        });
                    }
                }
            }
        }
    }

    /// What the artifacts and creatures tapped to help pay a waterbend cost have paid of it (`waterbend_taps`). The places
    /// they are tapped to are there before the untap step is built.
    fn waterbend_credit(&mut self, side: Sym) -> Sym {
        if self.waterbends.insert(side) {
            for card in self.helping_artifacts(side) {
                for zone in ["bf", "tapped"] {
                    self.net
                        .place(sym!("{zone}:{side}:{card}"), "card", Some(side));
                }
            }
        }
        self.net.place(sym!("wtb:{side}"), "mana", Some(side))
    }
    /// The artifacts of a side that are no creatures.
    fn helping_artifacts(&self, side: Sym) -> Vec<Sym> {
        self.sorted_definitions(side)
            .into_iter()
            .filter(|(card, definition)| {
                is_type(definition, "Artifact".into())
                    && !self.net.kinds.contains_key(&(side, *card))
            })
            .map(|(card, _)| card)
            .collect()
    }
    /// An activation with a waterbend cost spends the whole credit, and takes no more of it than the cost asks: an object
    /// tapped for more than the cost is no payment (CR 601.2h).
    pub fn waterbent(&self, t: &mut Transition, side: Sym, costs: &[Ir]) {
        for cost in costs.iter().filter(|c| c.kind() == "payWaterbend") {
            let (credit, asked) = (sym!("wtb:{side}"), number(cost.get("amount").get("value")));
            t.resets.push(credit);
            t.guards
                .push(Guard::le(credit, constant(asked)).family(Family::Order));
        }
    }
    /// Waterbend (CR 701.67a): "while paying a waterbend cost, you can tap your untapped artifacts and creatures to help;
    /// each one pays for {1}". Like the creatures of `convoke_taps`, each kind of creature and each other artifact of a side
    /// with such a cost gets a tap that pays {1} of it (`wtb:side`), a summoning-sick creature too (it is no {T} ability,
    /// CR 302.6). The credit empties as each step ends.
    pub fn waterbend_taps(&mut self) {
        for side in sorted(self.waterbends.iter().copied()) {
            let credit = sym!("wtb:{side}");
            for t in self.net.transitions.all() {
                // (a variant of the activation keeps the guard, not always what it empties)
                let spends = t.guards.iter().any(|g| g.place == credit);
                if t.is("pass") || spends && !t.resets.contains(&credit) {
                    self.at(t.id).resets.push(credit);
                }
            }
            let mut helpers: Vec<(Sym, Sym, Vec<&str>)> = self
                .sorted_kinds()
                .into_iter()
                .filter(|((q, kind), _)| *q == side && !UNKNOWN_KINDS.contains(&kind.as_str()))
                .map(|((_, kind), info)| (kind, card_of(&info, kind), vec!["bf", "new"]))
                .collect();
            helpers.extend(
                self.helping_artifacts(side)
                    .into_iter()
                    .map(|card| (card, card, vec!["bf"])),
            );
            for (kind, card, zones) in helpers {
                for zone in zones {
                    self.net.add(Transition {
                        inputs: vec![(sym!("{zone}:{side}:{kind}"), one())],
                        outputs: vec![(sym!("tapped:{side}:{kind}"), one()), (credit, one())],
                        provenance: ir!({"waterbend": kind, "path": "rules.costs"}),
                        ..Transition::new(
                            sym!("waterbend:{side}:{kind}@{zone}"),
                            "mana",
                            Some(side),
                            Some(card),
                            sym!("{kind} is tapped to help waterbend"),
                        )
                    });
                }
            }
        }
    }

    /// Inputs, outputs, reads and the generic mana of an ability's costs; and where the card is.
    pub fn costs(&mut self, side: Sym, name: Sym, rule: &Ir) -> Costs {
        let (mut inputs, mut outputs, mut reads) = (Arcs::new(), Arcs::new(), Arcs::new());
        let mut generic = None;
        let here = match rule.get("activationZone").text() {
            "hand" => "hand",
            "graveyard" => "gy",
            _ => "bf",
        };
        let (mut tapped, mut sacrificed, mut discarded, mut exiled) = (false, false, false, false);
        for cost in rule.get("costs").items().iter().filter(|c| c.is_map()) {
            let kind = cost.kind();
            let own = cost.get("permanent").or(cost.get("object")).kind() == "self";
            match kind {
                "tap" if own => tapped = true,
                "sacrificePermanent" | "exileSource" if own => {
                    sacrificed = true;
                    exiled = exiled || kind == "exileSource";
                }
                "payMana" => {
                    let (arcs, rest) = self.mana_cost_arcs(side, cost.get("manaCost"), &[], false);
                    generic = rest;
                    inputs.extend(arcs);
                }
                "payLife" => outputs.push((
                    sym!("lifeLost:{side}"),
                    self.quantity(cost.get("amount"), side),
                )),
                // (else: the walker's hand -> graveyard move of the cost counts the card, `effect_arcs`)
                "discardCard" if here == "hand" => (sacrificed, discarded) = (true, true),
                "payWaterbend" => {
                    // {1} less for each artifact and creature tapped to help (`waterbend_taps`)
                    let credit = self.waterbend_credit(side);
                    let asked = number(cost.get("amount").get("value"));
                    generic = Some((side, lin(asked, [(-1.0, credit, false)], 0.0)));
                }
                "millCards" => {
                    // a cost is paid in full (CR 118.3): the library must hold the cards to mill; the walker's library ->
                    // graveyard move mills them (`effect_arcs`)
                    let count = cost.get("count");
                    let count = if count.is_null() {
                        one()
                    } else {
                        self.quantity(count, side)
                    };
                    reads.push((sym!("lib:{side}"), count));
                }
                "payLoyalty" => {
                    let once = self
                        .net
                        .place(sym!("once:{side}:{name}"), "rule", Some(side));
                    inputs.push((once, one()));
                    let amount = number(cost.get("amount").get("value"));
                    let loyalty =
                        self.net
                            .place(sym!("loyalty:{side}:{name}"), "counter", Some(side)); // the walker's own
                    if amount < 0.0 {
                        inputs.push((loyalty, constant(-amount)));
                    } else {
                        outputs.push((loyalty, constant(amount)));
                    }
                }
                "removeCounters" | "payPlayerCounters" => {
                    let place = match own_counter(cost).filter(|_| kind == "removeCounters") {
                        Some(own) => {
                            // "remove N counters from this permanent": from its own counters (`pctr:`)
                            let place = self.net.place(
                                sym!("pctr:{side}:{name}:{own}"),
                                "counter",
                                Some(side),
                            );
                            self.spent_counters.insert(place);
                            place
                        }
                        None => sym!("counters:{side}"),
                    };
                    let count = if pays_x_counters(rule) && kind == "payPlayerCounters" {
                        tok(sym!("bound:chosen:{X_DECISION}")) // (one value per variant: `chosen_variants`)
                    } else {
                        self.quantity(cost.get("count"), side)
                    };
                    inputs.push((place, count));
                }
                _ => {}
            }
        }
        if rule.get("activationLimit").truthy() {
            let once = self
                .net
                .place(sym!("once:{side}:{name}"), "rule", Some(side));
            if !inputs.iter().any(|(place, _)| *place == once) {
                inputs.push((once, one())); // (a loyalty cost is once per turn already)
            }
        }
        let place = sym!("{here}:{side}:{name}");
        let gone: Arcs = if exiled {
            vec![(sym!("exile:{side}"), one())]
        } else {
            vec![
                (sym!("gy:{side}:{name}"), one()),
                (sym!("gy:{side}"), one()),
            ]
        };
        if here == "bf" {
            if tapped || sacrificed {
                inputs.push((place, one()));
            } else {
                reads.push((place, one()));
            }
            if tapped && !sacrificed {
                outputs.push((sym!("tapped:{side}:{name}"), one()));
            }
            if sacrificed {
                let piece = self.is_piece(side, name);
                if !piece {
                    outputs.extend(gone); // (a token ceases to exist, CR 111.7)
                }
                inputs.push((sym!("perms:{side}"), one()));
                // (a land or an artifact fewer: a fetch land and the land it finds are one land, not two)
                inputs.extend(type_counts(side, &self.definitions[&side][&name]));
                if tapped && self.net.kinds.contains_key(&(side, name)) {
                    inputs.push((sym!("creatures:{side}"), one())); // (untapped: `sacrificed_itself`)
                }
            }
        } else if sacrificed {
            inputs.extend([(place, one()), (sym!("{here}:{side}"), one())]);
            if here == "hand" {
                outputs.extend(gone);
            } else {
                outputs.push((sym!("exile:{side}"), one()));
            }
            if discarded {
                outputs.push((sym!("discarded:{side}"), one())); // cycling discards the card itself
            }
        } else {
            reads.push((place, one()));
        }
        (inputs, outputs, reads, generic, here.into())
    }

    /// The guard that its controller has the life its rule's life costs pay (`life_payable`).
    pub fn life_costs(&mut self, side: Sym, rule: &Ir) -> Vec<Guard> {
        let amounts: Vec<Expr> = rule
            .get("costs")
            .items()
            .iter()
            .filter(|c| c.kind() == "payLife")
            .map(|c| self.quantity(c.get("amount"), side))
            .collect();
        life_payable(side, &amounts)
    }

    pub fn mana_ability(&mut self, side: Sym, name: Sym, index: i64, rule: &Ir, definition: &Ir) {
        if let Some(cost) = unpayable_cost(rule) {
            return self.said(sym!("cost:{cost}"));
        }
        let (inputs, outputs, reads, generic, _) = self.costs(side, name, rule);
        let mut added_by_choice = mana_added(rule);
        let given = rule
            .get("costs")
            .items()
            .iter()
            .find(|c| exiled_for_mana(c));
        let given: Option<(Ir, Ir)> = given.map(|cost| {
            let decision = decision_of(&decisions_of(rule), cost.get("choice"));
            let where_ = decision.map_or(Ir::Null, |d| d.get("candidates").get("where").clone());
            (cost.get("bindManaValueAs").clone(), where_)
        });
        let condition = rule.get("activationCondition");
        if condition.is_map() {
            self.activation_conditions
                .push((side, name, index, condition.clone()));
        }
        let lent = self.imprinted(side, name, rule);
        if let Some(lent) = &lent {
            if lent.is_empty() {
                return;
            }
            added_by_choice = sorted(lent.keys().copied())
                .into_iter()
                .map(|c| (Some(c), Map::from_iter([(c, 1)])))
                .collect();
        }
        let colored = self.mana_of_colors(side, name, rule, definition);
        if let Some(colored) = &colored {
            if colored.is_empty() {
                return; // no colour to give (CR 106.5), or none that is read
            }
            added_by_choice = colored
                .iter()
                .map(|way| (way.choice, way.units.clone()))
                .collect();
        }
        if added_by_choice.is_empty() {
            return self.said("manaAbility:noAddMana");
        }
        // its other effects (a painland's damage to its controller): the ability's own arcs
        let (ins, outs, _) = self.effect_arcs(side, name, index);
        let amount = chosen_color_amount(rule);
        for (nth, (choice, added)) in added_by_choice.into_iter().enumerate() {
            let mut weights: Map<Sym, Expr> = added
                .iter()
                .map(|(c, n)| (*c, constant(*n as f64)))
                .collect();
            let mut whole = constant(added.values().sum::<i64>() as f64);
            if let Some(choice) = choice.filter(|_| !amount.is_null() && given.is_none()) {
                // "add X mana of any one colour": X of the colour chosen (devotion to it, for one)
                whole = if amount.kind() == "devotionToChosenColor" {
                    self.devotion(self.player_side(amount.get("player"), side), &[choice])
                } else {
                    self.quantity(&amount, side)
                };
                weights = Map::from_iter([(choice, whole)]);
            }
            let tag = choice.map_or_else(String::new, |c| format!(":{c}"));
            let what = if amount.is_null() {
                spelled(added)
            } else {
                format!("X {}", who(choice))
            };
            let mut t = Transition {
                inputs: inputs.iter().chain(&ins).copied().collect(),
                reads: reads.clone(),
                generic,
                guards: self.life_costs(side, rule),
                outputs: outputs
                    .iter()
                    .chain(&outs)
                    .copied()
                    .chain(weights.iter().map(|(c, w)| (sym!("mana:{side}:{c}"), *w)))
                    .chain([(sym!("mana:{side}"), whole)])
                    .collect(),
                provenance: ir!({"card": name, "ability": index, "path": sym!("rules[{index}]")}),
                ..Transition::new(
                    sym!("mana:{side}:{name}:{index}{tag}"),
                    "mana",
                    Some(side),
                    Some(name),
                    sym!("{name} adds {what}"),
                )
            };
            if let Some(kept) = colored.as_ref().and_then(|ways| ways[nth].kept) {
                Self::of_the_kept_color(&mut t, side, name, kept);
            }
            if let (Some(lent), Some(choice)) = (&lent, choice) {
                // one of the cards exiled with it has the colour
                let places = &lent[&choice];
                t.guards.push(Guard::ge(
                    places[0],
                    lin(1.0, places[1..].iter().map(|p| (-1.0, *p, false)), 0.0),
                ));
            }
            if let Some((bound, where_)) = &given {
                self.exile_for_mana(&t, side, name, choice, &amount, (bound, where_));
                continue;
            }
            // ("Sacrifice a Goblin: add {R}": one move per permanent given up)
            for mut given in self.sacrifice_variants(&t, side, name, rule) {
                for mut anywhere in self.sacrificed_itself(&mut given, side, name, rule) {
                    for source in self.untapped_source(&mut anywhere, side, name) {
                        for paid in self.tap_chosen_variants(&source, side, name, rule) {
                            self.net.add(paid);
                        }
                    }
                }
            }
        }
    }

    /// "Exile a creature you control: add X mana of any one color, where X is 1 plus the exiled creature's mana value": one
    /// move per permanent the filter accepts, with the mana its own mana value gives (CR 202.3; 0 for a token that copies no
    /// card, CR 202.3b).
    fn exile_for_mana(
        &mut self,
        base: &Transition,
        side: Sym,
        name: Sym,
        choice: Option<Sym>,
        amount: &Ir,
        (bound, where_): (&Ir, &Ir),
    ) {
        let pool = sym!("mana:{side}");
        for mut given in self.given_as_cost(base, side, where_, None, true) {
            let kind = text_of(given.told("exilesCost"));
            let worth = match self.net.kinds.get(&(side, kind)) {
                Some(info) if info.token && kind.starts_with("token:") => 0.0,
                Some(info) => match info.copy_of {
                    Some(copied) => mana_value(&self.definition_of(side, copied, &Kind::default())),
                    None => mana_value(&self.definition_of(side, kind, info)),
                },
                None => mana_value(&self.card_def(side, kind)),
            };
            let (Some(color), Some(made)) = (choice, with_bound(amount, bound, worth)) else {
                return self.said("manaAbility:conditionalAmount");
            };
            given
                .outputs
                .retain(|(p, _)| *p != pool && !p.starts_with(&format!("{pool}:")));
            let made = constant(made);
            given
                .outputs
                .extend([(sym!("{pool}:{color}"), made), (pool, made)]);
            for source in self.untapped_source(&mut given, side, name) {
                self.net.add(source);
            }
        }
    }

    /// For "add one mana of any of the exiled card's colors" (Chrome Mox), the places of the cards it may have exiled, by
    /// colour (`_imprints`); None for another ability. Two of them with cards of different colours are not told apart.
    pub fn imprinted(&mut self, side: Sym, name: Sym, rule: &Ir) -> Option<Map<Sym, Vec<Sym>>> {
        let mut made = rule
            .get("effects")
            .items()
            .iter()
            .filter(|e| e.kind() == "addMana");
        if made.next()?.get("mana").kind() != "linkedExiledCardColors" || made.next().is_some() {
            return None;
        }
        let where_ = self
            .card_def(side, name)
            .get("rules")
            .items()
            .iter()
            .find_map(imprint)?;
        let mut found: Map<Sym, Vec<Sym>> = Map::default();
        for (card, definition) in self.sorted_definitions(side) {
            if self.is_piece(side, card)
                || self
                    .faces
                    .get(&side)
                    .is_some_and(|faces| faces.contains_key(&card))
                || where_.truthy() && !matches(&definition, &where_)
            {
                continue;
            }
            for color in sorted(
                card_colors(&definition)
                    .into_iter()
                    .filter(|c| WUBRG.contains(c.as_str())),
            ) {
                let place =
                    self.net
                        .place(sym!("held:{side}:{name}:{side}:{card}"), "rule", Some(side));
                found.entry(color).or_default().push(place);
            }
        }
        Some(found)
    }

    /// "{T}: Add {C}. If you control an Urza's Mine and an Urza's Tower, add {C}{C}{C} instead": the ability as built makes
    /// the smaller amount; one more move makes the other while its condition holds. Each part of the condition is a count
    /// of permanents (`count_gate`); with one the net does not read, the smaller amount stays the only one. Run once every
    /// kind is registered.
    pub fn mana_while(&mut self) {
        for t in self.net.transitions.all() {
            let Some((card, index, rule)) = self.activated_mana(&t) else {
                continue;
            };
            let side = who(t.side);
            let [effect] = rule.get("effects").items() else {
                continue;
            };
            let mana = effect.get("mana");
            if mana.kind() != "conditionalMana" {
                continue;
            }
            let made = self.added_ways(side, card, mana.get("then"), true);
            if made.is_empty() {
                self.said("manaAbility:conditionalAmount");
                continue;
            }
            let condition = mana.get("condition");
            let parts = if condition.kind() == "and" {
                condition.get("operands").items()
            } else {
                std::slice::from_ref(condition)
            };
            let gates: Vec<_> = parts
                .iter()
                .map(|part| self.condition_read(part, side, card, index))
                .collect();
            if gates.is_empty() || gates.iter().any(Option::is_none) {
                self.said("manaAbility:condition");
                continue;
            }
            let holds: Vec<Guard> = gates
                .into_iter()
                .flatten()
                .flat_map(|gate| gate.0)
                .collect();
            for added in &made {
                let colors = way_name(added);
                let tag = if made.len() == 1 {
                    String::new()
                } else {
                    format!(":{colors}")
                };
                self.net.add(Transition {
                    id: sym!("{}:while{tag}", t.id),
                    label: sym!("{card} adds {colors}"),
                    guards: t.guards.iter().chain(&holds).copied().collect(),
                    outputs: t
                        .outputs
                        .iter()
                        .filter(|o| !o.0.starts_with("mana:"))
                        .copied()
                        .chain(added.iter().map(|(c, w)| (sym!("mana:{side}:{c}"), *w)))
                        .chain(added.values().map(|w| (sym!("mana:{side}"), *w)))
                        .collect(),
                    ..(*t).clone()
                });
            }
        }
    }

    /// The mana ability a move activates: its card, its place among the card's rules, the rule.
    pub fn activated_mana(&self, t: &Transition) -> Option<(Sym, i64, Ir)> {
        let index = ability_of(t).filter(|_| t.is("mana"))?;
        let card = text_of(t.told("card"));
        let definition = self.card_def(t.side?, card);
        let rule = definition
            .get("rules")
            .items()
            .get(usize::try_from(index).ok()?)
            .filter(|r| r.is_map())?;
        Some((card, index, rule.clone()))
    }

    /// "Add {G} for each creature you control", "{C} for each Locus on the battlefield": as much mana as there are
    /// permanents the ability counts, as it is activated. Run once every kind is registered.
    pub fn mana_counted(&mut self) {
        for t in self.net.transitions.all() {
            let Some((card, _, rule)) = self.activated_mana(&t) else {
                continue;
            };
            let side = who(t.side);
            let Some(mana) = rule
                .get("effects")
                .items()
                .iter()
                .find(|e| e.kind() == "addMana")
                .map(|e| e.get("mana"))
            else {
                continue;
            };
            let amount = mana.get("amount");
            if mana.kind() != "fixedMana" || !amount.is_map() || amount.kind() == "integer" {
                continue;
            }
            if amount.kind() != "countPermanents" {
                self.said(sym!("manaAbility:amount:{}", amount.get("kind").py_str()));
                continue;
            }
            let sides = if amount.get("allPlayers").truthy() {
                self.net.players.clone()
            } else {
                vec![self.player_side(amount.get("player"), side)]
            };
            let without = amount.get("excludeSource").truthy().then_some(card);
            let terms: Vec<(f64, Sym, bool)> = sides
                .into_iter()
                .flat_map(|q| self.permanent_terms(q, amount.get("where"), without))
                .collect();
            let made = lin(0.0, terms, 0.0);
            let listed = self.at(t.id);
            listed.outputs.retain(|o| !o.0.starts_with("mana:"));
            listed.outputs.extend([
                (sym!("mana:{side}:{}", mana.get("symbol").py_str()), made),
                (sym!("mana:{side}"), made),
            ]);
        }
    }

    /// "{T}, Remove a counter from this land: Add {G}{G}. If there are no counters on it, sacrifice it": the ability leaves
    /// the land tapped while a counter is left, and takes it to the graveyard with the last one. Each land in play holds
    /// one at least, so several copies lose one when their counters are fewer than they are.
    pub fn emptied_sources(&mut self) {
        for t in self.net.transitions.all() {
            let Some((card, _, rule)) = self.activated_mana(&t) else {
                continue;
            };
            let side = who(t.side);
            let emptied = rule.get("effects").items().iter().find(|e| {
                let then = e.get("then").items();
                e.kind() == "conditional"
                    && e.get("condition").kind() == "objectMatchesFilter"
                    && then.len() == 1
                    && then[0].kind() == "sacrificePermanent"
            });
            let Some(where_) = emptied.map(|e| e.get("condition").get("where")) else {
                continue;
            };
            if where_.kind() != "hasCounter" || where_.get("maximum").num() != Some(0.0) {
                continue;
            }
            let counters = sym!("pctr:{side}:{card}:{}", where_.get("counter").py_str());
            let taken = t
                .inputs
                .iter()
                .filter(|(p, _)| *p == counters)
                .fold(0.0, |sum, (_, w)| sum + w.constant().unwrap_or(0.0));
            let copies: Vec<(f64, Sym, bool)> = ["bf", "tapped"]
                .iter()
                .map(|zone| sym!("{zone}:{side}:{card}"))
                .filter(|p| self.net.has(*p))
                .map(|p| (1.0, p, false))
                .collect();
            let leaving = ["perms", "lands", "artifacts"].map(|zone| sym!("{zone}:{side}"));
            let gone = sorted([
                sym!("leftThisTurn:{side}"),
                sym!("gy:{side}"),
                sym!("gy:{side}:{card}"),
            ]);
            let inputs: Arcs = t
                .inputs
                .iter()
                .filter(|arc| !leaving.contains(&arc.0))
                .copied()
                .collect();
            let made: Arcs = t
                .outputs
                .iter()
                .filter(|arc| !gone.contains(&arc.0))
                .copied()
                .collect();
            let definition = &self.definitions[&side][&card];
            let types = [("Land", "lands"), ("Artifact", "artifacts")]
                .into_iter()
                .filter(|(kind, _)| is_type(definition, (*kind).into()))
                .map(|(_, place)| place);
            let left: Arcs = std::iter::once("perms")
                .chain(types)
                .map(|place| (sym!("{place}:{side}"), one()))
                .collect();
            let tapped = sym!("tapped:{side}:{card}");
            let fewer = Guard::le(
                counters,
                lin(taken - 1.0, copies.iter().copied(), -BIG_GUARD),
            );
            self.net.add(Transition {
                id: sym!("{}:emptied", t.id),
                label: sym!("{}, its last counter", t.label),
                inputs: inputs.iter().copied().chain(left).collect(),
                outputs: made
                    .iter()
                    .filter(|arc| arc.0 != tapped)
                    .copied()
                    .chain(gone.iter().map(|p| (*p, one())))
                    .collect(),
                guards: t.guards.iter().copied().chain([fewer]).collect(),
                ..(*t).clone()
            });
            let listed = self.at(t.id);
            (listed.inputs, listed.outputs) = (inputs, made);
            listed
                .guards
                .push(Guard::ge(counters, lin(taken, copies, -BIG_GUARD)));
        }
    }

    /// "This doesn't untap during your untap step" (Grim Monolith): the untap step leaves its tapped copies where they are;
    /// only a move of its own untaps them.
    pub fn stay_tapped(&mut self) {
        let mut stay: Set<(Sym, Sym)> = Set::default();
        for (side, cards) in &self.definitions {
            for (name, card) in cards {
                if card.get("rules").items().iter().any(|rule| {
                    rule.kind() == "staticAbility"
                        && !rule.get("condition").truthy()
                        && rule.get("modifiers").items().iter().any(|m| {
                            m.kind() == "doesNotUntap" && m.get("objects").kind() == "self"
                        })
                }) {
                    stay.insert((*side, *name));
                }
            }
        }
        if stay.is_empty() {
            return;
        }
        let mut places: Set<Sym> = stay
            .iter()
            .map(|(side, name)| sym!("tapped:{side}:{name}"))
            .collect();
        places.extend(
            self.net
                .kinds
                .iter()
                .filter(|((side, kind), info)| stay.contains(&(*side, card_of(info, *kind))))
                .map(|((side, kind), _)| sym!("tapped:{side}:{kind}")),
        );
        let untaps: Vec<Sym> = self
            .net
            .players
            .iter()
            .map(|q| phase_place(q, "untap"))
            .collect();
        for t in self.net.transitions.all() {
            if t.is("pass") && t.outputs.iter().any(|(p, _)| untaps.contains(p)) {
                self.at(t.id)
                    .transfers
                    .retain(|x| !(places.contains(&x.0) && x.1.starts_with("bf:")));
            }
        }
    }

    /// `land` taps for one mana of `color`: the inputs and the outputs.
    pub fn tapped_for(side: Sym, land: Sym, color: &str) -> (Arcs, Arcs) {
        (
            vec![(sym!("bf:{side}:{land}"), one())],
            vec![
                (sym!("tapped:{side}:{land}"), one()),
                (sym!("mana:{side}:{color}"), one()),
                (sym!("mana:{side}"), one()),
            ],
        )
    }

    pub fn basic_mana(&mut self, side: Sym, name: Sym, definition: &Ir, rules: &[Ir]) {
        if rules.iter().any(|r| r.kind() == "manaAbility") {
            return;
        }
        for color in subtypes(definition.get("typeLine").text())
            .iter()
            .filter_map(|t| land_color_of(t))
        {
            let (inputs, outputs) = Self::tapped_for(side, name, color);
            self.net.add(Transition {
                inputs,
                outputs,
                provenance: ir!({"card": name, "path": "typeLine (basic land type)"}),
                ..Transition::new(
                    sym!("mana:{side}:{name}:type:{color}"),
                    "mana",
                    Some(side),
                    Some(name),
                    sym!("{name} adds {color}"),
                )
            });
        }
    }

    /// "Each land is a Swamp in addition to its other land types": while the permanent that says so is in play, each land
    /// its filter takes also taps for that type's colour (CR 305.6-7), for whoever controls the land.
    pub fn given_land_types(&mut self) {
        for owner in self.net.players.clone() {
            for (source, definition) in self.sorted_definitions(owner) {
                for (index, rule) in definition
                    .get("rules")
                    .items()
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.kind() == "staticAbility")
                {
                    for modifier in rule.get("modifiers").items() {
                        let Some(color) = land_color(rule, modifier) else {
                            continue;
                        };
                        let objects = modifier.get("objects");
                        let sides = match objects.get("controller").kind() {
                            "" | "eachPlayer" => self.net.players.clone(),
                            "controllerOf" => vec![owner],
                            "opponentsOf" => vec![other(owner)],
                            whose => panic!("given land type: {whose}"), // (KeyError)
                        };
                        for side in sides {
                            for (land, body) in self.sorted_definitions(side) {
                                if !is_type(&body, "Land".into())
                                    || !self.matches(&body, objects.get("where"))
                                    || subtypes(body.get("typeLine").text())
                                        .iter()
                                        .any(|t| land_color_of(t).is_some_and(|c| color == *c))
                                {
                                    continue;
                                }
                                let itself = (side, land) == (owner, source);
                                let guards = if itself {
                                    vec![]
                                } else {
                                    vec![self.presence_guard(owner, source, true)]
                                };
                                let (inputs, outputs) = Self::tapped_for(side, land, &color);
                                self.net.add(Transition {
                                    inputs, outputs, guards,
                                    provenance: ir!({"card": source, "ability": index, "path": sym!("rules[{index}].modifiers")}),
                                    ..Transition::new(sym!("mana:{side}:{land}:given:{color}:{owner}:{source}"), "mana", Some(side),
                                                      Some(land), sym!("{land} adds {color}"))
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    /// A cost that taps untapped permanents its controller chooses ("tap two untapped artifacts you control"): `tap` costs
    /// on the chosen objects of a `chooseObjects`. One variant per choice of that many ready permanents (the same card may
    /// be chosen more than once) that the choice's filter accepts, each tapped. No permanent to choose: no activation.
    /// A creature that arrived this turn may be tapped so (CR 302.6 binds {T} and {Q} only). It goes first: it can neither
    /// attack nor pay {T}, so nothing is lost (one with haste is with the ready ones).
    pub fn tap_chosen_variants(
        &self,
        t: &Transition,
        side: Sym,
        name: Sym,
        rule: &Ir,
    ) -> Vec<Transition> {
        let decisions: Map<Sym, &Ir> = rule
            .get("declaration")
            .get("decisions")
            .items()
            .iter()
            .filter(|d| d.kind() == "chooseObjects")
            .map(|d| (text_of(d.get("id")), d))
            .collect();
        let chosen = rule
            .get("costs")
            .items()
            .iter()
            .filter(|c| c.kind() == "tap" && c.get("object").kind() == "chosenTarget")
            .map(|c| text_or(c.get("object").get("id")))
            .map(|id| Sym::from(id.as_str().rsplit_once(':').map_or(id.as_str(), |(d, _)| d)))
            .filter(|id| decisions.contains_key(id));
        let mut out = vec![t.clone()];
        for (chosen, count) in tallied(chosen) {
            let candidates = decisions[&chosen].get("candidates");
            let where_ = candidates.get("where");
            let mut names: Vec<Sym> = self
                .sorted_definitions(side)
                .into_iter()
                .filter(|(n, d)| {
                    !(self.is_piece(side, *n) && is_type(d, "Ability".into()))
                        && (!where_.truthy() || self.matches(d, where_))
                        && !(candidates.get("excludeSource").truthy() && *n == name)
                })
                .map(|(n, _)| n)
                .collect();
            if creatures_may_match(where_) {
                // a creature no list names (a card or a token) may be one the filter takes (its subtypes are not known)
                names.extend(
                    UNKNOWN_KINDS
                        .map(Sym::from)
                        .into_iter()
                        .filter(|k| self.net.kinds.contains_key(&(side, *k))),
                );
            }
            out = out
                .iter()
                .flat_map(|base| {
                    picks(&names, count as usize, true)
                        .into_iter()
                        .map(move |pick| {
                            let taken = tallied(pick.iter().copied());
                            let (mut ready, mut arrived, mut down) =
                                (Arcs::new(), Arcs::new(), Arcs::new());
                            for (n, k) in &taken {
                                let k = *k as f64;
                                down.push((sym!("tapped:{side}:{n}"), constant(k)));
                                let mut left = constant(k);
                                if self.net.kinds.contains_key(&(side, *n)) {
                                    let new = sym!("new:{side}:{n}");
                                    left = lin(k, [(-1.0, new, false)], 0.0);
                                    arrived.push((new, least(constant(k), tok(new))));
                                }
                                ready.push((sym!("bf:{side}:{n}"), left));
                            }
                            // (the ready ones first: what they give reads the new ones before those are taken)
                            ready.extend(arrived);
                            let mut paid = made_from(
                                base,
                                sym!("{}@tap:{}", base.id, joined(&pick, "+")),
                                sym!("{} tapping {}", base.label, joined(&pick, ", ")),
                            );
                            paid.pays(&ready, &down);
                            paid.tell("tapped", Ir::list(pick));
                            paid
                        })
                })
                .collect();
        }
        out
    }

    /// An ability with no {T} in its cost, whose source only has to be on the battlefield: the source may as well be
    /// tapped, have just arrived (CR 302.6 binds {T} only), attack or block, one variant per place it may be in. An
    /// attacker blocked is held by its block pair: the variant reads that its kind has one (`blockedKind`); a pump on it
    /// then reaches the power its strike deals (`power_of` reads the kind's bonuses as it strikes). An attacker between the
    /// two hits of double strike is `struck`.
    pub fn untapped_source(&mut self, t: &mut Transition, side: Sym, name: Sym) -> Vec<Transition> {
        let place = sym!("bf:{side}:{name}");
        let Some(ready) = t.reads.iter().position(|arc| arc.0 == place) else {
            return vec![t.clone()];
        };
        let creature = self.net.kinds.contains_key(&(side, name));
        let holds = ability_of(t).is_some_and(|index| self.holdable.contains(&(side, name, index)));
        // (`once`: a use of it)
        let changes = |p: Sym| {
            let (zone, owner, held) = parts_of(p);
            p != place
                && side == *owner
                && name == *held
                && !OUT_OF_PLAY.contains(&zone)
                && zone != "once"
        };
        if creature
            && !holds
            && !t
                .inputs
                .iter()
                .chain(&t.outputs)
                .chain(&t.reads)
                .any(|(p, _)| changes(*p))
        {
            // the move does nothing to its source, which only has to be in play: one move that looks for it anywhere (a
            // variant per place made most of a net: places x targets x cards discarded)
            t.reads.remove(ready);
            t.guards.push(self.count_guard(side, name, Op::Ge, 1.0));
            t.tell("sourceAnywhere", true);
            return vec![t.clone()];
        }
        let zones: Vec<&str> = if creature {
            self.net
                .place(sym!("blockedKind:{side}:{name}"), "combat", Some(side));
            SACRIFICE_ZONES
                .into_iter()
                .chain(["struck", "blocking", "blockedKind"])
                .filter(|z| *z != "bf")
                .collect()
        } else {
            vec!["tapped"]
        };
        std::iter::once(t.clone())
            .chain(zones.into_iter().map(|zone| {
                let mut there = made_from(
                    t,
                    sym!("{}@source:{zone}", t.id),
                    sym!("{} ({zone})", t.label),
                );
                there.reads[ready] = (sym!("{zone}:{side}:{name}"), one());
                there.tell("source", zone);
                there
            }))
            .collect()
    }

    /// A cost that sacrifices the source itself without tapping it: the source may be tapped or have just arrived (only a
    /// {T} cost needs it ready, CR 302.6), one variant per zone; a creature leaves the creature count too.
    pub fn sacrificed_itself(
        &mut self,
        t: &mut Transition,
        side: Sym,
        name: Sym,
        rule: &Ir,
    ) -> Vec<Transition> {
        let costs = rule.get("costs").items();
        let place = sym!("bf:{side}:{name}");
        let ready = t.inputs.iter().position(|arc| arc.0 == place);
        let itself = costs
            .iter()
            .any(|c| c.kind() == "sacrificePermanent" && c.get("permanent").kind() == "self");
        let Some(ready) = ready.filter(|_| itself && !costs.iter().any(|c| c.kind() == "tap"))
        else {
            return vec![t.clone()];
        };
        let creature = self.net.kinds.contains_key(&(side, name));
        let creatures = sym!("creatures:{side}");
        if creature && !t.inputs.iter().any(|arc| arc.0 == creatures) {
            t.pays(&[(creatures, one())], &[]);
        }
        let zones = if creature {
            &SACRIFICE_ZONES[..]
        } else {
            &["tapped"][..]
        };
        std::iter::once(t.clone())
            .chain(zones.iter().filter(|z| **z != "bf").map(|zone| {
                let mut there = made_from(t, sym!("{}@{zone}", t.id), sym!("{} ({zone})", t.label));
                there.inputs[ready] = (sym!("{zone}:{side}:{name}"), one());
                if let Some(paid) = &mut there.paid {
                    let mut arcs = Arc::make_mut(paid).inputs.iter_mut();
                    if let Some(arc) = arcs.find(|arc| arc.0 == place) {
                        *arc = there.inputs[ready];
                    }
                }
                there.tell("from", *zone);
                there
            }))
            .collect()
    }

    /// The mana a spell adds to its controller's pool as it resolves (Dark Ritual), by colour, one entry per choice of
    /// colours ("two mana in any combination of colours", among those the side's cards ask for). The amount is fixed, or
    /// counts the cards of its own name in its controller's graveyard (Rite of Flame) or the opponent's hand (Jeska's
    /// Will). A mode gives its mana in the cast that chooses it; a condition the net reads makes a cast of its own
    /// (`spell_mana_arcs`), another counts for the least of its two sides. An amount not read is counted as unread.
    pub fn spell_mana(&mut self, side: Sym, card: Sym, effects: &Ir) -> Vec<Map<Sym, Expr>> {
        let mut out: Vec<Map<Sym, Expr>> = vec![Map::default()];
        for effect in effects.items() {
            let mut ways: Vec<Map<Sym, Expr>> = Vec::new();
            if effect.kind() == "conditional" {
                let condition = effect.get("condition");
                let chosen = self
                    .mode_taken(condition)
                    .or_else(|| self.branches.get(&Sym::from(condition.json(true))).copied());
                if let Some(chosen) = chosen {
                    ways = self.spell_mana(
                        side,
                        card,
                        effect.get(if chosen { "then" } else { "else" }),
                    );
                } else {
                    let [then, otherwise] = ["then", "else"]
                        .map(|branch| self.spell_mana(side, card, effect.get(branch)));
                    if let ([then], [otherwise]) = (&then[..], &otherwise[..]) {
                        // the least of the two, by (constant, how many terms)
                        ways = vec![
                            then.iter()
                                .filter_map(|(c, a)| {
                                    let b = otherwise.get(c)?;
                                    let (x, y) = (a.as_lin()?, b.as_lin()?);
                                    let first =
                                        (x.constant, x.terms.len()) <= (y.constant, y.terms.len());
                                    Some((*c, if first { *a } else { *b }))
                                })
                                .collect(),
                        ];
                    }
                }
            } else if effect.kind() == "addMana" && to_controller(effect.get("player")) {
                ways = self.added_ways(side, card, effect.get("mana"), false);
                if ways.is_empty() {
                    self.said("spellMana:unread");
                }
            }
            if ways.iter().any(|way| !way.is_empty()) || ways.len() > 1 {
                out = out
                    .iter()
                    .flat_map(|had| {
                        ways.iter().map(|way| {
                            let colors: Set<Sym> = had.keys().chain(way.keys()).copied().collect();
                            sorted(colors)
                                .into_iter()
                                .map(|c| (c, plus(had.get(&c).copied(), way.get(&c).copied())))
                                .collect()
                        })
                    })
                    .collect();
            }
        }
        out
    }

    /// Whether the cast being built chooses the mode this condition asks for; None for another condition.
    pub fn mode_taken(&self, condition: &Ir) -> Option<bool> {
        let (decision, modes) = self.only_mode.as_ref()?;
        (condition.kind() == "selectionContains"
            && condition.get("selection").get("decisionId").sym() == Some(*decision))
        .then(|| modes.contains(&text_of(condition.get("value"))))
    }

    /// The mana an `addMana` adds, one entry per choice of colours (`every` colour, or those its side asks for); none when
    /// it is not read.
    pub fn added_ways(&self, side: Sym, card: Sym, mana: &Ir, every: bool) -> Vec<Map<Sym, Expr>> {
        let made = |counts: Map<Sym, i64>| -> Map<Sym, Expr> {
            counts
                .into_iter()
                .map(|(c, n)| (c, constant(n as f64)))
                .collect()
        };
        if let Some(text) = mana.sym() {
            // `(\{[WUBRGC]\})+`
            let found = symbols(&text);
            let whole = !found.is_empty()
                && found.iter().all(|s| s.len() == 1 && COLORS.contains(*s))
                && found.len() * 3 == text.len();
            return if whole {
                vec![made(tallied(found.into_iter().map(Sym::from)))]
            } else {
                vec![]
            };
        }
        let (kind, mut amount) = (mana.kind(), mana.get("amount"));
        let symbol = text_of(mana.get("symbol"));
        let fixed = kind == "fixedMana" && COLORS.contains(symbol.as_str());
        if fixed {
            if own_graveyard_name(amount) {
                return vec![Map::from_iter([(
                    symbol,
                    lin(0.0, [(1.0, sym!("gy:{side}:{card}"), false)], 0.0),
                )])];
            }
            let zone = if amount.kind() == "countCards" {
                amount.get("zone")
            } else {
                &Ir::Null
            };
            if zone.kind() == "hand"
                && !amount.get("where").truthy()
                && zone.get("player").kind() == "chosenTarget"
            {
                return vec![Map::from_iter([(
                    symbol,
                    lin(0.0, [(1.0, sym!("hand:{}", other(side)), false)], 0.0),
                )])];
            }
        }
        if amount.kind() == "integer" {
            amount = amount.get("value");
        }
        let Ir::Int(amount) = *amount else {
            return vec![];
        };
        if fixed {
            return vec![Map::from_iter([(symbol, constant(amount as f64))])];
        }
        if matches!(kind, "chooseColor" | "chooseColors") && amount > 0 && amount <= 5 {
            let colors = colors_of(&if every {
                Sym::from(WUBRG)
            } else {
                self.asked_colors(side)
            });
            return if kind == "chooseColors" {
                picks(&colors, amount as usize, true)
                    .into_iter()
                    .map(|pick| made(tallied(pick)))
                    .collect()
            } else {
                colors
                    .into_iter()
                    .map(|c| made(Map::from_iter([(c, amount)])))
                    .collect()
            };
        }
        vec![]
    }

    /// The colours the cards of a side ask for in a cost; all five when they ask for none. Mana of a colour nothing asks
    /// for pays no more than one of these does.
    pub fn asked_colors(&self, side: Sym) -> Sym {
        let mut asked: Set<char> = Set::default();
        let mut read = |cost: &Ir| {
            if cost.is_str() {
                asked.extend(
                    symbols(cost.text())
                        .into_iter()
                        .flat_map(str::chars)
                        .filter(|c| WUBRG.contains(*c)),
                );
            }
        };
        for definition in self.definitions[&side].values() {
            read(definition.get("manaCost"));
            for node in definition.get("rules").walk() {
                node.entries()
                    .iter()
                    .filter(|(k, _)| *k != "mana")
                    .for_each(|(_, v)| read(v));
            }
        }
        let found: String = WUBRG.chars().filter(|c| asked.contains(c)).collect();
        if found.is_empty() {
            WUBRG.into()
        } else {
            found.into()
        }
    }

    /// `spell_mana` of a spell's abilities as arcs of its cast: (the colours chosen, the arcs, the guards), one per choice,
    /// and one per side of a condition the net reads (threshold: five mana or three).
    pub fn spell_mana_arcs(
        &mut self,
        side: Sym,
        card: Sym,
        rules: &[Ir],
    ) -> Vec<(Sym, Vec<(Sym, Expr)>, Vec<Guard>)> {
        let effects: Vec<Ir> = rules
            .iter()
            .flat_map(|rule| rule.get("effects").items().iter().cloned())
            .collect();
        let mut cases: Vec<(String, Map<Sym, bool>, Vec<Guard>)> = vec![Default::default()];
        for (at, effect) in effects.iter().enumerate() {
            let condition = effect.get("condition");
            if effect.kind() != "conditional"
                || self.mode_taken(condition).is_some()
                || !["then", "else"].iter().any(|branch| {
                    effect
                        .get(branch)
                        .items()
                        .iter()
                        .any(|e| e.kind() == "addMana")
                })
            {
                continue;
            }
            let Some(read) = self.condition_read(condition, side, card, at as i64) else {
                continue;
            };
            let condition = Sym::from(condition.json(true));
            cases = cases
                .iter()
                .flat_map(|(tag, taken, guards)| {
                    [("+if", true, &read.0), ("", false, &read.1)].map(|(label, holds, more)| {
                        let mut taken = taken.clone();
                        taken.insert(condition, holds);
                        (
                            format!("{tag}{label}"),
                            taken,
                            guards.iter().chain(more).copied().collect(),
                        )
                    })
                })
                .collect();
        }
        let effects = Ir::list(effects);
        let mut out: Vec<(Sym, Arcs, Vec<Guard>)> = Vec::new();
        for (tag, taken, guards) in cases {
            self.branches = taken;
            let ways = self.spell_mana(side, card, &effects);
            self.branches = Map::default();
            for way in &ways {
                let name = if ways.len() == 1 {
                    sym!("{tag}")
                } else {
                    sym!("{tag}:{}", way_name(way))
                };
                let arcs = way
                    .iter()
                    .flat_map(|(c, w)| [(sym!("mana:{side}:{c}"), *w), (sym!("mana:{side}"), *w)])
                    .collect();
                out.push((name, arcs, guards.clone()));
            }
        }
        out
    }

    /// A spell that untaps up to N lands its controller chooses: N tokens of `untapLands`, each spent by
    /// `untapLand:side:L` on one tapped land L (no choice made at the cast).
    pub fn land_untaps(&mut self, side: Sym, rule: &Ir) -> Vec<(Sym, Expr)> {
        let mut chosen: Map<Sym, f64> = Map::default();
        let mut out = Arcs::new();
        for effect in rule.get("effects").items() {
            if effect.kind() == "choosePermanents" {
                let most = effect.get("maximum");
                if types_in(effect.get("candidates").get("where"))
                    .iter()
                    .any(|t| *t == "Land")
                    && most.kind() == "integer"
                {
                    chosen.insert(text_of(effect.get("id")), number(most.get("value")));
                }
            } else if effect.kind() == "untapPermanents" {
                if let Some(most) = chosen.get(&text_of(effect.get("objects").get("decisionId"))) {
                    out.push((sym!("untapLands:{side}"), constant(*most)));
                    self.untapped_lands.insert(side);
                } else if let Some(targets) = self.untap_targets(side, rule, effect) {
                    out.push(targets);
                } else {
                    self.said("untap:notChosenLands");
                }
            }
        }
        out
    }

    /// Each chosen land untaps (`untapLand:side:L`, one `untapLands` token); `untapLands:side:done` drops the tokens left,
    /// the choice made. All are chosen as the spell resolves (`untaps_at_once`): no token waits for a land tapped later.
    pub fn add_land_untaps(&mut self, only: Option<Sym>) {
        for side in sorted(self.untapped_lands.iter().copied()) {
            let done = sym!("untapLands:{side}:done");
            if only.is_some_and(|only| only != side) || self.net.transitions.contains(done) {
                continue;
            }
            let left = sym!("untapLands:{side}");
            self.net.add(Transition {
                guards: vec![some_in(left)],
                resets: vec![left],
                provenance: ir!({"path": "untapPermanents"}),
                ..Transition::new(
                    done,
                    "untap",
                    Some(side),
                    None,
                    sym!("{side} untaps no more lands"),
                )
            });
            for (card, definition) in self.sorted_definitions(side) {
                if is_type(&definition, "Land".into()) {
                    self.net.add(Transition {
                        inputs: vec![(left, one()), (sym!("tapped:{side}:{card}"), one())],
                        outputs: vec![(sym!("bf:{side}:{card}"), one())],
                        provenance: ir!({"card": card, "path": "untapPermanents"}),
                        ..Transition::new(
                            sym!("untapLand:{side}:{card}"),
                            "untap",
                            Some(side),
                            Some(card),
                            sym!("{side} untaps {card}"),
                        )
                    });
                }
            }
        }
    }

    /// The place of an enter trigger that adds mana of a colour its controller chooses (`trig:side:name:enterMana<index>`)
    /// and its resolutions, one per colour (CR 106.4: the mana stays in the pool until the step ends).
    pub fn enter_mana(
        &mut self,
        side: Sym,
        name: Sym,
        index: i64,
        added: &[(Option<Sym>, Map<Sym, i64>)],
    ) -> Sym {
        let place = sym!("trig:{side}:{name}:enterMana{index}");
        if !self.net.has(place) {
            self.net
                .place_as(place, "event", Some(side), "enters (mana)", true);
            for (choice, units) in added {
                let named = who(*choice);
                let whole = constant(units.values().sum::<i64>() as f64);
                self.net.add(Transition {
                    inputs: vec![(place, one())],
                    outputs: units.iter().map(|(c, n)| (sym!("mana:{side}:{c}"), constant(*n as f64)))
                        .chain([(sym!("mana:{side}"), whole)]).collect(),
                    provenance: ir!({"card": name, "ability": index, "path": sym!("rules[{index}].effects"), "color": *choice}),
                    ..Transition::new(sym!("trigger:{side}:{name}:enterMana{index}:{named}"), "trigger", Some(side), Some(name),
                                      sym!("{name} trigger (enters, adds {named})"))
                });
            }
        }
        place
    }

    /// The symbols of the cost `t` pays that may be paid several ways: its card's own cost for a cast by its printed cost,
    /// the mana costs of its ability for an activation.
    pub fn choice_symbols(&self, t: &Transition) -> Vec<(Sym, Vec<Sym>)> {
        let definition = self.card_of_move(t);
        if t.is("cast")
            && t.told("path").text() == "manaCost"
            && !["@alt", "@flashback", "@escape", "@free"]
                .iter()
                .any(|mark| t.id.contains(mark))
        {
            return symbol_choices(
                &str_or(definition.get("manaCost"))
                    .split("//")
                    .next()
                    .unwrap_or_default()
                    .into(),
            );
        }
        let rule = ability_of(t)
            .filter(|_| t.is("activate"))
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| definition.get("rules").items().get(index));
        rule.into_iter()
            .flat_map(|rule| rule.get("costs").items())
            .filter(|cost| cost.kind() == "payMana")
            .flat_map(|cost| symbol_choices(cost.get("manaCost")))
            .collect()
    }

    /// A hybrid symbol is paid with either of its colours (CR 107.4e), a Phyrexian one with its colour or 2 life (CR
    /// 107.4f): one variant per way to pay the symbols of a cost, beside the move that pays each with its first colour. A
    /// creature tapped for convoke pays a hybrid symbol with either of its colours too (CR 702.51a).
    pub fn symbol_ways(&mut self) {
        for t in self.net.transitions.all() {
            let Some(side) = t.side else { continue };
            let symbols = self.choice_symbols(&t);
            if symbols.is_empty() {
                continue;
            }
            let mut ways: Vec<Vec<Sym>> = vec![vec![]];
            for (first, others) in &symbols {
                ways = ways
                    .iter()
                    .flat_map(|way| {
                        std::iter::once(first)
                            .chain(others)
                            .map(move |paid| way.iter().copied().chain([*paid]).collect())
                    })
                    .collect();
            }
            let mut seen: Set<Vec<Sym>> =
                Set::from_iter([sorted(symbols.iter().map(|(first, _)| *first))]);
            let pool = sym!("mana:{side}");
            for way in ways {
                let named = sorted(way.iter().copied());
                if !seen.insert(named.clone()) {
                    continue;
                }
                if t.told("convoke").truthy() {
                    // (`Counter` subtraction: what is left above none)
                    let (mut asked, mut spared): (Map<Sym, i64>, Map<Sym, i64>) =
                        Default::default();
                    for paid in &way {
                        count(&mut asked, *paid);
                    }
                    for (first, _) in &symbols {
                        count(&mut spared, *first);
                    }
                    let beyond = |a: &Map<Sym, i64>, b: &Map<Sym, i64>| -> Map<Sym, i64> {
                        a.iter()
                            .map(|(c, n)| (*c, n - b.get(c).copied().unwrap_or(0)))
                            .filter(|(_, n)| *n > 0)
                            .collect()
                    };
                    self.convoked_way(
                        &t,
                        side,
                        &beyond(&asked, &spared),
                        &beyond(&spared, &asked),
                        &joined(&named, "+"),
                    );
                    continue;
                }
                let (mut less, mut more): (Map<Sym, i64>, Map<Sym, i64>) = Default::default();
                let (mut generic, mut life) = (0.0, 0.0);
                for ((first, _), paid) in symbols
                    .iter()
                    .zip(&way)
                    .filter(|((first, _), paid)| *paid != first)
                {
                    count(&mut less, sym!("{pool}:{first}"));
                    if *paid == "2" {
                        generic += 2.0;
                        count(&mut less, pool);
                    } else if *paid == "life" {
                        life += 2.0;
                        count(&mut less, pool);
                    } else {
                        count(&mut more, sym!("{pool}:{paid}"));
                    }
                }
                let mut inputs = Arcs::new();
                for (place, mut weight) in t.inputs.iter().copied() {
                    if let (Some(n), Some(asked)) = (
                        weight.constant(),
                        less.get_mut(&place).filter(|asked| **asked != 0),
                    ) {
                        let gone = if n < *asked as f64 { n } else { *asked as f64 };
                        *asked -= gone as i64;
                        weight = constant(n - gone);
                    }
                    if weight.constant() != Some(0.0) {
                        inputs.push((place, weight));
                    }
                }
                if less.values().any(|n| *n != 0) {
                    continue; // the cost was changed (a free cast): nothing to choose
                }
                inputs.extend(more.iter().map(|(place, n)| (*place, constant(*n as f64))));
                let mut paid = Transition {
                    inputs,
                    ..(*t).clone()
                };
                if generic != 0.0 {
                    let base = t.generic.map_or_else(|| constant(0.0), |(_, w)| w);
                    let Some(base) = base.as_lin() else { continue };
                    paid.generic = Some((
                        side,
                        lin(
                            base.constant + generic,
                            base.terms.iter().copied(),
                            base.floor,
                        ),
                    ));
                }
                if life != 0.0 {
                    let lost = (sym!("lifeLost:{side}"), constant(life));
                    paid.outputs.push(lost);
                    if let Some(costs) = &mut paid.paid {
                        Arc::make_mut(costs).outputs.push(lost);
                    }
                    paid.guards.extend(life_payable(side, &[constant(life)]));
                }
                let name = joined(&named, "+");
                paid.id = sym!("{}@pay:{name}", t.id);
                paid.label = sym!("{} (paid {name})", t.label);
                paid.tell("pays", name);
                self.net.add(paid);
            }
        }
    }

    /// The cast `t` of a convoke spell with `more` pips of some colours and `less` of others: each colour's arcs, what its
    /// creatures tapped pay left out, and the most they may pay of it (`convoke_guards`).
    fn convoked_way(
        &mut self,
        t: &Transition,
        side: Sym,
        more: &Map<Sym, i64>,
        less: &Map<Sym, i64>,
        name: &str,
    ) {
        if more
            .keys()
            .chain(less.keys())
            .any(|c| !COLORS.contains(c.as_str()))
        {
            self.said("convoke:symbol"); // {2/W}, {W/P}
            return;
        }
        let change = |c: Sym| {
            (more.get(&c).copied().unwrap_or(0) - less.get(&c).copied().unwrap_or(0)) as f64
        };
        let (pool, credit) = (format!("mana:{side}"), format!("cvk:{side}:"));
        let mut asked = more.clone();
        let mut inputs = Arcs::new();
        for &(place, weight) in &t.inputs {
            let paid = weight
                .as_lin()
                .filter(|_| place.starts_with(&pool))
                .and_then(|sum| {
                    let c = sum
                        .terms
                        .iter()
                        .find_map(|term| term.place.as_str().strip_prefix(&credit))
                        .filter(|c| COLORS.contains(*c))?;
                    Some((sum, Sym::from(c)))
                });
            let Some((sum, color)) = paid else {
                inputs.push((place, weight));
                continue;
            };
            asked.shift_remove(&color);
            let pips = sum.constant + change(color);
            if pips > 0.0 {
                inputs.push((place, lin(pips, sum.terms.iter().copied(), 0.0)));
            }
        }
        for (color, n) in asked {
            let left = lin(n as f64, [(-1.0, sym!("{credit}{color}"), false)], 0.0);
            inputs.extend([(sym!("{pool}:{color}"), left), (sym!("{pool}"), left)]);
        }
        let guards = t
            .guards
            .iter()
            .map(|g| {
                let color = g
                    .place
                    .as_str()
                    .strip_prefix(&credit)
                    .filter(|_| g.op == Op::Le)
                    .map(Sym::from);
                match (color, g.rhs.constant()) {
                    (Some(color), Some(most)) => {
                        Guard::le(g.place, constant(most + change(color))).family(g.family)
                    }
                    _ => *g,
                }
            })
            .collect();
        let mut paid = Transition {
            id: sym!("{}@pay:{name}", t.id),
            label: sym!("{} (paid {name})", t.label),
            inputs,
            guards,
            ..t.clone()
        };
        paid.tell("pays", name);
        self.net.add(paid);
    }

    /// "You can't spend mana to cast this spell": what is left of its cost once its cards are exiled (delve) is paid by the
    /// creatures tapped for it (convoke), each for one mana of it; a cost they cannot pay is no way to cast it.
    pub fn manaless_casts(&mut self) {
        for t in self.net.transitions.all() {
            let (true, Some(side), Some(card)) = (t.is("cast"), t.side, t.card) else {
                continue;
            };
            if !self.defined(side, card).is_some_and(no_mana_spent) {
                continue;
            }
            let (pool, credit) = (sym!("mana:{side}"), sym!("cvk:{side}"));
            let front = format!("{pool}:");
            let costs = t
                .inputs
                .iter()
                .filter_map(|(p, w)| {
                    p.as_str()
                        .strip_prefix(&front)
                        .map(|c| (sym!("{credit}:{c}"), *w))
                })
                .chain(t.generic.map(|(_, w)| (credit, w)));
            let mut paid = Arcs::new();
            let mut payable = true;
            for (place, weight) in costs {
                if let Some(sum) = weight
                    .as_lin()
                    .filter(|sum| sum.terms.iter().any(|term| term.place == place))
                {
                    let terms: Vec<_> = sum
                        .terms
                        .iter()
                        .filter(|term| term.place != place)
                        .copied()
                        .collect();
                    if !terms.is_empty() || sum.constant > 0.0 {
                        paid.push((place, lin(sum.constant, terms, 0.0)));
                    }
                } else if weight.constant() != Some(0.0) {
                    payable = false;
                    break;
                }
            }
            if !payable {
                self.net.transitions.remove(t.id);
                continue;
            }
            let listed = self.at(t.id);
            listed
                .inputs
                .retain(|(p, _)| *p != pool && !p.starts_with(&front));
            listed.inputs.extend(paid);
            listed.generic = None;
            listed.tell("noMana", true);
        }
    }

    /// The `spendRestriction`s with `key` of the mana `t` adds, read in its rule: said of the effect, or of its mana ("one mana
    /// of any color. Spend this mana only to ...").
    pub fn mana_rule(&self, t: &Transition, key: Sym) -> Vec<Ir> {
        let Some(index) = ability_of(t).filter(|index| *index >= 0) else {
            return vec![];
        };
        // (one given to the permanent is a rule of its own, not one of its card's: `granted_mana`)
        let card = if t.told("manaGiven").truthy() {
            self.card_def(who(t.side), text_of(t.told("card")))
        } else {
            self.card_of_move(t)
        };
        node(&card, &format!("rules[{index}]"))
            .walk()
            .into_iter()
            .filter(|n| n.kind() == "addMana")
            .flat_map(|n| {
                [
                    n.get("spendRestriction"),
                    n.get("mana").get("spendRestriction"),
                ]
            })
            .filter(|r| r.is_map() && r.get(&key).truthy())
            .cloned()
            .collect()
    }

    /// "Spend this mana only to cast a creature spell of the chosen type": one move per type a creature of the player has, read
    /// where a copy chose it (`typed:side:name:type`), and one while the choice is still to come (`typed:side:name:any`: the
    /// permanent entered in this reading, its player chooses what it needs). The moves of a type, by id. Two copies that chose
    /// different types give mana of either, as often as there are copies.
    fn typed_mana(&mut self) -> Map<Sym, Sym> {
        let mut out: Map<Sym, Sym> = Map::default();
        let mut sources: Set<(Sym, Sym)> = Set::default();
        for t in self.net.transitions.all() {
            let (Some(side), Some(name)) = (t.side.filter(|_| t.is("mana")), t.card) else {
                continue;
            };
            let chosen = "chosenCreatureTypeFromSource";
            if self.mana_rule(&t, chosen.into()).is_empty() {
                continue;
            }
            sources.insert((side, name));
            for kind in self.creature_types(side) {
                let place = self
                    .net
                    .place(typed_place(side, name, kind), "rule", Some(side));
                let mut of = (*t).clone();
                of.id = sym!("{}~of:{kind}", t.id);
                of.label = sym!("{} for a {kind}", t.label);
                of.reads.push((place, one()));
                out.insert(of.id, kind);
                self.net.add(of);
            }
            let any = self
                .net
                .place(typed_place(side, name, "any".into()), "rule", Some(side));
            self.at(t.id).reads.push((any, one()));
        }
        for (side, name) in sources {
            let here = [sym!("bf:{side}:{name}"), sym!("tapped:{side}:{name}")];
            for t in self.net.transitions.all() {
                let held = |arcs: &[(Sym, Expr)]| arcs.iter().any(|(p, _)| here.contains(p));
                if held(&t.outputs) && !held(&t.inputs) {
                    let any = typed_place(side, name, "any".into());
                    self.at(t.id).outputs.push((any, one()));
                }
            }
        }
        out
    }

    /// The creature types printed on the cards of a side.
    fn creature_types(&self, side: Sym) -> Vec<Sym> {
        let mut found: Set<Sym> = Set::default();
        for (_, definition) in self.cards_of(side) {
            let line = definition.get("typeLine").py_str();
            for face in line.split(" // ") {
                if let Some((types, own)) = face.split_once('—')
                    && types.contains("Creature")
                {
                    found.extend(own.split_whitespace().map(Sym::new));
                }
            }
        }
        sorted(found)
    }

    /// Mana some moves only may spend ("spend this mana only to cast a creature spell", CR 106.6): it is in the pool with
    /// the rest, and counted apart (`only:side:n`). A move it may pay for spends it first; any other must find its whole
    /// cost beside it, of the colours it asks too (`only:side:n:colour`: a Cavern's blue mana does not pay {U} because a
    /// Swamp is untapped). It is lost with the pool. And mana kept until end of turn (`retained:side:symbol`, `mana_kept`).
    pub fn restricted_mana(&mut self) {
        let of_type = self.typed_mana();
        let mut filters: Map<Sym, (Sym, Ir)> = Map::default();
        let mut colored: Map<Sym, Map<Sym, Sym>> = Map::default(); // the mana of each colour kept apart, by its pool's place
        for t in self.net.transitions.all() {
            let Some(side) = t.side.filter(|_| {
                matches!(
                    t.kind.as_str(),
                    "mana" | "trigger" | "cast" | "activate" | "resolve"
                )
            }) else {
                continue;
            };
            let pool = sym!("mana:{side}");
            let front = format!("{pool}:");
            let added: Arcs = t
                .outputs
                .iter()
                .filter(|(p, _)| *p == pool || p.starts_with(&front))
                .copied()
                .collect();
            if added.is_empty() {
                continue;
            }
            if !self
                .mana_rule(&t, "retainedUntilEndOfTurn".into())
                .is_empty()
            {
                for (p, w) in added.iter().filter(|(p, _)| *p != pool) {
                    let symbol = p.as_str().rsplit(':').next().unwrap_or_default();
                    let place =
                        self.net
                            .place(sym!("retained:{side}:{symbol}"), "mana", Some(side));
                    self.at(t.id).outputs.push((place, *w));
                }
            }
            let Some(mut restriction) = self.mana_rule(&t, "kind".into()).into_iter().next() else {
                continue;
            };
            if let Some(chosen) = of_type.get(&t.id) {
                let asked = restriction.get("where").clone();
                let chosen = ir!({"kind": "subtypeContains", "value": *chosen});
                restriction = restriction.with(
                    "where",
                    ir!({"kind": "and", "operands": Ir::list([asked, chosen])}),
                );
            }
            if !matches!(
                restriction.kind(),
                "castSpell" | "castSpellOrActivateAbility"
            ) {
                self.said(sym!("mana:only:{}", restriction.get("kind").py_str()));
                continue;
            }
            if restriction.get("chosenCreatureTypeFromSource").truthy() {
                self.said("mana:only:chosenType"); // (any creature: the type chosen is not known here)
            }
            let known = filters
                .iter()
                .find(|(_, (q, r))| {
                    *q == side
                        && r.get("kind") == restriction.get("kind")
                        && r.get("where") == restriction.get("where")
                })
                .map(|(at, _)| *at);
            let at = known.unwrap_or_else(|| {
                let at = self
                    .net
                    .place(sym!("only:{side}:{}", filters.len()), "mana", Some(side));
                filters.insert(at, (side, restriction));
                at
            });
            self.at(t.id).outputs.extend(
                added
                    .iter()
                    .filter(|(p, _)| *p == pool)
                    .map(|(_, w)| (at, *w)),
            );
            for (of, w) in added.iter().filter(|(p, _)| *p != pool) {
                let place = self
                    .net
                    .place(sym!("{at}:{}", part(*of, 2)), "mana", Some(side));
                colored.entry(at).or_default().insert(*of, place);
                self.at(t.id).outputs.push((place, *w));
            }
        }
        for (at, (side, restriction)) in filters {
            let pool = sym!("mana:{side}");
            let colored = colored.get(&at).cloned().unwrap_or_default();
            for t in self.net.transitions.all() {
                if t.is("pass") {
                    self.at(t.id)
                        .resets
                        .extend([at].into_iter().chain(colored.values().copied()));
                    continue;
                }
                let paid: Vec<Expr> = t
                    .inputs
                    .iter()
                    .filter(|(p, _)| *p == pool)
                    .map(|(_, w)| *w)
                    .chain(t.generic.filter(|(q, _)| *q == side).map(|(_, w)| w))
                    .collect();
                if paid.is_empty() {
                    continue;
                }
                let parts: Vec<_> = paid.iter().filter_map(|w| w.as_lin()).collect();
                if parts.len() < paid.len() {
                    self.said("mana:only:cost");
                    continue;
                }
                let whole = parts.iter().fold(0.0, |sum, w| sum + w.constant);
                let terms: Vec<_> = parts.iter().flat_map(|w| w.terms.iter().copied()).collect();
                let spends = (t.is("cast")
                    || t.is("activate") && restriction.kind() == "castSpellOrActivateAbility")
                    && self
                        .definitions
                        .get(&side)
                        .and_then(|cards| cards.get(&who(t.card)))
                        .is_some_and(|definition| {
                            self.card_matches(definition, restriction.get("where"))
                        });
                let listed = self.at(t.id);
                if spends {
                    listed
                        .inputs
                        .push((at, least(lin(whole, terms.clone(), 0.0), tok(at))));
                    // (whichever colour its generic part took: what is kept apart never outlives the mana it stands for)
                    for place in colored.values() {
                        let spent = lin(whole, terms.clone(), 0.0);
                        listed.inputs.push((*place, least(spent, tok(*place))));
                    }
                } else {
                    let beside = terms.into_iter().chain([(1.0, at, false).into()]);
                    listed.guards.push(Guard::ge(pool, lin(whole, beside, 0.0)));
                    for (of, place) in &colored {
                        let pips = t.inputs.iter().filter(|(p, _)| p == of);
                        let pips: Vec<_> = pips.filter_map(|(_, w)| w.as_lin()).collect();
                        if pips.is_empty() {
                            continue;
                        }
                        let asked = pips.iter().fold(0.0, |sum, w| sum + w.constant);
                        let terms = pips.iter().flat_map(|w| w.terms.iter().copied());
                        let beside = terms.chain([(1.0, *place, false).into()]);
                        listed
                            .guards
                            .push(Guard::ge(*of, lin(asked, beside.collect::<Vec<_>>(), 0.0)));
                    }
                }
            }
        }
    }

    /// The colours of mana each player's moves add.
    pub fn made_colors(&self) -> Map<Sym, Set<Sym>> {
        let mut makes: Map<Sym, Set<Sym>> = Map::default();
        // a mana ability, a trigger or a spell that adds mana
        for (place, _) in self.net.transitions.values().flat_map(|t| &t.outputs) {
            if let [zone, q, color] = place.as_str().split(':').collect::<Vec<_>>()[..]
                && zone == "mana"
                && WUBRG.contains(color)
            {
                makes.entry(q.into()).or_default().insert(color.into());
            }
        }
        makes
    }
    /// The colours a side's moves add that a cost does not ask yet, in order.
    fn more_colors(makes: &Map<Sym, Set<Sym>>, side: Sym, pips: &Set<Sym>) -> Vec<Sym> {
        sorted(
            makes
                .get(&side)
                .into_iter()
                .flatten()
                .copied()
                .filter(|c| !pips.contains(c)),
        )
    }
    /// The colours whose pips a move pays.
    fn pips_paid(t: &Transition, side: Sym) -> Set<Sym> {
        let front = format!("mana:{side}:");
        t.inputs
            .iter()
            .filter(|(p, _)| p.starts_with(&front))
            .map(|(p, _)| part(*p, 2))
            .collect()
    }
    /// One mana of each of these colours, and as many from the pool.
    fn colors_paid(side: Sym, colors: &[Sym]) -> impl Iterator<Item = (Sym, Expr)> + '_ {
        colors
            .iter()
            .map(move |c| (sym!("mana:{side}:{c}"), one()))
            .chain(
                (!colors.is_empty()).then(|| (sym!("mana:{side}"), constant(colors.len() as f64))),
            )
    }
    fn colors_id(t: &Transition, colors: &[Sym]) -> Sym {
        if colors.is_empty() {
            t.id
        } else {
            sym!("{}@colors:{}", t.id, joined(colors, ""))
        }
    }

    /// "Exile it if its mana value is at most the number of colours of mana spent" ({X}{W}): to exile a permanent of mana
    /// value N, its caster pays X with as many other colours as it takes, one mana of each; one cast per set of them. A
    /// permanent no set of colours reaches is not targeted: nothing would happen to it.
    pub fn converge_targets(&mut self) {
        let makes = self.made_colors();
        for t in self.net.transitions.all() {
            let Some(side) = t.side.filter(|_| t.is("cast") && t.told("target").truthy()) else {
                continue;
            };
            let source = self.card_of_move(&t);
            if !source.get("manaCost").py_str().contains("{X}")
                || !source
                    .get("rules")
                    .items()
                    .iter()
                    .flat_map(|rule| rule.get("effects").items())
                    .any(|e| {
                        let condition = e.get("condition");
                        condition.kind() == "objectMatchesFilter"
                            && condition.get("where").get("right").kind()
                                == "colorsOfManaSpentToCastSource"
                    })
            {
                continue;
            }
            let aimed = text_of(t.told("target"));
            let kind = Sym::from(
                aimed
                    .as_str()
                    .strip_prefix("stolen:")
                    .unwrap_or(aimed.as_str()),
            );
            let card = self
                .net
                .kinds
                .iter()
                .filter(|((_, k), _)| *k == kind)
                .find_map(|(_, info)| info.card.filter(|c| !c.is_empty()))
                .unwrap_or(kind);
            let definition = self.definitions.values().find_map(|cards| cards.get(&card));
            let pips = Self::pips_paid(&t, side);
            let more = definition.map_or(0, |d| {
                (mana_value(d) as i64 - pips.len() as i64).max(0) as usize
            });
            self.net.transitions.remove(t.id);
            for added in picks(&Self::more_colors(&makes, side, &pips), more, false) {
                let mut cast = Transition {
                    id: Self::colors_id(&t, &added),
                    ..(*t).clone()
                };
                cast.inputs.extend(Self::colors_paid(side, &added));
                cast.tell("colorsSpent", pips.len() + more);
                cast.tell("x", more);
                self.net.add(cast);
            }
        }
    }

    /// A creature that enters with a +1/+1 counter per colour of mana spent to cast it (a `putEnteringCounters` counting
    /// `colorsOfManaSpentToCastSource`, its own or the one of the creature a clone copies, CR 707.2): one cast per set of
    /// extra colours its controller's mana can make, each paid with one mana of that colour from the generic part. With k
    /// colours spent it enters as `counted_kind` k, a kind of its own with k counters in its body: two of them with
    /// different counters are not one kind (one power), as a fight or a block needs.
    pub fn colors_spent_counters(&mut self) {
        if !self.any_card(counts_colors_spent) {
            return;
        }
        let makes = self.made_colors();
        for t in self.net.transitions.all() {
            let Some(side) = t.side.filter(|_| t.is("cast")) else {
                continue;
            };
            let Some(generic) = t.generic.and_then(|(_, w)| w.constant()) else {
                continue;
            };
            let copies = t.told("copies");
            let mut kind = if copies.truthy() {
                text_of(copies)
            } else {
                who(t.card)
            };
            let Some(info) = self.net.kinds.get(&(side, kind)).cloned() else {
                continue;
            };
            if !info.parents.is_empty()
                || !counts_colors_spent(&self.card_def(side, card_of(&info, kind)))
            {
                continue;
            }
            // a copy of one that entered with counters copies the card, not its counters (CR 707.2)
            let entered = kind;
            if info.counted.is_some() && self.net.kinds.contains_key(&(side, who(info.card))) {
                kind = who(info.card);
            }
            let front = format!("mana:{side}:");
            let pips: Set<Sym> = t
                .inputs
                .iter()
                .filter(|(p, _)| p.starts_with(&front) && p.matches(':').count() == 2)
                .map(|(p, _)| part(*p, 2))
                .filter(|c| WUBRG.contains(c.as_str()))
                .collect();
            let extra = Self::more_colors(&makes, side, &pips);
            let mut variants: Vec<Transition> = Vec::new();
            for size in 0..=extra.len().min(generic as usize) {
                for added in picks(&extra, size, false) {
                    let spent = pips.len() + size;
                    let into = if spent == 0 {
                        kind
                    } else {
                        counted_kind(&mut self.net, side, kind, spent as i64)
                    };
                    let entering = IDLE_ZONES.map(|zone| {
                        (
                            sym!("{zone}:{side}:{entered}"),
                            sym!("{zone}:{side}:{into}"),
                        )
                    });
                    let mut cast = Transition {
                        id: Self::colors_id(&t, &added),
                        label: sym!("{} ({spent} colours)", t.label),
                        generic: Some((side, constant(generic - size as f64))),
                        ..(*t).clone()
                    };
                    cast.inputs.extend(Self::colors_paid(side, &added));
                    for (p, _) in &mut cast.outputs {
                        if let Some((_, to)) = entering.iter().find(|(from, _)| from == p) {
                            *p = *to;
                        }
                    }
                    cast.tell("colorsSpent", spent);
                    variants.push(cast);
                }
            }
            self.net.transitions.remove(t.id);
            for variant in variants {
                self.net.add(variant);
            }
        }
    }

    /// Sunburst on a permanent that is not a creature (CR 702.44a): a charge counter for each colour of mana spent to cast
    /// it. X paid with one mana of each of k colours, one cast per set of colours (the same colour twice, or colourless
    /// mana, adds to X and nothing else: left out).
    pub fn sunbursts(&mut self) {
        let sunburst = |d: &Ir| keywords(d).iter().any(|k| *k == "sunburst");
        if !self.any_card(sunburst) {
            return;
        }
        let makes = self.made_colors();
        for t in self.net.transitions.all() {
            if !t.is("cast") {
                continue;
            }
            let definition = self.card_of_move(&t);
            if !keywords(&definition).iter().any(|k| *k == "sunburst")
                || is_type(&definition, "Creature".into())
                || str_or(definition.get("manaCost")).matches("{X}").count() != 1
            {
                continue;
            }
            let side = who(t.side);
            let colors = Self::more_colors(&makes, side, &Set::default());
            let charges = self.net.place(
                sym!("pctr:{side}:{}:charge", who(t.card)),
                "counter",
                Some(side),
            );
            for size in 1..=colors.len() {
                for spent in picks(&colors, size, false) {
                    let mut cast = Transition {
                        id: Self::colors_id(&t, &spent),
                        label: sym!("{} ({size} colours)", t.label),
                        ..(*t).clone()
                    };
                    cast.inputs.extend(Self::colors_paid(side, &spent));
                    cast.outputs.push((charges, constant(size as f64)));
                    cast.tell("colorsSpent", size);
                    self.net.add(cast);
                }
            }
        }
    }

    /// Delve (CR 702.66): each card its caster exiles from their graveyard as the spell is cast pays for {1} of its generic
    /// cost. One variant of each cast per number k of cards exiled, from 1 to the generic cost, the generic cost lowered by
    /// k; no more than what a cost reducer, or the creatures tapped for it (convoke), leave of it. The variant needs k cards in the graveyard
    /// and asks k exiles (`delveReq`), which come before anything else reads the graveyard or a step ends. Mine are my
    /// choice: by name for a card with a use there (a move reads it by name, or a rule of its own works from the graveyard:
    /// a trigger, a cast from it, dredge), unnamed for the others (forced when no card with a use is there). The opponent's
    /// are forced and unnamed: their named cards stay (more moves of theirs, never fewer). The cards an escape exiles
    /// (CR 702.138) are asked the same way, those it must exile by card type (`delveReq:side:type`) by name, for both
    /// players.
    pub fn delves(&mut self) {
        let casts: Vec<_> = self
            .net
            .transitions
            .all()
            .into_iter()
            .filter(|t| {
                t.is("cast")
                    && t.side.is_some()
                    && t.generic.is_some()
                    && keyword_abilities(&self.card_of_move(t))
                        .iter()
                        .any(|a| a.kind() == "delve")
            })
            .collect();
        let asked = self
            .net
            .players
            .iter()
            .copied()
            .filter(|q| self.net.has(sym!("delveReq:{q}")));
        let sides = sorted(
            casts
                .iter()
                .filter_map(|t| t.side)
                .chain(asked)
                .collect::<Set<Sym>>(),
        );
        let mut used: Map<Sym, Vec<Sym>> = Map::default();
        for side in &sides {
            let gy = format!("gy:{side}:");
            let mut names: Set<Sym> = Set::default();
            for t in self.net.transitions.values() {
                let places = t
                    .inputs
                    .iter()
                    .chain(&t.reads)
                    .map(|(p, _)| *p)
                    .chain(t.guards.iter().map(|g| g.place));
                names.extend(
                    places
                        .filter_map(|p| p.as_str().strip_prefix(&gy))
                        .map(Sym::from),
                );
            }
            names.extend(
                self.definitions
                    .get(side)
                    .into_iter()
                    .flatten()
                    .filter(|(_, definition)| {
                        definition
                            .get("rules")
                            .items()
                            .iter()
                            .any(|r| r.get("triggerZone").text() == "graveyard")
                            || keyword_abilities(definition)
                                .iter()
                                .any(|a| a.kind() == "dredge" || graveyard_cast(a.kind()).is_some())
                    })
                    .map(|(name, _)| *name),
            );
            names.retain(|n| self.net.has(sym!("{gy}{n}")));
            used.insert(*side, sorted(names));
        }
        let mut counting: Map<Sym, Vec<Sym>> = Map::default();
        for t in &casts {
            let side = who(t.side);
            let Some(generic) = t.generic.and_then(|(_, w)| w.as_lin()) else {
                self.said("delve:reducedCost");
                continue;
            };
            if generic.terms.iter().any(|term| term.coef > 0.0) {
                self.said("delve:raisedCost"); // (a tax too can be paid so: not more than the printed cost here)
            }
            let lowers = generic.terms.iter().find(|term| term.coef < 0.0);
            let mut request = self.net.place(sym!("delveReq:{side}"), "rule", Some(side));
            let counted = delve_counted(&self.card_of_move(t));
            if !counted.is_null() {
                // what it exiles counts ("a +1/+1 counter for each instant and sorcery card exiled with it"): a request of
                // its own, in which each of those cards is named
                request =
                    self.net
                        .place(sym!("delveReq:{side}@{}", who(t.card)), "rule", Some(side));
                let cards = self
                    .sorted_definitions(side)
                    .into_iter()
                    .filter(|(c, d)| {
                        self.card_matches(d, &counted) && self.net.has(sym!("gy:{side}:{c}"))
                    })
                    .map(|(c, _)| c)
                    .collect();
                counting.insert(request, cards);
            }
            for k in 1..=generic.constant as i64 {
                let left = generic.constant - k as f64;
                let exiled = constant(k as f64);
                let mut cast = Transition {
                    id: sym!("{}+delve{k}", t.id),
                    label: sym!("{}, exiling {k} from the graveyard (delve)", t.label),
                    generic: (left > 0.0 || !generic.terms.is_empty())
                        .then(|| (side, lin(left, generic.terms.iter().copied(), 0.0))),
                    ..(**t).clone()
                };
                cast.outputs.push((request, exiled));
                // (cast from the graveyard, it is no longer there)
                let itself = t.inputs.iter().any(|(p, _)| *p == sym!("gy:{side}"));
                let there = constant((k + i64::from(itself)) as f64);
                cast.guards.push(Guard::ge(sym!("gy:{side}"), there));
                if let Some(lowers) = lowers {
                    // (each card exiled pays for a {1} still asked)
                    let by = -lowers.coef;
                    let others = generic
                        .terms
                        .iter()
                        .filter(|term| term.place != lowers.place)
                        .map(|term| (term.coef / by, term.place, term.harmful));
                    cast.guards.push(
                        Guard::le(lowers.place, lin(left / by, others, -BIG_GUARD))
                            .family(Family::Order),
                    );
                }
                cast.tell("delve", k);
                self.net.add(cast);
            }
        }
        for side in self.net.players.clone() {
            for (card_type, places) in self.graveyard_cards_by_type(side) {
                self.exiled_by_type(side, card_type, &places);
            }
        }
        let requests: Vec<Sym> = sides
            .iter()
            .map(|side| sym!("delveReq:{side}"))
            .chain(counting.keys().copied())
            .collect();
        for request in requests
            .into_iter()
            .filter(|request| self.net.has(*request))
            .collect::<Vec<_>>()
        {
            let named = request
                .as_str()
                .split_once(':')
                .map_or("", |(_, rest)| rest);
            let (side, spell) = named.split_once('@').unwrap_or((named, ""));
            let (side, spell) = (Sym::from(side), Sym::from(spell));
            let graveyard = sym!("gy:{side}");
            let counts = counting.get(&request).cloned().unwrap_or_default();
            let base = sym!("delve:{named}");
            let sized = self.net.has(sym!("ctr:{side}:{spell}"));
            // the +1/+1 counter the spell enters with for `card`, exiled as it is cast
            let grown = |card: Sym| -> Arcs {
                ["boost", "tough", "ctr"]
                    .into_iter()
                    .filter(|on| counts.contains(&card) && (*on != "ctr" || sized))
                    .map(|on| (sym!("{on}:{side}:{spell}"), one()))
                    .collect()
            };
            let exile = self.net.place(sym!("exile:{side}"), "zone", Some(side));
            let front = format!("{graveyard}:");
            for t in self.net.transitions.all() {
                if t.is("pass")
                    || t.inputs
                        .iter()
                        .chain(&t.reads)
                        .any(|(p, _)| *p == graveyard || p.starts_with(&front))
                {
                    self.at(t.id).guards.push(waits_for(request));
                }
            }
            let in_graveyard = |c: Sym| sym!("{graveyard}:{c}");
            // each exile is one of the request's (`request`: the relaxation spends its count only)
            let unnamed = |id: Sym, label: Sym, urgent: bool, guards: Vec<Guard>| Transition {
                inputs: vec![(request, one()), (graveyard, one())],
                outputs: vec![(exile, one())],
                provenance: ir!({"request": request}),
                urgent,
                guards,
                ..Transition::new(id, "delve", Some(side), None, label)
            };
            let by_name = |c: Sym, urgent: bool| Transition {
                inputs: vec![
                    (request, one()),
                    (graveyard, one()),
                    (in_graveyard(c), one()),
                ],
                outputs: std::iter::once((exile, one())).chain(grown(c)).collect(),
                provenance: ir!({"delves": c, "request": request}),
                urgent,
                ..Transition::new(
                    sym!("{base}:{c}"),
                    "delve",
                    Some(side),
                    Some(c),
                    sym!("{side} exiles {c} (delve)"),
                )
            };
            if side != "me" {
                let guards = counts.iter().map(|c| none_in(in_graveyard(*c))).collect();
                self.net.add(unnamed(
                    base,
                    sym!("{side} exiles a card (delve)"),
                    true,
                    guards,
                ));
                for c in &counts {
                    self.net.add(by_name(*c, true)); // (those that count first: their creature is the bigger)
                }
                continue;
            }
            let shown = sorted(
                used[&side]
                    .iter()
                    .chain(&counts)
                    .copied()
                    .collect::<Set<Sym>>(),
            );
            let kept: Vec<Sym> = shown.iter().map(|c| in_graveyard(*c)).collect();
            let spare = Guard::ge(
                graveyard,
                lin(1.0, kept.iter().map(|p| (1.0, *p, false)), 0.0),
            );
            let label = sym!("{side} exiles a card with no use there (delve)");
            // no card with a use there: no choice
            let guards = std::iter::once(spare)
                .chain(kept.iter().map(|p| none_in(*p)))
                .collect();
            self.net
                .add(unnamed(sym!("{base}:spare"), label, true, guards));
            if !kept.is_empty() {
                self.net
                    .add(unnamed(sym!("{base}:spare?"), label, false, vec![spare]));
            }
            for c in shown {
                self.net.add(by_name(c, false));
            }
        }
    }

    /// The card of this type an escape exiles (`escape_types`). None left: one exiled for another type had it too.
    fn exiled_by_type(&mut self, side: Sym, card_type: Sym, places: &[Sym]) {
        let (request, graveyard) = (sym!("delveReq:{side}:{card_type}"), sym!("gy:{side}"));
        if !self.net.has(request) {
            return;
        }
        let front = format!("{graveyard}:");
        for t in self.net.transitions.all() {
            if t.is("pass")
                || t.inputs
                    .iter()
                    .chain(&t.reads)
                    .any(|(p, _)| *p == graveyard || p.starts_with(&front))
            {
                self.at(t.id).guards.push(waits_for(request));
            }
        }
        let exile = self.net.place(sym!("exile:{side}"), "zone", Some(side));
        for place in places {
            let card = Sym::from(&place.as_str()[front.len()..]);
            self.net.add(Transition {
                urgent: side != "me",
                inputs: vec![(request, one()), (graveyard, one()), (*place, one())],
                outputs: vec![(exile, one())],
                provenance: ir!({"delves": card, "request": request}),
                ..Transition::new(
                    sym!("delve:{side}:{card_type}:{card}"),
                    "delve",
                    Some(side),
                    Some(card),
                    sym!("{side} exiles {card} ({card_type}, escape)"),
                )
            });
        }
        let none = Guard::le(
            places[0],
            lin(
                0.0,
                places[1..].iter().map(|p| (-1.0, *p, false)),
                -BIG_GUARD,
            ),
        );
        self.net.add(Transition {
            urgent: true,
            inputs: vec![(request, one())],
            provenance: ir!({"request": request}),
            guards: vec![none],
            ..Transition::new(
                sym!("delve:{side}:{card_type}:had"),
                "delve",
                Some(side),
                None,
                sym!("{side} exiled a {card_type} already (escape)"),
            )
        });
    }

    /// "Whenever a <filter> card leaves your graveyard, put a +1/+1 counter on this creature": every move that takes such a
    /// card out of that graveyard, by name or with the whole of it, makes the creatures of its kind there as much bigger.
    /// Those exiled to pay for the creature itself left before it was there.
    pub fn graveyard_leave_counters(&mut self) {
        for side in self.net.players.clone() {
            for (name, definition) in self.cards_of(side) {
                for (index, rule) in definition.get("rules").items().iter().enumerate() {
                    let event = rule.get("event");
                    let [effect] = rule.get("effects").items() else {
                        continue;
                    };
                    if event.kind() != "cardsLeftGraveyard"
                        || effect.kind() != "putCounters"
                        || effect.get("counter").text() != "+1/+1"
                        || effect.get("permanent").kind() != "self"
                        || rule.get("condition").truthy()
                        || !to_controller(event.get("player"))
                        || !self.net.kinds.contains_key(&(side, name))
                    {
                        continue;
                    }
                    let each = number(effect.get("count").get("value")) as i64;
                    let cards: Set<Sym> = self.definitions[&side]
                        .iter()
                        .filter(|(c, d)| {
                            self.net.has(sym!("gy:{side}:{c}"))
                                && self.matches(d, event.get("where"))
                        })
                        .map(|(c, _)| sym!("gy:{side}:{c}"))
                        .collect();
                    let kinds: Vec<Sym> = self
                        .net
                        .kinds
                        .iter()
                        .filter(|((q, _), info)| *q == side && info.card == Some(name))
                        .map(|((_, k), _)| *k)
                        .collect();
                    *self
                        .net
                        .unclassified
                        .entry("trigger:cardsLeftGraveyard".into())
                        .or_insert(0) -= 1;
                    self.unread_parts.retain(|(card, part)| {
                        *card != name || !part.starts_with("trigger:cardsLeftGraveyard")
                    });
                    if self
                        .definitions
                        .values()
                        .flat_map(|held| held.values())
                        .any(|d| {
                            d.get("rules")
                                .walk()
                                .into_iter()
                                .any(exiles_a_whole_graveyard)
                        })
                    {
                        // the moves that do are given what they empty later (`graveyards_exiled`)
                        self.now_reading(side, name, index as i64);
                        self.said("trigger:cardsLeftGraveyard:wholeGraveyard");
                        self.reading = None;
                    }
                    let own = sym!("delveReq:{side}@{name}");
                    // where a counter goes, while a creature of the kind is there
                    let mut grown: Vec<(Sym, Expr)> = Vec::new();
                    for kind in kinds {
                        let there = in_play_places(&self.net, side, kind)
                            .into_iter()
                            .map(|p| (BIG_GUARD, p, false));
                        let there = lin(0.0, there, 0.0);
                        let sized = self.net.has(sym!("ctr:{side}:{kind}"));
                        grown.extend(
                            ["boost", "tough", "ctr"]
                                .into_iter()
                                .filter(|on| *on != "ctr" || sized)
                                .map(|on| (sym!("{on}:{side}:{kind}"), there)),
                        );
                    }
                    for t in self.net.transitions.all() {
                        if t.told("request").sym() == Some(own) {
                            continue;
                        }
                        let left: Vec<Expr> = t
                            .inputs
                            .iter()
                            .filter(|(p, _)| cards.contains(p))
                            .map(|(_, w)| *w)
                            .chain(
                                t.resets
                                    .iter()
                                    .filter(|p| cards.contains(*p))
                                    .map(|p| tok(*p)),
                            )
                            .collect();
                        if left.is_empty() {
                            continue;
                        }
                        let listed = self.at(t.id);
                        for (place, there) in &grown {
                            for w in &left {
                                listed
                                    .outputs
                                    .extend((0..each).map(|_| (*place, least(*w, *there))));
                            }
                        }
                    }
                }
            }
        }
        self.net.unclassified.retain(|_, n| *n > 0); // (drops what is read after all)
    }

    /// "Untap up to N lands" is chosen in full as the spell resolves (CR 608.2): while its tokens (`untapLands`) are left,
    /// the moves of its controller wait but the untaps, the `:done` that drops the rest and the urgent ones. A token kept
    /// for later would untap a land tapped after the spell resolved. Prohibition guards (none left): the relaxation ignores
    /// them. Run last.
    pub fn untaps_at_once(&mut self) {
        for side in sorted(self.untapped_lands.iter().copied()) {
            let place = sym!("untapLands:{side}");
            for t in self.net.transitions.all() {
                if t.side == Some(side)
                    && !t.urgent
                    && !t.inputs.iter().any(|(p, _)| *p == place)
                    && !t.guards.iter().any(|g| g.place == place)
                {
                    self.at(t.id)
                        .guards
                        .push(none_in(place).family(Family::Prohibition));
                }
            }
        }
    }
}
