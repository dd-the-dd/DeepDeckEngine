//! Port of `petri_build_counters.py`: counters, sacrifices and discards.
//!
//! Owns the variants of a move that puts counters on a chosen permanent, sacrifices (a cost, an edict), discards as a cost,
//! proliferate, and the counters that return a creature (undying, persist).

use crate::build::combat_moves::{dies, one, to_graveyard, tok};
use crate::build::core::{Builder, card_of, parts_of, str_or};
use crate::build::mana::{joined, picks, tallied};
use crate::build::targets::{combat_zones, without_combat};
use crate::build::tools::{none_in, parts, some_in, text_of, variant, who};
use crate::cards::face_down::gone_to;
use crate::cards::game_pieces::GIVEN_UP;
use crate::cards::graph::other;
use crate::cards::readers::{
    army_counters, bends_earth, controller_of_self, creatures_may_match, events_this_turn, is_type,
    keyword_abilities, keyword_on_target, number,
};
use crate::cards::walker::types_in;
use crate::expr::{Term, carried_const};
use crate::kinds::{UNKNOWN_KINDS, counted_kind, has_keyword, owner_of, power_of, toughness_of};
use crate::net::{BIG_GUARD, bind_arcs, bind_guards, move_key};
use crate::zones::{BATTLEFIELD_ZONES, IDLE_ZONES, RETURNING, SACRIFICE_ZONES};
use crate::{
    Arcs, Expr, Guard, Ir, Kind, Map, Set, Sym, Transition, constant, ir, least, lin, sym,
};
use std::sync::Arc;

/// "Exile N cards from your graveyard" as a cost, whatever the cards: how many.
pub fn any_exiled(rule: &Ir, cost: &Ir) -> Option<usize> {
    exiled_cards(rule, cost)
        .filter(|(zone, _, where_)| *zone == "gy" && !where_.truthy())
        .map(|(_, count, _)| count)
}

/// "Exile N cards from your graveyard" (or hand) as a cost: (the zone, how many, the filter).
pub fn exiled_cards(rule: &Ir, cost: &Ir) -> Option<(&'static str, usize, Ir)> {
    let (from, chosen) = (cost.get("from"), cost.get("objects"));
    let zone = match from.kind() {
        "graveyard" => "gy",
        "hand" => "hand",
        _ => return None,
    };
    if cost.kind() != "move"
        || cost.get("to").kind() != "exile"
        || chosen.kind() != "chosenObjects"
        || !controller_of_self(from.get("player"))
    {
        return None;
    }
    let decision = *decisions_of(rule).get(&text_of(chosen.get("id")))?;
    let (quantity, candidates) = (decision.get("quantity"), decision.get("candidates"));
    let count = quantity.get("value");
    if quantity.kind() != "exactly"
        || count.kind() != "integer"
        || candidates.kind() != "cards"
        || candidates.get("excludeSource").truthy()
    {
        return None;
    }
    let count = number(count.get("value")) as usize;
    Some((zone, count, candidates.get("where").clone()))
}

/// The counters put under a condition on their own target: (the filter, whether it must hold, whether the other branch puts
/// none).
type OnTarget = (Ir, bool, bool);

/// `{str(d.get("id")): d for d in rule["declaration"]["decisions"]}`.
pub fn decisions_of(rule: &Ir) -> Map<Sym, &Ir> {
    rule.get("declaration")
        .get("decisions")
        .items()
        .iter()
        .filter(|d| d.is_map())
        .map(|d| (text_of(d.get("id")), d))
        .collect()
}
/// A decision by the id of the object it chose, or of the choice of several it is one of (`decision:0`, `decision:1`).
pub fn decision_of<'a>(decisions: &Map<Sym, &'a Ir>, id: &Ir) -> Option<&'a Ir> {
    let id = text_of(id);
    let front = Sym::from(
        id.as_str()
            .rsplit_once(':')
            .map_or(id.as_str(), |(front, _)| front),
    );
    [id, front]
        .iter()
        .filter_map(|id| decisions.get(id))
        .copied()
        .find(|d| d.truthy())
}
/// `'' if zone == 'bf' else '@' + zone`.
fn at_zone(zone: &str) -> String {
    if zone == "bf" {
        String::new()
    } else {
        format!("@{zone}")
    }
}
fn known(definition: &Ir) -> Option<&Ir> {
    (!definition.is_null()).then_some(definition)
}
/// The counts a noncreature card leaves with it, and whether it is a token.
pub fn type_counts(side: Sym, definition: &Ir) -> Arcs {
    [("Artifact", "artifacts"), ("Land", "lands")]
        .into_iter()
        .filter(|(kind, _)| is_type(definition, (*kind).into()))
        .map(|(_, count)| (sym!("{count}:{side}"), one()))
        .collect()
}
/// `arc not in counted[:1]`: the arcs without the side's counter count (the first one, and any equal to it).
fn uncounted(arcs: &Arcs) -> Arcs {
    let counted = arcs
        .iter()
        .find(|arc| arc.0.starts_with("counters:"))
        .copied();
    arcs.iter()
        .filter(|arc| Some(**arc) != counted)
        .copied()
        .collect()
}
/// `list.remove(first match)`.
fn drop_first(arcs: &mut Arcs, gone: impl Fn(&(Sym, Expr)) -> bool) {
    if let Some(at) = arcs.iter().position(gone) {
        arcs.remove(at);
    }
}

/// A spell's "target player sacrifices N creatures": the target player chooses N of their creatures (`chooseCards` from
/// their permanents), then sacrifices the cards chosen. (The creature filter, N, whether the target may be either player),
/// or None.
pub fn target_player_edict(rule: &Ir) -> Option<(Ir, i64, bool)> {
    let decisions = decisions_of(rule);
    let effects = rule.get("effects").items();
    effects.iter().find_map(|choose| {
        let (player, source) = (choose.get("player"), choose.get("from"));
        if choose.kind() != "chooseCards"
            || player.kind() != "chosenTarget"
            || source.kind() != "eachPermanent"
            || source.get("player") != player
            || !types_in(source.get("where"))
                .iter()
                .any(|t| *t == "Creature")
        {
            return None;
        }
        let candidates = decisions.get(&text_of(player.get("id")))?.get("candidates");
        let sacrificed = effects.iter().any(|e| {
            let objects = e.get("objects");
            e.kind() == "sacrificePermanents"
                && e.get("player") == player
                && objects.kind() == "decisionResult"
                && objects.get("decisionId") == choose.get("id")
        });
        if !sacrificed || candidates.kind() != "players" {
            return None;
        }
        let count = number(choose.get("count").get("value")) as i64;
        Some((
            source.get("where").clone(),
            if count == 0 { 1 } else { count },
            candidates.get("where").kind() != "isOpponentOf",
        ))
    })
}

/// Counters put under a condition on their own target ("if target creature is legendary, put a +1/+1 counter on it": a
/// `conditional` whose condition is `objectMatchesFilter` of the chosen target the `putCounters` names): per such effect
/// (by `Ir::ident`), the filter, whether it must hold (the `then` branch) or not (`else`), and whether the other branch
/// puts no counters (a target that does not meet it gets none).
pub fn target_conditions(effects: &Ir) -> Map<usize, OnTarget> {
    let mut out: Map<usize, OnTarget> = Map::default();
    for node in effects.walk() {
        let condition = node.get("condition");
        let aimed = condition.get("object");
        if !matches!(node.kind(), "conditional" | "conditionalEffect")
            || condition.kind() != "objectMatchesFilter"
            || aimed.kind() != "chosenTarget"
        {
            continue;
        }
        for (branch, otherwise) in [("then", "else"), ("else", "then")] {
            let alone = !node
                .get(otherwise)
                .walk()
                .iter()
                .any(|x| x.kind() == "putCounters");
            for x in node.get(branch).walk() {
                let on = x.get("permanent");
                if x.kind() == "putCounters"
                    && on.kind() == "chosenTarget"
                    && text_of(on.get("id")) == text_of(aimed.get("id"))
                {
                    out.insert(
                        x.ident(),
                        (condition.get("where").clone(), branch == "then", alone),
                    );
                }
            }
        }
    }
    out
}

