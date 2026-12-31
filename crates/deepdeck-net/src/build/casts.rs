//! Port of `petri_build_casts.py`: one transition per way to cast a card (its faces, an adventure, from the
//! graveyard, its modes, X, kicker, a copy) and per land play.

use super::commanders::FROM_COMMAND;
use super::core::{Builder, MANA_SPENT, card_of, counts_mana_spent};
use super::mana::{picks, tallied};
use super::player_amounts::pays_x_counters;
use super::statics::conjuncts;
use super::tools::{none_in, one, parts, some_in, text_of, text_or, tok, variant, waits_for, who};
use super::turn::life_payable;
use crate::cards::cast_profile::{cast_profile, walk};
use crate::cards::game_pieces::in_order;
use crate::cards::graph::other;
use crate::cards::readers::{
    GIVEN, GRAVEYARD_CASTS, WAS_CAST, X_DECISION, cascade, controller_of_self, counter_lock,
    entry_discard, event_cost, exiled_to_play, gives_free_casts, graveyard_cast, impending,
    impending_name, is_type, keyword_abilities, keywords, kicker, mana_value, mentions_x,
    modal_effects, number, of_opponent, own_graveyard_casts, selection_mode, sends_itself, spell_x,
    split_faces, toughness, walk_effects, x_counters, x_entering, x_in_costs,
};
use crate::cards::walker::types_in;
use crate::expr::{Lin, Node, Term};
use crate::holdings::UNFIT;
use crate::kinds::{UNKNOWN_KINDS, present};
use crate::moves::{OPEN, WRITTEN, compared};
use crate::net::{Ask, BIG_GUARD, Family, Op, bind_arcs};
use crate::zones::{
    BATTLEFIELD_ZONES, IDLE_ZONES, PRIORITY_MOVES, RETURNING, instant_window, phase_place,
    sorcery_window,
};
use crate::{
    Arcs, Expr, Guard, Ir, Map, Marking, Set, Sym, Transition, constant, ir, least, lin, sym,
    unless,
};
use std::sync::Arc;

/// In a cast's name: the card of my hand its alternative cost exiles; the lands it sacrifices.
/// A cast from the graveyard an effect lets its player make for a time, and the number of the effect.
const FROM_YARD: &str = "@fromGraveyard@turn";
pub const EXILING: &str = "~exiling:";
/// In a cast's name: how many cards the net does not name its alternative cost exiles from the hand.
const UNSEEN: &str = "~unseen:";
pub const SACRIFICING: &str = "~sacrificing:";
/// Targets that are on the stack: a position of the net has none there.
pub const ON_STACK: [&str; 2] = ["spells", "stackItems"];
/// Effects on each permanent of a chosen player that help that player.
pub const HELPFUL_EFFECTS: [&str; 4] = [
    "grantKeyword",
    "modifyPowerToughness",
    "putCounters",
    "untapPermanent",
];

/// One way to pay for a cast: its name's suffix, its reads, its extra inputs, its mana cost.
pub type Way = (Sym, Arcs, Arcs, Ir);
type Pick = (Ir, Sym, Sym);

/// `itertools.combinations` of `0..n` (`combinations_with_replacement` when `again`), in its order.
fn combinations(n: usize, k: usize, again: bool) -> Vec<Vec<usize>> {
    fn grow(
        from: usize,
        n: usize,
        k: usize,
        again: bool,
        held: &mut Vec<usize>,
        out: &mut Vec<Vec<usize>>,
    ) {
        if held.len() == k {
            out.push(held.clone());
            return;
        }
        for i in from..n {
            held.push(i);
            grow(if again { i } else { i + 1 }, n, k, again, held, out);
            held.pop();
        }
    }
    let mut out = vec![];
    grow(0, n, k, again, &mut vec![], &mut out);
    out
}
/// The generic cost with `more` mana in it.
fn dearer(generic: Option<(Sym, Expr)>, side: Sym, more: f64) -> Option<(Sym, Expr)> {
    match generic {
        None => Some((side, constant(more))),
        Some((q, weight)) => Some((
            q,
            match weight.as_lin() {
                Some(l) => lin(l.constant + more, l.terms.iter().copied(), l.floor),
                None => weight,
            },
        )),
    }
}
fn joined(names: &[Sym]) -> String {
    names
        .iter()
        .map(|name| name.as_str())
        .collect::<Vec<_>>()
        .join("+")
}
/// The alternative cost a cast of this name pays (`cast_profile`). None: its mana cost.
fn alternative_paid(definition: &Ir, suffix: Sym) -> Option<Ir> {
    let (_, way) = suffix.as_str().split_once("@alt")?;
    let digits = way.split(|c: char| !c.is_ascii_digit()).next()?;
    let profile = cast_profile(definition);
    let ways = profile.get("alternativeCosts").items();
    ways.get(digits.parse::<usize>().ok()?).cloned()
}
fn sorted(names: &Set<Sym>) -> Vec<Sym> {
    let mut out: Vec<Sym> = names.iter().copied().collect();
    out.sort();
    out
}
/// The declaration's decisions of a rule.
fn decisions(rule: &Ir) -> &[Ir] {
    rule.get("declaration").get("decisions").items()
}

/// `_mode_player`: the player a mode of a modal spell is aimed at when the mode chooses a target player whose
/// permanents its effects reach. None when the mode chooses no such player.
pub fn mode_player(rules: &[Ir], mode: Sym) -> Option<Sym> {
    for rule in rules {
        for choice in decisions(rule) {
            let candidates = choice.get("candidates");
            if candidates.kind() != "players"
                || choice.get("condition").get("value").sym() != Some(mode)
            {
                continue;
            }
            if candidates.get("where").kind() == "isOpponentOf" {
                return Some("opponent".into());
            }
            for effect in walk_effects(rule.get("effects")) {
                for key in ["object", "recipient", "permanent", "permanents"] {
                    let player = effect.get(key).get("player");
                    if player.kind() != "chosenTarget" || player.get("id") != choice.get("id") {
                        continue;
                    }
                    let helps = HELPFUL_EFFECTS.contains(&effect.kind())
                        && effect.get("counter").text() != "-1/-1"
                        && ["power", "toughness"]
                            .iter()
                            .all(|k| number(effect.get(k).get("value")) >= 0.0);
                    return Some(if helps { "me" } else { "opponent" }.into());
                }
            }
        }
    }
    None
}

/// `_mode_choice`: a spell whose caster chooses one or more of its modes: the decision's id, its modes, and the
/// fewest and most modes chosen.
pub fn mode_choice(rules: &[Ir]) -> Option<(Sym, Vec<Sym>, i64, i64)> {
    let of = |value: &Ir| {
        number(if value.is_map() {
            value.get("value")
        } else {
            value
        })
    };
    for rule in rules.iter().filter(|rule| rule.kind() == "spellAbility") {
        for decision in decisions(rule).iter().filter(|d| d.kind() == "chooseModes") {
            let maximum = decision.get("maximum");
            let options: Vec<Sym> = decision
                .get("options")
                .items()
                .iter()
                .map(text_of)
                .collect();
            if maximum.kind() == "conditionalValue" {
                // "choose one; both instead if you control a commander": the net does not read the condition, so the
                // caster chooses the fewer of the two
                let (a, b) = (
                    number(maximum.get("ifTrue").get("value")),
                    number(maximum.get("ifFalse").get("value")),
                );
                let (fewer, more) = (a.min(b), a.max(b));
                if more > 1.0 && options.len() > 1 && fewer >= 1.0 {
                    let most = (fewer as i64).min(options.len() as i64);
                    return Some((text_of(decision.get("id")), options, 1, most));
                }
            }
            let (top, low) = (of(maximum), of(decision.get("minimum")));
            if top > 1.0 && options.len() > 1 {
                let most = (top as i64).min(options.len() as i64);
                return Some((
                    text_of(decision.get("id")),
                    options,
                    (low as i64).max(1),
                    most,
                ));
            }
        }
    }
    None
}

/// `_sacrificed_creature`: a spell that sacrifices a permanent of its controller's as an additional cost, or one of
/// its controller's creatures as an effect: (the filter, whether the source is excluded).
pub fn sacrificed_creature(definition: &Ir) -> Option<(Ir, bool)> {
    for rule in definition
        .get("rules")
        .items()
        .iter()
        .filter(|rule| rule.kind() == "spellAbility")
    {
        for cost in rule.get("declaration").get("additionalCosts").items() {
            let chosen = cost.get("permanent");
            if cost.kind() == "sacrificePermanent" && chosen.kind() == "chosenObject" {
                let id = text_of(chosen.get("id"));
                let candidates = decisions(rule)
                    .iter()
                    .rev()
                    .find(|d| d.is_map() && text_of(d.get("id")) == id)
                    .map_or(&Ir::Null, |d| d.get("candidates"));
                return Some((
                    candidates.get("where").clone(),
                    candidates.get("excludeSource").truthy(),
                ));
            }
        }
        for effect in rule.get("effects").items() {
            if effect.kind() == "sacrificePermanents"
                && controller_of_self(effect.get("player"))
                && types_in(effect.get("where")).contains(&Sym::from("Creature"))
                && effect
                    .get("count")
                    .find("value")
                    .is_none_or(|n| n.num() == Some(1.0))
            {
                return Some((effect.get("where").clone(), false));
            }
        }
    }
    None
}

/// `_copies_only`: what a storm spell's copies alone make of its effect `weight`: once per spell cast before it this
/// turn. None when it cannot be written as a weight.
pub fn copies_only(weight: Expr, players: &[Sym]) -> Option<Expr> {
    let stormed = |each: f64| {
        lin(
            0.0,
            players
                .iter()
                .map(|side| (each, sym!("storm:{side}"), false)),
            0.0,
        )
    };
    if let Some(value) = weight.constant() {
        return Some(stormed(value));
    }
    match weight.node() {
        Node::Least(a, b) => {
            let (each, held) = (a.constant()?, b.as_lin()?);
            Some(least(
                stormed(each),
                lin(held.constant - each, held.terms.iter().copied(), held.floor),
            ))
        }
        Node::Lin(l)
            if l.floor == 0.0
                && l.terms
                    .iter()
                    .all(|t| t.coef < 0.0 && !t.harmful && -t.coef >= l.constant) =>
        {
            Some(
                l.terms
                    .iter()
                    .fold(stormed(l.constant), |out, t| unless(t.place, out)),
            )
        }
        _ => None,
    }
}

/// `_both`: the sum of a storm spell's own weight and its copies', None when it is no weight.
pub fn both(own: Expr, copies: Expr) -> Option<Expr> {
    let plus =
        |l: &crate::expr::Lin, more: f64| lin(l.constant + more, l.terms.iter().copied(), l.floor);
    if let (Some(value), Some(l)) = (own.constant(), copies.as_lin().filter(|l| l.floor <= 0.0)) {
        return Some(plus(l, value));
    }
    if let (Node::Least(a, b), Node::Least(more, _)) = (own.node(), copies.node()) {
        return Some(least(plus(more.as_lin()?, a.constant()?), *b));
    }
    None
}

/// `_must_target`: what the targets a spell cannot be cast without are ("spells", "stackItems", "permanents", ...).
pub fn must_target(rules: &[Ir]) -> Set<Sym> {
    rules
        .iter()
        .flat_map(decisions)
        .filter(|d| {
            d.kind() == "chooseTargets"
                && !d.get("condition").truthy()
                && d.find("minimum").is_none_or(|n| number(n) >= 1.0)
        })
        .map(|d| text_of(d.get("candidates").get("kind")))
        .collect()
}

/// `_with_bound`: a quantity with what the effects before it named ("where X is ...") in place of the names.
pub fn with_bound(quantity: &Ir, bound: &Map<Sym, Ir>) -> Ir {
    match quantity {
        Ir::Map(_) => match bound
            .get(&text_of(quantity.get("id")))
            .filter(|_| quantity.kind() == "boundValue")
        {
            Some(value) => with_bound(value, &Map::default()),
            None => Ir::map(
                quantity
                    .entries()
                    .iter()
                    .map(|(k, v)| (*k, with_bound(v, bound))),
            ),
        },
        Ir::List(_) => Ir::list(quantity.items().iter().map(|v| with_bound(v, bound))),
        _ => quantity.clone(),
    }
}

/// `_as_cast`: whether a condition on how the spell was cast holds: an optional cost only on the cast that paid it, a
/// mode chosen once. None for any other condition.
pub fn as_cast(condition: &Ir, kicked: bool) -> Option<bool> {
    let decision = condition.get("selection").get("decisionId").text();
    if condition.kind() == "castChoiceMade" || decision == "additionalCostMode" {
        return Some(kicked);
    }
    if matches!(
        condition.kind(),
        "selectionContains" | "selectionCountAtLeast"
    ) && decision == "chosenModes"
    {
        return Some(
            condition
                .get("minimum")
                .find("value")
                .is_none_or(|n| matches!(n, Ir::Int(n) if *n <= 1)),
        );
    }
    None
}

/// `_entry_copy`: the filter of the creature a permanent may enter as a copy of; Null otherwise.
pub fn entry_copy(definition: &Ir) -> Ir {
    for rule in definition.get("rules").items() {
        if rule.kind() != "replacementEffect"
            || rule.get("event").kind() != "wouldEnterBattlefield"
            || rule.get("event").get("object").kind() != "self"
        {
            continue;
        }
        for replacement in rule
            .get("replacement")
            .items()
            .iter()
            .filter(|r| r.kind() == "copyEnteringPermanent")
        {
            let decision = rule
                .get("decisions")
                .items()
                .iter()
                .find(|d| d.is_map() && d.get("id") == replacement.get("decisionId"));
            if let Some(decision) = decision.filter(|d| d.kind() == "chooseBattlefieldPermanent") {
                let where_ = decision.get("where");
                return if where_.truthy() {
                    where_.clone()
                } else {
                    ir!({"kind": "cardTypeContains", "value": "Creature"})
                };
            }
        }
    }
    Ir::Null
}

/// `_entry_copy_unread`: what `copy_variants` leaves aside of a permanent that enters as a copy.
pub fn entry_copy_unread(definition: &Ir) -> Vec<Sym> {
    let copies: Vec<(&Ir, &Ir)> = definition
        .get("rules")
        .items()
        .iter()
        .filter(|r| r.kind() == "replacementEffect")
        .flat_map(|r| r.get("replacement").items().iter().map(move |e| (r, e)))
        .filter(|(_, e)| e.kind() == "copyEnteringPermanent")
        .collect();
    let mut out = vec![];
    if copies.iter().any(|(r, _)| {
        r.get("decisions")
            .items()
            .iter()
            .any(|d| !d.get("controlledByEnteringController").truthy())
    }) {
        out.push("theirs".into());
    }
    if copies
        .iter()
        .any(|(_, e)| e.get("except").truthy() || e.get("grantKeywords").truthy())
    {
        out.push("except".into());
    }
    out
}