/// Guards for a condition holding and for it not holding: a count of events this turn the net keeps (`events_this_turn`),
/// or morbid ("a creature died this turn", any player's: `creaturesDied`); None for a condition it does not read.
pub fn condition_guards(condition: &Ir, side: Sym) -> Option<(Vec<Guard>, Vec<Guard>)> {
    if !condition.is_map() {
        return None;
    }
    if let Some((place, from)) = events_this_turn(condition, side) {
        return Some((
            vec![Guard::ge(place, constant(from))],
            vec![Guard::le(place, constant(from - 1.0))],
        ));
    }
    let (left, right, op) = (
        condition.get("left"),
        condition.get("right"),
        condition.get("operator").text(),
    );
    let where_ = left.get("where");
    if condition.kind() != "compare"
        || !matches!(op, ">=" | ">")
        || left.kind() != "countEventsThisTurn"
        || left.get("event").text() != "permanentDied"
        || left.get("player").truthy()
        || right.kind() != "integer"
        || where_.kind() != "cardTypeContains"
        || where_.get("value").text() != "Creature"
    {
        return None;
    }
    let from = number(right.get("value")) + if op == ">" { 1.0 } else { 0.0 };
    let theirs = [(-1.0, sym!("creaturesDied:{}", other(side)), false)];
    let place = sym!("creaturesDied:{side}");
    Some((
        vec![Guard::ge(place, lin(from, theirs, -BIG_GUARD))],
        vec![Guard::le(place, lin(from - 1.0, theirs, -BIG_GUARD))],
    ))
}

/// A permanent something taps: a land, or a card with a {T} cost or that enters tapped.
pub fn can_be_tapped(definition: &Ir) -> bool {
    is_type(definition, "Land".into())
        || definition.get("rules").walk().iter().any(|node| {
            node.kind() == "tap" || node.kind() == "setEnteringState" && node.get("tapped").truthy()
        })
}

impl Builder {
    /// A cast whose kicker sacrifices a permanent (CR 702.33a, 601.2h): one variant per permanent of its caster's the
    /// kicker's filter accepts (a creature dies, its death triggers fire, `zone_change_signals`); none there, no kicked
    /// cast. Any other cast as it is.
    pub fn kicker_sacrifices(
        &mut self,
        t: &Transition,
        side: Sym,
        name: Sym,
        kicker: Option<(Sym, bool, &Ir)>,
    ) -> Vec<Transition> {
        let Some((_, _, where_)) = kicker.filter(|kicker| kicker.1) else {
            return vec![t.clone()];
        };
        let mut out = if creatures_may_match(where_) {
            self.own_sacrifices(t, side, name, where_, false, false)
        } else {
            vec![]
        };
        let mut paid = t.clone();
        paid.inputs.push((sym!("perms:{side}"), one()));
        out.extend(self.own_card_sacrifices(&paid, side, name, where_, false));
        for made in &mut out {
            made.tell("kicked", true);
        }
        out
    }

    /// A proliferate request resolves at once: one more poison counter on each opponent who has one, one more +1/+1 counter
    /// on each of its controller's creature kinds that have one, one more -1/-1 counter on each of the opponent's that have
    /// one, and one more counter of each kind a cost of its controller's removes (`spent_counters`) on each of their
    /// permanents' counter places that have one. A deliberate under-approximation: the player chooses any subset (CR
    /// 701.27a); this is the subset that helps them, never a counter that hurts them, so a proof that uses it holds.
    pub fn proliferates(&mut self) {
        for side in self.net.players.clone() {
            let request = sym!("prolif:{side}");
            if !self.net.has(request) {
                continue;
            }
            let foe = other(side);
            let some = |place: Sym| least(one(), tok(place));
            let poison = sym!("poison:{foe}");
            let mut outputs: Arcs = vec![(poison, some(poison))];
            for ((q, kind), _) in self.sorted_kinds() {
                let (plus, minus) = (sym!("ctr:{q}:{kind}"), sym!("mctr:{q}:{kind}"));
                let bonus = [sym!("boost:{q}:{kind}"), sym!("tough:{q}:{kind}")];
                if q == side && self.net.has(plus) {
                    outputs.push((plus, some(plus)));
                    outputs.extend(bonus.map(|place| (place, some(plus))));
                }
                if q == foe && self.net.has(minus) {
                    let down = lin(0.0, [(-1.0, minus, false)], -1.0); // -1 while it has one
                    outputs.push((minus, some(minus)));
                    outputs.extend(bonus.map(|place| (place, down)));
                }
            }
            let front = format!("pctr:{side}:");
            let mut spent: Vec<Sym> = self
                .spent_counters
                .iter()
                .filter(|p| p.starts_with(&front))
                .copied()
                .collect();
            spent.sort();
            outputs.extend(spent.into_iter().map(|place| (place, some(place))));
            self.net.add(Transition {
                inputs: vec![(request, one())],
                outputs,
                urgent: true,
                provenance: ir!({"path": "proliferate"}),
                ..Transition::new(
                    sym!("proliferate:{side}"),
                    "trigger",
                    Some(side),
                    None,
                    sym!("{side} proliferates"),
                )
            });
        }
    }

    /// Counters put by the effects (`counter_variants_of`); counters put in the branches of a `conditional` ("put a +1/+1
    /// counter; if a creature died this turn, three instead") come from the branch that applies, not both: a case where its
    /// condition holds (guarded) with the `then` counters, and one where it does not with the `else` counters. A condition
    /// the net cannot read leaves both cases open, one of them to be chosen.
    pub fn counter_variants(&mut self, base: &Transition, side: Sym, rule: &Ir) -> Vec<Transition> {
        let puts = |branch: &Ir| {
            branch
                .walk()
                .into_iter()
                .filter(|x| x.kind() == "putCounters")
                .cloned()
                .collect::<Vec<Ir>>()
        };
        // counters in both branches: one or the other ("... instead"); counters in one branch only (an empty `else`) keep
        // the move as it was
        let conditionals: Vec<&Ir> = rule
            .get("effects")
            .walk()
            .into_iter()
            .filter(|e| {
                e.kind() == "conditional"
                    && ["then", "else"]
                        .iter()
                        .all(|branch| !puts(e.get(branch)).is_empty())
            })
            .collect();
        if conditionals.is_empty() {
            return self.counter_variants_of(base, side, rule, &Set::default());
        }
        let mut out: Vec<Transition> = Vec::new();
        for case in 0..1_usize << conditionals.len() {
            // `product(("then", "else"), repeat=n)`: the last one changes first
            let choice: Vec<bool> = (0..conditionals.len())
                .rev()
                .map(|bit| case >> bit & 1 == 0)
                .collect();
            let mut skip: Set<usize> = Set::default();
            let mut made = base.clone();
            for (then, conditional) in choice.iter().zip(&conditionals) {
                let condition = conditional.get("condition");
                match condition_guards(condition, side) {
                    None => self.said(sym!(
                        "conditionalCounters:{}",
                        condition.get("kind").py_str()
                    )),
                    Some(read) => made.guards.extend(if *then { read.0 } else { read.1 }),
                }
                let dropped = puts(conditional.get(if *then { "else" } else { "then" }));
                skip.extend(dropped.iter().map(Ir::ident));
                for x in dropped {
                    // the side's counter count the walker gave the branch left out
                    let k = number(x.get("count").get("value"));
                    drop_first(&mut made.outputs, |a| {
                        a.0.starts_with("counters:") && a.1.constant() == Some(k)
                    });
                }
            }
            let names: Vec<&str> = choice
                .iter()
                .map(|then| if *then { "then" } else { "else" })
                .collect();
            made.id = sym!("{}:{}", base.id, names.join("."));
            out.extend(self.counter_variants_of(&made, side, rule, &skip));
        }
        out
    }

    /// +1/+1 or -1/-1 counters put on a target creature, or on a creature chosen as the effect resolves
    /// (`choosePermanents`, at any depth of the effects): one variant per creature kind the filter accepts (either side
    /// unless the filter names a controller), whose lasting `boost` and `tough` change by the count, in place of the side's
    /// counter count. A choice of the creature with the least (or most) toughness or power (bolster) is guarded: no creature
    /// of another kind beats the chosen one on the battlefield.
    ///
    /// Counters on a target keep its decision (`countersTarget`, with the side and the count): another effect on the same
    /// target (a fight) takes the same creature. Counters under a condition on that target ("if it is legendary",
    /// `target_conditions`) go only on the kinds that meet it; a variant without them (`uncountered`: the kinds that got
    /// them) is the target that does not.
    pub fn counter_variants_of(
        &mut self,
        base: &Transition,
        side: Sym,
        rule: &Ir,
        skip: &Set<usize>,
    ) -> Vec<Transition> {
        let decisions = decisions_of(rule);
        let effects = rule.get("effects");
        let chosen: Map<Sym, &Ir> = effects
            .walk()
            .into_iter()
            .filter(|e| e.kind() == "choosePermanents")
            .map(|e| (text_of(e.get("id")), e))
            .collect();
        let conditions = target_conditions(effects);
        let mut out = vec![base.clone()];
        for effect in effects.walk() {
            let counter = effect.get("counter").text();
            let sized = matches!(counter, "+1/+1" | "-1/-1");
            // (a keyword counter goes with the sized ones put on the same target)
            let keyword = keyword_on_target(effect).filter(|(target, _)| {
                !effects.walk().into_iter().any(|e| {
                    e.kind() == "putCounters"
                        && matches!(e.get("counter").text(), "+1/+1" | "-1/-1")
                        && e.get("permanent").get("id").sym() == Some(*target)
                })
            });
            if effect.kind() != "putCounters"
                || !sized && keyword.is_none()
                || skip.contains(&effect.ident())
                || army_counters(effect)
                || bends_earth(effect)
            {
                continue;
            }
            let (target, count) = (effect.get("permanent"), effect.get("count"));
            let sign = if counter == "+1/+1" { 1.0 } else { -1.0 };
            let fixed = count.kind() == "integer";
            if target.kind() == "eachPermanent" && fixed {
                let n = number(count.get("value"));
                let cases = self.plus_cases(&[side, other(side)]);
                let mut each_way: Vec<Transition> = Vec::new();
                for t in &out {
                    for (suffix, extra, guards) in &cases {
                        let extra = extra.iter().map(|(q, k)| (*q, sign * k)).collect();
                        let mut each = self.each_counters(t, side, target, sign * n, Some(&extra));
                        each.id = sym!("{}{suffix}", each.id);
                        each.guards.extend(guards);
                        each_way.push(each);
                    }
                }
                out = each_way;
                continue;
            }
            let decision = match target.kind() {
                "chosenTarget" => decisions.get(&text_of(target.get("id"))),
                "decisionResult" => chosen.get(&text_of(target.get("decisionId"))),
                _ => None,
            };
            let Some(decision) = decision.filter(|_| fixed) else {
                continue;
            };
            let amount = if sized {
                number(count.get("value")) * sign
            } else {
                0.0
            };
            let candidates = decision.get("candidates");
            let sides = if candidates.get("controller").truthy() {
                vec![side]
            } else {
                vec![side, other(side)]
            };
            let aimed = (target.kind() == "chosenTarget").then(|| text_of(target.get("id")));
            let beside: Vec<(Sym, f64)> = effects
                .walk()
                .into_iter()
                .filter(|e| aimed.is_some() && keyword_on_target(e).map(|k| k.0) == aimed)
                .map(|e| {
                    (
                        e.get("counter").text().into(),
                        number(e.get("count").get("value")),
                    )
                })
                .collect();
            // a keyword the same target gains (`expand_grant`): one creature gets both
            let gains: Vec<Sym> = effects
                .walk()
                .into_iter()
                .filter(|e| {
                    let object = e.get("object");
                    e.kind() == "grantKeyword"
                        && object.kind() == "chosenTarget"
                        && Some(text_of(object.get("id"))) == aimed
                })
                .map(|e| text_of(e.get("keyword")))
                .collect();
            let condition = aimed.and_then(|_| conditions.get(&effect.ident()));
            let mut variants: Vec<Transition> = Vec::new();
            for t in &out {
                self.granted = self.granted_at(t).filter(|_| !gains.is_empty());
                self.ungranted = match self.granted {
                    Some(_) => vec![],
                    None => gains.clone(),
                };
                let kept = if sized {
                    uncounted(&t.outputs)
                } else {
                    t.outputs.clone()
                };
                let mut countered: Set<Sym> = Set::default();
                for (suffix, extra, plus) in self.plus_cases(&sides) {
                    variants.extend(self.counters_on_kinds(
                        t,
                        &kept,
                        &sides,
                        suffix,
                        &extra,
                        &plus,
                        candidates,
                        amount,
                        &beside,
                        aimed,
                        condition,
                        &mut countered,
                    ));
                }
                if condition.is_some_and(|c| c.2) {
                    // the target does not meet the condition: no counters, on any other kind
                    let mut unmet = Transition {
                        id: sym!("{}#unmet", t.id),
                        outputs: kept,
                        ..t.clone()
                    };
                    let mut countered: Vec<Sym> = countered.into_iter().collect();
                    countered.sort();
                    unmet.tell("countersTarget", aimed);
                    unmet.tell("uncountered", Ir::list(countered));
                    variants.push(unmet);
                }
            }
            self.ungranted.clear();
            self.granted = None;
            if !variants.is_empty() {
                out = variants;
            }
        }
        // a regeneration shield on the same move's target (they share the target's variants)
        out.iter()
            .flat_map(|t| self.shield_variants(t, side, rule))
            .collect()
    }

    /// `counter_variants_of`'s variants of `t` for one bonus case: one per kind and zone of the creatures that may take the
    /// counters (`countered` gets each kind, `side:kind`).
    #[allow(clippy::too_many_arguments)]
    pub fn counters_on_kinds(
        &mut self,
        t: &Transition,
        kept: &[(Sym, Expr)],
        sides: &[Sym],
        suffix: Sym,
        extra: &Map<Sym, f64>,
        plus: &[Guard],
        candidates: &Ir,
        amount: f64,
        beside: &[(Sym, f64)],
        aimed: Option<Sym>,
        condition: Option<&OnTarget>,
        countered: &mut Set<Sym>,
    ) -> Vec<Transition> {
        // "target attacking creature": where those are
        let fighting = combat_zones(candidates.get("where"));
        let where_ = &without_combat(candidates.get("where"));
        let zones: Vec<&str> = BATTLEFIELD_ZONES
            .into_iter()
            .filter(|zone| match &fighting {
                Some(fighting) => fighting.contains(&Sym::new(zone)),
                None => IDLE_ZONES.contains(zone),
            })
            .collect();
        // where the creature is that this move gives a keyword, when it is the same target (`expand_grant`)
        let granted = self.granted.map(parts);
        let zones = match granted {
            Some((zone, _, _))
                if fighting
                    .as_ref()
                    .is_none_or(|f| f.contains(&Sym::new(zone))) =>
            {
                vec![zone]
            }
            Some(_) => vec![],
            None => zones,
        };
        let mut variants: Vec<Transition> = Vec::new();
        for ((q, kind), info) in self.sorted_kinds() {
            if !sides.contains(&q) || UNKNOWN_KINDS.contains(&kind.as_str()) {
                continue;
            }
            if granted.is_some_and(|(_, side, to)| (side, to) != (q.as_str(), kind.as_str())) {
                continue; // (the target is the creature that gets the keyword)
            }
            let lacks = |keyword: &&Sym| !has_keyword(&info.keywords, keyword);
            if let Some(keyword) = self.ungranted.iter().find(lacks).copied() {
                // it would have got the keyword too: that variant does both. Where a grant is not read so, it is said
                if Some(q) != t.side
                    || matches!(keyword.as_str(), "haste" | "cantBlock" | "indestructible")
                {
                    self.said(sym!("grant:{keyword}BesideCounters"));
                } else if !info.blank {
                    continue;
                }
            }
            let definition = self.definition_of(q, kind, &info);
            if where_.truthy() && !definition.is_null() && !self.kind_accepts(Some(&definition), &info, where_)
                // the condition on the target ("if it is legendary") does not hold for it
                || condition.is_some_and(|c| self.kind_accepts(known(&definition), &info, &c.0) != c.1)
                || candidates.get("excludeSource").truthy() && info.card == t.card
            {
                continue;
            }
            let extreme = self.extremum_guards(q, kind, candidates);
            if extra.iter().any(|(s, more)| *s != q && *more != 0.0) {
                continue; // a bonus case of the other side: the same as its own case 0
            }
            let more = extra.get(&q).copied().unwrap_or(0.0);
            let placed = amount + if amount > 0.0 { more } else { -more };
            if placed < 0.0 {
                self.shrunk.insert((q, kind)); // -1/-1 counters may leave it no toughness
            }
            countered.insert(sym!("{q}:{kind}"));
            let own = sym!("ctrPlus:{q}");
            let held = sym!("{}:{q}:{kind}", if placed > 0.0 { "ctr" } else { "mctr" });
            for zone in &zones {
                if amount != 0.0 {
                    self.net.place(held, "rule", Some(q));
                }
                let mut there = variant(
                    t,
                    sym!("{}#{q}:{kind}{}{suffix}", t.id, at_zone(zone)),
                    sym!("{}, counters on {kind}", t.label),
                );
                if granted.is_none() {
                    there.reads.push((sym!("{zone}:{q}:{kind}"), one()));
                }
                there
                    .guards
                    .extend(extreme.iter().chain(plus.iter().filter(|g| g.place == own)));
                there.outputs = kept.to_vec();
                if amount != 0.0 {
                    there.outputs.extend([
                        (sym!("boost:{q}:{kind}"), carried_const(placed)),
                        (sym!("tough:{q}:{kind}"), carried_const(placed)),
                        (held, constant(if placed > 0.0 { placed } else { -placed })),
                    ]);
                }
                for (counter, n) in beside {
                    let own = sym!("pctr:{q}:{}:{counter}", info.card.unwrap_or(kind));
                    let own = self.net.place(own, "counter", Some(q));
                    there.outputs.push((own, constant(*n)));
                }
                there.tell("counters", kind);
                if let Some(aimed) = aimed {
                    there.tell("countersTarget", aimed);
                    there.tell("countersSide", q);
                    there.tell("countersPlaced", placed);
                }
                variants.push(there);
            }
        }
        variants
    }