pub fn toughness_printed(definition: &Ir) -> f64 {
    let printed = definition
        .find("toughness")
        .map_or(String::new(), Ir::py_str);
    let digits = printed.trim_start_matches('-');
    if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
        printed.parse().unwrap_or_else(|_| toughness(definition))
    } else {
        toughness(definition)
    }
}

/// `PLAYED_FROM`: what the name of a land play says of the zone it comes from.
fn played_from(zone: Sym) -> &'static str {
    match zone.as_str() {
        "gy" => "@gy",
        "playable" => "@exiled",
        _ => "",
    }
}
/// The step a card of this timing is cast in.
fn window_of(side: Sym, definition: &Ir) -> Sym {
    if cast_profile(definition).get("timing").text() == "instant" {
        instant_window(&side)
    } else {
        sorcery_window(&side)
    }
}
/// `weight`, the mana spent it reads (`MANA_SPENT`) being `amount`, never under the least of it.
fn with_spent(weight: Expr, amount: Expr) -> Expr {
    let spent = Sym::from(MANA_SPENT);
    match weight.node() {
        Node::Least(a, b) => least(with_spent(*a, amount), with_spent(*b, amount)),
        Node::Unless(place, inner) => unless(*place, with_spent(*inner, amount)),
        Node::Lin(read) => {
            if let ([term], Some(paid)) = (&read.terms[..], amount.as_lin())
                && term.place == spent
                && term.coef > 0.0
                && !paid.terms.is_empty()
            {
                let more = paid.terms.iter().map(|t| Term {
                    coef: term.coef * t.coef,
                    ..*t
                });
                return lin(
                    read.constant + term.coef * paid.constant,
                    more,
                    read.floor.max(read.constant + term.coef * paid.floor),
                );
            }
            weight.bound_to(&Map::from_iter([(spent, amount)]))
        }
    }
}
/// How an asked comparison is held as `>=` and `<=` that hold or not; one entry per case, no two of them together.
fn compared_as(op: &str, holds: bool) -> Option<Vec<Vec<(Op, bool)>>> {
    Some(match (op, holds) {
        (">=", _) => vec![vec![(Op::Ge, holds)]],
        ("<=", _) => vec![vec![(Op::Le, holds)]],
        (">", _) => vec![vec![(Op::Le, !holds)]],
        ("<", _) => vec![vec![(Op::Ge, !holds)]],
        ("==" | "=", true) | ("!=", false) => vec![vec![(Op::Ge, true), (Op::Le, true)]],
        ("==" | "=", false) | ("!=", true) => vec![vec![(Op::Ge, false)], vec![(Op::Le, false)]],
        _ => return None,
    })
}