    /// A regeneration shield on a target creature (`installRegenerationShield`, CR 701.15): one variant per creature kind
    /// the filter accepts, in any battlefield zone, that adds a shield to the kind (`shield:{side}:{kind}`, gone at
    /// cleanup). The next destruction of a creature of that kind uses it up instead (`regenerations`).
    pub fn shield_variants(&mut self, base: &Transition, side: Sym, rule: &Ir) -> Vec<Transition> {
        let decisions = decisions_of(rule);
        let mut out = vec![base.clone()];
        for effect in rule
            .get("effects")
            .walk()
            .into_iter()
            .filter(|e| e.kind() == "installRegenerationShield")
        {
            let target = effect.get("object");
            let decision = if target.kind() == "chosenTarget" {
                decisions.get(&text_of(target.get("id")))
            } else {
                None
            };
            let Some(decision) = decision else {
                self.said(sym!("regeneration:{}", target.get("kind").py_str()));
                continue;
            };
            let candidates = decision.get("candidates");
            let where_ = candidates.get("where");
            let sides = if candidates.get("controller").truthy() {
                vec![side]
            } else {
                vec![side, other(side)]
            };
            let mut variants: Vec<Transition> = Vec::new();
            for t in &out {
                for ((q, kind), info) in self.sorted_kinds() {
                    let definition = self.definition_of(q, kind, &info);
                    if !sides.contains(&q)
                        || UNKNOWN_KINDS.contains(&kind.as_str())
                        || where_.truthy()
                            && !definition.is_null()
                            && !self.kind_accepts(Some(&definition), &info, where_)
                    {
                        continue;
                    }
                    let shield =
                        self.net
                            .place_as(sym!("shield:{q}:{kind}"), "rule", Some(q), "", false);
                    for zone in BATTLEFIELD_ZONES {
                        let mut there = Transition {
                            id: sym!("{}#shield:{q}:{kind}{}", t.id, at_zone(zone)),
                            label: sym!("{}, regenerating {kind}", t.label),
                            ..t.clone()
                        };
                        there.reads.push((sym!("{zone}:{q}:{kind}"), one()));
                        there.outputs.push((shield, one()));
                        there.tell("shield", kind);
                        variants.push(there);
                    }
                }
            }
            if !variants.is_empty() {
                out = variants;
            }
        }
        out
    }

    /// Counters put on each creature a filter accepts (CR 122.1): each creature kind of the players named gets them on its
    /// lasting `boost` and `tough`, as the creatures there now are the ones affected (none for a kind with no creature on
    /// the battlefield), in place of the side's counter count.
    pub fn each_counters(
        &mut self,
        t: &Transition,
        side: Sym,
        target: &Ir,
        amount: f64,
        extra: Option<&Map<Sym, f64>>,
    ) -> Transition {
        let sides = match target.get("player").kind() {
            "controllerOf" | "you" => vec![side],
            "opponentsOf" | "opponent" => vec![other(side)],
            _ => vec![side, other(side)],
        };
        let where_ = target.get("where");
        let mut out = Transition {
            outputs: uncounted(&t.outputs),
            ..t.clone()
        };
        for ((q, kind), info) in self.sorted_kinds() {
            let definition = self.definition_of(q, kind, &info);
            if !sides.contains(&q)
                || UNKNOWN_KINDS.contains(&kind.as_str())
                || where_.truthy() && !definition.is_null() && !self.matches(&definition, where_)
            {
                continue;
            }
            // amount while the kind is on the battlefield, else 0: max(amount, amount * creatures) for a malus, min(amount,
            // amount * creatures) for a bonus
            let placed = amount
                + extra
                    .and_then(|extra| extra.get(&q))
                    .copied()
                    .unwrap_or(0.0); // "plus N" (`plus_cases`)
            if placed < 0.0 {
                self.shrunk.insert((q, kind)); // a malus that lasts: it may leave the kind no toughness
            }
            let terms = BATTLEFIELD_ZONES.map(|zone| (placed, sym!("{zone}:{q}:{kind}"), false));
            let there = if placed < 0.0 {
                lin(0.0, terms, placed)
            } else {
                least(constant(placed), lin(0.0, terms, 0.0))
            };
            out.outputs.extend([
                (sym!("boost:{q}:{kind}"), there),
                (sym!("tough:{q}:{kind}"), there),
            ]);
        }
        out
    }

    /// For a choice of the creature with the least (or most) toughness or power: no creature of another kind on the
    /// battlefield beats `kind` (a tie leaves the choice open). Each guard bounds a place of the other kind by BIG when it
    /// does not beat `kind`, by 0 when it does.
    pub fn extremum_guards(&mut self, side: Sym, kind: Sym, candidates: &Ir) -> Vec<Guard> {
        let extremum = candidates.get("extremum");
        if !extremum.truthy() {
            return vec![];
        }
        let measure: Option<fn(Sym, Sym, &Kind) -> Expr> = match extremum.get("property").text() {
            "toughness" => Some(toughness_of),
            "power" => Some(power_of),
            _ => None,
        };
        let direction = extremum.get("direction").text();
        let Some(measure) = measure.filter(|_| matches!(direction, "least" | "most")) else {
            self.said(sym!("extremum:{}", extremum.get("property").py_str()));
            return vec![];
        };
        const BIG: f64 = 1e6;
        let mine = measure(side, kind, &self.net.kinds[&(side, kind)])
            .as_lin()
            .expect("a sum");
        let mut guards: Vec<Guard> = Vec::new();
        for ((q, other_kind), info) in self.sorted_kinds() {
            if q != side || other_kind == kind {
                continue;
            }
            let theirs = measure(side, other_kind, &info).as_lin().expect("a sum");
            // least: theirs - mine + 1 > 0 when it does not beat mine; most: mine - theirs + 1
            let (high, low) = if direction == "least" {
                (theirs, mine)
            } else {
                (mine, theirs)
            };
            let terms = high
                .terms
                .iter()
                .map(|t| Term {
                    coef: BIG * t.coef,
                    ..*t
                })
                .chain(low.terms.iter().map(|t| Term {
                    coef: -BIG * t.coef,
                    ..*t
                }));
            let margin = least(
                constant(BIG),
                lin(BIG * (high.constant - low.constant + 1.0), terms, 0.0),
            );
            guards.extend(
                BATTLEFIELD_ZONES.map(|zone| Guard::le(sym!("{zone}:{side}:{other_kind}"), margin)),
            );
        }
        guards
    }

    /// A cost that discards a card the controller chooses from their hand: one activation per card of mine the choice's
    /// filter accepts, which goes from my hand to my graveyard by name (the count arcs come from `costs`).
    pub fn discard_variants(&self, base: &Transition, side: Sym, rule: &Ir) -> Vec<Transition> {
        let decisions = decisions_of(rule);
        let mut out = vec![base.clone()];
        for cost in rule
            .get("costs")
            .items()
            .iter()
            .filter(|c| c.kind() == "discardCard")
        {
            let chosen = cost.get("card");
            let decision = if chosen.kind() == "chosenObject" {
                decisions.get(&text_of(chosen.get("id")))
            } else {
                None
            };
            let Some(decision) = decision.filter(|_| rule.get("activationZone").text() != "hand")
            else {
                continue;
            };
            let where_ = decision.get("candidates").get("where");
            let mut variants: Vec<Transition> = Vec::new();
            for t in &out {
                for (card, _) in self
                    .sorted_definitions(side)
                    .iter()
                    .filter(|(_, d)| !where_.truthy() || self.matches(d, where_))
                {
                    let mut paid = variant(
                        t,
                        sym!("{}-{card}", t.id),
                        sym!("{}, discarding {card}", t.label),
                    );
                    paid.pays(
                        &[(sym!("hand:{side}:{card}"), one())],
                        &[(sym!("gy:{side}:{card}"), one())],
                    );
                    paid.tell("discards", *card);
                    variants.push(paid);
                }
            }
            if !variants.is_empty() {
                out = variants;
            }
        }
        out
    }

    /// The cards of a hand or a graveyard an ability's cost takes: discarded, then exiled.
    pub fn card_variants(&mut self, base: &Transition, side: Sym, rule: &Ir) -> Vec<Transition> {
        self.discard_variants(base, side, rule)
            .iter()
            .flat_map(|t| self.exile_variants(t, side, rule))
            .collect()
    }

    /// A cost that exiles cards its controller chooses from their hand, or the cards of a filter from their graveyard: one
    /// activation per choice of cards, by name. Of three cards or more only how many leave is read. (Any cards of the
    /// graveyard: `any_exiled`.)
    fn exile_variants(&mut self, base: &Transition, side: Sym, rule: &Ir) -> Vec<Transition> {
        let mut out = vec![base.clone()];
        for cost in rule.get("costs").items() {
            if any_exiled(rule, cost).is_some() {
                continue;
            }
            let Some((zone, count, where_)) = exiled_cards(rule, cost) else {
                continue;
            };
            let all = constant(count as f64);
            self.net.place(sym!("exile:{side}"), "zone", Some(side));
            let mut names: Vec<Sym> = vec![];
            if count <= 2 {
                names = self
                    .sorted_definitions(side)
                    .iter()
                    .filter(|(card, d)| {
                        !self.is_piece(side, *card)
                            && (!where_.truthy() || self.matches(d, &where_))
                    })
                    .map(|(card, _)| *card)
                    .collect();
            } else {
                self.said("cost:exileCards:unnamed");
            }
            let choices = if count <= 2 {
                picks(&names, count, true)
            } else {
                vec![vec![]]
            };
            let mut variants: Vec<Transition> = Vec::new();
            for t in &out {
                for choice in &choices {
                    let named = joined(choice, "+");
                    let mut paid = variant(
                        t,
                        sym!("{}-exile:{named}", t.id),
                        sym!("{}, exiling {named}", t.label),
                    );
                    let mut taken: Arcs = vec![(sym!("{zone}:{side}"), all)];
                    for (card, n) in tallied(choice.iter().copied()) {
                        let place = sym!("{zone}:{side}:{card}");
                        self.net.place(place, "card", Some(side));
                        taken.push((place, constant(n as f64)));
                    }
                    paid.pays(&taken, &[(sym!("exile:{side}"), all)]);
                    paid.tell("exiles", Ir::list(choice.iter().copied()));
                    variants.push(paid);
                }
            }
            out = variants; // (no such card in the deck: the cost cannot be paid)
        }
        out
    }

    /// A cost that sacrifices another permanent the controller chooses: one activation per permanent of mine the choice's
    /// filter accepts, a creature kind (it dies) or a noncreature card.
    pub fn sacrifice_variants(
        &mut self,
        base: &Transition,
        side: Sym,
        name: Sym,
        rule: &Ir,
    ) -> Vec<Transition> {
        let decisions = decisions_of(rule);
        let mut out = vec![base.clone()];
        for cost in rule
            .get("costs")
            .items()
            .iter()
            .filter(|c| c.kind() == "sacrificePermanent")
        {
            let chosen = cost.get("permanent");
            let decision = if chosen.kind() == "chosenObject" {
                decision_of(&decisions, chosen.get("id"))
            } else {
                None
            };
            let Some(decision) = decision else { continue };
            let candidates = decision.get("candidates");
            let (where_, excluded) = (
                candidates.get("where"),
                candidates.get("excludeSource").truthy(),
            );
            let effect = chosen.get("id").text() == GIVEN_UP;
            let variants: Vec<Transition> = out
                .iter()
                .flat_map(|t| {
                    let mut made = self.cost_sacrifices(t, side, name, where_, excluded);
                    if effect {
                        // ("sacrifice a creature. When you do, ...": done as the ability resolves, no part of its cost)
                        made.iter_mut().for_each(|m| m.paid = t.paid.clone());
                    }
                    made
                })
                .collect();
            if variants.is_empty() && !self.creature_pays(side, where_) {
                self.said("cost:sacrificeAnother:notCreature");
                continue;
            }
            out = variants;
        }
        // two sacrifices of the same choice: A then B is B then A
        let mut seen = Set::default();
        out.retain(|t| seen.insert(move_key(t)));
        out
    }

    /// A cost that returns a permanent its controller chooses to its owner's hand ("return a Forest you control to its
    /// owner's hand"): one activation per permanent of theirs the filter accepts, a creature kind or another card, untapped
    /// or tapped, which leaves play for the hand (a token ceases to exist, CR 111.7). None there, no activation.
    pub fn return_variants(&mut self, base: &Transition, side: Sym, rule: &Ir) -> Vec<Transition> {
        let decisions = decisions_of(rule);
        let mut out = vec![base.clone()];
        for cost in rule
            .get("costs")
            .items()
            .iter()
            .filter(|c| c.kind() == "returnPermanentToOwnersHand")
        {
            let Some(decision) = decision_of(&decisions, cost.get("permanent").get("id")) else {
                continue;
            };
            let candidates = decision.get("candidates");
            let left_out = base
                .card
                .filter(|_| candidates.get("excludeSource").truthy());
            out = out
                .iter()
                .flat_map(|t| self.returned_as_cost(t, side, candidates.get("where"), left_out))
                .collect();
        }
        // of equal moves the first one, at the place of the last
        let mut each = Map::default();
        for t in out.into_iter().rev() {
            each.insert(move_key(&t), t);
        }
        each.into_values().rev().collect()
    }

    /// The cards that are no creature, instant or sorcery a filter accepts: (card, its type counts, whether it is a token).
    pub fn other_permanents(
        &self,
        side: Sym,
        where_: &Ir,
        left_out: Option<Sym>,
    ) -> Vec<(Sym, Arcs, bool)> {
        self.sorted_definitions(side)
            .iter()
            .filter(|(card, definition)| {
                !["Creature", "Instant", "Sorcery"]
                    .iter()
                    .any(|each| is_type(definition, (*each).into()))
                    && Some(*card) != left_out
                    && (!where_.truthy() || self.matches(definition, where_))
            })
            .map(|(card, definition)| {
                let token = self.is_piece(side, *card) && self.returned(side, *card).is_none()
                    || str_or(definition.get("typeLine")).contains("Token");
                (*card, type_counts(side, definition), token)
            })
            .collect()
    }

    /// `t` with one permanent of `side`'s the filter accepts returned to its owner's hand.
    pub fn returned_as_cost(
        &self,
        t: &Transition,
        side: Sym,
        where_: &Ir,
        left_out: Option<Sym>,
    ) -> Vec<Transition> {
        self.given_as_cost(t, side, where_, left_out, false)
    }
    /// `returned_as_cost`, or (`exiled`) the same with the permanent exiled.
    pub fn given_as_cost(
        &self,
        t: &Transition,
        side: Sym,
        where_: &Ir,
        left_out: Option<Sym>,
        exiled: bool,
    ) -> Vec<Transition> {
        let mut ways: Vec<(Sym, &str, Arcs, Arcs)> = Vec::new();
        let back = |owner: Sym, card: Sym, token: bool| -> Arcs {
            if exiled {
                // (a token goes there and ceases to exist: none more, but it did not die)
                vec![(
                    sym!("exile:{owner}"),
                    constant(if token { 0.0 } else { 1.0 }),
                )]
            } else {
                gone_to("hand", owner, card, token)
            }
        };
        for ((q, kind), info) in self.sorted_kinds() {
            if q != side
                || UNKNOWN_KINDS.contains(&kind.as_str())
                || left_out.is_some() && info.card == left_out
                || where_.truthy()
                    && !self.kind_accepts(known(&self.definition_of(q, kind, &info)), &info, where_)
            {
                continue;
            }
            for zone in SACRIFICE_ZONES {
                let taken = std::iter::once((sym!("{zone}:{side}:{kind}"), one()))
                    .chain(dies(side))
                    .collect();
                ways.push((
                    kind,
                    zone,
                    taken,
                    back(owner_of(q, kind), card_of(&info, kind), info.token),
                ));
            }
        }
        for (card, counts, token) in self.other_permanents(side, where_, left_out) {
            for zone in ["bf", "tapped"] {
                let place = sym!("{zone}:{side}:{card}");
                if self.net.has(place) {
                    let taken = [(place, one()), (sym!("perms:{side}"), one())]
                        .into_iter()
                        .chain(counts.iter().copied())
                        .collect();
                    let whole = self.returned(side, card).unwrap_or(card);
                    ways.push((card, zone, taken, back(side, whole, token)));
                }
            }
        }
        ways.into_iter()
            .map(|(kind, zone, taken, back)| {
                let (tag, verb, told) = if exiled {
                    ("~exiling:", "exiling", "exilesCost")
                } else {
                    (RETURNING, "returning", "returnsCost")
                };
                let mut paid = Transition {
                    id: sym!("{}{tag}{kind}{}", t.id, at_zone(zone)),
                    label: sym!("{}, {verb} {kind}", t.label),
                    ..t.clone()
                };
                paid.pays(&taken, &back);
                paid.tell(told, kind);
                paid
            })
            .collect()
    }