type Under = Vec<(Expr, Op, Expr, bool)>;
/// `asked_to_pay` while it reads the effects.
struct Asking {
    side: Sym,
    times: Expr,
    bound: Map<Sym, Ir>,
    out: Vec<Ask>,
}
impl Asking {
    fn read(&self, b: &mut Builder, quantity: &Ir) -> Option<Expr> {
        let before = b.net.unclassified.clone();
        let found = b.quantity(&with_bound(quantity, &self.bound), self.side);
        if b.net.unclassified == before {
            return Some(found);
        }
        b.said("counter:amountAsked");
        None
    }
    fn walk(&mut self, b: &mut Builder, effects: &Ir, under: &Under, known: bool) {
        for effect in effects.items() {
            match effect.kind() {
                "bind" => {
                    self.bound
                        .insert(text_of(effect.get("id")), effect.get("value").clone());
                }
                "tryPayCost" if effect.get("cost").kind() == "payMana" => {
                    let cost = effect.get("cost");
                    let amount = if cost.get("manaCost").truthy() {
                        Some(constant(mana_value(cost)))
                    } else {
                        self.read(b, cost.get("genericAmount"))
                    };
                    self.out.push(Ask {
                        under: under.clone(),
                        amount: amount.filter(|_| known),
                        times: self.times,
                    });
                }
                // another cost than mana (its hand discarded): no number says it, and it is asked all the same
                "tryPayCost" => self.out.push(Ask {
                    under: under.clone(),
                    amount: None,
                    times: self.times,
                }),
                "conditional" => {
                    let condition = effect.get("condition");
                    if condition.kind() == "costWasPaid" {
                        continue; // (what paying, or not, brings)
                    }
                    if let Some(chosen) = as_cast(condition, b.kicked) {
                        self.walk(
                            b,
                            effect.get(if chosen { "then" } else { "else" }),
                            under,
                            known,
                        );
                        continue;
                    }
                    let (left, right) = if condition.kind() == "compare" {
                        (
                            self.read(b, condition.get("left")),
                            self.read(b, condition.get("right")),
                        )
                    } else {
                        (None, None)
                    };
                    for (branch, holds) in [("then", true), ("else", false)] {
                        match (
                            left,
                            right,
                            compared_as(condition.get("operator").text(), holds),
                        ) {
                            (Some(left), Some(right), Some(cases)) => {
                                for case in cases {
                                    let mut more = under.clone();
                                    more.extend(
                                        case.into_iter()
                                            .map(|(op, holds)| (left, op, right, holds)),
                                    );
                                    self.walk(b, effect.get(branch), &more, known);
                                }
                            }
                            _ => self.walk(b, effect.get(branch), under, false),
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

impl Builder {
    /// The cards of a side that are cast or played as themselves: no token, no face.
    fn own_cards(&self, side: Sym) -> Vec<(Sym, Ir)> {
        self.sorted_definitions(side)
            .into_iter()
            .filter(|(c, _)| !self.is_piece(side, *c) && !self.is_face(side, *c))
            .collect()
    }
    /// The cards of a side's list this filter accepts.
    fn fitting(&self, side: Sym, where_: &Ir) -> Vec<Sym> {
        self.own_cards(side)
            .into_iter()
            .filter(|(_, d)| self.card_matches(d, where_))
            .map(|(c, _)| c)
            .collect()
    }
    /// A cost paid with `n` cards of the hand the net does not name: the hand holds as many of them, a card it names being
    /// seen for what it is. The move tells how many, and which cards of the list they may be.
    fn unseen_payment(&mut self, t: &mut Transition, side: Sym, n: i64, where_: &Ir) {
        let seen: Vec<Sym> = self
            .own_cards(side)
            .into_iter()
            .map(|(card, _)| {
                self.net
                    .place(sym!("hand:{side}:{card}"), "card", Some(side))
            })
            .collect();
        let unfit = sym!("{UNFIT}{side}");
        let unfit = (self.net).place_as(unfit, "counter", Some(side), "", false);
        let named = seen.into_iter().chain([unfit]).map(|p| (1.0, p, false));
        t.guards
            .push(Guard::ge(sym!("hand:{side}"), lin(n as f64, named, 0.0)));
        t.tell("unseen", n);
        t.tell("fits", Ir::list(self.fitting(side, where_)));
    }
    fn is_face(&self, side: Sym, name: Sym) -> bool {
        self.faces
            .get(&side)
            .is_some_and(|faces| faces.contains_key(&name))
    }
    /// The cost reductions that apply to a card.
    fn reducers_of(&self, side: Sym, definition: &Ir) -> Vec<(f64, Sym, bool)> {
        self.reducers
            .get(&side)
            .into_iter()
            .flatten()
            .filter(|(filter, _)| self.card_matches(definition, filter))
            .map(|(_, r)| *r)
            .collect()
    }
    fn cast_way(
        &mut self,
        side: Sym,
        name: Sym,
        definition: &Ir,
        (suffix, reads, extra, cost): &Way,
    ) {
        self.cast(
            side,
            name,
            definition,
            *suffix,
            reads,
            extra,
            cost,
            "hand".into(),
            "graveyard".into(),
            None,
            &[],
            None,
        );
    }

    /// `casts`: casts and land plays.
    pub fn casts(&mut self) {
        for side in [Sym::from("me"), Sym::from("opponent")] {
            // a predefined token is made, never cast; a face is cast as its card
            for (name, definition) in self.own_cards(side) {
                self.now_reading(side, name, -1);
                self.card_casts(side, name, &definition);
            }
            let by_name = |held: &Map<Sym, Map<Sym, Sym>>| {
                let mut out: Vec<(Sym, Sym)> = held
                    .get(&side)
                    .into_iter()
                    .flatten()
                    .map(|(a, b)| (*a, *b))
                    .collect();
                out.sort();
                out
            };
            let (adventures, faces) = (by_name(&self.adventures), by_name(&self.faces));
            for (adventure, card) in &adventures {
                self.now_reading(side, *card, -1);
                self.adventure_casts(side, *adventure, *card);
            }
            for (face, card) in faces {
                if !adventures.iter().any(|(adventure, _)| *adventure == face) {
                    self.now_reading(side, card, -1);
                    self.face_play(side, face, card);
                }
            }
        }
        self.reading = None;
    }
    fn card_casts(&mut self, side: Sym, name: Sym, definition: &Ir) {
        if !split_faces(definition).is_empty() {
            return; // played by its faces
        }
        if is_type(definition, "Land".into()) {
            self.land_play(side, name, definition, None, "hand".into());
            return;
        }
        let printed = definition.get("manaCost");
        if !printed.truthy() && !definition.get("rules").truthy() {
            return;
        }
        let profile = cast_profile(definition);
        let instant = profile.get("timing").text() == "instant";
        let mut variants: Vec<Way> = vec![];
        let window = if instant {
            instant_window(&side)
        } else {
            sorcery_window(&side)
        };
        let payable = printed.truthy()
            || definition
                .get("faces")
                .items()
                .iter()
                .any(|f| f.get("manaCost").truthy());
        if payable {
            // a card with no mana cost cannot be cast for it (CR 118.6): for free, or for another cost
            variants.push(("".into(), vec![(window, one())], vec![], printed.clone()));
        }
        let abilities = keyword_abilities(definition);
        self.suspend(side, name, definition, window);
        self.impending(side, name, definition, window);
        if payable && !instant {
            let flash = self
                .flash
                .get(&side)
                .into_iter()
                .flatten()
                .filter(|(source, _)| self.matches(definition, source));
            for (n, (_, place)) in flash.enumerate() {
                // each of them may be the only one there
                let again = if n == 0 { String::new() } else { n.to_string() };
                variants.push((
                    sym!("@flash{again}"),
                    vec![(instant_window(&side), one()), (*place, one())],
                    vec![],
                    printed.clone(),
                ));
            }
        }
        variants.extend(self.free_casts(side, definition, window));
        for (at, alt) in profile.get("alternativeCosts").items().iter().enumerate() {
            let mut extra: Arcs = vec![];
            let pitched = alt.get("exileFromHand");
            let exiled = if pitched.truthy() {
                number(alt.get("exiledCards")).max(1.0) as usize
            } else {
                0
            };
            if exiled > 0 {
                extra.push((sym!("hand:{side}"), constant(exiled as f64)));
            }
            let mana = alt.get("mana");
            let mut cost: String = mana
                .get("pips")
                .entries()
                .iter()
                .map(|(c, n)| format!("{{{c}}}").repeat(number(n).max(0.0) as usize))
                .collect();
            if mana.get("generic").truthy() {
                cost += &format!("{{{}}}", mana.get("generic").py_str());
            }
            if alt.get("life").truthy() {
                extra.push(("life".into(), constant(number(alt.get("life")))));
            }
            // one cast per choice of cards the cost accepts, so the plan knows which ones are kept; for the opponent, with
            // cards of its hand the net does not name too (`unseen_payment`)
            let fits = if exiled > 0 {
                self.fitting(side, pitched)
            } else {
                vec![]
            };
            let most = if side == "me" { 0 } else { exiled };
            let paying: Vec<(usize, Vec<Sym>)> = (0..=most)
                .flat_map(|unseen| {
                    picks(&fits, exiled - unseen, true)
                        .into_iter()
                        .map(move |cards| (unseen, cards))
                })
                .collect();
            let foe = other(side);
            let asked = event_cost(alt.get("when"), foe);
            let mut reads: Arcs = vec![(window, one())];
            if let Some((place, n)) = asked {
                reads.push((
                    self.net.place_as(place, "counter", Some(foe), "", false),
                    constant(n),
                ));
            }
            let cost: Ir = if cost.is_empty() {
                "{0}".into()
            } else {
                cost.into()
            };
            let mut ways: Vec<Way> = paying
                .into_iter()
                .map(|(unseen, cards)| {
                    let mut taken = extra.clone();
                    let mut how = String::new();
                    if unseen > 0 {
                        how += &format!("{UNSEEN}{unseen}");
                    }
                    if !cards.is_empty() {
                        how += &format!("{EXILING}{}", joined(&cards));
                    }
                    for (card, n) in tallied(cards) {
                        taken.push((sym!("hand:{side}:{card}"), constant(n as f64)));
                    }
                    (sym!("@alt{at}{how}"), reads.clone(), taken, cost.clone())
                })
                .collect();
            if alt.get("pitchX").text() == "manaValue" {
                // X is the mana value of the card exiled, and nothing is paid for it (CR 107.3c, 118.9)
                let mut values: Vec<(Sym, i64)> = self
                    .own_cards(side)
                    .into_iter()
                    .filter(|(_, d)| self.card_matches(d, pitched))
                    .map(|(c, d)| (c, mana_value(&d) as i64))
                    .collect();
                values.sort_by_key(|(_, value)| *value);
                for way in &ways {
                    let unseen = way.0.contains(UNSEEN);
                    let exiled = |c: &Sym| way.2.contains(&(sym!("hand:{side}:{c}"), one()));
                    let mut given: Vec<i64> = values
                        .iter()
                        .filter(|(c, _)| unseen || exiled(c))
                        .map(|(_, value)| *value)
                        .collect();
                    given.dedup();
                    self.pitched_x = Some(given);
                    self.cast_way(side, name, definition, way);
                }
                self.pitched_x = None;
                continue;
            } else if alt.has("pitchX") {
                self.said("alternativeCost:declaresX");
                continue;
            }
            if alt.get("returnLand").truthy() {
                ways = self.returning(side, alt.get("returnLand"), ways);
            }
            let given = alt.get("sacrifice");
            if given.truthy() {
                let (where_, count) = (given.get("where"), number(given.get("count")) as i64);
                let lands = self.definitions[&side]
                    .values()
                    .any(|d| is_type(d, "Land".into()) && self.matches(d, where_));
                if lands {
                    ways = self.sacrificing(side, where_, count, ways);
                } else if count == 1 {
                    self.cost_sacrifice = Some((where_.clone(),));
                    for way in &ways {
                        self.cast_way(side, name, definition, way);
                    }
                    self.cost_sacrifice = None;
                    continue;
                } else {
                    self.said("alternativeCost:sacrifices");
                    continue;
                }
            }
            if alt.get("when").is_map() && asked.is_none() {
                self.free_when.push((
                    side,
                    name,
                    sym!("cast:{side}:{name}@alt{at}"),
                    alt.get("when").clone(),
                ));
                if self.commands(side, name) {
                    self.free_when.push((
                        side,
                        name,
                        sym!("cast:{side}:{name}{FROM_COMMAND}@alt{at}"),
                        alt.get("when").clone(),
                    ));
                }
                for n in 0..self.yard_ways.get(&side).map_or(0, Vec::len) {
                    self.free_when.push((
                        side,
                        name,
                        sym!("cast:{side}:{name}{FROM_YARD}{n}@alt{at}"),
                        alt.get("when").clone(),
                    ));
                }
            }
            variants.extend(ways);
        }
        let paid = kicker(definition);
        let from_graveyard = own_graveyard_casts(definition).next().is_some();
        for way in variants {
            self.cast_way(side, name, definition, &way);
            self.cast_from_exile(side, name, definition, &way);
            let (suffix, reads, extra, cost) = way;
            if from_graveyard {
                // "you may cast this card from your graveyard": the same cast from there (`own_graveyard_gates`)
                if suffix.is_empty() || suffix.starts_with("@flash") {
                    self.cast(
                        side,
                        name,
                        definition,
                        sym!("{suffix}@fromGraveyard"),
                        &reads,
                        &extra,
                        &cost,
                        "gy".into(),
                        "graveyard".into(),
                        None,
                        &[],
                        None,
                    );
                    if paid.is_some() {
                        self.said("castFromGraveyard:kicker");
                    }
                } else if !suffix.starts_with("@free") {
                    self.said("castFromGraveyard:otherCost");
                }
            }
            if let Some((mana, sacrifices, where_)) = paid
                .as_ref()
                .filter(|_| suffix.is_empty() || suffix.starts_with("@flash"))
            {
                // its kicker paid too: its mana with the spell's, the permanent it sacrifices (`cast`), the kicked
                // branch of its effects (CR 702.33d)
                let cost = Ir::from(sym!("{}{mana}", text_or(&cost)));
                self.cast(
                    side,
                    name,
                    definition,
                    sym!("{suffix}@kicked"),
                    &reads,
                    &extra,
                    &cost,
                    "hand".into(),
                    "graveyard".into(),
                    None,
                    &[],
                    Some((*mana, *sacrifices, where_)),
                );
            }
        }
        for ability in &abilities {
            let kind = text_of(ability.get("kind"));
            if GRAVEYARD_CASTS.iter().any(|(k, _)| kind == *k) {
                self.graveyard_cast(side, name, definition, kind, ability, window);
            }
        }
    }

    /// `_sacrificing`: the casts that sacrifice `count` lands (Fireblast: two Mountains): one per set of lands the
    /// filter accepts, untapped or tapped, the tapped ones first.
    pub fn sacrificing(&mut self, side: Sym, where_: &Ir, count: i64, ways: Vec<Way>) -> Vec<Way> {
        let lands: Vec<(Sym, String)> = self
            .sorted_definitions(side)
            .into_iter()
            .filter(|(_, d)| is_type(d, "Land".into()) && self.matches(d, where_))
            .flat_map(|(c, _)| {
                [
                    (sym!("tapped:{side}:{c}"), format!("{c}@tapped")),
                    (sym!("bf:{side}:{c}"), c.to_string()),
                ]
            })
            .collect();
        let sets = combinations(lands.len(), count.max(0) as usize, true);
        ways.iter()
            .flat_map(|(suffix, reads, extra, cost)| {
                let lands = &lands;
                sets.iter().map(move |chosen| {
                    let named: Vec<&str> = chosen.iter().map(|i| lands[*i].1.as_str()).collect();
                    let mut taken = extra.clone();
                    taken.extend(chosen.iter().map(|i| (lands[*i].0, one())));
                    taken.extend([
                        (sym!("lands:{side}"), constant(count as f64)),
                        (sym!("perms:{side}"), constant(count as f64)),
                    ]);
                    (
                        sym!("{suffix}{SACRIFICING}{}", named.join("+")),
                        reads.clone(),
                        taken,
                        cost.clone(),
                    )
                })
            })
            .collect()
    }

    /// `free_cost_gates`: an alternative cost with a condition is only there while it holds. Run once every kind is
    /// registered.
    pub fn free_cost_gates(&mut self) {
        self.settle_bases();
        for (side, name, prefix, condition) in self.free_when.clone() {
            self.now_reading(side, name, -1);
            let mut guards: Vec<Guard> = vec![];
            for mut part in conjuncts(&condition) {
                if part.kind() == "spellCastOrdinal" && part.get("period").text() == "game" {
                    let cast_before = self.count_casts(side, "game".into(), &Ir::Null);
                    guards.push(Guard::le(
                        cast_before,
                        constant(number(part.get("ordinal")) - 1.0),
                    ));
                    continue;
                }
                if part.kind() == "playerQuantifier"
                    && part.get("quantifier").text() == "some"
                    && part.get("players").kind() == "opponentsOf"
                {
                    part = of_opponent(part.get("condition"));
                }
                let read = match self.activation_gate(side, name, -1, &part) {
                    Some(guard) => Some(vec![guard]),
                    None => self
                        .condition_read(&part, side, name, -1)
                        .map(|(holds, _)| holds),
                };
                match read {
                    Some(more) => guards.extend(more),
                    None => self.said(sym!("alternativeCost:{}", text_of(part.get("kind")))),
                }
            }
            for id in self.net.transitions.ids() {
                if id.starts_with(prefix.as_str()) && self.net.transitions.need(id).is("cast") {
                    self.at(id).guards.extend(&guards);
                }
            }
            // the casts the targeted ones were made from: what both have is the cast's, not its resolution's
            // (`held_targets`)
            let mut bases: Map<Sym, Arc<Transition>> = Map::default();
            let made: Vec<Sym> = self.target_bases.keys().copied().collect();
            for id in made {
                let base = self.target_bases[&id].clone();
                let listed = !self.own_bases.contains_key(&id)
                    && self.net.transitions.listed(base.id).is_some();
                if !listed && base.is("cast") && base.id.starts_with(prefix.as_str()) {
                    let gated = bases.entry(base.id).or_insert_with(|| {
                        let mut gated = (*base).clone();
                        gated.guards.extend(&guards);
                        Arc::new(gated)
                    });
                    self.target_bases.insert(id, gated.clone());
                }
            }
        }
        self.reading = None;
        for (place, (side, _, names)) in self.net.cast_counts.clone() {
            for id in self.net.transitions.ids() {
                let t = self.net.transitions.need(id);
                if t.is("cast")
                    && t.side == Some(side)
                    && names
                        .as_ref()
                        .is_none_or(|names| names.contains(&who(t.card)))
                {
                    self.at(id).outputs.push((place, one()));
                }
            }
        }
    }

    /// `_returning`: the casts that return a permanent of `side`'s to its hand (Daze: an Island): one per land the
    /// filter accepts, untapped or tapped. As they were for an opponent of whom no such land is known.
    pub fn returning(&mut self, side: Sym, where_: &Ir, ways: Vec<Way>) -> Vec<Way> {
        let lands: Vec<Sym> = self
            .sorted_definitions(side)
            .into_iter()
            .filter(|(_, d)| is_type(d, "Land".into()) && self.matches(d, where_))
            .map(|(c, _)| c)
            .collect();
        if lands.is_empty() && side != "me" {
            return ways;
        }
        let mut out = vec![];
        for (suffix, reads, extra, cost) in &ways {
            for land in &lands {
                for zone in ["bf", "tapped"] {
                    let mut taken = extra.clone();
                    taken.extend([
                        (sym!("{zone}:{side}:{land}"), one()),
                        (sym!("lands:{side}"), one()),
                        (sym!("perms:{side}"), one()),
                    ]);
                    out.push((
                        sym!("{suffix}{RETURNING}{land}{}", super::tools::tag(zone)),
                        reads.clone(),
                        taken,
                        cost.clone(),
                    ));
                }
            }
        }
        out
    }

    /// `_free_casts`: the casts a permanent in play gives for no mana (Omniscience; Aluren, for both players and as
    /// though they had flash). Not a spell with {X}: its X would be 0.
    pub fn free_casts(&mut self, side: Sym, definition: &Ir, window: Sym) -> Vec<Way> {
        if text_or(definition.get("manaCost")).contains("{X}") {
            return vec![];
        }
        let mut out: Map<String, Way> = Map::default();
        for (owner, source, rule) in &self.statics {
            for modifier in rule.get("modifiers").items() {
                if !modifier.is_map()
                    || !gives_free_casts(modifier)
                    || rule.get("condition").truthy()
                {
                    continue;
                }
                let everyone = modifier.get("players").kind() == "eachPlayer";
                if (*owner != side && !everyone) || !self.matches(definition, modifier.get("where"))
                {
                    continue;
                }
                let when = if modifier.get("asThoughFlash").truthy() {
                    instant_window(&side)
                } else {
                    window
                };
                let whose = if *owner == side {
                    source.to_string()
                } else {
                    format!("{source} ({owner})")
                };
                let way = (
                    sym!("@free:{whose}"),
                    vec![(when, one()), (sym!("bf:{owner}:{source}"), one())],
                    vec![],
                    "{0}".into(),
                );
                out.insert(whose, way);
            }
        }
        out.into_values().collect()
    }

    /// `given_casts`: the cards an effect gives to cast without paying ("cascade", "you may play the exiled card", a
    /// copy of an imprinted card): `giveReq:` asks for one. The card waits (`given:side:card`, `copied:` for a copy)
    /// until it is cast or left, before anyone does anything else.
    pub fn given_casts(&mut self) {
        let mut waits: Vec<Sym> = vec![];
        for side in self.net.players.clone() {
            let mut zones: Vec<(Sym, Sym)> = self
                .gives
                .values()
                .filter(|(q, _, _)| *q == side)
                .map(|(_, _, g)| (g.zone(), if g.copy { "nowhere".into() } else { g.after }))
                .collect();
            // the cards suspended: cast for free once their last time counter is gone (`suspend`)
            let mut timed: Vec<(Sym, Sym)> = self
                .suspended
                .keys()
                .filter(|(q, _)| *q == side)
                .map(|(_, card)| {
                    (
                        *card,
                        if is_type(&self.card_def(side, *card), "Creature".into()) {
                            "givenReady"
                        } else {
                            "given"
                        }
                        .into(),
                    )
                })
                .collect();
            timed.sort();
            zones.extend(timed.iter().map(|(_, zone)| (*zone, Sym::new("graveyard"))));
            zones.sort();
            zones.dedup();
            for (zone, after) in zones {
                let all = self.rule_place(sym!("{zone}:{side}"), side);
                waits.push(all);
                let requests: Vec<Sym> = self
                    .gives
                    .iter()
                    .filter(|(_, (q, _, g))| *q == side && g.zone() == zone)
                    .map(|(request, _)| *request)
                    .collect();
                let mut names: Set<Sym> = requests
                    .into_iter()
                    .flat_map(|request| self.given_by(request))
                    .collect();
                names.extend(
                    timed
                        .iter()
                        .filter(|(_, to)| *to == zone)
                        .map(|(card, _)| *card),
                );
                let built: Set<Sym> = self.net.transitions.ids().into_iter().collect();
                for card in sorted(&names) {
                    self.rule_place(sym!("{zone}:{side}:{card}"), side);
                    let definition = self.card_def(side, card);
                    let extra: Arcs = if zone == "copied" {
                        vec![]
                    } else {
                        vec![(sym!("exile:{side}"), one())]
                    };
                    self.cast(
                        side,
                        card,
                        &definition,
                        sym!("@{zone}"),
                        &[],
                        &extra,
                        &"{0}".into(),
                        zone,
                        after,
                        None,
                        &[],
                        None,
                    );
                    if let Some((mana, sacrifices, where_)) = kicker(&definition) {
                        // its additional costs may still be paid (CR 601.2f-h)
                        let cost: Ir = if mana.is_empty() {
                            "{0}".into()
                        } else {
                            mana.into()
                        };
                        self.cast(
                            side,
                            card,
                            &definition,
                            sym!("@{zone}@kicked"),
                            &[],
                            &extra,
                            &cost,
                            zone,
                            after,
                            None,
                            &[],
                            Some((mana, sacrifices, &where_)),
                        );
                    }
                }
                if zone == "givenReady" {
                    // haste until its controller loses it: ready from now on, as if it had been there
                    let front = format!("new:{side}:");
                    for id in self
                        .net
                        .transitions
                        .ids()
                        .into_iter()
                        .filter(|id| !built.contains(id))
                    {
                        for (place, _) in &mut self.at(id).outputs {
                            if place.starts_with(&front) {
                                *place = sym!("bf:{}", &place.as_str()[4..]);
                            }
                        }
                    }
                }
            }
            let ready: Set<Sym> = timed.iter().map(|(_, zone)| *zone).collect();
            for (card, zone) in &timed {
                let due = self.rule_place(sym!("suspendDue:{side}:{card}"), side);
                waits.push(due);
                self.net.add(Transition {
                    urgent: true,
                    inputs: vec![(due, one())],
                    outputs: vec![
                        (sym!("{zone}:{side}"), one()),
                        (sym!("{zone}:{side}:{card}"), one()),
                    ],
                    guards: sorted(&ready)
                        .into_iter()
                        .map(|z| waits_for(sym!("{z}:{side}")))
                        .collect(),
                    provenance: ir!({"card": *card, "suspended": true}),
                    ..Transition::new(
                        sym!("give:suspend:{side}:{card}"),
                        "clear",
                        Some(side),
                        Some(*card),
                        sym!("{card} has no time counter left"),
                    )
                });
            }
        }
        let mut gives: Vec<_> = self
            .gives
            .iter()
            .map(|(request, asked)| (*request, asked.clone()))
            .collect();
        gives.sort_by_key(|(request, _)| *request);
        for (request, (side, name, give)) in gives {
            if give.source == "search" {
                continue; // the move that searches takes the card (`expand_picked`)
            }
            waits.push(request);
            if give.source == "top" {
                self.top_revealed(request, side, name, &give);
                continue;
            }
            let zone = give.zone();
            let prov =
                ir!({"card": name, "gives": request, "rest": give.rest, "source": give.source});
            let wait = waits_for(sym!("{zone}:{side}"));
            let short = &request.as_str()["giveReq:".len()..];
            let mut origins: Vec<Sym> = vec![];
            for card in self.given_by(request) {
                let held = give.source == "held";
                let out = [
                    (sym!("{zone}:{side}"), one()),
                    (sym!("{zone}:{side}:{card}"), one()),
                ];
                let origin = match give.source.as_str() {
                    "held" => sym!("held:{side}:{name}:{side}:{card}"),
                    "until" => sym!("lib:{side}:{card}"),
                    _ => sym!("gy:{side}:{card}"),
                };
                if !held && !self.net.has(origin) {
                    continue;
                }
                origins.push(self.rule_place(origin, side));
                let id = sym!("give:{short}:{card}");
                let provenance = ir!({..prov, "given": card});
                if held {
                    let from = (origin, one());
                    self.net.add(Transition {
                        urgent: true,
                        inputs: [(request, one())]
                            .into_iter()
                            .chain((!give.copy).then_some(from))
                            .collect(),
                        reads: give.copy.then_some(from).into_iter().collect(),
                        outputs: out.to_vec(),
                        guards: vec![wait],
                        provenance,
                        ..Transition::new(
                            id,
                            "clear",
                            Some(side),
                            Some(name),
                            sym!("{name} gives {card} to cast"),
                        )
                    });
                    continue;
                }
                let whole = sym!("{}:{side}", parts(origin).0);
                let mut outputs: Arcs = vec![(sym!("exile:{side}"), one())];
                outputs.extend((give.source == "until").then(|| (sym!("libOut:{side}"), one())));
                outputs.extend(out);
                self.net.add(Transition {
                    inputs: vec![(request, one()), (whole, one()), (origin, one())],
                    guards: vec![wait],
                    outputs,
                    provenance,
                    ..Transition::new(
                        id,
                        "draw",
                        Some(side),
                        Some(card),
                        sym!("{name} finds {card}"),
                    )
                });
            }
            self.net.add(Transition {
                urgent: true,
                inputs: vec![(request, tok(request))],
                guards: [some_in(request)]
                    .into_iter()
                    .chain(origins.into_iter().map(none_in))
                    .collect(),
                provenance: prov,
                ..Transition::new(
                    sym!("give:{short}:none"),
                    "clear",
                    Some(side),
                    Some(name),
                    sym!("{name} finds no card"),
                )
            });
        }
        let given: Vec<Sym> = self
            .net
            .places
            .keys()
            .copied()
            .filter(|p| GIVEN.iter().any(|g| p.starts_with(g)) && p.matches(':').count() >= 2)
            .collect();
        for place in given {
            let (zone, side, card) = parts(place);
            let kept = zone == "givenKept";
            let mut t = Transition::new(
                sym!("leave:{place}"),
                "trigger",
                Some(side.into()),
                Some(card.into()),
                sym!("{card} is not cast"),
            );
            t.inputs = vec![(place, one()), (sym!("{zone}:{side}"), one())];
            if kept {
                t.inputs.push((sym!("exile:{side}"), one()));
                t.outputs = vec![
                    (sym!("hand:{side}"), one()),
                    (sym!("hand:{side}:{card}"), one()),
                ];
            }
            t.provenance = ir!({"card": card, "declined": true});
            self.net.add(t);
        }
        self.put_back_on_top();
        self.given_waits = waits.into_iter().map(waits_for).collect();
    }

    /// Suspend (CR 702.62): whenever its owner could begin to cast the card from hand, they may pay its cost and exile it
    /// with N time counters (`suspended:side:card:n`, the cards that have n left), a special action: nobody answers it. One
    /// counter goes at each of their upkeeps (`time_counters`); with the last, the card is cast without paying for it, or
    /// stays in exile (`given_casts`).
    fn suspend(&mut self, side: Sym, name: Sym, definition: &Ir, window: Sym) {
        for (index, rule) in definition.get("rules").items().iter().enumerate() {
            let ability = rule.get("ability");
            if rule.kind() != "keywordAbility" || ability.kind() != "suspend" {
                continue;
            }
            let (cost, counters) = (ability.get("cost"), ability.get("timeCounters"));
            let whole = match counters {
                Ir::Int(n) if *n >= 1 => Some(*n as i64),
                _ => None,
            };
            let Some(counters) = whole.filter(|_| {
                cost.kind() == "payMana"
                    && !cost.get("manaCost").py_str().contains("{X}")
                    && !self.suspended.contains_key(&(side, name))
            }) else {
                self.said("keyword:suspend");
                continue;
            };
            self.suspended.insert((side, name), counters);
            let left: Vec<Sym> = (1..=counters)
                .map(|n| self.rule_place(sym!("suspended:{side}:{name}:{n}"), side))
                .collect();
            let (mana, generic) = self.mana_cost_arcs(side, cost.get("manaCost"), &[], false);
            let exile = self.net.place(sym!("exile:{side}"), "zone", Some(side));
            let guards = self
                .prohibited
                .get(&sym!("cast:{side}"))
                .into_iter()
                .flatten()
                .map(|p| none_in(*p).family(Family::Prohibition))
                .collect();
            self.net.add(Transition {
                inputs: [
                    (sym!("hand:{side}"), one()),
                    (sym!("hand:{side}:{name}"), one()),
                ]
                .into_iter()
                .chain(mana)
                .collect(),
                reads: vec![(window, one())],
                outputs: vec![(exile, one()), (left[left.len() - 1], one())],
                generic,
                guards,
                provenance: ir!({"card": name, "ability": index as i64, "special": true}),
                ..Transition::new(
                    sym!("suspend:{side}:{name}"),
                    "activate",
                    Some(side),
                    Some(name),
                    sym!("{side} suspends {name}"),
                )
            });
        }
    }

    /// Impending (CR 702.176): the card cast for that cost, a creature spell still, enters with its time counters.
    fn impending(&mut self, side: Sym, name: Sym, definition: &Ir, window: Sym) {
        let Some((cost, counters)) = impending(definition) else {
            let mut abilities = keyword_abilities(definition).into_iter();
            if abilities.any(|a| a.kind() == "impending") {
                self.said("keyword:impending");
            }
            return;
        };
        let waiting = impending_name(name, counters);
        self.cast(
            side,
            waiting,
            &self.card_def(side, waiting),
            "".into(),
            &[(window, one())],
            &[],
            &cost,
            "hand".into(),
            "graveyard".into(),
            Some(name),
            &[],
            None,
        );
    }

    /// At the beginning of its controller's end step, a permanent cast for its impending cost loses a time counter; with the
    /// last, it is the creature, tapped or not as it was.
    fn impending_counters(&mut self) {
        for side in self.net.players.clone() {
            let end = phase_place(&side, "end");
            for (name, definition) in self.own_cards(side) {
                let Some((_, counters)) = impending(&definition) else {
                    continue;
                };
                let shown = |b: &Self, name: Sym| {
                    let held = b.net.cards.get(&sym!("{side}:{name}"));
                    held.map_or(0, |c| c.presence.len())
                };
                if shown(self, name) != shown(self, impending_name(name, counters)) {
                    self.said("impending:statics"); // what it does as a creature only
                }
                for t in self.net.transitions.all() {
                    if !t.is("pass") || !t.outputs.iter().any(|(p, _)| *p == end) {
                        continue;
                    }
                    for zone in ["bf", "tapped", "new"] {
                        let place = |name: Sym| sym!("{zone}:{side}:{name}");
                        let last = place(impending_name(name, 1));
                        if !self.net.has(last) {
                            continue;
                        }
                        self.net.place(place(name), "card", Some(side));
                        let t = self.at(t.id);
                        t.outputs.push((sym!("creatures:{side}"), tok(last)));
                        t.transfers.push((last, place(name)));
                        t.transfers.extend((2..=counters).map(|n| {
                            (
                                place(impending_name(name, n)),
                                place(impending_name(name, n - 1)),
                            )
                        }));
                    }
                }
            }
        }
    }

    /// Each suspended card loses a time counter as its owner's upkeep begins. Run once the passes are built.
    pub fn time_counters(&mut self) {
        self.impending_counters();
        let mut suspended: Vec<((Sym, Sym), i64)> =
            self.suspended.iter().map(|(key, n)| (*key, *n)).collect();
        suspended.sort();
        for ((side, card), counters) in suspended {
            let places: Vec<Sym> = std::iter::once(sym!("suspendDue:{side}:{card}"))
                .chain((1..=counters).map(|n| sym!("suspended:{side}:{card}:{n}")))
                .collect();
            let upkeep = phase_place(&side, "upkeep");
            for t in self.net.transitions.all() {
                if t.is("pass") && t.outputs.iter().any(|(p, _)| *p == upkeep) {
                    self.at(t.id)
                        .transfers
                        .extend(places.windows(2).map(|pair| (pair[1], pair[0])));
                }
            }
        }
    }

    /// `play_exiled`: cards exiled that their owner may play from there (`exiled_to_play`): played at their cost and
    /// their timing from exile (`playable:side:card`), or left there once the turn is over. The cards of the top are
    /// named by chance, as draws are, but are no draws.
    pub fn play_exiled(&mut self) {
        for side in self.net.players.clone() {
            let any = self.definitions[&side]
                .values()
                .flat_map(|d| d.get("rules").items())
                .any(|r| exiled_to_play(r).is_some());
            if !any {
                continue;
            }
            let built: Set<Sym> = self.net.transitions.ids().into_iter().collect();
            let mut cards = self.own_cards(side);
            cards.retain(|(c, d)| !self.borrowed[&side].contains(c) && split_faces(d).is_empty());
            for (card, definition) in &cards {
                self.rule_place(sym!("playable:{side}:{card}"), side);
                self.rule_place(sym!("playableNext:{side}:{card}"), side);
                if is_type(definition, "Land".into()) {
                    self.land_play(side, *card, definition, None, "playable".into());
                } else if definition.get("manaCost").truthy() {
                    let window = window_of(side, definition);
                    self.cast(
                        side,
                        *card,
                        definition,
                        "@exiled".into(),
                        &[(window, one())],
                        &[],
                        definition.get("manaCost"),
                        "playable".into(),
                        "graveyard".into(),
                        None,
                        &[],
                        None,
                    );
                }
            }
            let (counted, exile) = (sym!("playable:{side}"), sym!("exile:{side}"));
            for id in self.net.transitions.ids() {
                // exile counts them
                if !built.contains(&id) && self.net.transitions.need(id).takes(counted) {
                    self.at(id)
                        .inputs
                        .iter_mut()
                        .filter(|(p, _)| *p == counted)
                        .for_each(|arc| arc.0 = exile);
                }
            }
            for when in ["now", "next"] {
                let kept: &[&str] = if when == "next" {
                    &["playableNext", "playable"]
                } else {
                    &["playable"]
                };
                let request = self.rule_place(sym!("exileReq:{side}:top:{when}"), side);
                let library = sym!("lib:{side}");
                let prov = ir!({"exiles": request});
                self.net.add(Transition {
                    urgent: true,
                    inputs: vec![(request, tok(request))],
                    guards: vec![some_in(request), none_in(library)],
                    provenance: prov.clone(),
                    ..Transition::new(
                        sym!("exile:{side}:top:{when}:none"),
                        "clear",
                        Some(side),
                        None,
                        sym!("{side} has no card left to exile"),
                    )
                });
                for (card, _) in &cards {
                    let named = sym!("{library}:{card}");
                    if !self.net.has(named) {
                        continue;
                    }
                    let mut outputs = vec![(exile, one()), (sym!("libOut:{side}"), one())];
                    outputs.extend(
                        kept.iter()
                            .map(|zone| (sym!("{zone}:{side}:{card}"), one())),
                    );
                    self.net.add(Transition {
                        inputs: vec![(request, one()), (library, one()), (named, one())],
                        outputs,
                        provenance: prov.clone(),
                        ..Transition::new(
                            sym!("exile:{side}:top:{when}:{card}"),
                            "draw",
                            Some(side),
                            Some(*card),
                            sym!("{side} exiles {card}, to be played from there"),
                        )
                    });
                }
                let request = self.rule_place(sym!("exileReq:{side}:hand:{when}"), side);
                let hand = sym!("hand:{side}");
                let held: Vec<Sym> = cards
                    .iter()
                    .map(|(c, _)| *c)
                    .filter(|c| self.net.has(sym!("{hand}:{c}")))
                    .collect();
                let draws = self.rule_place(sym!("drawReq:{side}"), side);
                let mut inputs = vec![(request, one()), (hand, tok(hand))];
                inputs.extend(held.iter().map(|c| sym!("{hand}:{c}")).map(|p| (p, tok(p))));
                let mut outputs = vec![(exile, tok(hand)), (draws, tok(hand))];
                for zone in kept {
                    outputs.extend(
                        held.iter()
                            .map(|c| (sym!("{zone}:{side}:{c}"), tok(sym!("{hand}:{c}")))),
                    );
                }
                self.net.add(Transition {
                    urgent: true,
                    inputs,
                    outputs,
                    provenance: ir!({"exiles": request}),
                    ..Transition::new(
                        sym!("exile:{side}:hand:{when}"),
                        "clear",
                        Some(side),
                        None,
                        sym!("{side} exiles their hand, to be played from there, and draws"),
                    )
                });
            }
        }
    }

    /// `exiled_first`: nobody does anything else while cards are being exiled (CR 608.2). Run once every move is built.
    pub fn exiled_first(&mut self) {
        let waits: Vec<Guard> = self
            .net
            .places_from("exileReq:")
            .into_iter()
            .map(waits_for)
            .collect();
        self.nobody_before(&waits);
    }

    /// `_given_by`: the cards a request may give: those its filter accepts, or those its source may hold (an imprint
    /// names them).
    pub fn given_by(&mut self, request: Sym) -> Vec<Sym> {
        let (side, name, give) = &self.gives[&request];
        let mark = format!("held:{side}:{name}:{side}:");
        let imprinted: Set<Sym> = if give.copy {
            self.net
                .places
                .keys()
                .filter_map(|p| p.strip_prefix(mark.as_str()))
                .map(Sym::new)
                .collect()
        } else {
            Set::default()
        };
        let mut cards = self.givable(*side, &give.where_);
        cards.retain(|c| imprinted.is_empty() || imprinted.contains(c));
        cards
    }

    /// `given_first`: nobody does anything else while a card given to cast waits for its answer.
    pub fn given_first(&mut self) {
        if self.given_waits.is_empty() {
            return;
        }
        let waits = self.given_waits.clone();
        for id in self.net.transitions.ids() {
            let t = self.at(id);
            let given = t
                .inputs
                .iter()
                .any(|(p, _)| GIVEN.iter().any(|g| p.starts_with(g)));
            if t.is("pass")
                || PRIORITY_MOVES.contains(&t.kind.as_str()) && t.side.is_some() && !given
            {
                t.guards.extend(&waits);
            }
        }
    }

    /// `recast_casts`: a card exiled so that its owner may cast it from there for a given cost: that cast, at the
    /// card's own timing.
    pub fn recast_casts(&mut self) {
        let mut recasts: Vec<_> = self
            .recasts
            .iter()
            .map(|(place, how)| (*place, *how))
            .collect();
        recasts.sort();
        for (place, (side, card, cost)) in recasts {
            let definition = self.card_def(side, card);
            let reducers = self.reducers_of(side, &definition);
            let (mana, generic) = self.mana_cost_arcs(side, &cost.into(), &reducers, false);
            let mut inputs = vec![(place, one()), (sym!("exile:{side}"), one())];
            inputs.extend(mana);
            let mut outputs = vec![(sym!("storm:{side}"), one())];
            outputs.extend(self.enter_arcs(side, card, &definition, true));
            outputs.extend(self.cast_signal(side, &definition));
            self.net.add(Transition {
                inputs,
                reads: vec![(window_of(side, &definition), one())],
                generic,
                guards: self.casts_prohibited(side),
                outputs,
                provenance: ir!({"card": card, "path": "manaCost", "picks": card, "from": "exile"}),
                ..Transition::new(
                    sym!("cast:{side}:{card}@recast"),
                    "cast",
                    Some(side),
                    Some(card),
                    sym!("{side} casts {card} from exile"),
                )
            });
        }
    }
    fn casts_prohibited(&self, side: Sym) -> Vec<Guard> {
        self.prohibited
            .get(&sym!("cast:{side}"))
            .into_iter()
            .flatten()
            .map(|p| none_in(*p).family(Family::Prohibition))
            .collect()
    }

    /// `face_play`: one face of a split or modal double-faced card in the hand: a land face is played as a land, any
    /// other face cast for its own cost and timing (CR 709.3, 712.12).
    pub fn face_play(&mut self, side: Sym, face: Sym, card: Sym) {
        let definition = self.card_def(side, face);
        if is_type(&definition, "Land".into()) {
            self.land_play(side, face, &definition, Some(card), "hand".into());
            return;
        }
        let window = window_of(side, &definition);
        self.cast(
            side,
            face,
            &definition,
            "".into(),
            &[(window, one())],
            &[],
            definition.get("manaCost"),
            "hand".into(),
            "graveyard".into(),
            Some(card),
            &[],
            None,
        );
    }

    /// `adventure_casts`: an Adventure is cast from the hand with its card, for its own cost and timing; the card then
    /// goes to exile on an adventure, from where it may be cast for its own cost (CR 715.3, 715.4).
    pub fn adventure_casts(&mut self, side: Sym, adventure: Sym, card: Sym) {
        let (spell, definition) = (self.card_def(side, adventure), self.card_def(side, card));
        let window = window_of(side, &spell);
        self.cast(
            side,
            adventure,
            &spell,
            "".into(),
            &[(window, one())],
            &[],
            spell.get("manaCost"),
            "hand".into(),
            "adventure".into(),
            Some(card),
            &[],
            None,
        );
        let own = text_or(definition.get("manaCost"))
            .as_str()
            .split(" // ")
            .next()
            .unwrap_or("");
        let timing = window_of(side, &definition);
        self.cast(
            side,
            card,
            &definition,
            "@adventure".into(),
            &[(timing, one())],
            &[(sym!("exile:{side}"), one())],
            &own.into(),
            "adventure".into(),
            "graveyard".into(),
            None,
            &[],
            None,
        );
    }

    /// `graveyard_cast`: flashback and kin: cast from the graveyard for the keyword's cost; the spell is exiled after
    /// (back to the graveyard with retrace). A discard is an extra input on the hand count; escape's "exile N other cards"
    /// is asked card by card, as delve's (`delves`), and "any number of other cards with N card types among them" by type
    /// (`escape_types`). A cost of several sacrifices alike, and nothing else, is given up one by one before the cast
    /// (`offered_sacrifices`); another cost of several is not read: no cast then.
    pub fn graveyard_cast(
        &mut self,
        side: Sym,
        name: Sym,
        definition: &Ir,
        kind: Sym,
        ability: &Ir,
        window: Sym,
    ) {
        let after: Sym = graveyard_cast(&kind).unwrap_or("graveyard").into();
        let costs: Vec<&Ir> = [ability.get("cost")]
            .into_iter()
            .chain(ability.get("costs").items())
            .filter(|c| c.is_map())
            .flat_map(|c| {
                if c.kind() == "compositeCost" {
                    c.get("costs").items().iter().collect()
                } else {
                    vec![c]
                }
            })
            .collect();
        let given: Vec<&Ir> = costs
            .iter()
            .copied()
            .filter(|c| c.kind() == "sacrificePermanent")
            .collect();
        let suffix = sym!("@{kind}");
        if given.len() > 1 {
            if given.len() == costs.len()
                && given
                    .iter()
                    .all(|c| c.get("where") == given[0].get("where"))
            {
                let offered = self.rule_place(sym!("offered:{side}:{name}"), side);
                self.offered.insert(
                    offered,
                    (
                        side,
                        name,
                        given[0].get("where").clone(),
                        given.len() as i64,
                    ),
                );
                self.cast(
                    side,
                    name,
                    definition,
                    suffix,
                    &[(window, one())],
                    &[(offered, constant(given.len() as f64))],
                    &"{0}".into(),
                    "gy".into(),
                    after,
                    None,
                    &[],
                    None,
                );
                return;
            }
            self.said(sym!("{kind}:sacrifices"));
            return;
        }
        let mut mana_cost = definition.get("manaCost").clone();
        let mut extra: Arcs = vec![];
        let mut reads: Arcs = vec![(window, one())];
        let mut asked_out: Arcs = vec![];
        let mut types = 0_usize;
        let hand = sym!("hand:{side}");
        for cost in &costs {
            match cost.kind() {
                "payMana" => mana_cost = cost.get("manaCost").clone(),
                "exileCard" | "exileCards" => {
                    let count = if cost.get("count").is_null() {
                        one()
                    } else {
                        self.quantity(cost.get("count"), side)
                    };
                    extra.push((sym!("gy:{side}"), count));
                    self.net.place(sym!("exile:{side}"), "zone", Some(side));
                }
                "exileGraveyardCards" => {
                    self.net.place(sym!("exile:{side}"), "zone", Some(side));
                    let (asked, among) = (
                        cost.get("quantity").get("count"),
                        cost.get("aggregateCondition"),
                    );
                    let number = if asked.is_null() {
                        None
                    } else {
                        self.quantity(asked, side).constant()
                    };
                    if among.kind() == "distinctCardTypesAtLeast" && !cost.get("where").truthy() {
                        types = self
                            .quantity(among.get("count"), side)
                            .constant()
                            .unwrap_or(0.0) as usize;
                    } else if let Some(number) =
                        number.filter(|_| !among.truthy() && !cost.get("where").truthy())
                    {
                        asked_out.push((
                            self.rule_place(sym!("delveReq:{side}"), side),
                            constant(number),
                        ));
                        reads.push((sym!("gy:{side}"), constant(number + 1.0))); // (and the card itself)
                    } else {
                        self.said(sym!("{kind}:exileGraveyardCards"));
                        extra.push((
                            sym!("gy:{side}"),
                            constant(number.filter(|n| *n != 0.0).unwrap_or(1.0)),
                        ));
                    }
                }
                "discardCard" | "discardCards" => extra.push((hand, one())),
                "payLife" => {
                    let amount = self.quantity(cost.get("amount"), side);
                    extra.push(("life".into(), amount));
                }
                _ => {}
            }
        }
        if matches!(kind.as_str(), "jumpStart" | "graveyardCastWithDiscard")
            && !extra.iter().any(|(p, _)| *p == hand)
        {
            extra.push((hand, one()));
        }
        if !given.is_empty() && !costs.iter().any(|c| c.kind() == "payMana") {
            mana_cost = "{0}".into(); // the sacrifice is the whole cost
        }
        self.cost_sacrifice = given.first().map(|c| (c.get("where").clone(),));
        if types > 0 {
            self.escape_types(
                side, name, definition, kind, &reads, &extra, &mana_cost, types, &asked_out,
            );
        } else {
            self.cast(
                side,
                name,
                definition,
                suffix,
                &reads,
                &extra,
                &mana_cost,
                "gy".into(),
                after,
                None,
                &asked_out,
                None,
            );
        }
        self.cost_sacrifice = None;
    }

    /// `_escape_types`: "Exile any number of other cards from your graveyard with four or more card types among them"
    /// (CR 702.138): one cast per set of four types, each asking the exile of a card that has it (`delveReq:side:type`,
    /// `delves`). It needs another card of each of these types there.
    #[allow(clippy::too_many_arguments)]
    fn escape_types(
        &mut self,
        side: Sym,
        name: Sym,
        definition: &Ir,
        kind: Sym,
        reads: &[(Sym, Expr)],
        extra: &[(Sym, Expr)],
        mana_cost: &Ir,
        least: usize,
        paid_out: &[(Sym, Expr)],
    ) {
        let after: Sym = graveyard_cast(&kind).unwrap_or("graveyard").into();
        let by_type = self.graveyard_cards_by_type(side);
        let mut types: Vec<Sym> = by_type.keys().copied().collect();
        types.sort();
        let itself = sym!("gy:{side}:{name}");
        for chosen in combinations(types.len(), least, false) {
            let chosen: Vec<Sym> = chosen.into_iter().map(|at| types[at]).collect();
            let before: Set<Sym> = self.net.transitions.ids().into_iter().collect();
            let mut paid = paid_out.to_vec();
            for card_type in &chosen {
                paid.push((
                    self.rule_place(sym!("delveReq:{side}:{card_type}"), side),
                    one(),
                ));
            }
            let suffix = sym!(
                "@{kind}:{}",
                chosen
                    .iter()
                    .map(|t| t.as_str())
                    .collect::<Vec<_>>()
                    .join("+")
            );
            self.cast(
                side,
                name,
                definition,
                suffix,
                reads,
                extra,
                mana_cost,
                "gy".into(),
                after,
                None,
                &paid,
                None,
            );
            let made: Vec<Sym> = self
                .net
                .transitions
                .ids()
                .into_iter()
                .filter(|id| !before.contains(id))
                .collect();
            for card_type in &chosen {
                let places = &by_type[card_type];
                let asked = 1.0 + f64::from(u8::from(places.contains(&itself)));
                let there = Guard::ge(
                    places[0],
                    lin(
                        asked,
                        places[1..].iter().map(|p| (-1.0, *p, false)),
                        -BIG_GUARD,
                    ),
                );
                for id in &made {
                    self.at(*id).guards.push(there);
                }
            }
        }
    }

    /// `entry_discard_casts`: a permanent whose controller discards a card as it enters, or it goes to the graveyard
    /// instead: one cast per card of my hand it accepts (any card of the opponent's), and one that discards none.
    #[allow(clippy::too_many_arguments)]
    pub fn entry_discard_casts(
        &mut self,
        side: Sym,
        name: Sym,
        definition: &Ir,
        suffix: Sym,
        reads: &[(Sym, Expr)],
        extra: &[(Sym, Expr)],
        mana_cost: &Ir,
        where_: &Ir,
        zone: Sym,
        after: Sym,
        card: Option<Sym>,
    ) {
        let mine = side == "me";
        let cards: Vec<Sym> = if mine {
            self.own_cards(side)
                .into_iter()
                .filter(|(_, d)| self.card_matches(d, where_))
                .map(|(c, _)| c)
                .collect()
        } else {
            vec!["a card".into()]
        };
        let gone = self
            .net
            .place(sym!("discarded:{side}"), "event", Some(side));
        for given in cards {
            self.entry_paid = Some(given);
            let mut taken = extra.to_vec();
            taken.push((sym!("hand:{side}"), one()));
            let mut paid_out = vec![(sym!("gy:{side}"), one()), (gone, one())];
            if mine {
                taken.push((sym!("hand:{side}:{given}"), one()));
                paid_out.push((sym!("gy:{side}:{given}"), one()));
            }
            self.cast(
                side,
                name,
                definition,
                sym!("{suffix}+discard:{given}"),
                reads,
                &taken,
                mana_cost,
                zone,
                after,
                card,
                &paid_out,
                None,
            );
        }
        self.entry_paid = Some("".into());
        self.cast(
            side,
            name,
            definition,
            sym!("{suffix}+discard:none"),
            reads,
            extra,
            mana_cost,
            zone,
            after,
            card,
            &[],
            None,
        );
        self.entry_paid = None;
    }

    /// `modal_casts`: "Choose one or more" (CR 700.2): one cast per mode, with that mode's effects only, and one per
    /// set of several modes. Escalate makes each mode beyond the first cost its cost once more (CR 702.120a).
    #[allow(clippy::too_many_arguments)]
    pub fn modal_casts(
        &mut self,
        side: Sym,
        name: Sym,
        definition: &Ir,
        suffix: Sym,
        reads: &[(Sym, Expr)],
        extra: &[(Sym, Expr)],
        mana_cost: &Ir,
        choice: (Sym, &[Sym], i64, i64),
        zone: Sym,
        after: Sym,
        card: Option<Sym>,
        kicker: Option<(Sym, bool, &Ir)>,
    ) {
        let (decision, options, least, most) = choice;
        let mut sets: Vec<Vec<Sym>> = if least <= 1 {
            options.iter().map(|mode| vec![*mode]).collect()
        } else {
            vec![]
        };
        let escalate = self.escalate_cost(side, definition);
        if escalate.is_some() {
            let useful: Vec<Sym> = options
                .iter()
                .copied()
                .filter(|mode| self.mode_reads(side, name, definition, decision, *mode))
                .collect();
            for k in least.max(2)..=most.min(useful.len() as i64) {
                sets.extend(
                    combinations(useful.len(), k as usize, false)
                        .into_iter()
                        .map(|chosen| chosen.into_iter().map(|i| useful[i]).collect::<Vec<_>>())
                        .filter(|chosen| in_order(chosen)),
                );
            }
        }
        for chosen in sets {
            let more = chosen.len() - 1;
            let (mana, paid, discarded) = escalate
                .clone()
                .filter(|_| more > 0)
                .unwrap_or_else(|| ("".into(), vec![], vec![]));
            let times = |arcs: &[(Sym, f64)]| {
                arcs.iter()
                    .map(|(place, n)| (*place, constant(n * more as f64)))
                    .collect::<Arcs>()
            };
            let mut taken = extra.to_vec();
            taken.extend(times(&paid));
            let cost = if mana.is_empty() {
                mana_cost.clone()
            } else {
                sym!("{}{}", text_or(mana_cost), mana.as_str().repeat(more)).into()
            };
            self.only_mode = Some((decision, chosen.iter().copied().collect()));
            self.cast(
                side,
                name,
                definition,
                sym!("{suffix}#{}", joined(&chosen)),
                reads,
                &taken,
                &cost,
                zone,
                after,
                card,
                &times(&discarded),
                kicker,
            );
            self.only_mode = None;
        }
    }

    /// `_escalate_cost`: what each mode beyond the first costs: nothing without escalate; with it, mana, life, a card
    /// discarded, or several of them. None for a cost the net does not read.
    pub fn escalate_cost(
        &mut self,
        side: Sym,
        definition: &Ir,
    ) -> Option<(Sym, Vec<(Sym, f64)>, Vec<(Sym, f64)>)> {
        let first = definition
            .get("rules")
            .items()
            .iter()
            .find(|r| r.kind() == "keywordAbility" && r.get("ability").kind() == "escalate")
            .map(|r| r.get("ability").get("cost"));
        let (mut mana, mut ins, mut outs) = (String::new(), vec![], vec![]);
        let mut left: std::collections::VecDeque<&Ir> = first.into_iter().collect();
        while let Some(cost) = left.pop_front() {
            if !cost.is_map() {
                self.said("escalate:unread");
                return None;
            }
            match cost.kind() {
                "compositeCost" => left.extend(cost.get("costs").items()),
                "payMana" if cost.get("manaCost").is_str() => mana += cost.get("manaCost").text(),
                "payLife" if cost.get("amount").kind() == "integer" => {
                    ins.push(("life".into(), number(cost.get("amount").get("value"))))
                }
                "discardCard" => {
                    ins.push((sym!("hand:{side}"), 1.0));
                    outs.extend([(sym!("gy:{side}"), 1.0), (sym!("discarded:{side}"), 1.0)]);
                }
                _ => {
                    self.said(sym!("escalate:{}", text_of(cost.get("kind"))));
                    return None;
                }
            }
        }
        Some((mana.into(), ins, outs))
    }

    /// `_mode_reads`: a mode changes something the net reads: an edge of the walker, or a keyword granted.
    pub fn mode_reads(
        &mut self,
        side: Sym,
        name: Sym,
        definition: &Ir,
        decision: Sym,
        mode: Sym,
    ) -> bool {
        let rules = definition.get("rules");
        rules
            .items()
            .iter()
            .enumerate()
            .filter(|(_, rule)| rule.kind() == "spellAbility")
            .any(|(index, rule)| {
                self.edges
                    .get(&sym!("ability:{side}:{name}:{index}"))
                    .into_iter()
                    .flatten()
                    .any(|edge| {
                        selection_mode(rules, super::tools::path_of(edge)) == Some((decision, mode))
                    })
                    || modal_effects(rule.get("effects"))
                        .iter()
                        .any(|(effect, selection)| {
                            *selection == Some((decision, mode)) && effect.kind() == "grantKeyword"
                        })
            })
    }

    /// `cast`: one way to cast a card: from `zone` (hand or graveyard), then to `after` if it is no permanent;
    /// `paid_out` are what paying its additional costs makes. With storm, each effect of the spell repeats once per
    /// spell cast before it this turn. With `kicker`, the cast pays it.
    #[allow(clippy::too_many_arguments)]
    pub fn cast(
        &mut self,
        side: Sym,
        name: Sym,
        definition: &Ir,
        suffix: Sym,
        reads: &[(Sym, Expr)],
        extra: &[(Sym, Expr)],
        mana_cost: &Ir,
        zone: Sym,
        after: Sym,
        card: Option<Sym>,
        paid_out: &[(Sym, Expr)],
        kicker: Option<(Sym, bool, &Ir)>,
    ) {
        if zone == "hand" && !self.in_yard && !suffix.starts_with("@free") {
            // the same casts, whatever their cost, from the graveyard while an effect lets its player make them
            let ways = self.yard_ways.get(&side).cloned().unwrap_or_default();
            self.in_yard = true;
            for (n, (way, where_, place)) in ways.iter().enumerate() {
                if *way != "castingPermission"
                    || where_.truthy() && !self.card_matches(definition, where_)
                {
                    continue;
                }
                let mut reads = reads.to_vec();
                reads.push((*place, one()));
                self.cast(
                    side,
                    name,
                    definition,
                    sym!("{FROM_YARD}{n}{suffix}"),
                    &reads,
                    extra,
                    mana_cost,
                    "gy".into(),
                    after,
                    card,
                    paid_out,
                    kicker,
                );
            }
            self.in_yard = false;
        }
        if zone == "hand" && self.from_command_too(side, card.unwrap_or(name), suffix) {
            self.cast(
                side,
                name,
                definition,
                sym!("{FROM_COMMAND}{suffix}"),
                reads,
                extra,
                mana_cost,
                "command".into(),
                after,
                card,
                paid_out,
                kicker,
            );
        }
        if kicker.is_some() && !self.kicked {
            self.kicked = true;
            self.cast(
                side, name, definition, suffix, reads, extra, mana_cost, zone, after, card,
                paid_out, kicker,
            );
            self.kicked = false;
            return;
        }
        let rules: Vec<Ir> = definition
            .get("rules")
            .items()
            .iter()
            .filter(|r| r.is_map())
            .cloned()
            .collect();
        let after = if after == "graveyard" {
            sends_itself(&rules).unwrap_or(after)
        } else {
            after
        };
        if self.only_mode.is_none() {
            if let Some((decision, options, least, most)) = mode_choice(&rules) {
                self.modal_casts(
                    side,
                    name,
                    definition,
                    suffix,
                    reads,
                    extra,
                    mana_cost,
                    (decision, &options, least, most),
                    zone,
                    after,
                    card,
                    kicker,
                );
                return;
            }
        }
        let discards = entry_discard(definition);
        if !discards.is_null() && self.entry_paid.is_none() {
            self.entry_discard_casts(
                side, name, definition, suffix, reads, extra, mana_cost, &discards, zone, after,
                card,
            );
            return;
        }
        let key = sym!("{side}:{name}");
        let permanent = !(is_type(definition, "Instant".into())
            || is_type(definition, "Sorcery".into()))
            && self.entry_paid.is_none_or(|paid| !paid.is_empty());
        let (quiet, always) = if permanent && self.has_enter_triggers(key) {
            self.quiet_places(side, name, side, false)
        } else {
            (vec![], false)
        };
        if !quiet.is_empty() && !always && !self.quiet {
            // its enter triggers stopped while a suppression is there (`quiet_places`): a cast of its own, where they
            // do nothing
            self.quiet = true;
            self.cast(
                side,
                name,
                definition,
                sym!("{suffix}~quiet"),
                reads,
                extra,
                mana_cost,
                zone,
                after,
                card,
                &[],
                kicker,
            );
            self.quiet = false;
        }
        // a card cast for its impending cost is a creature spell until it enters
        let as_cast = definition.get("castAs");
        let spell = if as_cast.truthy() {
            definition.with("typeLine", as_cast.clone())
        } else {
            definition.clone()
        };
        let mut reducers = self.reducers_of(side, &spell);
        let commander = (zone == "command").then(|| card.unwrap_or(name));
        reducers.extend(commander.map(|own| Self::command_tax(side, own)));
        let abilities = keyword_abilities(definition);
        let convoke = abilities.iter().any(|a| a.kind() == "convoke");
        let (mana_arcs, generic) = self.mana_cost_arcs(side, mana_cost, &reducers, convoke);
        let life: Vec<Expr> = extra
            .iter()
            .filter(|(p, _)| *p == "life")
            .map(|(_, w)| *w)
            .collect();
        let extra: Arcs = extra
            .iter()
            .filter(|(p, _)| *p != "life")
            .copied()
            .collect();
        // the lands of `extra` when the cast returns, or sacrifices, them
        let lands = |mark: &str| -> Vec<Sym> {
            if !suffix.contains(mark) {
                return vec![];
            }
            extra
                .iter()
                .map(|(p, _)| parts(*p))
                .filter(|(zone, q, _)| matches!(*zone, "bf" | "tapped") && side == **q)
                .map(|(_, _, land)| Sym::new(land))
                .collect()
        };
        let (returned, lands_given) = (lands(RETURNING), lands(SACRIFICING));
        // the player each chosen mode is aimed at, when it chooses one (`mode_player`)
        let modes = self
            .only_mode
            .as_ref()
            .map_or(vec![], |(_, modes)| sorted(modes));
        let players: Vec<(Sym, Sym)> = modes
            .iter()
            .filter_map(|m| Some((*m, mode_player(&rules, *m)?)))
            .collect();
        let of = card.unwrap_or(name);
        let mut t = Transition::new(
            sym!("cast:{side}:{name}{suffix}"),
            "cast",
            Some(side),
            Some(name),
            sym!("{side} casts {name}{suffix}"),
        );
        t.inputs = vec![
            (sym!("{zone}:{side}:{of}"), one()),
            (sym!("{zone}:{side}"), one()),
        ];
        t.inputs.extend(mana_arcs);
        t.inputs.extend(extra.iter().copied());
        t.reads = reads.to_vec();
        t.generic = generic;
        t.outputs = vec![(sym!("storm:{side}"), one())];
        t.outputs
            .extend(commander.map(|own| Self::command_cast(side, own)));
        t.outputs
            .extend(life.iter().map(|w| (sym!("lifeLost:{side}"), *w)));
        t.outputs.extend(paid_out);
        t.outputs.extend(returned.iter().flat_map(|land| {
            [
                (sym!("hand:{side}:{land}"), one()),
                (sym!("hand:{side}"), one()),
            ]
        }));
        t.outputs.extend(lands_given.iter().flat_map(|land| {
            [
                (sym!("gy:{side}:{land}"), one()),
                (sym!("gy:{side}"), one()),
            ]
        }));
        t.provenance = ir!({"card": name, "path": "manaCost"});
        if self.only_mode.is_some() {
            t.tell("mode", joined(&modes));
        }
        if modes.len() > 1 {
            let mut plain: Vec<Sym> = modes
                .iter()
                .map(|m| Sym::new(m.as_str().split('*').next().unwrap_or("")))
                .collect();
            plain.sort();
            t.tell("modes", Ir::list(plain));
        }
        if of != name {
            t.tell("faceOf", of); // a face of the card `card`
        }
        if !players.is_empty() {
            t.tell("modePlayers", Ir::map(players));
        }
        if self.kicked {
            t.tell("kicked", true);
        }
        if let Some(paid) = self.entry_paid.filter(|paid| !paid.is_empty()) {
            t.tell("discardNamed", side);
            t.tell("entryPaid", true);
            if side == "me" {
                t.tell("discards", paid);
            }
        }
        if let Some((_, whose)) = suffix.as_str().split_once("@free:") {
            t.tell("free", whose.split('#').next().unwrap_or(""));
        }
        if let Some((_, pitched)) = suffix.as_str().split_once(EXILING) {
            t.tell("pitches", pitched.strip_suffix("~quiet").unwrap_or(pitched));
        }
        if !returned.is_empty() {
            t.tell("returns", Ir::list(returned));
        }
        if !lands_given.is_empty() {
            t.tell("landsGiven", Ir::list(lands_given));
        }
        if convoke {
            t.tell("convoke", true);
            t.resets = self.convoke_resets(side);
        }
        if definition.get("fusedFrom").truthy() {
            t.tell("fused", definition.get("fusedFrom"));
        }
        t.guards = self.casts_prohibited(side);
        t.guards.extend(life_payable(side, &life));
        if let Some((_, unseen)) = suffix.as_str().split_once(UNSEEN) {
            let digits = unseen.split(|c: char| !c.is_ascii_digit()).next();
            let n = digits.and_then(|n| n.parse().ok()).unwrap_or(1);
            let where_ = alternative_paid(definition, suffix)
                .map_or(Ir::Null, |alt| alt.get("exileFromHand").clone());
            self.unseen_payment(&mut t, side, n, &where_);
        }
        if convoke {
            t.guards
                .extend(self.convoke_guards(side, mana_cost, &reducers));
        }
        if !quiet.is_empty() && !always {
            let (off, on) = self.quiet_guards(&quiet);
            t.guards.push(if self.quiet { on } else { off });
        }
        let mut picks: Vec<Pick> = vec![];
        let mut acts = false; // whether the spell does something with no target chosen
        let storm = keywords(definition).contains(&Sym::from("storm"));
        let ability = sym!("ability:{side}:{name}");
        let resolves_away = ["Instant", "Sorcery"].map(|kind| is_type(definition, kind.into()));
        if storm && resolves_away == [false; 2] {
            // its copies become tokens (CR 608.3f, 702.40a), each entering with the ones before it there: of one kind, they
            // would share their counters
            self.said("storm:permanentCopies");
        }
        for (index, rule) in rules
            .iter()
            .enumerate()
            .filter(|(_, rule)| rule.kind() == "spellAbility")
        {
            let (ins, mut outs, more) = self.effect_arcs(side, name, index as i64);
            outs.extend(self.land_untaps(side, rule));
            outs.extend(self.next_copies(side, name, rule));
            acts = acts || !ins.is_empty() || !outs.is_empty();
            t.inputs.extend(ins.iter().copied());
            if storm {
                outs = self.stormed(ability, &outs);
                let library: Arcs = ins
                    .iter()
                    .filter(|(p, _)| p.starts_with("lib:"))
                    .copied()
                    .collect(); // the cards they mill
                t.inputs
                    .extend(self.stormed(ability, &library).split_off(library.len()));
            }
            t.outputs.extend(outs);
            picks.extend(more);
        }
        let mut put = |arcs: &[(&str, bool)]| {
            for (zone, named) in arcs {
                t.outputs.push((
                    if *named {
                        sym!("{zone}:{side}:{of}")
                    } else {
                        sym!("{zone}:{side}")
                    },
                    one(),
                ));
            }
        };
        if permanent {
            let entered = self.enter_arcs(side, name, definition, true);
            t.outputs.extend(entered);
            if let Some(charged) = x_counters(definition) {
                let counters =
                    self.net
                        .place(sym!("pctr:{side}:{name}:{charged}"), "counter", Some(side));
                t.outputs
                    .push((counters, tok(sym!("bound:chosen:{X_DECISION}"))));
            }
            if !self.quiet && !always {
                for (ins, outs, more) in self.etb.get(&key).into_iter().flatten() {
                    t.inputs.extend(ins);
                    t.outputs.extend(outs);
                    picks.extend(more.iter().cloned());
                }
            }
        } else {
            match after.as_str() {
                "exile" => put(&[("exile", false)]),
                "library" => put(&[("lib", true), ("lib", false)]), // it shuffles itself in
                "hand" => put(&[("hand", true), ("hand", false)]),  // it comes back
                "nowhere" => {} // a copy of a card: it ceases to exist
                "adventure" => put(&[("exile", false), ("adventure", true), ("adventure", false)]),
                _ => put(&[("gy", true), ("gy", false)]),
            }
        }
        t.outputs.extend(self.cast_signal(side, &spell));
        for _ in abilities.iter().filter(|a| a.kind() == "cascade") {
            let request = self.rule_place(sym!("giveReq:{side}:{name}:cascade"), side);
            self.gives
                .insert(request, (side, name, cascade(mana_value(definition))));
            t.outputs.push((request, one()));
        }
        let sacrificed = sacrificed_creature(definition);
        let spell_rules: Vec<Ir> = rules
            .iter()
            .filter(|r| r.kind() == "spellAbility")
            .cloned()
            .collect();
        let aims = if !permanent && self.only_mode.is_none() {
            must_target(&spell_rules)
        } else {
            Set::default()
        };
        let mut aimless = ON_STACK.iter().any(|a| aims.contains(&Sym::from(*a)))
            || aims.contains(&Sym::from("permanents")) && !acts;
        // a spell's X: one cast per X, unless it picks X cards (`x_picks` has a cast per X then; X damage to a target picks
        // none)
        let x_in_cost = if spell_x(definition)
            && !picks
                .iter()
                .any(|(edge, from, _)| *from != *"target" && mentions_x(edge.get("quantity")))
        {
            text_or(definition.get("manaCost")).matches("{X}").count() as i64
        } else {
            0
        };
        // the mana it adds: one cast per choice of its colours
        let mut bases: Vec<Transition> = vec![];
        for (tag, arcs, guards) in self.spell_mana_arcs(side, of, &spell_rules) {
            let arcs = if storm {
                self.stormed(ability, &arcs)
            } else {
                arcs
            };
            aimless = aimless && arcs.is_empty();
            let mut base = t.clone();
            base.id = sym!("{}{tag}", t.id);
            base.outputs.extend(arcs);
            base.guards.extend(guards);
            if let Some((_, colours)) = tag.as_str().rsplit_once(':') {
                base.tell("colours", colours); // those chosen as it resolves
            }
            bases.push(base);
        }
        let mut chosen = vec![];
        self.fixed_x = self.unpaid_x(side, definition, suffix);
        for base in &bases {
            chosen.extend(self.chosen_variants(base, side, &spell_rules, false, x_in_cost));
        }
        self.fixed_x = None;
        for (base, numbers) in chosen {
            self.chosen = numbers; // the targets' damage reads the chosen number too
            let asked = self.asked_to_pay(side, &spell_rules, storm);
            let mut cases = vec![];
            for x_case in self.x_variants(&base, side, name, definition) {
                for (at, copy_case) in self
                    .copy_variants(&x_case, side, name, definition)
                    .into_iter()
                    .enumerate()
                {
                    cases.extend(self.conditioned(
                        &copy_case,
                        side,
                        name,
                        if at == 0 { &picks } else { &[] },
                        permanent,
                    ));
                }
            }
            for (case, case_picks) in cases {
                for made in self.expand_picks(&case, &case_picks) {
                    for made in self.attach_variants(&made, side, name) {
                        let mut aimed = vec![];
                        for player in self.player_variants(&made, side, name) {
                            aimed.extend(self.target_player_edict(
                                &player,
                                side,
                                name,
                                &spell_rules,
                            ));
                        }
                        for aimed in aimed {
                            let unaimed = aimed.id == t.id;
                            let paid = match &sacrificed {
                                Some((where_, exclude)) => {
                                    self.cost_sacrifices(&aimed, side, name, where_, *exclude)
                                }
                                None => vec![aimed],
                            };
                            for paid in paid {
                                let kicked = match self.cost_sacrifice.clone() {
                                    Some((where_,)) => self
                                        .own_sacrifices(&paid, side, name, &where_, false, false),
                                    None => self.kicker_sacrifices(&paid, side, name, kicker),
                                };
                                let priced = self.cost_sacrifice.is_some();
                                for kicked in kicked {
                                    for countered in self.spell_counters(&kicked, side, definition)
                                    {
                                        // no target, no copy, no other choice than what is sacrificed for its cost
                                        let plain = unaimed
                                            && countered.id == kicked.id
                                            && (priced || kicked.id == paid.id);
                                        let made = if storm {
                                            self.copies_joined(&countered)
                                        } else {
                                            countered
                                        };
                                        let id = self.net.add(made);
                                        if !asked.is_empty() {
                                            self.net.asks.insert(id, asked.clone());
                                        }
                                        if aimless && plain {
                                            self.net.aimless.insert(id);
                                            if ON_STACK
                                                .iter()
                                                .any(|a| aims.contains(&Sym::from(*a)))
                                            {
                                                self.net.needs_stack.insert(id);
                                                self.said("target:ownSpell"); // (its caster's own, to be counted)
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            self.chosen = Map::default();
        }
    }
    /// `mana_spent`: "the amount of mana spent to cast it" (CR 601.2h) in the move that casts it: its pips and its generic
    /// part, once every reduction and tax is in them. A creature tapped for convoke is no mana. A permanent put onto the
    /// battlefield without being cast had none spent.
    pub fn mana_spent(&mut self) {
        let spent = Sym::from(MANA_SPENT);
        let counts = |definition: &Ir| definition.walk().into_iter().any(counts_mana_spent);
        for t in self.net.transitions.all() {
            let read = |arcs: &Arcs| arcs.iter().any(|(_, w)| w.places().contains(&spent));
            if !read(&t.inputs) && !read(&t.outputs) {
                continue;
            }
            let own = t.is("cast") && (counts(&self.card_of_move(&t)) || t.told("copies").truthy());
            let put = t.outputs.iter().any(|(p, _)| {
                let (zone, q, kind) = parts(*p);
                let (q, kind) = (Sym::new(q), Sym::new(kind));
                let info = self.net.kinds.get(&(q, kind));
                let card = info.map_or(kind, |info| card_of(info, kind));
                BATTLEFIELD_ZONES.contains(&zone) && counts(&self.card_def(q, card))
            });
            let amount = if own {
                let pool = sym!("mana:{}", who(t.side));
                let paid = t
                    .inputs
                    .iter()
                    .filter(|(p, _)| *p == pool)
                    .map(|(_, w)| *w)
                    .chain(t.generic.map(|(_, w)| w));
                paid.map(Expr::as_lin).collect::<Option<Vec<_>>>()
            } else {
                put.then(Vec::new)
            };
            // (a part is never under its floor)
            let floor = |part: &&Lin| match part.terms[..] {
                [] => part.constant.max(part.floor),
                _ => part.floor,
            };
            let amount = match amount {
                Some(parts) => lin(
                    parts.iter().map(|part| part.constant).sum(),
                    parts.iter().flat_map(|part| part.terms.iter().copied()),
                    parts.iter().map(floor).sum(),
                ),
                None => {
                    self.said("quantity:manaSpentToCast");
                    one()
                }
            };
            let listed = self.at(t.id);
            for (_, w) in listed.inputs.iter_mut().chain(&mut listed.outputs) {
                *w = with_spent(*w, amount);
            }
        }
    }
    /// `self.etb.get(key) or self.etb_if.get(key)`.
    fn has_enter_triggers(&self, key: Sym) -> bool {
        self.etb.get(&key).is_some_and(|held| !held.is_empty())
            || self.etb_if.get(&key).is_some_and(|held| !held.is_empty())
    }

    /// `asked_to_pay`: what a spell that counters asks the other player to pay ("unless its controller pays {X}"), for
    /// the number chosen as it is cast. With storm, each copy asks for its own payment (CR 702.40a).
    pub fn asked_to_pay(&mut self, side: Sym, rules: &[Ir], storm: bool) -> Vec<Ask> {
        let counters = |e: &Ir| matches!(e.kind(), "counterSpell" | "counterStackObject");
        if !rules
            .iter()
            .any(|r| walk(r.get("effects")).into_iter().any(counters))
        {
            return vec![];
        }
        let times = if storm {
            lin(
                1.0,
                self.net
                    .players
                    .iter()
                    .map(|q| (1.0, sym!("storm:{q}"), false)),
                0.0,
            )
        } else {
            one()
        };
        let mut asking = Asking {
            side,
            times,
            bound: Map::default(),
            out: vec![],
        };
        for rule in rules {
            asking.walk(self, rule.get("effects"), &vec![], true);
        }
        asking.out
    }

    /// `_stormed`: a storm spell's outputs with those of its copies, each in an arc of its own. What the spell does to
    /// a chosen player, its copies do to the same one (`player_variants` moves both arcs together).
    pub fn stormed(&mut self, ability: Sym, outs: &[(Sym, Expr)]) -> Vec<(Sym, Expr)> {
        let mut out = outs.to_vec();
        for arc in outs {
            let Some(weight) = copies_only(arc.1, &self.net.players) else {
                self.said("storm:copies");
                continue;
            };
            let copies = (arc.0, weight);
            out.push(copies);
            self.copy_arcs.push(copies);
            for (_, paths) in self.player_arcs.iter_mut().filter(|(key, _)| {
                key.as_str()
                    .rsplit_once(':')
                    .is_some_and(|(a, _)| ability == *a)
            }) {
                for arcs in paths.values_mut().flat_map(|group| group.values_mut()) {
                    if arcs.contains(arc) {
                        arcs.push(copies);
                    }
                }
            }
        }
        out
    }

    /// `_copies_joined`: the storm spell's own arcs and its copies' (`stormed`) as one arc each, where one weight says
    /// both.
    pub fn copies_joined(&mut self, t: &Transition) -> Transition {
        if t.renumbered() {
            return t.clone();
        }
        let joined = |arcs: &Arcs| {
            let mut out: Arcs = vec![];
            for arc in arcs {
                let own = if self.copy_arcs.contains(arc) {
                    out.iter().position(|(p, _)| *p == arc.0)
                } else {
                    None
                };
                match own.and_then(|own| Some((own, both(out[own].1, arc.1)?))) {
                    Some((own, weight)) => out[own].1 = weight,
                    None => out.push(*arc),
                }
            }
            out
        };
        Transition {
            inputs: joined(&t.inputs),
            outputs: joined(&t.outputs),
            ..t.clone()
        }
    }

    /// `chosen_variants`: a number its controller chooses as the ability resolves (`chooseNumber`), or an X announced
    /// and paid: one variant per number from the minimum to the maximum, each with the number in place of
    /// `bound:chosen:<binding>`. An unread maximum keeps the number at 1.
    pub fn chosen_variants(
        &mut self,
        base: &Transition,
        side: Sym,
        rules: &[Ir],
        paid_x: bool,
        x_in_cost: i64,
    ) -> Vec<(Transition, Map<Sym, f64>)> {
        let mut choices: Vec<(Sym, i64, i64, Option<(Sym, f64)>)> = vec![];
        let mut x_cost: Option<(i64, Option<Sym>)> = None;
        let (mut from_life, mut in_counters) = (false, false);
        let all = Ir::list(rules.iter().cloned());
        for rule in rules {
            let effects: Vec<&Ir> = rule
                .get("effects")
                .items()
                .iter()
                .filter(|e| e.is_map())
                // "you may pay any amount of life": the number is chosen as it is done
                .flat_map(|e| match e.kind() {
                    "optionalAction" => e
                        .get("actions")
                        .items()
                        .iter()
                        .filter(|a| a.is_map())
                        .collect(),
                    _ => vec![e],
                })
                .collect();
            let per_x = if paid_x { x_in_costs(rule) } else { 0 };
            let declared = decisions(rule)
                .iter()
                .find(|d| d.kind() == "chooseNumber" && d.get("id").text() == X_DECISION);
            if let Some(declared) = declared.filter(|_| per_x != 0) {
                // an X announced as the ability is activated and paid in its cost (CR 107.3, 602.2b), with mana of one
                // colour only when the ability says so
                let low = declared.get("minimum");
                let least = number(if low.is_map() { low.get("value") } else { low }) as i64;
                choices.push((X_DECISION.into(), least, self.written(&all), None));
                let mana = rule.get("xManaRestriction").get("mana");
                x_cost = Some((per_x, mana.truthy().then(|| text_of(mana))));
            }
            if paid_x && per_x == 0 && pays_x_counters(rule) {
                // an X paid with the player's own counters: no maximum but those they have
                choices.push((X_DECISION.into(), 0, self.written(&all), None));
                (x_cost, in_counters) = (Some((0, None)), true);
            }
            for (at, effect) in effects.iter().enumerate() {
                if effect.kind() != "chooseNumber" || !effect.get("bind").truthy() {
                    continue;
                }
                let (bind, low, high) = (
                    text_of(effect.get("bind")),
                    effect.get("minimum"),
                    effect.get("maximum"),
                );
                let least = if low.kind() == "integer" {
                    number(low.get("value")) as i64
                } else {
                    0
                };
                if high.kind() == "integer" {
                    choices.push((bind, least, number(high.get("value")) as i64, None));
                } else if high.kind() == "lifeTotal" && controller_of_self(high.get("player")) {
                    // (no maximum but the life there is: `life_payable`)
                    from_life = choices.is_empty(); // (only the first choice is written)
                    choices.push((bind, least, self.written(&all), None));
                } else if high.kind() == "countPlayerCounters"
                    && controller_of_self(high.get("player"))
                {
                    // counters the ability gave its controller before the choice offset the payment
                    let given: f64 = effects[..at]
                        .iter()
                        .filter(|e| {
                            e.kind() == "addPlayerCounters"
                                && e.get("counter") == high.get("counter")
                                && controller_of_self(e.get("player"))
                                && e.get("count").kind() == "integer"
                        })
                        .map(|e| number(e.get("count").get("value")))
                        .sum();
                    choices.push((
                        bind,
                        least,
                        self.written(&all),
                        Some((sym!("counters:{side}"), given)),
                    ));
                } else {
                    self.said(sym!("chooseNumber:maximum:{}", text_of(high.get("kind"))));
                    choices.push((bind, 1, 1, None));
                }
            }
        }
        if x_in_cost != 0 && choices.is_empty() {
            // a spell's X, announced as it is cast and paid with its mana cost (CR 107.3, 601.2b): one cast per X
            // (or the one X there is when that cost is not paid)
            let (least, most) = self
                .fixed_x
                .map_or_else(|| (0, self.written(&all)), |x| (x, x));
            choices.push((X_DECISION.into(), least, most, None));
            x_cost = Some((if self.fixed_x.is_some() { 0 } else { x_in_cost }, None));
        }
        if choices.len() > 1 {
            self.said("chooseNumber:several");
        }
        let Some((binding, least, most, offset)) = choices.first().copied() else {
            return vec![(base.clone(), Map::default())];
        };
        // no maximum but what pays for it (`moves`)
        let free = x_cost.is_some_and(|(per_x, _)| per_x != 0)
            || offset.is_some()
            || from_life
            || in_counters;
        let placeholder = sym!("bound:chosen:{binding}");
        let is_x = binding == X_DECISION && x_cost.is_some();
        // the choices that take and make nothing (X = 0 of an ability with no other cost): left out, unless every
        // choice is one
        let (mut out, mut idle) = (vec![], vec![]);
        let given = self
            .pitched_x
            .clone()
            .filter(|_| binding == X_DECISION && x_in_cost != 0);
        let paid = given.is_none(); // (an X the exiled card gives costs nothing)
        for n in given.unwrap_or_else(|| (least..=most).collect()) {
            let stats = Map::from_iter([(placeholder, constant(n as f64))]);
            let mut t = variant(
                base,
                sym!("{}:n{n}", base.id),
                sym!("{} (chooses {n})", base.label),
            );
            t.inputs = bind_arcs(&base.inputs, &stats);
            t.outputs = bind_arcs(&base.outputs, &stats);
            t.paid = base.paid_bound(&stats);
            if let Some((place, given)) = offset {
                let at = |arcs: &Arcs, test: &dyn Fn(Expr) -> bool| -> Vec<usize> {
                    arcs.iter()
                        .enumerate()
                        .filter(|(_, (p, w))| *p == place && test(*w))
                        .map(|(i, _)| i)
                        .collect()
                };
                let paid = at(&base.inputs, &|w| w.places().contains(&placeholder));
                let gained = at(&base.outputs, &|w| w.constant() == Some(given));
                if let (true, [paid], [gained]) = (given != 0.0, &paid[..], &gained[..]) {
                    let left = given - n as f64;
                    t.inputs.remove(*paid);
                    t.outputs.remove(*gained);
                    if left < 0.0 {
                        t.inputs.push((place, constant(-left)));
                    } else if left > 0.0 {
                        t.outputs.push((place, constant(left)));
                    }
                }
            }
            if let Some((per_x, color)) = x_cost.filter(|_| is_x && paid && n != 0) {
                let paid = (per_x * n) as f64;
                if let Some(color) = color {
                    t.inputs.extend([
                        (sym!("mana:{side}:{color}"), constant(paid)),
                        (sym!("mana:{side}"), constant(paid)),
                    ]);
                } else {
                    t.generic = dearer(t.generic, side, paid);
                }
            }
            // a "destroy each" under an X condition the X does not meet is not done
            t.outputs.retain(|(p, w)| {
                !(self.each_destroys.contains_key(p)
                    && w.places().is_empty()
                    && w.value(&Marking::default()) <= 0.0)
            });
            t.reads = bind_arcs(&base.reads, &stats);
            t.guards = base
                .guards
                .iter()
                .map(|g| Guard::new(g.place, g.op, g.rhs.bound_to(&stats), g.family))
                .collect();
            if from_life {
                t.guards.extend(life_payable(side, &[constant(n as f64)]));
            }
            let noop = t.generic.is_none()
                && base.resets.is_empty()
                && base.transfers.is_empty()
                && t.inputs
                    .iter()
                    .chain(&t.outputs)
                    .all(|(_, w)| w.constant() == Some(0.0));
            t.tell("chosen", n);
            if free {
                t.tell(OPEN, "n");
            }
            if is_x {
                t.tell("x", n); // the `xValue` the Engine shows on each activation option
            }
            (if noop { &mut idle } else { &mut out })
                .push((t, Map::from_iter([(binding, n as f64)])));
        }
        if out.is_empty() { idle } else { out }
    }

    /// The X of a cast for an alternative cost (`suffix`): the mana value of the card it exiles when the cost says so,
    /// else 0 (CR 107.3b). None when the mana cost is paid, and for an exiled card that is not known.
    fn unpaid_x(&self, side: Sym, definition: &Ir, suffix: Sym) -> Option<i64> {
        if !alternative_paid(definition, suffix)?.get("pitchX").truthy() {
            return Some(0);
        }
        let (_, card) = suffix.as_str().split_once(EXILING)?;
        let card = card.split(['#', '~']).next()?;
        self.defined(side, card.into())
            .map(|d| mana_value(d) as i64)
    }

    /// `written`: the largest number written out for a choice with no maximum: past every number of the cards it is
    /// compared with, from where its moves grow evenly (`moves`).
    pub fn written(&mut self, rules: &Ir) -> i64 {
        let cards = || self.definitions.values().flat_map(|side| side.values());
        // a permanent that counters the spells of one mana value
        let locked = self.locked.unwrap_or_else(|| {
            cards()
                .flat_map(|d| d.get("rules").items())
                .any(|r| r.is_map() && counter_lock(r).is_some())
        });
        if !locked && !compared(rules, &mentions_x) {
            self.locked = Some(locked);
            return WRITTEN;
        }
        let highest = self.highest.unwrap_or_else(|| {
            cards()
                .flat_map(|d| {
                    [
                        mana_value(d),
                        number(d.get("power")),
                        number(d.get("toughness")),
                    ]
                })
                .reduce(f64::max)
                .unwrap_or(0.0) as i64
        });
        (self.locked, self.highest) = (Some(locked), Some(highest));
        let printed = walk(rules)
            .into_iter()
            .filter(|n| n.kind() == "integer")
            .filter_map(|n| match n.get("value") {
                Ir::Int(n) => Some(*n),
                _ => None,
            });
        WRITTEN.max(3 + printed.fold(highest, i64::max))
    }

    /// What a creature of its own kind leaves on the battlefield as it enters.
    fn staying(&self, side: Sym, name: Sym) -> Set<Sym> {
        let presence = self
            .net
            .cards
            .get(&sym!("{side}:{name}"))
            .map_or(vec![], |card| {
                card.presence.iter().map(|(p, _)| *p).collect()
            });
        IDLE_ZONES
            .iter()
            .map(|zone| sym!("{zone}:{side}:{name}"))
            .chain(
                ["perms", "creatures", "artifacts", "lands"]
                    .iter()
                    .map(|count| sym!("{count}:{side}")),
            )
            .chain(presence)
            .collect()
    }

    /// `x_variants`: a creature that enters with counters for the X paid (CR 107.3): one cast per useful X. With no
    /// toughness left (CR 704.5f) it is put into its owner's graveyard as it enters.
    pub fn x_variants(
        &mut self,
        base: &Transition,
        side: Sym,
        name: Sym,
        definition: &Ir,
    ) -> Vec<Transition> {
        let most = self.written(definition.get("rules"));
        let options = x_entering(definition, most);
        let Some(info) = self
            .net
            .kinds
            .get(&(side, name))
            .filter(|_| !options.is_empty())
        else {
            return vec![base.clone()];
        };
        let live = info.toughness;
        let per_x = text_or(definition.get("manaCost")).matches("{X}").count() as f64;
        let printed = toughness_printed(definition);
        let stays = self.staying(side, name);
        let mut out = vec![];
        for option in options {
            let x = number(option.get("x")) as i64;
            let counters = option.get("counters");
            let (plus, minus) = (number(counters.get("+1/+1")), number(counters.get("-1/-1")));
            let grow = plus - minus;
            let paid = per_x * x as f64;
            let mut t = variant(
                base,
                sym!("{}:x{x}", base.id),
                sym!("{} (X={x})", base.label),
            );
            if paid != 0.0 {
                t.generic = dearer(t.generic, side, paid);
            }
            if printed + grow <= 0.0 {
                t.outputs.retain(|(p, _)| !stays.contains(p));
                t.outputs.extend([
                    (sym!("gy:{side}:{name}"), one()),
                    (sym!("gy:{side}"), one()),
                ]);
            } else {
                if grow != 0.0 {
                    t.outputs
                        .push((sym!("boost:{side}:{name}"), constant(grow)));
                }
                if printed + grow != live {
                    t.outputs
                        .push((sym!("tough:{side}:{name}"), constant(printed + grow - live)));
                }
                if plus + minus != 0.0 {
                    t.outputs
                        .push((sym!("counters:{side}"), constant(plus + minus)));
                }
                for (count, n) in [("ctr", plus), ("mctr", minus)] {
                    if n != 0.0 {
                        t.outputs.push((
                            self.rule_place(sym!("{count}:{side}:{name}"), side),
                            constant(n),
                        ));
                    }
                }
            }
            t.tell("x", x);
            if option.get("open").truthy() {
                t.tell(OPEN, "x");
            }
            out.push(t);
        }
        out
    }

    /// `copy_variants`: a creature that may enter as a copy of a creature its controller has: one cast per creature
    /// kind of mine its filter accepts, and the cast that copies nothing, which enters as itself (the first).
    pub fn copy_variants(
        &mut self,
        base: &Transition,
        side: Sym,
        name: Sym,
        definition: &Ir,
    ) -> Vec<Transition> {
        let choice = entry_copy(definition);
        if choice.is_null() || !self.net.kinds.contains_key(&(side, name)) {
            return vec![base.clone()];
        }
        for part in entry_copy_unread(definition) {
            self.said(sym!("entersAsCopy:{part}"));
        }
        let stays = self.staying(side, name);
        let mut out = vec![base.clone()]; // it copies nothing: it enters as itself (`zero_toughness_dies`)
        for ((q, kind), info) in self.sorted_kinds() {
            let copied = self.definition_of(side, kind, &info);
            if q != side
                || kind == name
                || UNKNOWN_KINDS.contains(&kind.as_str())
                || !info.parents.is_empty()
                || copied.is_null()
                || !self.card_matches(&copied, &choice)
            {
                continue;
            }
            let mut t = variant(
                base,
                sym!("{}~copy:{kind}", base.id),
                sym!("{}, as a copy of {kind}", base.label),
            );
            t.outputs.retain(|(p, _)| !stays.contains(p));
            let entered = self.enter_arcs(side, kind, &copied, false);
            t.outputs.extend(entered);
            for (ins, outs, _) in self
                .etb
                .get(&sym!("{side}:{kind}"))
                .into_iter()
                .flatten()
                .filter(|_| !self.quiet)
            {
                t.inputs.extend(ins);
                t.outputs.extend(outs);
            }
            t.guards.push(present(side, kind));
            t.tell("copies", kind);
            out.push(t);
        }
        out
    }

    pub fn spell_counters(
        &mut self,
        t: &Transition,
        side: Sym,
        definition: &Ir,
    ) -> Vec<Transition> {
        let mut out = vec![t.clone()];
        for rule in definition.get("rules").items() {
            if rule.kind() == "spellAbility" && self.puts_on_creatures(rule) {
                out = out
                    .iter()
                    .flat_map(|t| self.counter_variants(t, side, rule))
                    .collect();
            }
        }
        out
    }

    /// `_puts_on_creatures`: whether `counter_variants` may change a move of `rule`: its effects put counters or a
    /// regeneration shield. Read once per rule.
    pub fn puts_on_creatures(&mut self, rule: &Ir) -> bool {
        if let Some((_, puts)) = self.putting.get(&rule.ident()) {
            return *puts;
        }
        let puts = walk(rule.get("effects"))
            .into_iter()
            .any(|e| matches!(e.kind(), "putCounters" | "installRegenerationShield"));
        self.putting.insert(rule.ident(), (rule.clone(), puts)); // (the rule kept: its id stays its own)
        puts
    }

    /// `conditioned`: a permanent's enter triggers that check a condition (`etb_if`): one entering where the condition
    /// holds (guarded, with the trigger's arcs) and one where it does not (without).
    pub fn conditioned(
        &mut self,
        t: &Transition,
        side: Sym,
        name: Sym,
        picks: &[Pick],
        permanent: bool,
    ) -> Vec<(Transition, Vec<Pick>)> {
        let mut cases = vec![(t.clone(), picks.to_vec())];
        if !permanent || self.quiet {
            return cases;
        }
        for ((ins, outs, more), (place, least)) in self
            .etb_if
            .get(&sym!("{side}:{name}"))
            .into_iter()
            .flatten()
        {
            if *place == WAS_CAST {
                // "if you cast it": what the card's own cast does, and no other way in
                if t.is("cast") && t.card == Some(name) {
                    for (case, case_picks) in &mut cases {
                        case.inputs.extend(ins);
                        case.outputs.extend(outs);
                        case_picks.extend(more.iter().cloned());
                    }
                }
                continue;
            }
            let mut split = vec![];
            for (mut case, case_picks) in cases {
                let mut met = variant(
                    &case,
                    sym!("{}+if", case.id),
                    sym!("{} (condition met)", case.label),
                );
                met.inputs.extend(ins);
                met.outputs.extend(outs);
                met.guards.push(Guard::ge(*place, constant(*least)));
                met.tell("condition", *place);
                let met_picks = case_picks.iter().chain(more).cloned().collect();
                case.guards.push(Guard::le(*place, constant(least - 1.0)));
                split.extend([(case, case_picks), (met, met_picks)]);
            }
            cases = split;
        }
        cases
    }

    /// `land_play`: a land played from `zone`, and from the graveyard while a permanent lets its controller.
    pub fn land_play(
        &mut self,
        side: Sym,
        name: Sym,
        definition: &Ir,
        card: Option<Sym>,
        zone: Sym,
    ) {
        let mut sources: Vec<(Sym, Arcs)> = vec![(zone, vec![])];
        if let Some(lets) = self
            .permissions
            .get(&sym!("landsFromGraveyard:{side}"))
            .filter(|p| zone == "hand" && !p.is_empty())
        {
            sources.push(("gy".into(), vec![(*lets, one())]));
        }
        if zone == "hand" {
            let ways = self.yard_ways.get(&side).into_iter().flatten();
            sources.extend(
                ways.filter(|(way, _, _)| *way == "playLandsFromGraveyard")
                    .map(|(_, _, place)| ("gy".into(), vec![(*place, one())])),
            );
        }
        let key = sym!("{side}:{name}");
        let of = card.unwrap_or(name);
        let (quiet, always) = if self.has_enter_triggers(key) {
            self.quiet_places(side, name, side, true)
        } else {
            (vec![], false)
        };
        let gated = !quiet.is_empty() && !always;
        for (n, (zone, more_reads)) in sources.into_iter().enumerate() {
            let again = if n < 2 { String::new() } else { n.to_string() };
            for silent in if gated {
                vec![false, true]
            } else {
                vec![always]
            } {
                let how = if silent && !always { "~quiet" } else { "" };
                let mut t = Transition::new(
                    sym!("play:{side}:{name}{}{again}{how}", played_from(zone)),
                    "land",
                    Some(side),
                    Some(name),
                    sym!("{side} plays {name}"),
                );
                t.inputs = vec![
                    (sym!("{zone}:{side}:{of}"), one()),
                    (sym!("{zone}:{side}"), one()),
                    (sym!("landDrops:{side}"), one()),
                ];
                t.reads = vec![(sorcery_window(&side), one())];
                t.reads.extend(more_reads.iter().copied());
                t.outputs = self.enter_arcs(side, name, definition, false);
                t.provenance = ir!({"card": name, "path": "typeLine"});
                if of != name {
                    t.tell("faceOf", of);
                }
                if gated {
                    // its enter triggers fire only while no suppression is there (`quiet_places`)
                    let (off, on) = self.quiet_guards(&quiet);
                    t.guards.push(if silent { on } else { off });
                }
                let mut picks: Vec<Pick> = vec![];
                for (ins, outs, more) in
                    self.etb.get(&key).into_iter().flatten().filter(|_| !silent)
                {
                    t.inputs.extend(ins);
                    t.outputs.extend(outs);
                    picks.extend(more.iter().cloned());
                }
                self.quiet = silent;
                let cases = self.conditioned(&t, side, name, &picks, true);
                self.quiet = false;
                for (case, case_picks) in cases {
                    for made in self.expand_picks(&case, &case_picks) {
                        self.net.add(made);
                    }
                }
            }
        }
    }
}