    /// "Target players each lose N life and sacrifice a creature" (`forEachPlayer` over the chosen target players, its
    /// effects performed by each): one move aimed at the opponent and one at both players (aiming at its controller alone is
    /// left out). Each player aimed at loses the life and sacrifices a creature: the controller one of its choice (a variant
    /// per kind; none when it has none); the opponent one of theirs, a pending `edict:` the opponent's urgent moves settle
    /// (`edicts`). The walker reads those effects as the controller's: their arcs are replaced.
    pub fn each_target_player(
        &mut self,
        t: &Transition,
        side: Sym,
        name: Sym,
        rule: &Ir,
    ) -> Vec<Transition> {
        let (mut loss, mut sacrifices, mut where_) = (0.0, 0, Ir::Null);
        for each in rule.get("effects").items() {
            if each.kind() != "forEachPlayer" || each.get("players").kind() != "chosenTargets" {
                continue;
            }
            for node in each.get("effects").walk() {
                let performer = node.get("performer");
                if performer.kind() != "boundValue" || performer.get("id") != each.get("bind") {
                    continue;
                }
                if node.kind() == "loseLife" {
                    loss += self
                        .quantity(node.get("amount"), side)
                        .constant()
                        .unwrap_or(0.0);
                } else if node.kind() == "sacrificePermanents" {
                    let count = number(node.get("count").get("value")) as i64;
                    sacrifices += if count == 0 { 1 } else { count };
                    where_ = node.get("where").clone();
                }
            }
        }
        if loss == 0.0 && sacrifices == 0 {
            return vec![t.clone()];
        }
        let foe = other(side);
        let mut base = t.outputs.clone();
        if loss != 0.0 {
            let lost = [side, foe].map(|q| sym!("lifeLost:{q}"));
            drop_first(&mut base, |a| {
                lost.contains(&a.0) && a.1.constant() == Some(loss)
            });
        }
        // the walker's count of the controller's sacrifice: the controller's own sacrifice takes it in its place
        // (`own_sacrifices`), a move that does not aim at the controller drops it
        let mut unaimed = t.inputs.clone();
        let counts = [sym!("creatures:{side}"), sym!("perms:{side}")];
        for _ in 0..sacrifices {
            drop_first(&mut unaimed, |a| counts.contains(&a.0));
        }
        let mut out: Vec<Transition> = Vec::new();
        for aimed in [vec![foe], vec![side, foe]] {
            let both = aimed.len() == 2;
            let tag = if both { "each" } else { "opponent" };
            let mut case = Transition {
                id: sym!("{}@{tag}", t.id),
                label: sym!("{}, aimed at {tag}", t.label),
                inputs: if both {
                    t.inputs.clone()
                } else {
                    unaimed.clone()
                },
                outputs: base.clone(),
                ..t.clone()
            };
            if loss != 0.0 {
                case.outputs
                    .extend(aimed.iter().map(|q| (sym!("lifeLost:{q}"), constant(loss))));
            }
            case.tell("targetPlayers", Ir::list(aimed));
            if sacrifices != 0 {
                let owed = self.edict_place(foe, &where_);
                case.outputs.push((owed, constant(sacrifices as f64)));
            }
            if !both || sacrifices == 0 {
                out.push(case);
                continue;
            }
            for mut own in self.own_sacrifices(&case, side, name, &where_, false, true) {
                own.id = sym!(
                    "{}~{side}:{}",
                    case.id,
                    &own.id.as_str()[case.id.len() + 1..]
                );
                out.push(own);
            }
            // the controller has no creature: it sacrifices none
            case.id = sym!("{}~{side}:none", case.id);
            case.guards.push(none_in(sym!("creatures:{side}")));
            out.push(case);
        }
        out
    }

    /// "Target player sacrifices a creature" (CR 701.21a: the player chosen picks one of theirs, `target_player_edict`):
    /// aimed at the opponent, a pending `edict:` their urgent moves settle (`edicts`); aimed at its controller, when the
    /// target may be either player, a variant per creature kind of theirs it may sacrifice, and one when it has none.
    pub fn target_player_edict(
        &mut self,
        t: &Transition,
        side: Sym,
        name: Sym,
        rules: &[Ir],
    ) -> Vec<Transition> {
        let Some((where_, count, either)) = rules.iter().find_map(target_player_edict) else {
            return vec![t.clone()];
        };
        let foe = other(side);
        let owed = self.edict_place(foe, &where_);
        let mut theirs = t.clone();
        if either || !t.is("trigger") {
            theirs.id = sym!("{}>opponent", t.id);
            theirs.label = sym!("{}, aimed at the opponent", t.label);
        }
        theirs.outputs.push((owed, constant(count as f64)));
        theirs.tell("targetPlayer", "opponent");
        let mut out = vec![theirs];
        if !either {
            return out;
        }
        let mut mine = Transition {
            id: sym!("{}>me", t.id),
            label: sym!("{}, aimed at its controller", t.label),
            ..t.clone()
        };
        mine.tell("targetPlayer", "me");
        out.extend(self.own_sacrifices(&mine, side, name, &where_, false, true));
        mine.id = sym!("{}:none", mine.id);
        mine.guards.push(none_in(sym!("creatures:{side}")));
        out.push(mine);
        out
    }

    /// Where `side` owes the sacrifice of a permanent `where_` accepts: one place per filter.
    fn edict_place(&mut self, side: Sym, where_: &Ir) -> Sym {
        let mut place = sym!("edict:{side}");
        let mut n = 1;
        while self.edict_filters.get(&place).is_some_and(|w| w != where_) {
            n += 1;
            place = sym!("edict:{side}:{n}");
        }
        self.edict_filters.insert(place, where_.clone());
        place
    }

    /// A permanent a player owes to an opponent's "sacrifices a creature" (`edict_place`): which one is that player's
    /// choice, so these moves are not urgent, mine no more than the opponent's: a search weighs each of them
    /// (`WinShare::given_up`). One with nothing the filter accepts owes nothing.
    pub fn edicts(&mut self) {
        let mut filters: Vec<(Sym, Ir)> = self
            .edict_filters
            .iter()
            .map(|(place, where_)| (*place, where_.clone()))
            .collect();
        filters.sort_by(|a, b| a.0.cmp(&b.0));
        for (owed, where_) in filters {
            let side: Sym = owed.split(':').nth(1).expect("a player").into();
            let owed = self.net.place(owed, "rule", Some(side));
            let mut kinds: Vec<(Sym, Kind)> = self
                .sorted_kinds()
                .into_iter()
                .filter(|((q, _), _)| *q == side)
                .map(|((_, kind), info)| (kind, info))
                .collect();
            kinds.sort_by(|a, b| a.1.power.total_cmp(&b.1.power));
            for (kind, info) in kinds {
                let definition = self.definition_of(side, kind, &info);
                if where_.truthy()
                    && !definition.is_null()
                    && !self.kind_accepts(Some(&definition), &info, &where_)
                {
                    continue;
                }
                for zone in IDLE_ZONES.into_iter().chain(["atk"]) {
                    self.net.add(Transition {
                        inputs: [(owed, one()), (sym!("{zone}:{side}:{kind}"), one())]
                            .into_iter()
                            .chain(dies(side))
                            .collect(),
                        outputs: to_graveyard(side, kind, &info),
                        provenance: ir!({"card": kind, "edict": true, "owes": owed}),
                        ..Transition::new(
                            sym!("{owed}:{kind}{}", at_zone(zone)),
                            "sacrifice",
                            Some(side),
                            Some(kind),
                            sym!("{side} sacrifices {kind}"),
                        )
                    });
                }
            }
            // "a creature or planeswalker": what else the filter accepts
            let other = Transition {
                inputs: vec![(owed, one()), (sym!("perms:{side}"), one())],
                provenance: ir!({"edict": true, "owes": owed}),
                ..Transition::new(
                    owed,
                    "sacrifice",
                    Some(side),
                    None,
                    sym!("{side} sacrifices a permanent"),
                )
            };
            let mut none = vec![some_in(owed), none_in(sym!("creatures:{side}"))];
            for t in self.own_card_sacrifices(&other, side, "".into(), &where_, false) {
                if !where_.truthy() || !t.inputs.iter().all(|(p, _)| self.net.has(*p)) {
                    continue; // (no filter: a creature)
                }
                let held = t.inputs.iter().map(|(p, _)| *p);
                none.extend(
                    held.filter(|p| p.starts_with("bf:") || p.starts_with("tapped:"))
                        .map(none_in),
                );
                self.net.add(t);
            }
            self.net.add(Transition {
                urgent: true,
                guards: none,
                inputs: vec![(owed, tok(owed))],
                ..Transition::new(
                    sym!("{owed}:none"),
                    "clear",
                    Some(side),
                    None,
                    sym!("{side} has nothing to sacrifice"),
                )
            });
        }
    }

    /// Whether a cost's filter names creatures, or accepts a creature kind of `side`'s.
    pub fn creature_pays(&self, side: Sym, where_: &Ir) -> bool {
        types_in(where_).iter().any(|t| *t == "Creature")
            || self.net.kinds.iter().any(|((q, _), info)| {
                *q == side
                    && info.card.is_some_and(|card| {
                        !card.is_empty() && self.matches(&self.card_def(*q, card), where_)
                    })
            })
    }

    /// `t` with a cost that sacrifices a permanent of its controller's: one variant per permanent the filter accepts,
    /// creatures and noncreature cards alike.
    pub fn cost_sacrifices(
        &mut self,
        t: &Transition,
        side: Sym,
        name: Sym,
        where_: &Ir,
        exclude_source: bool,
    ) -> Vec<Transition> {
        let mut out = if self.creature_pays(side, where_) {
            self.own_sacrifices(t, side, name, where_, exclude_source, true)
        } else {
            vec![]
        };
        out.extend(self.own_card_sacrifices(t, side, name, where_, exclude_source));
        out
    }

    /// `t` sacrificing one noncreature permanent of its controller's ("sacrifice an artifact"): one variant per such card of
    /// theirs the filter accepts, untapped or tapped. It leaves the battlefield, with the counts of its types, for its
    /// owner's graveyard (a token: nowhere, CR 111.7); none there, no activation. A quantity read on a sacrificed creature is
    /// 0, and a count arc the walker wrote for a creature is the permanent's.
    pub fn own_card_sacrifices(
        &self,
        t: &Transition,
        side: Sym,
        name: Sym,
        where_: &Ir,
        exclude_source: bool,
    ) -> Vec<Transition> {
        let stats: Map<Sym, Expr> = ["bound:power", "bound:toughness"]
            .map(|stat| (stat.into(), constant(0.0)))
            .into_iter()
            .collect();
        let creatures = sym!("creatures:{side}");
        let mut inputs = bind_arcs(&t.inputs, &stats);
        for (p, _) in inputs.iter_mut().filter(|(p, _)| *p == creatures) {
            *p = sym!("perms:{side}");
        }
        let made = bind_arcs(&t.outputs, &stats);
        let guards = bind_guards(&t.guards, &stats);
        let mut variants: Vec<Transition> = Vec::new();
        for (card, counts, token) in
            self.other_permanents(side, where_, exclude_source.then_some(name))
        {
            for zone in ["bf", "tapped"] {
                let place = sym!("{zone}:{side}:{card}");
                if !self.net.has(place) {
                    continue;
                }
                let mut paid = variant(
                    t,
                    sym!("{}~{card}{}", t.id, at_zone(zone)),
                    sym!("{}, sacrificing {card}", t.label),
                );
                paid.inputs = inputs.clone();
                paid.outputs = made.clone();
                paid.paid = t.paid_bound(&stats);
                if let Some(cost) = &mut paid.paid {
                    for (p, _) in Arc::make_mut(cost).inputs.iter_mut() {
                        if *p == creatures {
                            *p = sym!("perms:{side}");
                        }
                    }
                }
                let whole = self.returned(side, card).unwrap_or(card);
                let gone: Arcs = std::iter::once((place, one()))
                    .chain(counts.iter().copied())
                    .collect();
                let dead = [
                    (sym!("gy:{side}"), one()),
                    (sym!("gy:{side}:{whole}"), one()),
                ];
                paid.pays(&gone, &dead[if token { 2 } else { 0 }..]);
                paid.guards.clone_from(&guards);
                paid.tell("sacrifices", card);
                variants.push(paid);
            }
        }
        variants
    }

    /// `t` sacrificing one creature of its controller's: one variant per creature kind of theirs the filter accepts, in any
    /// zone it may be sacrificed from (it leaves the battlefield and dies). A quantity read on the sacrificed creature
    /// (`bound:power`, `bound:toughness`) becomes the power or toughness of the kind.
    pub fn own_sacrifices(
        &self,
        t: &Transition,
        side: Sym,
        name: Sym,
        where_: &Ir,
        exclude_source: bool,
        counted: bool,
    ) -> Vec<Transition> {
        // the sacrifice's own count arc (the walker's `consumes`) is the sacrificed creature's (`counted`: a cost the walker
        // reads; a kicker's is not)
        let mut base_inputs = t.inputs.clone();
        let mut base_paid = t.paid.clone();
        if counted {
            let counts = [sym!("creatures:{side}"), sym!("perms:{side}")];
            drop_first(&mut base_inputs, |arc| counts.contains(&arc.0));
            if let Some(paid) = &mut base_paid {
                drop_first(&mut Arc::make_mut(paid).inputs, |arc| {
                    counts.contains(&arc.0)
                });
            }
        }
        let mut variants: Vec<Transition> = Vec::new();
        for ((q, kind), info) in self.sorted_kinds() {
            if q != side
                || UNKNOWN_KINDS.contains(&kind.as_str())
                || exclude_source && info.card == Some(name)
            {
                continue;
            }
            let definition = self.definition_of(q, kind, &info);
            if where_.truthy()
                && !definition.is_null()
                && !self.kind_accepts(Some(&definition), &info, where_)
            {
                continue;
            }
            let mut stats: Map<Sym, Expr> = Map::from_iter([
                ("bound:power".into(), power_of(q, kind, &info)),
                ("bound:toughness".into(), toughness_of(q, kind, &info)),
            ]);
            for (place, (stat, test)) in &self.given_up_if {
                let holds =
                    !definition.is_null() && self.kind_accepts(Some(&definition), &info, test);
                stats.insert(
                    *place,
                    if holds {
                        stats[&sym!("bound:{stat}")]
                    } else {
                        constant(0.0)
                    },
                );
            }
            let (inputs, outputs) = (
                bind_arcs(&base_inputs, &stats),
                bind_arcs(&t.outputs, &stats),
            );
            let guards = bind_guards(&t.guards, &stats);
            for zone in SACRIFICE_ZONES {
                let mut paid = variant(
                    t,
                    sym!("{}~{kind}{}", t.id, at_zone(zone)),
                    sym!("{}, sacrificing {kind}", t.label),
                );
                paid.inputs = inputs.clone();
                paid.outputs = outputs.clone();
                paid.paid = base_paid.clone();
                paid.paid = paid.paid_bound(&stats);
                let gone: Arcs = std::iter::once((sym!("{zone}:{q}:{kind}"), one()))
                    .chain(dies(q))
                    .collect();
                let dead: Arcs = to_graveyard(q, kind, &info).into_iter().collect();
                paid.pays(&gone, &dead);
                paid.guards.clone_from(&guards);
                paid.tell("sacrifices", kind);
                variants.push(paid);
            }
        }
        variants
    }

    /// An ability that untaps a permanent, which is ready again. "Untap this" (Grim Monolith): its source, tapped, is the
    /// one. A target: one activation per tapped permanent of its controller's the filter accepts, whatever its type: every
    /// creature kind, and each other card that can be tapped (a land, a mana rock). "Another" leaves the source out of its
    /// own choice: a second copy of it is still a target, one more than the copy its cost taps. Counters already put on the
    /// same target (Tezzeret, Cruel Captain) hold the choice: that creature untaps, or a permanent that takes none
    /// (`uncountered`).
    pub fn untap_variants(&mut self, base: &Transition, side: Sym, rule: &Ir) -> Vec<Transition> {
        let decisions = decisions_of(rule);
        let mut out: Vec<Transition> = Vec::new();
        for effect in rule
            .get("effects")
            .items()
            .iter()
            .filter(|e| e.kind() == "untapPermanent")
        {
            let target = effect.get("permanent");
            if target.kind() == "self" {
                let card = who(base.card);
                let here = sym!("bf:{side}:{card}");
                let Some(ready) = base.reads.iter().position(|arc| arc.0 == here) else {
                    self.said("untap:selfNotInPlay");
                    continue;
                };
                let mut made = base.clone();
                let ready = made.reads.remove(ready);
                made.inputs.push((sym!("tapped:{side}:{card}"), one()));
                made.outputs.push(ready);
                made.tell("untaps", base.card);
                out.push(made);
                continue;
            }
            let shared =
                !target.get("id").is_null() && base.told("countersTarget") == target.get("id");
            if shared && base.provenance.has("counters") {
                let (q, kind) = (
                    text_of(base.told("countersSide")),
                    text_of(base.told("counters")),
                );
                let there = sym!("tapped:{q}:{kind}");
                let mut made = base.clone();
                if let Some(tapped) = made.reads.iter().position(|arc| arc.0 == there) {
                    let tapped = made.reads.remove(tapped);
                    made.inputs.push(tapped);
                    made.outputs.push((sym!("bf:{q}:{kind}"), one()));
                }
                out.push(made);
                continue;
            }
            let countered: Set<Sym> = if shared {
                base.told("uncountered")
                    .items()
                    .iter()
                    .filter_map(Ir::sym)
                    .collect()
            } else {
                Set::default()
            };
            let where_ = decisions
                .get(&text_of(target.get("id")))
                .map_or(&Ir::Null, |d| d.get("candidates").get("where"));
            let mut kinds: Vec<Sym> = self
                .sorted_kinds()
                .into_iter()
                .filter(|((q, kind), info)| {
                    *q == side
                        && !UNKNOWN_KINDS.contains(&kind.as_str())
                        && !countered.contains(&sym!("{side}:{kind}"))
                        && self
                            .definitions
                            .get(&side)
                            .and_then(|cards| cards.get(&who(info.card)))
                            .is_some_and(|definition| {
                                !where_.truthy()
                                    || self.kind_accepts(Some(definition), info, where_)
                            })
                })
                .map(|((_, kind), _)| kind)
                .collect();
            kinds.extend(
                self.sorted_definitions(side)
                    .into_iter()
                    .filter(|(card, definition)| {
                        !self.net.kinds.contains_key(&(side, *card))
                            && can_be_tapped(definition)
                            && (!where_.truthy() || self.matches(definition, where_))
                    })
                    .map(|(card, _)| card),
            );
            for kind in kinds {
                let mut made = variant(
                    base,
                    sym!("{}^{kind}", base.id),
                    sym!("{}, untapping {kind}", base.label),
                );
                made.inputs.push((sym!("tapped:{side}:{kind}"), one()));
                made.outputs.push((sym!("bf:{side}:{kind}"), one()));
                made.tell("untaps", kind);
                out.push(made);
            }
            if out.is_empty() {
                self.said("untap:noTarget");
            }
        }
        if out.is_empty() {
            vec![base.clone()]
        } else {
            out
        }
    }

    /// The return of a creature that dies without a counter (`undying`, `persist`): its watcher, and its trigger, which
    /// brings it back as `counted_kind`. The kind it returns as.
    fn returns_counted(
        &mut self,
        side: Sym,
        card: Sym,
        keyword: &str,
        bare: &str,
        label: &str,
        counters: i64,
    ) -> Sym {
        let place = self.net.place_as(
            sym!("trig:{side}:{card}:{keyword}"),
            "event",
            Some(side),
            label,
            true,
        );
        self.watchers.push(ir!({
            "place": place, "side": side, "card": card, "self": true, "sides": Ir::Null, "where": Ir::Null, "another": false,
            "died": true, "bare": bare
        }));
        let back = counted_kind(&mut self.net, side, card, counters);
        self.net.add(Transition {
            inputs: vec![
                (place, one()),
                (sym!("gy:{side}:{card}"), one()),
                (sym!("gy:{side}"), one()),
            ],
            outputs: vec![
                (sym!("new:{side}:{back}"), one()),
                (sym!("perms:{side}"), one()),
                (sym!("creatures:{side}"), one()),
            ],
            provenance: ir!({"card": card, "keyword": keyword, "path": "rules.keywordAbility"}),
            ..Transition::new(
                sym!("trigger:{side}:{card}:{keyword}"),
                "trigger",
                Some(side),
                Some(card),
                sym!("{card} returns ({keyword})"),
            )
        });
        back
    }

    /// The creature cards of a side with a keyword ability, printed without counters.
    fn returning_cards(&self, side: Sym, keyword: &str) -> Vec<Sym> {
        self.cards_of(side)
            .into_iter()
            .filter(|(card, definition)| {
                self.net
                    .kinds
                    .get(&(side, *card))
                    .is_some_and(|info| info.counted.unwrap_or(0) == 0)
                    && keyword_abilities(definition)
                        .iter()
                        .any(|a| a.kind() == keyword)
            })
            .map(|(card, _)| card)
            .collect()
    }

    /// Undying (CR 702.93a): when a creature with undying dies, if it had no +1/+1 counters on it, it returns to the
    /// battlefield under its owner's control with a +1/+1 counter. It returns as `counted_kind` 1, a kind of its own with
    /// the counter in its body; a death of a kind with counters (`counted`) fires nothing (`zone_change_signals`). Nothing to
    /// choose: the return is urgent (`forced_triggers`).
    pub fn undying_returns(&mut self) {
        for side in self.net.players.clone() {
            for card in self.returning_cards(side, "undying") {
                self.returns_counted(side, card, "undying", "+1/+1", "dies without counters", 1);
            }
        }
    }

    /// Persist (CR 702.79a): when a creature with persist dies, if it had no -1/-1 counters on it, it returns to the
    /// battlefield under its owner's control with a -1/-1 counter. Like undying (`undying_returns`), it returns as
    /// `counted_kind` -1, a kind of its own with the counter in its body; a death of that kind fires nothing
    /// (`zone_change_signals`), nor one of a kind holding -1/-1 counters (`mctr:`) put by an effect. A +1/+1 counter put on
    /// the returned kind cancels its -1/-1 counter (CR 704.5q, `persist_cancels`): the creature is of its card's kind again,
    /// and persists again. A card with toughness 1 would return as a 0/0 and die at once: the net does not build its return
    /// (a kind's toughness is at least 1).
    pub fn persist_returns(&mut self) {
        for side in self.net.players.clone() {
            for card in self.returning_cards(side, "persist") {
                if self.net.kinds[&(side, card)].toughness <= 1.0 {
                    self.said("persist:toughness1");
                    continue;
                }
                let back = self.returns_counted(
                    side,
                    card,
                    "persist",
                    "-1/-1",
                    "dies without -1/-1 counters",
                    -1,
                );
                self.persist_cancels(side, back);
            }
        }
    }

    /// A +1/+1 counter on a creature of a kind with a -1/-1 counter in its body (`counted_kind` -1) and a -1/-1 counter
    /// cancel (CR 704.5q, a state-based action): the creature moves to the kind it was counted from, the +1/+1 counter
    /// (`ctr:`) and the bonus it gave (`boost`, `tough`) gone with the -1/-1 counter. One creature per firing, in each zone
    /// it may be in.
    pub fn persist_cancels(&mut self, side: Sym, kind: Sym) {
        let info = &self.net.kinds[&(side, kind)];
        let (card, base, counted) = (info.card, who(info.uncounted), info.counted.unwrap_or(0));
        if !self.net.kinds.contains_key(&(side, base)) || counted >= 0 {
            return;
        }
        let plus = self
            .net
            .place(sym!("ctr:{side}:{kind}"), "rule", Some(side));
        for zone in IDLE_ZONES {
            // (in combat, once it leaves it: a block pair holds its kind)
            self.net.add(Transition {
                urgent: true,
                inputs: vec![
                    (sym!("{zone}:{side}:{kind}"), one()),
                    (plus, one()),
                    (sym!("boost:{side}:{kind}"), one()),
                    (sym!("tough:{side}:{kind}"), one()),
                ],
                outputs: vec![(sym!("{zone}:{side}:{base}"), one())],
                provenance: ir!({"card": card, "path": "counterAnnihilation", "kind": kind}),
                ..Transition::new(
                    sym!("cancel:{side}:{kind}@{zone}"),
                    "clear",
                    Some(side),
                    card,
                    sym!("a +1/+1 and a -1/-1 counter on {kind} cancel"),
                )
            });
        }
    }

    /// The counters on a card's permanents (`pctr:side:card:counter`) leave with the last of them (a new object, CR 400.7):
    /// once no permanent of the card is on the battlefield, in any zone or as any creature kind of it.
    pub fn permanent_counters_leave(&mut self) {
        for place in self.net.places_from("pctr:") {
            let (_, side, rest) = parts_of(place);
            let side = Sym::from(side);
            let card = Sym::from(rest.rsplit_once(':').map_or(rest, |(card, _)| card));
            let mut zones: Set<Sym> = IDLE_ZONES
                .iter()
                .map(|zone| sym!("{zone}:{side}:{card}"))
                .collect();
            for ((_, kind), _) in self
                .net
                .kinds
                .iter()
                .filter(|((q, _), info)| *q == side && info.card == Some(card))
            {
                zones.extend(BATTLEFIELD_ZONES.map(|zone| sym!("{zone}:{side}:{kind}")));
            }
            zones.retain(|z| self.net.has(*z));
            let Some(first) = zones.first().copied() else {
                continue;
            };
            let gone = lin(0.0, zones.iter().skip(1).map(|z| (-1.0, *z, false)), -1e9);
            self.net.add(Transition {
                urgent: true,
                guards: vec![Guard::ge(place, constant(1e-9)), Guard::le(first, gone)],
                inputs: vec![(place, tok(place))],
                ..Transition::new(
                    sym!("{place}:leaves"),
                    "clear",
                    Some(side),
                    Some(card),
                    sym!("the counters on {card} leave with it"),
                )
            });
        }
    }
}
