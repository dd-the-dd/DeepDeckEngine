//! Port of `petri_build_abilities.py`: activated and triggered abilities, and the signals that feed triggers.

use super::attachments::enchants_own;
use super::attack_declarations::{Declared, declared_attack};
use super::core::{Builder, card_of};
use super::counters::any_exiled;
use super::destructions::DESTROYED_BY_FOE;
use super::effects::times;
use super::flags::untap_chosen;
use super::life_payments::{paid_life, pays_life};
use super::locks::PUT_TAPPED;
use super::revealed_cards::reveals_always;
use super::statics::IN_PLAY;
use super::stopped_attackers::stops;
use super::tools::{
    Entry, none_in, one, parts, path_of, rest_after, some_in, tag, terms_of, text_of, text_or, tok,
    variant, waits_for, who,
};
use super::turn::life_payable;
use crate::cards::cast_profile::{matches, walk};
use crate::cards::game_pieces::price_of_trigger;
use crate::cards::graph::other;
use crate::cards::readers::{
    FLAG_KEYWORDS, LEAVE_EVENTS, OPTIONAL_EFFECTS, RETURNED_AS, WAS_CAST, arrival,
    controller_of_self, copied_keywords, copies_for_each_target, counter_lock, counter_unless,
    creature_count_guards, damage_lifegain, destroys_damaged, discards_to_draw, entry_discards,
    event_amount, events_this_turn, imprint, is_type, keyword_abilities, keywords,
    lifted_condition, mana_added, mana_value, moves_itself, number, offered_at_a_price,
    own_counter_elsewhere, own_entry, permanent_types, returned_types, swap, threshold_guards,
    trigger_modes, turns_over, turns_over_when_won, unless_paid, unpayable_cost, untaps_entered,
    walk_effects,
};
use crate::cards::walker::{TRIGGERING_OBJECTS, types_in};
use crate::expr::Node;
use crate::kinds::{EARTH, UNKNOWN_KINDS, in_play_places, owner_of, power_of, toughness_of};
use crate::net::{
    APPROX_PREFIX, BIG_GUARD, Family, MoveKey, Op, Paid, PaidKey, arc_difference, bind_arcs,
    guard_difference, move_key, paid_key, renamed_arcs, split_arcs,
};
use crate::zones::{
    BATTLEFIELD_ZONES, IDLE_ZONES, IN_PLAY_ZONES, SACRIFICE_ZONES, engine_step, instant_window,
    sorcery_window,
};
use crate::{
    Arcs, Expr, Guard, Ir, Kind, Map, Set, Sym, Transition, constant, expr::carried_const, ir,
    least, lin, sym, unless,
};
use std::sync::Arc;

/// The exceptions of a token copy the net reads (CR 707.9b): its body, not legendary, no mana cost; a type or subtype
/// added changes nothing the net reads.
const COPY_EXCEPTIONS: [&str; 5] = [
    "setBasePowerToughness",
    "removeSupertype",
    "removeManaCost",
    "addSubtypes",
    "addCardTypes",
];
/// The object an event names: the card, or the permanent it was as it left (CR 400.7, 707.2).
/// The most sets of cards of one size written out for "discard up to N cards, then draw that many".
const DISCARD_SETS: usize = 5000;
const EVENT_OBJECTS: [&str; 2] = ["triggeringCard", "triggeringPermanent"];

/// Whose combat damage to a player a `damageDealtBySource` event waits for (CR 510.3a, 603.2): `Null`, its own source's;
/// a filter, the creatures of its controller that pass it. None: another recipient or source, or damage the card may also
/// deal outside combat, which no strike says.
fn damage_to_players(event: &Ir, definition: &Ir) -> Option<Ir> {
    if event.kind() != "damageDealtBySource" {
        return None;
    }
    let (recipient, source) = (event.get("recipient"), event.get("source"));
    let combat = event.get("combatOnly").truthy();
    let to_a_foe = recipient.kind() == "player"
        && matches!(recipient.get("player").kind(), "eachPlayer" | "opponentsOf");
    let deals = || {
        definition
            .get("rules")
            .walk()
            .iter()
            .any(|node| node.kind() == "dealDamage" || node.kind() == "fight")
    };
    match source.kind() {
        "self" if to_a_foe && (combat || !deals()) => Some(Ir::Null),
        "permanents" if to_a_foe && combat && source.get("controller").kind() == "controllerOf" => {
            Some(source.get("where").clone())
        }
        _ => None,
    }
}

/// Player events the net signals (`player_signals`), with their trigger label.
fn player_event(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "cardDrawn" => "a card drawn",
        "lifeGained" => "life gained",
        "playerDiscardedCard" => "a card discarded",
        "cardsDiscarded" => "one or more cards discarded",
        _ => return None,
    })
}
/// `ENGINE_STEPS.get(str(step), str(step))`.
fn step_name(step: &Ir) -> Sym {
    let step = text_of(step);
    engine_step(&step).map_or(step, Sym::new)
}
/// The events of a rule: those of a "one of", or its only one.
fn events_of(rule: &Ir) -> Vec<Ir> {
    let event = rule.get("event");
    if event.kind() == "oneOf" {
        event.get("events").items().to_vec()
    } else {
        vec![if event.truthy() {
            event.clone()
        } else {
            Ir::empty()
        }]
    }
}
fn counter_test(where_: &Ir) -> Option<Sym> {
    (where_.kind() == "hasCounter" && matches!(where_.get("counter").text(), "+1/+1" | "-1/-1"))
        .then(|| text_of(where_.get("counter")))
}

/// `_block_event`: a block event of this permanent's own: ("blockedBy", filter, once), or ("blocks", filter, once); the
/// filter is on the other creature. None for another event.
pub fn block_event(item: &Ir) -> Option<(Sym, Ir, bool)> {
    if item.kind() == "permanentBecameBlocked"
        && item.get("object").kind() == "self"
        && !item.get("where").truthy()
    {
        return Some(("blockedBy".into(), Ir::Null, true));
    }
    if item.kind() != "eventPattern" || item.get("lemma").text() != "block" {
        return None;
    }
    let (subject, counterpart) = (item.get("subject"), item.get("counterpart"));
    if subject.get("object").kind() != "self" {
        return None;
    }
    let role = counterpart.get("role");
    match subject.get("role").text() {
        "attacker" if role.text() == "blocker" => Some((
            "blockedBy".into(),
            counterpart.get("where").clone(),
            counterpart.get("oneOrMore").truthy(),
        )),
        "blocker" if role.is_null() || role.text() == "attacker" => {
            Some(("blocks".into(), counterpart.get("where").clone(), true))
        }
        _ => None,
    }
}

/// `_counterpart_as_player`: whether every `combatCounterpart` in the effects is read for its player only.
pub fn counterpart_as_player(node: &Ir, parent: &Ir) -> bool {
    match node {
        Ir::Map(_) if node.kind() == "combatCounterpart" => {
            matches!(parent.kind(), "controllerOf" | "ownerOf")
        }
        Ir::Map(_) => node
            .entries()
            .iter()
            .filter(|(key, _)| !(*key == "blockingAttacker" && node.kind() == "createTokens"))
            .all(|(_, v)| counterpart_as_player(v, node)),
        Ir::List(_) => node
            .items()
            .iter()
            .all(|v| counterpart_as_player(v, parent)),
        _ => true,
    }
}

/// `_any_controller`: "Whenever a creature enters", under anyone's control (CR 603.2).
pub fn any_controller(event: &Ir) -> bool {
    event.kind() == "permanentEntered"
        && event.get("anyController").truthy()
        && !event.get("player").truthy()
}

/// `_on_event_controller`: effects done to the controller (or owner) of the object the event names, or to the player it
/// names.
pub fn on_event_controller(effects: &Ir) -> bool {
    walk(effects).into_iter().any(|node| {
        node.kind() == "triggeringPlayer"
            || matches!(node.kind(), "controllerOf" | "ownerOf")
                && TRIGGERING_OBJECTS.contains(&node.get("object").kind())
    })
}

/// `_counter_filter`: a filter with "a +1/+1 (or -1/-1) counter on it" split into the filter without that test, read on
/// the card, and the counter, read on the kind's counters.
pub fn counter_filter(where_: &Ir) -> (Ir, Option<Sym>) {
    if let Some(counter) = counter_test(where_) {
        return (Ir::Null, Some(counter));
    }
    if where_.kind() == "and" {
        let operands = where_.get("operands").items();
        if let Some((at, counter)) = operands
            .iter()
            .enumerate()
            .find_map(|(i, operand)| Some((i, counter_test(operand)?)))
        {
            let mut rest = operands.to_vec();
            rest.remove(at);
            let left = match rest.len() {
                0 => Ir::Null,
                1 => rest.remove(0),
                _ => where_.with("operands", Ir::list(rest)),
            };
            return (left, Some(counter));
        }
    }
    (where_.clone(), None)
}

/// `_delayed_return_step`: the step of "when this dies, return this card to its owner's hand at the beginning of the next
/// <step>". A return of the card that died named as the event's card (`triggeringCard`) is not read: the Engine moves no
/// card then.
pub fn delayed_return_step(rule: &Ir) -> Option<Sym> {
    let event = rule.get("event");
    let effects: Vec<&Ir> = rule
        .get("effects")
        .items()
        .iter()
        .filter(|e| e.is_map())
        .collect();
    let [installed] = effects[..] else {
        return None;
    };
    if event.kind() != "permanentDied"
        || event.get("object").kind() != "self"
        || installed.kind() != "installDelayedStepTrigger"
    {
        return None;
    }
    let inner: Vec<&Ir> = installed
        .get("effects")
        .items()
        .iter()
        .filter(|e| e.is_map())
        .collect();
    let [moved] = inner[..] else { return None };
    (moved.kind() == "moveCards"
        && moved.get("cards").kind() == "self"
        && moved.get("to").kind() == "hand")
        .then(|| step_name(installed.get("step")))
}

/// `_sizes_the_team`: the filters of what a rule does until end of turn to each permanent they accept.
pub fn sizes_the_team(rule: &Ir) -> Vec<Ir> {
    rule.get("effects")
        .items()
        .iter()
        .filter(|e| e.get("duration").truthy() && e.get("object").kind() == "eachPermanent")
        .map(|e| e.get("object").get("where").clone())
        .collect()
}

/// `_optional`: a triggered ability whose effects start with a choice to do them, with nothing done on a refusal.
pub fn optional(rule: &Ir) -> bool {
    optional_effects(rule.get("effects"))
}
fn optional_effects(effects: &Ir) -> bool {
    effects.items().iter().any(|e| {
        (e.kind() == "optionalEffects" || OPTIONAL_EFFECTS.contains(&e.kind()))
            && !e.get("declineEffects").truthy()
    })
}

/// `_returns_self_attached`: a trigger whose effects move its own card from the graveyard to the battlefield and attach it
/// to the permanent whose entering triggered it.
pub fn returns_self_attached(rule: &Ir) -> bool {
    let nodes = walk(rule.get("effects"));
    nodes.iter().any(|n| {
        n.kind() == "moveCards"
            && n.get("cards").kind() == "self"
            && n.get("from").kind() == "graveyard"
            && n.get("to").kind() == "battlefield"
    }) && nodes
        .iter()
        .any(|n| n.kind() == "attachPermanent" && n.get("to").kind() == "observedEventObject")
}

/// What a trigger does with the card its event names: where the card goes (`to`, None: it stays), whether it makes a
/// token copy of it (`copied`) with a body of its own (`copy`), and whether its controller may decline.
#[derive(Clone, Debug, Default)]
pub struct CardPlan {
    pub to: Option<Sym>,
    pub copy: Option<(f64, f64)>,
    pub copied: bool,
    pub optional: bool,
    pub not_legendary: bool,
}
/// A trigger acting on the card its event names (`card_trigger`).
#[derive(Clone, Debug)]
pub struct CardTrigger {
    pub side: Sym,
    pub card: Sym,
    pub index: i64,
    pub plan: CardPlan,
}

impl CardPlan {
    fn visit<'a>(&mut self, effects: impl IntoIterator<Item = &'a Ir>) -> bool {
        effects.into_iter().all(|effect| self.reads(effect))
    }
    fn reads(&mut self, effect: &Ir) -> bool {
        let to = effect.get("to").kind();
        match effect.kind() {
            "optionalAction" | "optionalEffects" | "performAction" => {
                if effect.get("declineEffects").truthy() {
                    return false;
                }
                self.optional = self.optional || effect.kind() != "performAction";
                let action = effect.get("action");
                self.visit(
                    effect
                        .get("effects")
                        .or(effect.get("actions"))
                        .items()
                        .iter()
                        .chain(action.is_map().then_some(action))
                        .chain(effect.get("onPerformed").items()),
                )
            }
            "moveCards"
                if EVENT_OBJECTS.contains(&effect.get("cards").kind())
                    && self.to.is_none()
                    && matches!(to, "exile" | "battlefield" | "hand") =>
            {
                self.to = Some(to.into());
                true
            }
            "createTokens" if !self.copied => {
                let (token, quantity) = (effect.get("token"), effect.get("quantity"));
                if token.kind() != "copyOf"
                    || !EVENT_OBJECTS.contains(&token.get("object").kind())
                    || quantity.truthy()
                        && (quantity.kind() != "integer" || number(quantity.get("value")) != 1.0)
                {
                    return false;
                }
                for change in token.get("except").items() {
                    if !COPY_EXCEPTIONS.contains(&change.kind()) {
                        return false;
                    }
                    if change.kind() == "removeSupertype"
                        && change.repr().to_lowercase().contains("legendary")
                    {
                        self.not_legendary = true;
                    }
                    if change.kind() == "setBasePowerToughness" {
                        let (power, toughness) = (change.get("power"), change.get("toughness"));
                        if power.kind() != "integer" || toughness.kind() != "integer" {
                            return false;
                        }
                        self.copy =
                            Some((number(power.get("value")), number(toughness.get("value"))));
                    }
                }
                self.copied = true;
                true
            }
            _ => false,
        }
    }
}

/// `_event_card_plan`: a trigger whose every effect acts on the card its event names (CR 400.7): its plan. None for a
/// trigger with any other effect (its arcs are read from the effect graph).
pub fn event_card_plan(rule: &Ir) -> Option<CardPlan> {
    let mut plan = CardPlan::default();
    (rule.is_map() && plan.visit(rule.get("effects").items()) && (plan.to.is_some() || plan.copied))
        .then_some(plan)
}

/// `_attached_departure`: "When enchanted creature is put into exile" (CR 603.10a): the zones it fires for, as the net
/// names them; None for another event.
pub fn attached_departure(event: &Ir) -> Option<Vec<Sym>> {
    let moved = event.get("subject").get("object");
    let (attachment, from, to) = (moved.get("attachment"), event.get("from"), event.get("to"));
    if event.kind() != "eventPattern"
        || event.get("lemma").text() != "move"
        || moved.kind() != "attachedPermanent"
        || attachment.truthy() && attachment.kind() != "self"
        || !from.is_null() && from.text() != "battlefield"
    {
        return None;
    }
    let zones = [
        ("graveyard", "gy"),
        ("exile", "exile"),
        ("hand", "hand"),
        ("library", "lib"),
    ];
    if to.is_null() {
        return Some(zones.iter().map(|(_, zone)| (*zone).into()).collect());
    }
    zones
        .iter()
        .find(|(name, _)| to.text() == *name)
        .map(|(_, zone)| vec![(*zone).into()])
}

/// One of `watchers`, taken apart.
struct Watcher {
    place: Sym,
    side: Sym,
    card: Sym,
    own: bool,
    sides: Vec<Sym>,
    where_: Ir,
    counter: Option<Sym>,
    another: bool,
    died: bool,
    bare: Option<Sym>,
    kinds: Ir,
}
impl Watcher {
    fn read(w: &Ir) -> Self {
        let (where_, counter) = counter_filter(w.get("where"));
        Self {
            place: text_of(w.get("place")),
            side: text_of(w.get("side")),
            card: text_of(w.get("card")),
            own: w.get("self").truthy(),
            sides: w.get("sides").items().iter().map(text_of).collect(),
            where_,
            counter,
            another: w.get("another").truthy(),
            died: w.get("died").truthy(),
            bare: w.get("bare").sym(),
            kinds: w.get("kinds").clone(),
        }
    }
}
/// `t.provenance["fires"]` with one more place.
/// The label of a trigger that a payment makes.
const ONCE_PAID: &str = "once it is paid";

/// "Whenever you attack (with one or more ...)", with nothing asked of the number of attackers or of its own card.
fn once_per_attack(event: &Ir) -> bool {
    let known = ["kind", "player", "controller", "where"];
    event.entries().iter().all(|(key, value)| {
        known.contains(&key.as_str())
            || *key == *"minimum" && value.num().or(value.get("value").num()) == Some(1.0)
            || !value.truthy()
    })
}

fn fires(t: &mut Transition, place: Sym) {
    let mut held = t.told("fires").items().to_vec();
    held.push(place.into());
    t.tell("fires", Ir::list(held));
}
/// `Lin(0.0, tuple((n, p, False) for _, p, _ in copies))`: `n` per copy.
fn per_copy(n: f64, copies: Expr) -> Expr {
    lin(0.0, terms_of(copies).map(|(_, p, _)| (n, p, false)), 0.0)
}
/// The mana a choice of an ability adds.
fn mana_arcs(side: Sym, units: &Map<Sym, i64>) -> impl Iterator<Item = (Sym, Expr)> {
    let whole = (
        sym!("mana:{side}"),
        constant(units.values().sum::<i64>() as f64),
    );
    units
        .iter()
        .map(|(c, n)| (sym!("mana:{side}:{c}"), constant(*n as f64)))
        .collect::<Arcs>()
        .into_iter()
        .chain([whole])
}

/// The filter of "if it's a <...> card, add mana" about the one card an ability targets and moves: the mana of that branch is
/// all the ability adds.
fn mana_if_picked(rule: &Ir) -> Option<&Ir> {
    let effects = rule.get("effects").items();
    let moved = effects
        .iter()
        .find(|e| e.kind() == "moveCards")?
        .get("cards");
    let adds = |node: &Ir| {
        let all = node.walk();
        all.iter().filter(|n| n.kind() == "addMana").count()
    };
    let branch = effects.iter().find(|e| {
        let (condition, object) = (e.get("condition"), e.get("condition").get("object"));
        matches!(e.kind(), "conditional" | "conditionalEffect")
            && condition.kind() == "objectMatchesFilter"
            && object.kind() == "chosenTarget"
            && moved.kind() == "chosenTargets"
            && object.get("id") == moved.get("id")
            && adds(e.get("then")) > 0
    })?;
    (adds(branch.get("then")) == adds(rule.get("effects")))
        .then(|| branch.get("condition").get("where"))
}

/// `costs`, and the cards chosen to pay them ("exile a card from your graveyard") among the arcs `picked` has more than
/// `base`: those of the zones a pick of the cost takes from and puts in, and no pick of the effect.
fn with_cards_paid(
    costs: &Paid,
    index: i64,
    picks: &[(Ir, Sym, Sym)],
    picked: &Transition,
    base: &Transition,
) -> Paid {
    let mut costs = costs.clone();
    let head = format!("rules[{index}].costs[");
    let (paid, done): (Vec<_>, Vec<_>) = picks
        .iter()
        .partition(|(edge, _, _)| path_of(edge).starts_with(&head));
    if paid.is_empty() {
        return costs;
    }
    let mine = |arcs: Arcs, zone: fn(&(Ir, Sym, Sym)) -> Sym| -> Arcs {
        let short = |pick: &&(Ir, Sym, Sym)| match zone(pick).as_str() {
            "graveyard" => Sym::new("gy"),
            _ => zone(pick),
        };
        let theirs: Set<Sym> = done.iter().map(short).collect();
        let zones: Set<Sym> = paid
            .iter()
            .map(short)
            .filter(|z| !theirs.contains(z))
            .collect();
        arcs.into_iter()
            .filter(|(p, _)| zones.iter().any(|z| p.starts_with(&format!("{z}:"))))
            .collect()
    };
    costs
        .inputs
        .extend(mine(split_arcs(&picked.inputs, &base.inputs).1, |p| p.1));
    costs
        .outputs
        .extend(mine(split_arcs(&picked.outputs, &base.outputs).1, |p| p.2));
    costs
}

impl Builder {
    /// `trig:side:name:index`, waiting as the permanent enters: what its entering gives is that token only.
    fn waits_entered(&mut self, side: Sym, name: Sym, index: i64) -> Sym {
        let waits = self.net.place_as(
            sym!("trig:{side}:{name}:{index}"),
            "event",
            Some(side),
            "enters",
            true,
        );
        self.etb.entry(sym!("{side}:{name}")).or_default().push((
            vec![],
            vec![(waits, one())],
            vec![],
        ));
        waits
    }
    /// The card a creature kind is, its own name when it is no known one.
    fn kind_card(&self, side: Sym, kind: Sym) -> Sym {
        self.net
            .kinds
            .get(&(side, kind))
            .map_or(kind, |info| card_of(info, kind))
    }
    fn prohibitions(&self, what: Sym) -> Vec<Guard> {
        self.prohibited
            .get(&what)
            .into_iter()
            .flatten()
            .map(|p| none_in(*p).family(Family::Prohibition))
            .collect()
    }

    /// `_imprints`: "When this enters, you may exile a card from your hand": the trigger waits, then names the card exiled
    /// (`held:`, which its mana reads), or exiles none.
    pub fn imprints(&mut self, side: Sym, name: Sym, index: i64, where_: &Ir) {
        let waits = self.waits_entered(side, name, index);
        let provenance =
            ir!({"card": name, "ability": index, "path": format!("rules[{index}].effects")});
        self.net.add(Transition {
            inputs: vec![(waits, one())],
            provenance: ir!({..provenance, "declined": true}),
            ..Transition::new(
                sym!("trigger:{side}:{name}:{index}:declined"),
                "trigger",
                Some(side),
                Some(name),
                sym!("{name} trigger declined"),
            )
        });
        for (card, definition) in self.sorted_definitions(side) {
            if self.is_piece(side, card)
                || self
                    .faces
                    .get(&side)
                    .is_some_and(|faces| faces.contains_key(&card))
                || where_.truthy() && !matches(&definition, where_)
            {
                continue;
            }
            let held = self.rule_place(sym!("held:{side}:{name}:{side}:{card}"), side);
            self.net.add(Transition {
                inputs: vec![
                    (waits, one()),
                    (sym!("hand:{side}:{card}"), one()),
                    (sym!("hand:{side}"), one()),
                ],
                outputs: vec![(sym!("exile:{side}"), one()), (held, one())],
                provenance: ir!({..provenance, "imprints": card}),
                ..Transition::new(
                    sym!("trigger:{side}:{name}:{index}:{card}"),
                    "trigger",
                    Some(side),
                    Some(name),
                    sym!("{name} exiles {card}"),
                )
            });
        }
    }

    pub fn activated(&mut self, side: Sym, name: Sym, index: i64, rule: &Ir) {
        if let Some(cost) = unpayable_cost(rule) {
            return self.said(sym!("cost:{cost}"));
        }
        let (mut inputs, mut outputs, mut reads, generic, _) = self.costs(side, name, rule);
        let mut own_costs = Paid {
            inputs: inputs.clone(),
            outputs: outputs.clone(),
        };
        let (ins, outs, picks) = self.effect_arcs(side, name, index);
        if let Some(also) = self.cost_arcs.get(&sym!("ability:{side}:{name}:{index}")) {
            own_costs.inputs.extend_from_slice(&also.inputs);
            own_costs.outputs.extend_from_slice(&also.outputs);
        }
        reads.retain(|arc| !ins.contains(arc)); // the card it moves is there (`returns_itself`)
        for cost in rule.get("costs").items() {
            if let Some(number) = any_exiled(rule, cost) {
                // each card is asked as those an escape exiles (`delves`): one move per card, not per set of cards and target
                let number = constant(number as f64);
                let asked = (self.rule_place(sym!("delveReq:{side}"), side), number);
                own_costs.outputs.push(asked);
                outputs.push(asked);
                reads.push((sym!("gy:{side}"), number));
            }
        }
        let costs = rule.get("costs").items();
        if ins.is_empty() && picks.is_empty() && costs.iter().all(|c| c.kind() == "payMana") {
            self.holdable.insert((side, name, index));
        }
        let sorcery = costs.iter().any(|c| c.kind() == "payLoyalty");
        let pays_counters = ins.iter().any(|(p, _)| p.starts_with("pctr:"));
        reads.push((
            if sorcery {
                sorcery_window(&side)
            } else {
                instant_window(&side)
            },
            one(),
        ));
        let costs_end = (inputs.len(), outputs.len());
        inputs.extend(ins);
        outputs.extend(outs);
        let mut t = Transition {
            inputs,
            outputs,
            reads,
            generic,
            guards: self.prohibitions(sym!("activate:{side}")),
            provenance: ir!({"card": name, "ability": index, "path": format!("rules[{index}]")}),
            ..Transition::new(
                sym!("act:{side}:{name}:{index}"),
                "activate",
                Some(side),
                Some(name),
                sym!("{side} activates {name} ({index})"),
            )
        };
        t.guards.extend(self.life_costs(side, rule));
        self.waterbent(&mut t, side, costs);
        t.paid = Some(Arc::new(Paid::of(&own_costs.inputs, &own_costs.outputs)));
        let condition = rule.get("activationCondition");
        if condition.is_map() {
            self.activation_conditions
                .push((side, name, index, condition.clone()));
        }
        if let Some(swap) = swap(rule) {
            for mut variant in self.swap_variants(&t, &swap) {
                for source in self.untapped_source(&mut variant, side, name) {
                    self.net.add(source);
                }
            }
            return;
        }
        self.self_pumps(&mut t, side, name, rule);
        let mut added = mana_added(rule);
        // "if it's a green card, add one mana": known once the card is picked
        let if_picked = mana_if_picked(rule).map(|where_| (where_, std::mem::take(&mut added)));
        // several mana of one colour its controller chooses ("add three mana of any one colour")
        let mut by_color: Vec<(Sym, i64)> = vec![];
        for (color, units) in &added {
            by_color.extend(
                units
                    .values()
                    .filter(|n| **n > 1)
                    .filter_map(|n| Some(((*color)?, *n))),
            );
        }
        if let [(None, units)] = &added[..]
            && !t
                .outputs
                .iter()
                .any(|(p, _)| p.starts_with(&format!("mana:{side}")))
        {
            // an ability that adds mana among other effects (it targets: not a mana ability, CR 605.1a)
            t.outputs.extend(mana_arcs(side, units));
        }
        let effects = rule.get("effects").items();
        let stops = stops(side, rule);
        let untaps = stops.is_none() && effects.iter().any(|e| e.kind() == "untapPermanent");
        // "tap it": each copy of its source that is not in combat (one there keeps its place)
        let mut taps: Vec<(Sym, Sym)> = vec![];
        if effects
            .iter()
            .any(|e| e.kind() == "tapPermanent" && e.get("permanent").kind() == "self")
        {
            for ((q, kind), info) in self.sorted_kinds() {
                if q == side && info.card == Some(name) {
                    taps.extend(
                        ["bf", "new"].iter().map(|zone| {
                            (sym!("{zone}:{side}:{kind}"), sym!("tapped:{side}:{kind}"))
                        }),
                    );
                }
            }
        }
        // (a card it takes from a zone is its product, once picked; one from outside the game may also be in exile)
        let takes = picks
            .iter()
            .any(|(_, from, _)| matches!(from.as_str(), "graveyard" | "library" | "hand"));
        if t.outputs.is_empty() && !takes && !untaps && stops.is_none() && !pays_counters {
            self.said("activated:noProduct");
        }
        if added.is_empty()
            && taps.is_empty()
            && !untaps
            && stops.is_none()
            && self.in_two_moves(rule)
        {
            self.reflexive(t, costs_end, side, name, index, rule, &picks);
            return;
        }
        let mut seen: Set<(MoveKey, PaidKey)> = Set::default();
        let mut colored: Vec<Transition> = by_color
            .into_iter()
            .map(|(color, n)| {
                let mut t = t.clone();
                t.id = sym!("{}:{color}", t.id);
                t.outputs.extend([
                    (sym!("mana:{side}:{color}"), constant(n as f64)),
                    (sym!("mana:{side}"), constant(n as f64)),
                ]);
                t
            })
            .collect();
        if colored.is_empty() {
            colored.push(t);
        }
        let rules = [rule.clone()];
        let mut cases = vec![];
        for one in &colored {
            cases.extend(self.chosen_variants(one, side, &rules, true, 0));
        }
        for (chosen, numbers) in cases {
            self.chosen = numbers; // the targets' damage reads the chosen number too
            let mut ways = vec![];
            for picked in self.expand_picks(&chosen, &picks) {
                let gives = if_picked.as_ref().filter(|(where_, _)| {
                    self.defined(side, text_of(picked.told("picks")))
                        .is_some_and(|card| self.matches(card, where_))
                });
                let Some((_, added)) = gives else {
                    ways.push(picked);
                    continue;
                };
                for (color, units) in added {
                    let mut t = picked.clone();
                    if let Some(color) = color {
                        t.id = sym!("{}:{color}", t.id);
                    }
                    t.outputs.extend(mana_arcs(side, units));
                    ways.push(t);
                }
            }
            for mut picked in ways {
                picked.paid = chosen
                    .paid
                    .as_ref()
                    .map(|paid| Arc::new(with_cards_paid(paid, index, &picks, &picked, &chosen)));
                for aimed in self.player_variants(&picked, side, name) {
                    let mut ways = self.each_target_player(&aimed, side, name, rule);
                    if let Some(stops) = &stops {
                        ways = ways
                            .iter()
                            .flat_map(|made| self.stopped_attackers(made, side, stops))
                            .collect();
                    }
                    for made in ways {
                        for paid in self.paid_variants(&made, side, name, rule, untaps) {
                            if !seen.insert((move_key(&paid), paid_key(&paid))) {
                                continue; // the same move by other choices (sacrifices in another order)
                            }
                            let mut paid = paid;
                            paid.transfers.extend(taps.iter().copied());
                            paid.id = self.net.add(paid.clone());
                            self.derive_target_base(&paid, &made);
                        }
                    }
                }
            }
            self.chosen = Map::default();
        }
    }
    /// The ways to pay an ability whose targets are chosen: what it returns, sacrifices, discards, counts, untaps, taps.
    pub fn paid_variants(
        &mut self,
        made: &Transition,
        side: Sym,
        name: Sym,
        rule: &Ir,
        untaps: bool,
    ) -> Vec<Transition> {
        let mut out = vec![];
        for returned in self.return_variants(made, side, rule) {
            for paid in self.sacrifice_variants(&returned, side, name, rule) {
                for discarded in self.card_variants(&paid, side, rule) {
                    for countered in self.counter_variants(&discarded, side, rule) {
                        let ready = if untaps {
                            self.untap_variants(&countered, side, rule)
                        } else {
                            vec![countered]
                        };
                        for mut variant in ready {
                            for mut anywhere in
                                self.sacrificed_itself(&mut variant, side, name, rule)
                            {
                                for source in self.untapped_source(&mut anywhere, side, name) {
                                    out.extend(self.tap_chosen_variants(&source, side, name, rule));
                                }
                            }
                        }
                    }
                }
            }
        }
        out
    }

    /// `derived_abilities`: a creature moved to a derived kind (`kind+keyword`) keeps its activated and mana abilities:
    /// each one whose source is the card's own kind gets a copy whose source is the derived kind (`^<derived>`). Run
    /// once every activation is built.
    pub fn derived_abilities(&mut self) {
        let mut derived: Map<(Sym, Sym), Vec<Sym>> = Map::default();
        for ((q, kind), info) in self.sorted_kinds() {
            if let Some(card) = info
                .card
                .filter(|card| !info.parents.is_empty() && kind != *card && !info.blank)
            {
                derived.entry((q, card)).or_default().push(kind);
            }
        }
        if derived.is_empty() {
            return;
        }
        for t in self.net.transitions.all() {
            let (Some(side), Some(card)) = (t.side, t.card) else {
                continue;
            };
            if !matches!(t.kind.as_str(), "activate" | "mana")
                || t.told("target").sym() == Some(card)
            {
                continue;
            }
            let Some(kinds) = derived.get(&(side, card)).cloned() else {
                continue;
            };
            let own: Set<Sym> = BATTLEFIELD_ZONES
                .iter()
                .chain(&["done", "struck", "blockedKind", "boostEot", "toughEot"])
                .map(|zone| sym!("{zone}:{side}:{card}"))
                .collect();
            let anywhere = t.told("sourceAnywhere").truthy();
            let mine = t.inputs.iter().chain(&t.reads);
            if !(anywhere || mine.clone().any(|(p, _)| own.contains(p)))
                || mine
                    .chain(&t.outputs)
                    .any(|(p, _)| p.colons() >= 2 && kinds.iter().any(|k| *k == *parts(*p).2))
            {
                continue; // not from its own kind, or a move that already reaches a derived kind (its grant)
            }
            for kind in kinds {
                // (Python cuts at the last ':', which a card's name may hold)
                let to: Map<Sym, Sym> = own
                    .iter()
                    .map(|p| {
                        (
                            *p,
                            sym!(
                                "{}:{kind}",
                                p.as_str().rsplit_once(':').map_or("", |(head, _)| head)
                            ),
                        )
                    })
                    .collect();
                let mut made = variant(&t, sym!("{}^{kind}", t.id), sym!("{} ({kind})", t.label));
                (made.resets, made.urgent) = (t.resets.clone(), t.urgent);
                if anywhere {
                    let here = sym!("bf:{side}:{card}");
                    made.guards.retain(|g| !(g.place == here && g.op == Op::Ge));
                    let there = self.count_guard(side, kind, Op::Ge, 1.0);
                    made.guards.push(there);
                }
                made.inputs = renamed_arcs(&t.inputs, &to);
                made.reads = renamed_arcs(&t.reads, &to);
                made.outputs = renamed_arcs(&t.outputs, &to);
                made.paid = t.paid_renamed(&to);
                if t.told("tapped").is_list() {
                    // how many it taps in one zone reads the other (`tap_chosen_variants`)
                    let read = to.iter().map(|(from, to)| (*from, tok(*to))).collect();
                    made.inputs = bind_arcs(&made.inputs, &read);
                    made.paid = made.paid_bound(&read);
                }
                made.tell("sourceKind", kind);
                self.net.add(made);
            }
        }
    }

    /// `_derive_target_base`: a targeted move's variant made after its targets has as its untargeted move the same variant
    /// of the move the target was added to: that move with the target's arcs taken out.
    pub fn derive_target_base(&mut self, variant: &Transition, targeted: &Transition) {
        let Some(base) = self.base_of(targeted.id) else {
            return;
        };
        if variant.id == targeted.id
            || self.target_bases.contains_key(&variant.id)
            || !variant.id.starts_with(targeted.id.as_str())
        {
            return;
        }
        let without = |all: &Arcs, aimed: &Arcs, plain: &Arcs| {
            arc_difference(all, &arc_difference(aimed, plain))
        };
        let made = Transition {
            id: sym!("{}{}", base.id, &variant.id.as_str()[targeted.id.len()..]),
            inputs: without(&variant.inputs, &targeted.inputs, &base.inputs),
            reads: without(&variant.reads, &targeted.reads, &base.reads),
            outputs: without(&variant.outputs, &targeted.outputs, &base.outputs),
            guards: guard_difference(
                &variant.guards,
                &guard_difference(&targeted.guards, &base.guards),
            ),
            provenance: variant
                .provenance
                .without(&["target", "effect", "targetId"]),
            ..variant.clone()
        };
        self.target_bases.insert(variant.id, made.into());
        let own = self.own_base();
        self.own_bases.insert(variant.id, own);
    }

    /// `granted_abilities`: an activated ability a spell grants a target creature until end of turn (CR 613.1f): the cast
    /// has a variant per creature kind the target may be, which leaves a `granted` token on the kind; the ability, walked
    /// as a piece of the creature's controller, is activated by a creature of that kind and uses the token up.
    pub fn granted_abilities(&mut self) {
        let mut held: Map<(Sym, Sym), Vec<(Sym, Vec<Sym>)>> = Map::default();
        for (holder, granted) in &self.lent {
            for (card, pieces) in granted {
                let caster = self
                    .lent_by
                    .get(&(*holder, *card))
                    .copied()
                    .unwrap_or(*holder);
                held.entry((caster, *card))
                    .or_default()
                    .push((*holder, pieces.clone()));
            }
        }
        held.sort_keys();
        let kinds_of = |b: &Self, q: Sym| -> Vec<Sym> {
            b.sorted_kinds()
                .into_iter()
                .map(|(key, _)| key)
                .filter(|(s, k)| *s == q && !UNKNOWN_KINDS.contains(&k.as_str()))
                .map(|(_, k)| k)
                .collect()
        };
        for ((caster, card), holders) in held {
            for t in self
                .net
                .transitions
                .all()
                .into_iter()
                .filter(|t| t.is("cast") && t.side == Some(caster) && t.card == Some(card))
            {
                let mut variants = vec![];
                for (holder, pieces) in &holders {
                    let theirs = if *holder == caster { "" } else { ":theirs" };
                    for kind in kinds_of(self, *holder) {
                        let granted: Vec<Sym> = pieces
                            .iter()
                            .map(|piece| {
                                self.rule_place(sym!("granted:{holder}:{piece}:{kind}"), *holder)
                            })
                            .collect();
                        for zone in BATTLEFIELD_ZONES {
                            let id = sym!("{}@granted:{kind}{}{theirs}", t.id, tag(zone));
                            let mut made = variant(&t, id, sym!("{} -> {kind}", t.label));
                            made.resets = t.resets.clone();
                            made.reads.push((sym!("{zone}:{holder}:{kind}"), one()));
                            made.outputs.extend(granted.iter().map(|p| (*p, one())));
                            made.tell("granted", kind);
                            variants.push(made);
                        }
                    }
                }
                if !variants.is_empty() {
                    self.net.transitions.remove(t.id);
                    for made in variants {
                        self.net.add(made);
                    }
                }
            }
        }
        for (side, granted) in self.lent.clone() {
            let kinds = kinds_of(self, side);
            for piece in granted.into_values().flatten() {
                for t in self
                    .net
                    .transitions
                    .all()
                    .into_iter()
                    .filter(|t| t.card == Some(piece) && t.side == Some(side))
                {
                    self.net.transitions.remove(t.id);
                    for kind in &kinds {
                        let mine: Map<Sym, Sym> = BATTLEFIELD_ZONES
                            .iter()
                            .map(|zone| {
                                (sym!("{zone}:{side}:{piece}"), sym!("{zone}:{side}:{kind}"))
                            })
                            .collect();
                        let granted = self.rule_place(sym!("granted:{side}:{piece}:{kind}"), side);
                        let mut made = variant(
                            &t,
                            sym!("{}@by:{kind}", t.id),
                            sym!("{} by {kind}", t.label),
                        );
                        made.resets = t.resets.clone();
                        made.inputs = renamed_arcs(&t.inputs, &mine);
                        made.inputs.push((granted, one()));
                        made.reads = renamed_arcs(&t.reads, &mine);
                        made.outputs = renamed_arcs(&t.outputs, &mine);
                        made.tell("grantedTo", *kind);
                        self.net.add(made);
                    }
                }
            }
        }
    }

    /// `prowess` (CR 702.108): each noncreature spell its controller casts gives each creature with it +1/+1 until end of
    /// turn. Run once every kind is registered (the derived ones included).
    pub fn prowess(&mut self) {
        let mut kinds: Map<Sym, Vec<Sym>> = Map::default();
        for ((q, kind), info) in self.sorted_kinds() {
            let base = info.base.filter(|b| !b.is_empty()).unwrap_or(kind);
            let definition = self
                .defined(q, base)
                .filter(|d| d.truthy())
                .cloned()
                .unwrap_or_else(|| self.definition_of(q, kind, &info));
            if keyword_abilities(&definition)
                .iter()
                .any(|a| a.kind() == "prowess")
            {
                kinds.entry(q).or_default().push(kind);
            }
        }
        for t in self.net.transitions.all() {
            let side = who(t.side);
            if !t.is("cast")
                || self
                    .defined(side, who(t.card))
                    .is_none_or(|d| is_type(d, "Creature".into()))
            {
                continue;
            }
            for kind in kinds.get(&side).into_iter().flatten() {
                let there = lin(
                    0.0,
                    BATTLEFIELD_ZONES
                        .iter()
                        .map(|zone| (1.0, sym!("{zone}:{side}:{kind}"), false)),
                    0.0,
                );
                let grown = ["boostEot", "toughEot"]
                    .map(|zone| (sym!("{zone}:{side}:{kind}"), least(one(), there)));
                self.at(t.id).outputs.extend(grown);
            }
        }
    }

    /// `graveyard_entry`: "Whenever a creature <filter> enters, (you may) return this from your graveyard to the
    /// battlefield attached to it": the trigger is split per creature kind of the watched sides the filter accepts.
    #[allow(clippy::too_many_arguments)]
    pub fn graveyard_entry(
        &mut self,
        place: Sym,
        side: Sym,
        name: Sym,
        index: i64,
        where_: &Ir,
        sides: &[Sym],
        optional: bool,
    ) {
        self.per_kind.insert(place);
        self.filtered.insert(place);
        for ((q, kind), info) in self.sorted_kinds() {
            let definition = self.definition_of(q, kind, &info);
            if !sides.contains(&q)
                || UNKNOWN_KINDS.contains(&kind.as_str())
                || !info.parents.is_empty()
                || kind.starts_with("stolen:")
                || definition.is_null()
                || (where_.truthy() && !self.kind_accepts(Some(&definition), &info, where_))
            {
                continue;
            }
            self.net.place_as(
                sym!("{place}@{kind}"),
                "event",
                Some(side),
                &format!("{kind} enters"),
                true,
            );
        }
        self.graveyard_entries
            .push((side, name, index, place, where_.clone(), optional));
    }

    /// `watch_enters`: every "whenever a <filter> enters" trigger listens (`enter_listeners`) before any move is built, so
    /// a token a trigger makes fires the triggers read after it too.
    pub fn watch_enters(&mut self) {
        for side in [Sym::from("me"), Sym::from("opponent")] {
            for (name, definition) in self.cards_of(side) {
                for (index, rule) in definition
                    .get("rules")
                    .items()
                    .iter()
                    .filter(|r| r.is_map())
                    .enumerate()
                {
                    let index = index as i64;
                    if untaps_entered(rule) {
                        self.untapped_entries.push((side, name, index));
                        continue;
                    }
                    if rule.kind() != "triggeredAbility" || damage_lifegain(rule) {
                        continue;
                    }
                    for item in events_of(rule) {
                        if !matches!(item.kind(), "landPlayed" | "permanentEntered") {
                            continue;
                        }
                        let places = self.enter_places(side, name, index, &item, rule);
                        if rule.get("triggerZone").text() == "graveyard" {
                            // it works while the card is in its owner's graveyard (CR 113.6k): one token per copy there
                            self.from_graveyard.extend(places.values().copied());
                        }
                        let where_ = if item.kind() == "landPlayed" {
                            ir!({"kind": "cardTypeContains", "value": "Land"})
                        } else {
                            item.get("where").clone()
                        };
                        for (s, there) in places {
                            self.enter_listeners.entry(s).or_default().push((
                                there,
                                side,
                                name,
                                where_.clone(),
                            ));
                        }
                    }
                }
            }
        }
    }

    /// `trigger`: enter triggers fold into the card's entering; step and event triggers get a token place the control net
    /// or the signalling transitions fill, and a transition that resolves it.
    pub fn trigger(&mut self, side: Sym, name: Sym, index: i64, rule: &Ir) {
        let dying = events_of(rule)
            .iter()
            .any(|e| LEAVE_EVENTS.contains(&e.kind()) && e.get("object").kind() == "self");
        self.dying = dying.then_some((side, name));
        self.trigger_abilities(side, name, index, rule);
        self.dying = None;
        if dying {
            self.leaving_triggers
                .push((sym!("trig:{side}:{name}:{index}"), side, name));
        }
    }

    /// `leaving_kinds`: a leave trigger of a card with several creature kinds that reads its own power or toughness reads
    /// those of the kind that left (CR 608.2h). Run once every kind exists, before `zone_change_signals`.
    pub fn leaving_kinds(&mut self) {
        for (place, side, name) in self.leaving_triggers.clone() {
            self.per_leaving_kind(place, side, name);
        }
    }

    pub fn per_leaving_kind(&mut self, place: Sym, side: Sym, name: Sym) {
        if !self.net.has(place) {
            return;
        }
        let made: Vec<_> = self
            .net
            .transitions
            .all()
            .into_iter()
            .filter(|t| t.takes(place))
            .collect();
        let (power, toughness): (Sym, Sym) =
            ("bound:self:power".into(), "bound:self:toughness".into());
        let own = |w: Expr| w.places().iter().any(|p| *p == power || *p == toughness);
        if !made.iter().any(|t| {
            t.inputs.iter().chain(&t.outputs).any(|(_, w)| own(*w))
                || t.guards.iter().any(|g| own(g.rhs))
        }) {
            return;
        }
        let kinds: Vec<(Sym, Kind)> = self
            .sorted_kinds()
            .into_iter()
            .filter(|((q, kind), info)| {
                *q == side && !UNKNOWN_KINDS.contains(&kind.as_str()) && info.card == Some(name)
            })
            .map(|((_, kind), info)| (kind, info))
            .collect();
        let bound = |t: &mut Transition, kind: Sym, info: &Kind| {
            let stats = Map::from_iter([
                (power, power_of(side, kind, info)),
                (toughness, toughness_of(side, kind, info)),
            ]);
            t.inputs = bind_arcs(&t.inputs, &stats);
            t.outputs = bind_arcs(&t.outputs, &stats);
            t.guards = t
                .guards
                .iter()
                .map(|g| Guard::new(g.place, g.op, g.rhs.bound_to(&stats), g.family))
                .collect();
        };
        if let [(kind, info)] = &kinds[..] {
            // one kind: the trigger reads it, no split
            for t in made {
                bound(self.at(t.id), *kind, info);
            }
            return;
        }
        let label = self.net.places[&place].label;
        let split: Vec<(Sym, Kind, Sym)> = kinds
            .into_iter()
            .map(|(kind, info)| {
                (
                    kind,
                    info,
                    self.net
                        .place_as(sym!("{place}@{kind}"), "event", Some(side), &label, true),
                )
            })
            .collect();
        for watcher in &mut self.watchers {
            if watcher.get("place").sym() == Some(place) && watcher.get("self").truthy() {
                *watcher = watcher.with(
                    "kinds",
                    Ir::map(split.iter().map(|(kind, _, there)| (*kind, *there))),
                );
            }
        }
        for t in made {
            self.net.transitions.remove(t.id);
            for (kind, info, there) in &split {
                let mut each = (*t).clone();
                each.id = sym!("{}@{kind}", t.id);
                each.label = sym!("{} ({kind})", t.label);
                bound(&mut each, *kind, info);
                each.inputs
                    .iter_mut()
                    .filter(|(p, _)| *p == place)
                    .for_each(|arc| arc.0 = *there);
                each.tell("left", *kind);
                self.net.add(each);
            }
        }
    }

    /// `_trigger`: an enter trigger folds into what brings the permanent in; any other gets its place, what feeds it and
    /// what resolves it.
    pub fn trigger_abilities(&mut self, side: Sym, name: Sym, index: i64, rule: &Ir) {
        if self.mana_each_main_phase(side, name, index, rule) {
            return;
        }
        let foe = other(side);
        let events = events_of(rule);
        let definition = self.card_def(side, name);
        // an enter trigger's arcs fold into the move that brings the permanent in, which reads them before it is there:
        // what counts the permanent counts it too (`devotion`)
        let team = sizes_the_team(rule);
        // (nor is what its player may refuse to pay, "you may discard a card. If you do, ...": it is chosen once it is there)
        let waits_there = team.iter().any(|where_| self.matches(&definition, where_))
            || rule.get("condition").is_null() && offered_at_a_price(rule);
        let enters = events
            .iter()
            .any(|e| e.kind() == "enterBattlefield" && e.get("object").kind() == "self");
        self.entering = (!waits_there && enters).then_some((side, name));
        let mut arcs: Entry = self.effect_arcs(side, name, index);
        self.entering = None;
        let (modes, copied) = (trigger_modes(rule), copied_keywords(rule));
        let plan = event_card_plan(rule);
        if returned_types(rule).is_some() && self.defines(side, sym!("{name}{RETURNED_AS}")) {
            self.returns_as(side, name, index);
            return;
        }
        if plan.is_none()
            && walk_effects(rule.get("effects"))
                .iter()
                .any(|node| node.kind() == "triggeringCard")
        {
            // the card its event names, with effects the per-card resolution does not read
            self.said("trigger:eventCard:effects");
        }
        let key = sym!("{side}:{name}");
        for item in &events {
            let (kind, obj) = (item.kind(), item.get("object").kind());
            let departure = attached_departure(item);
            let mut condition = rule.get("condition").clone();
            if kind == "enterBattlefield" && obj == "self" {
                if matches!(item.get("entryState").get("tapped"), Ir::Bool(false))
                    && own_entry(&definition).is_some()
                {
                    self.ready_etb.entry(key).or_default().push((
                        index,
                        arcs.clone(),
                        optional(rule),
                    ));
                    continue;
                }
                if item.get("fromZone").text() == "graveyard" && condition.is_null() {
                    self.graveyard_etb.entry(key).or_default().push((
                        index,
                        arcs.clone(),
                        optional(rule),
                    ));
                    continue;
                }
                if let Some(imprinted) = imprint(rule).filter(|_| condition.is_null()) {
                    self.imprints(side, name, index, &imprinted);
                    continue;
                }
                let added = mana_added(rule);
                let price = price_of_trigger(rule).is_some();
                if (!self.ability_counters.is_empty()
                    || waits_there
                    || self.enters_wait
                    || price
                    || unless_paid(rule).is_some()
                    || untap_chosen(rule).is_some())
                    && (condition.is_null() || price)
                    && modes.is_none()
                    && copied.is_none()
                {
                    // a deck here counters triggered abilities (Stifle), or its effect is on each creature there, the one
                    // entering among them, or it is a payment to make or refuse (an offer at a price among them), or it may
                    // untap its target: the trigger waits where it can be, and resolves
                    // once that one is in play
                    let waits = self.waits_entered(side, name, index);
                    if events.len() == 1 {
                        self.trigger_moves(
                            side,
                            name,
                            index,
                            rule,
                            item,
                            waits,
                            Some("enters".into()),
                            &arcs,
                            "",
                        );
                    }
                    continue;
                }
                if let [(_, units)] = &added[..] {
                    // mana it adds as it enters (CR 106.4: it stays in the pool until the step ends)
                    arcs.1.extend(mana_arcs(side, units));
                } else if !added.is_empty() {
                    // one mana of a colour chosen as it resolves: the entering leaves the trigger waiting (`trig:`), and
                    // one resolution per colour adds that mana
                    let asked = self.enter_mana(side, name, index, &added);
                    arcs.1.push((asked, one()));
                }
                if condition == ir!({"kind": "sourceOnBattlefield"}) {
                    condition = Ir::Null; // it has just entered, and its trigger is read as it enters
                }
                if condition.is_null() && (modes.is_some() || copied.is_some()) {
                    // a mode, or what a target gives it, chosen as the trigger goes on the stack (CR 603.3c, 603.3d): the
                    // entering leaves it waiting, one resolution per choice
                    let waits = self.waits_entered(side, name, index);
                    if let Some((decision, options)) = &modes {
                        self.modal_moves(
                            side,
                            name,
                            index,
                            rule,
                            item,
                            waits,
                            (*decision, options),
                        );
                    } else if events.len() == 1 {
                        self.trigger_moves(
                            side,
                            name,
                            index,
                            rule,
                            item,
                            waits,
                            Some("enters".into()),
                            &Entry::default(),
                            "",
                        );
                    }
                } else if condition.is_null() {
                    self.etb.entry(key).or_default().push(arcs.clone());
                } else {
                    let check = if condition.kind() == "wasCast"
                        && condition.get("object").kind() == "self"
                    {
                        (WAS_CAST.into(), 1.0)
                    } else if let Some(check) = events_this_turn(&condition, side) {
                        check
                    } else {
                        // a condition the net does not read: the trigger may do nothing
                        self.said(sym!("condition:{}", text_of(condition.get("kind"))));
                        (sym!("unread:{side}:{name}:{index}"), 1.0)
                    };
                    self.etb_if
                        .entry(key)
                        .or_default()
                        .push((arcs.clone(), check));
                }
                continue;
            }
            // "whenever a player ...": the Engine says it with the event's own flag (`anyPlayer`)
            let player = if item.get("anyPlayer").truthy() {
                "anyPlayer"
            } else {
                item.get("player").kind()
            };
            let theirs = matches!(player, "opponent" | "opponentsOf");
            let mut sides = if theirs {
                vec![foe]
            } else if matches!(player, "eachPlayer" | "anyPlayer") || any_controller(item) {
                vec![side, foe]
            } else {
                vec![side]
            };
            if kind == "spellCast" && item.get("targets").is_map() {
                // "whenever a player casts a spell that targets only this creature": read on the casts aimed at its kind
                // (`copies_for_each_target`), not as a place
                if copies_for_each_target(rule).is_none() {
                    self.said("trigger:spellCast:targets");
                } else {
                    self.target_cast_triggers
                        .push((side, name, sides, item.clone(), rule.clone()));
                }
                continue;
            }
            if kind == "controlledPermanentManaAbilityActivated" {
                continue; // a mana ability: read on the mana moves (`tapped_creature_mana`)
            }
            if kind == "stateConditionMet" {
                self.state_trigger(side, name, index, rule, item, &arcs);
                continue;
            }
            // "whenever a creature you control leaves the battlefield": a filter on what only the permanent itself knows (a
            // token, its counters) is not read
            let leaves = LEAVE_EVENTS.contains(&kind)
                || kind == "controlledPermanentLeftBattlefield"
                    && !walk(item.get("where"))
                        .iter()
                        .any(|node| matches!(node.kind(), "isToken" | "hasCounter"));
            let struck = damage_to_players(item, &definition);
            let block = block_event(item);
            let mut blocks = false; // read as a block trigger
            let mut arrived: Option<Ir> = None;
            let mut declared: Option<Declared> = None;
            let mut chapters: Vec<i64> = vec![];
            let label: Option<Sym> = if kind == "stepBegan" {
                // (`step_pass` reads whose step it is: its controller's, or `@` the player's)
                let step = step_name(item.get("step"));
                Some(if sides.contains(&side) {
                    sym!("step:{step}")
                } else {
                    sym!("step:{step}@{foe}")
                })
            } else if matches!(kind, "spellCast" | "landPlayed" | "permanentEntered") {
                if kind == "spellCast" && item.get("opponentOfSourceController").truthy() {
                    sides = vec![foe];
                }
                None
            } else if leaves && !item.get("damagedBySourceThisTurn").truthy() {
                Some(
                    if kind == "permanentDied" {
                        "dies"
                    } else {
                        "leaves the battlefield"
                    }
                    .into(),
                )
            } else if let Some(label) = player_event(kind) {
                if item.get("opponentOfSourceController").truthy() {
                    sides = vec![foe];
                }
                Some(label.into())
            } else if kind == "declaredAttacker" && obj == "self" {
                Some("attacks".into())
            } else if kind == "combatDamageToPlayer" && item.get("source").kind() == "self" {
                Some("deals combat damage to a player".into())
            } else if struck.is_some() {
                Some("combat damage is dealt to a player".into())
            } else if kind == "attachedPermanentDied" {
                Some("the creature it is attached to dies".into())
            } else if departure.is_some() {
                Some("the creature it is attached to leaves".into())
            } else if let Some((role, _, _)) = block
                .as_ref()
                .filter(|_| counterpart_as_player(rule.get("effects"), &Ir::Null))
            {
                blocks = true;
                Some(
                    if *role == "blockedBy" {
                        "becomes blocked"
                    } else {
                        "blocks"
                    }
                    .into(),
                )
            } else if kind == "permanentDealtDamage"
                && obj == "self"
                && !item.get("firstTimeEachTurn").truthy()
            {
                Some("is dealt damage".into())
            } else if kind == "becameTarget" && obj == "self" {
                Some("becomes a target".into())
            } else if kind == "reflexiveTriggerCreated" {
                Some(ONCE_PAID.into()) // it waits for the trigger that makes it (`reflexes_apart`)
            } else if kind == "controlledCreaturesAttacked" && once_per_attack(item) {
                Some("its controller attacks".into())
            } else if destroys_damaged(rule) {
                continue; // read as its kind's keyword in combat (`DESTROYS_DAMAGED`)
            } else if kind == "sagaChapterReached" && obj == "self" {
                chapters = item
                    .get("chapters")
                    .items()
                    .iter()
                    .filter(|c| c.is_map())
                    .map(|c| number(c.get("value")) as i64)
                    .collect();
                chapters.sort_unstable();
                chapters.dedup();
                Some(sym!(
                    "chapter {}",
                    chapters
                        .iter()
                        .map(i64::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            } else if kind == DESTROYED_BY_FOE && player == "controllerOf" {
                Some("a permanent of its controller's is destroyed".into())
            } else if pays_life(item) {
                Some("life paid".into())
            } else if let Some(found) = declared_attack(item) {
                declared = Some(found);
                Some("attackers are declared".into())
            } else if let Some(found) = arrival(item) {
                arrived = Some(found);
                Some("put into a graveyard".into())
            } else {
                self.said(sym!("trigger:{}", text_of(item.get("kind"))));
                continue;
            };
            let shown = label.map_or(kind.to_string(), |label| label.to_string());
            let place = self.net.place_as(
                sym!("trig:{side}:{name}:{index}"),
                "event",
                Some(side),
                &shown,
                true,
            );
            let attached = kind == "attachedPermanentDied" || departure.is_some();
            let per_card = plan
                .clone()
                .filter(|_| obj != "self" && (attached || leaves));
            let by_card = per_card.is_some();
            if let Some(plan) = per_card {
                // it acts on the card that left: one trigger place per card (`card_trigger`)
                self.card_triggers.insert(
                    place,
                    CardTrigger {
                        side,
                        card: name,
                        index,
                        plan,
                    },
                );
            }
            if attached {
                let zones = self.attached_zones.entry(place).or_default();
                let first = zones.is_empty();
                zones.extend(departure.unwrap_or_else(|| vec!["gy".into()]));
                if first {
                    self.attached_deaths.push((place, side, name)); // `attached_death_signals`
                }
                if by_card || !first {
                    continue; // its resolution is per card, or made with the first event read
                }
            }
            let mut places: Map<Sym, Sym> = sides.iter().map(|s| (*s, place)).collect();
            if sides.len() > 1
                && (kind == "stepBegan"
                    || on_event_controller(rule.get("effects"))
                        && (kind == "spellCast" || player_event(kind).is_some()))
            {
                // the other player's own place: "that player" is then known, and whose step it was
                for (s, there) in places.iter_mut().filter(|(s, _)| **s != side) {
                    *there = self.net.place_as(
                        sym!("{place}:{s}"),
                        "event",
                        Some(side),
                        &format!("{shown}@{s}"),
                        true,
                    );
                }
            }
            if matches!(kind, "declaredAttacker" | "combatDamageToPlayer") {
                self.combat_triggers.push((place, side, name, kind.into()));
            } else if let Some(where_) = struck {
                if item.get("source").kind() == "self" {
                    let kind = "combatDamageToPlayer".into();
                    self.combat_triggers.push((place, side, name, kind));
                } else {
                    self.combat_watchers.push((place, side, name, where_));
                }
            } else if kind == "controlledCreaturesAttacked" && declared.is_none() {
                self.attack_triggers
                    .push((place, side, item.get("where").clone()));
            } else if let Some(block) = block.filter(|_| blocks) {
                self.block_triggers.push((place, side, name, block));
            } else if player_event(kind).is_some() {
                for (s, there) in &places {
                    if kind == "cardDrawn" && item.get("drawOrdinal").truthy() {
                        self.nth_draws
                            .insert(*there, (*s, number(item.get("drawOrdinal")) as i64));
                    }
                    self.listeners
                        .entry(sym!("{kind}:{s}"))
                        .or_default()
                        .push((*there, side, name));
                }
            } else if kind == "spellCast" {
                for (s, there) in &places {
                    self.listeners
                        .entry(sym!("spellCast:{s}"))
                        .or_default()
                        .push((*there, side, name));
                    let zone = item.get("fromZone").or(item.get("fromZoneNot"));
                    if !zone.is_null() {
                        self.cast_origins
                            .insert(*there, (!item.get("fromZone").is_null(), text_of(zone)));
                    }
                    let (asked, where_) = (rule.get("condition"), item.get("where"));
                    if where_.truthy() {
                        self.cast_filters.insert(*there, where_.clone()); // the spells it watches (`cast_signal`)
                    }
                    let n = number(item.get("spellCastOrdinal"));
                    if n >= 1.0 {
                        let counted = self.count_casts(
                            *s,
                            text_of(item.get("spellCastOrdinalPeriod")),
                            where_,
                        );
                        self.nth_casts.insert(*there, (counted, n as i64));
                    } else if asked.kind() == "spellCastOrdinal"
                        && asked.get("spell").kind() == "triggeringSpell"
                    {
                        // "if it's the second creature spell you cast this turn"
                        if asked.get("where").truthy() {
                            self.cast_filters.insert(*there, asked.get("where").clone());
                        }
                        let counted =
                            self.count_casts(*s, text_of(asked.get("period")), asked.get("where"));
                        self.nth_casts
                            .insert(*there, (counted, number(asked.get("ordinal")) as i64));
                    }
                }
            } else if matches!(kind, "landPlayed" | "permanentEntered") {
                // listening since `watch_enters` (a graveyard trigger zone, `from_graveyard`, too)
                places = self.enter_places(side, name, index, item, rule);
                let creature_event = kind != "landPlayed"
                    && !types_in(item.get("where")).contains(&Sym::from("Land"));
                if self.from_graveyard.contains(&place)
                    && creature_event
                    && returns_self_attached(rule)
                {
                    if item.get("anyController").truthy() {
                        sides = vec![side, foe];
                    }
                    let may = optional(rule)
                        || rule
                            .get("effects")
                            .items()
                            .iter()
                            .any(|e| e.kind() == "optionalEffects");
                    self.graveyard_entry(place, side, name, index, item.get("where"), &sides, may);
                    continue; // resolved by `graveyard_enter_returns`, once the casts made the attachments
                }
            } else if attached {
                // registered above
            } else if kind == DESTROYED_BY_FOE {
                self.destroyed_watchers
                    .push((place, side, name, index, item.get("where").clone())); // `destructions_watched`
            } else if kind == "lifeLost" {
                for (s, there) in &places {
                    let listening = self.listeners.entry(paid_life(*s)).or_default();
                    listening.push((*there, side, name)); // `life_payments`
                }
            } else if let Some(declared) = declared {
                self.attack_declared
                    .push((place, side, name, index, declared)); // `attack_declarations`
            } else if let Some(arrived) = arrived {
                let yard = rule.get("triggerZone").text() == "graveyard";
                self.arrivals.push(
                    ir!({..arrived, "place": place, "side": side, "card": name, "yard": yard}),
                );
            } else if kind == "permanentDealtDamage" {
                self.damage_triggers.push((place, side, name, item.clone())); // `damage_signals`
            } else if kind == "becameTarget" {
                if counter_unless(rule).is_none() {
                    self.targeted.push((place, side, name, item.clone())); // `targeted_signals`
                } // else a payment of the move that targets it (`targeting_paid`)
            } else if kind == "sagaChapterReached" {
                self.saga_chapters
                    .entry((side, name))
                    .or_default()
                    .extend(chapters.iter().map(|chapter| (*chapter, place))); // `sagas`
            } else if leaves {
                let watched = if obj == "self" {
                    Ir::Null
                } else if theirs {
                    Ir::list([foe])
                } else if matches!(player, "controllerOf" | "you") {
                    Ir::list([side])
                } else {
                    Ir::list([side, foe])
                };
                self.watchers.push(ir!({
                    "place": place, "side": side, "card": name, "self": obj == "self", "sides": watched, "where": item.get("where"),
                    "another": item.get("excludeSource").truthy(), "died": kind == "permanentDied"
                }));
                if by_card {
                    continue;
                }
            }
            // an effect on "that creature's controller": the trigger of each player's creature entering (its own place)
            // does it to that player only
            let mut whose: Map<Sym, Sym> = Map::default();
            for (s, there) in &places {
                whose.entry(*there).or_insert(*s);
            }
            let aimed = if whose.len() > 1 {
                self.event_arcs
                    .get(&sym!("ability:{side}:{name}:{index}"))
                    .cloned()
                    .unwrap_or_default()
            } else {
                vec![]
            };
            for (there, s) in whose {
                let mut kept = arcs.clone();
                kept.1.retain(|arc| {
                    !aimed.iter().any(|(_, a)| a == arc)
                        || aimed.iter().any(|(o, a)| a == arc && *o == s)
                });
                let suffix = if there == place {
                    String::new()
                } else {
                    format!(":{s}")
                };
                self.trigger_moves(side, name, index, rule, item, there, label, &kept, &suffix);
            }
        }
    }

    /// `_returns_as`: "When this dies, if it was a creature, return it; it's an enchantment": the card enters from the
    /// graveyard as a permanent of its own (`returned_as`), and does not come back again.
    pub fn returns_as(&mut self, side: Sym, name: Sym, index: i64) {
        let place = self.net.place_as(
            sym!("trig:{side}:{name}:{index}"),
            "event",
            Some(side),
            "dies",
            true,
        );
        self.watchers.push(ir!({
            "place": place, "side": side, "card": name, "self": true, "sides": Ir::Null, "where": Ir::Null, "another": false, "died": true
        }));
        let provenance =
            ir!({"card": name, "ability": index, "path": format!("rules[{index}].effects")});
        let back = sym!("{name}{RETURNED_AS}");
        let yard = sym!("gy:{side}:{name}");
        let outputs = self.enter_arcs(side, back, &self.card_def(side, back), false);
        let t = Transition {
            urgent: true,
            inputs: vec![(place, one()), (yard, one()), (sym!("gy:{side}"), one())],
            outputs,
            provenance: provenance.clone(),
            ..Transition::new(
                sym!("trigger:{side}:{name}:{index}"),
                "trigger",
                Some(side),
                Some(name),
                sym!("{name} returns as no creature"),
            )
        };
        self.net.add(t);
        self.trigger_gone(
            sym!("trigger:{side}:{name}:{index}:gone"),
            side,
            name,
            place,
            yard,
            provenance,
        );
    }
    /// A trigger on a card that is no longer in its zone does nothing.
    fn trigger_gone(
        &mut self,
        id: Sym,
        side: Sym,
        name: Sym,
        place: Sym,
        card: Sym,
        provenance: Ir,
    ) {
        self.net.add(Transition {
            urgent: true,
            inputs: vec![(place, one())],
            guards: vec![none_in(card)],
            provenance: provenance.with("declined", true),
            ..Transition::new(
                id,
                "trigger",
                Some(side),
                Some(name),
                sym!("{name} trigger (the card is gone)"),
            )
        });
    }

    /// `_modal_moves`: the moves of a "choose one" trigger: those of each mode, with that mode's effects only.
    #[allow(clippy::too_many_arguments)]
    pub fn modal_moves(
        &mut self,
        side: Sym,
        name: Sym,
        index: i64,
        rule: &Ir,
        item: &Ir,
        place: Sym,
        modes: (Sym, &[Sym]),
    ) {
        for mode in modes.1 {
            self.only_mode = Some((modes.0, Set::from_iter([*mode])));
            let arcs = self.effect_arcs(side, name, index);
            let chosen = rule.with("effects", Ir::list(self.chosen_effects(rule)));
            self.trigger_moves(
                side,
                name,
                index,
                &chosen,
                item,
                place,
                Some(*mode),
                &arcs,
                &format!("#{mode}"),
            );
            self.only_mode = None;
        }
    }

    /// `_keyword_copies`: "Choose another target creature. If it has flying and this doesn't, put a flying counter on this.
    /// Do the same for ...": one variant per creature kind with one of those keywords, and the plain move.
    pub fn keyword_copies(
        &mut self,
        t: &Transition,
        side: Sym,
        copied: (Sym, &Map<Sym, Sym>),
    ) -> Vec<Transition> {
        let mut out = vec![t.clone()];
        for ((q, kind), info) in self.sorted_kinds() {
            let definition = if info.blank || info.token {
                Ir::Null
            } else {
                self.definition_of(q, kind, &info)
            };
            let printed = keywords(&definition);
            let has: Vec<Sym> = copied
                .1
                .keys()
                .copied()
                .filter(|k| info.keywords.has(k) || printed.contains(k))
                .collect();
            if has.is_empty()
                || UNKNOWN_KINDS.contains(&kind.as_str())
                || q == side && info.card == t.card
            {
                continue;
            }
            let mut each = t.clone();
            each.id = sym!("{}@{kind}{}", t.id, if q == side { ":mine" } else { "" });
            each.label = sym!("{} -> {kind}", t.label);
            for keyword in &has {
                let place = self.net.place(
                    sym!("pctr:{side}:{}:{}", who(t.card), copied.1[keyword]),
                    "counter",
                    Some(side),
                );
                each.outputs.push((place, unless(place, one())));
            }
            if side != "me" && has.iter().any(|k| !FLAG_KEYWORDS.contains(&k.as_str())) {
                each.outputs.push((self.approximate_keywords(), one()));
            }
            let there = self.count_guard(q, kind, Op::Ge, 1.0);
            each.guards.push(there);
            each.tell("target", kind);
            each.tell("targetSide", q);
            each.tell("targetId", copied.0);
            each.tell("effect", "copyKeywords");
            out.push(each);
        }
        out
    }
    fn approximate_keywords(&mut self) -> Sym {
        self.net
            .place_as(sym!("{APPROX_PREFIX}Keywords"), "rule", None, "", false)
    }

    /// `entry_discards`: "As this enters, discard any number of creature cards; it enters with a flying counter if one has
    /// flying ...": beside the plain cast, one cast per card of the hand whose keywords count (one card at most: an
    /// under-approximation).
    pub fn entry_discards(&mut self) {
        for side in self.net.players.clone() {
            let cards = self.sorted_definitions(side);
            for (name, definition) in &cards {
                let Some((where_, gives)) = entry_discards(definition) else {
                    continue;
                };
                let draws = definition.get("rules").items().iter().any(|r| {
                    r.kind() == "triggeredAbility"
                        && r.get("event").kind() == "enterBattlefield"
                        && r.get("effects").items().iter().any(|e| {
                            e.kind() == "drawCards" && e.get("count").kind() == "countCounters"
                        })
                });
                let mut names: Vec<(Sym, Sym)> = gives.into_iter().collect();
                names.sort();
                let casts: Vec<_> = self
                    .net
                    .transitions
                    .all()
                    .into_iter()
                    .filter(|t| t.is("cast") && t.side == Some(side) && t.card == Some(*name))
                    .collect();
                for (card, held) in &cards {
                    let theirs = keywords(held);
                    let counters: Vec<Sym> = names
                        .iter()
                        .filter(|(k, _)| theirs.contains(k))
                        .map(|(_, c)| *c)
                        .collect();
                    let hand = sym!("hand:{side}:{card}");
                    if counters.is_empty()
                        || !self.net.has(hand)
                        || where_.truthy() && !self.matches(held, &where_)
                    {
                        continue;
                    }
                    let mut outputs: Arcs = vec![
                        (sym!("gy:{side}:{card}"), one()),
                        (sym!("gy:{side}"), one()),
                        (sym!("discarded:{side}"), one()),
                    ];
                    for c in &counters {
                        outputs.push((
                            self.net
                                .place(sym!("pctr:{side}:{name}:{c}"), "counter", Some(side)),
                            one(),
                        ));
                    }
                    if draws {
                        outputs.push((sym!("drawReq:{side}"), constant(counters.len() as f64)));
                    }
                    if side != "me" {
                        outputs.push((self.approximate_keywords(), one()));
                    }
                    for t in &casts {
                        let mut each = (**t).clone();
                        each.id = sym!("{}~discards:{card}", t.id);
                        each.label = sym!("{}, discarding {card}", t.label);
                        each.inputs
                            .extend([(hand, one()), (sym!("hand:{side}"), one())]);
                        each.outputs.extend(outputs.iter().copied());
                        each.tell("entryDiscard", *card);
                        self.net.add(each);
                    }
                }
            }
        }
    }

    /// `_trigger_condition`: a trigger's own condition the net reads, as the guards that hold while it does and while it
    /// does not: the creatures a player has, an event counted this turn, the life gained this turn, the counters on the
    /// source.
    pub fn trigger_condition(
        &mut self,
        condition: &Ir,
        side: Sym,
        name: Sym,
    ) -> Option<(Vec<Guard>, Vec<Guard>)> {
        if let found @ Some(_) = creature_count_guards(condition, side) {
            return found;
        }
        if let Some((place, least)) = events_this_turn(condition, side) {
            if !self.net.has(place) {
                self.net.place_as(place, "counter", None, "", false);
            }
            return threshold_guards(place, &">=".into(), least);
        }
        let (left, right, where_) = (
            condition.get("left"),
            condition.get("right"),
            condition.get("where"),
        );
        let operator = condition.get("operator").text();
        if condition.kind() == "compare"
            && left.kind() == "lifeGainedThisTurn"
            && right.kind() == "integer"
            && matches!(operator, ">=" | ">")
        {
            let q = self.player_side(left.get("player"), side);
            let least = number(right.get("value")) + if operator == ">" { 1.0 } else { 0.0 };
            let since = self.passing_place(sym!("gainedAtTurn:{q}"), q);
            let gained = sym!("lifeGained:{q}");
            return Some((
                vec![Guard::ge(gained, lin(least, [(1.0, since, false)], -1e9))],
                vec![Guard::le(
                    gained,
                    lin(least - 1.0, [(1.0, since, false)], -1e9),
                )],
            ));
        }
        if condition.kind() == "objectMatchesFilter"
            && condition.get("object").kind() == "self"
            && where_.kind() == "hasCounter"
            && !own_counter_elsewhere(where_.get("counter").text())
        {
            let place = self.net.place(
                sym!("pctr:{side}:{name}:{}", text_of(where_.get("counter"))),
                "counter",
                Some(side),
            );
            return threshold_guards(
                place,
                &">=".into(),
                where_.find("minimum").map_or(1.0, number),
            );
        }
        None
    }

    /// `_trigger_moves`: the moves that resolve a trigger waiting on `place`: its effects (a variant per target, player and
    /// payment), declining it, its condition failing.
    #[allow(clippy::too_many_arguments)]
    pub fn trigger_moves(
        &mut self,
        side: Sym,
        name: Sym,
        index: i64,
        rule: &Ir,
        item: &Ir,
        place: Sym,
        label: Option<Sym>,
        arcs: &Entry,
        suffix: &str,
    ) {
        let (condition, rule) = lifted_condition(rule);
        let rule = &rule;
        let price = price_of_trigger(rule);
        let nothing = Entry::default();
        // (a price is paid by its own arcs, `pays`)
        let (inputs, outputs, picks) = if price.is_some() { &nothing } else { arcs };
        let shown = label.map_or_else(|| text_of(item.get("kind")), |label| label);
        let id = sym!("trigger:{side}:{name}:{index}{suffix}");
        let told = |path: &str| ir!({"card": name, "ability": index, "path": format!("rules[{index}].{path}")});
        let beside = |id: Sym, label: Sym, path: &str| Transition {
            inputs: vec![(place, one())],
            provenance: told(path),
            ..Transition::new(id, "trigger", Some(side), Some(name), label)
        };
        let mut t = beside(id, sym!("{name} trigger ({shown})"), "event");
        t.inputs.extend(inputs.iter().copied());
        t.outputs = outputs.clone();
        if let Some((_, modes)) = &self.only_mode {
            let mut modes: Vec<&str> = modes.iter().map(|mode| mode.as_str()).collect();
            modes.sort_unstable();
            t.tell("mode", modes.join("+"));
        }
        self.self_pumps(&mut t, side, name, rule); // "this creature gets +N/+N": on its own kind
        let yard = sym!("gy:{side}:{name}");
        if let Some(goes) = moves_itself(rule).filter(|_| !t.takes(yard)) {
            // the card itself, if it is still there; gone, nothing happens
            t.inputs.extend([(yard, one()), (sym!("gy:{side}"), one())]);
            if goes == "exile" {
                t.outputs.push((sym!("exile:{side}"), one()));
            } else {
                let mut entry = self.enter_arcs(side, name, &self.card_def(side, name), false);
                if walk_effects(rule.get("effects"))
                    .iter()
                    .any(|e| e.kind() == "moveCards" && e.get("to").get("tapped").truthy())
                {
                    let ready = [sym!("new:{side}:{name}"), sym!("bf:{side}:{name}")];
                    entry
                        .iter_mut()
                        .filter(|(p, _)| ready.contains(p))
                        .for_each(|arc| arc.0 = sym!("tapped:{side}:{name}"));
                    t.tell(PUT_TAPPED, true);
                }
                t.outputs.extend(entry);
                t.tell("picks", name);
            }
            self.trigger_gone(sym!("{id}:gone"), side, name, place, yard, told("effects"));
        }
        if let Some(step) = delayed_return_step(rule) {
            // "return it to its owner's hand at the beginning of the next end step": owed until that step comes
            // (`delayed_return_moves`)
            self.delayed_returns.insert((side, name, step));
            t.outputs.push((
                self.rule_place(sym!("returns:{side}:{name}:{step}"), side),
                one(),
            ));
        }
        if rule.get("triggerLimit").kind() == "onceEachTurn" {
            // "this ability triggers only once each turn": its first resolution of the turn (one per copy in play) does it,
            // the others nothing. A position read in the middle of a turn says so when it is the card's only trigger
            let fired = self.passing_place(sym!("fired:{side}:{name}:{index}"), side);
            if self
                .card_def(side, name)
                .get("rules")
                .items()
                .iter()
                .filter(|r| r.kind() == "triggeredAbility")
                .count()
                == 1
            {
                self.net.fired_once.insert(fired, (side, name));
            }
            let copies: Vec<(f64, Sym, bool)> = terms_of(self.on_battlefield(side, name))
                .map(|(_, p, _)| (1.0, p, false))
                .collect();
            t.guards
                .push(Guard::le(fired, lin(-1.0, copies.iter().copied(), 0.0)));
            t.outputs.push((fired, one()));
            let mut done = beside(
                sym!("{id}:limited"),
                sym!("{name} trigger (once each turn, already done)"),
                "triggerLimit",
            );
            done.urgent = true;
            done.guards = vec![Guard::ge(fired, lin(0.0, copies, 1.0))];
            done.tell("declined", true);
            self.net.add(done);
        }
        if condition.kind() == "sourceNeedsEcho" {
            // echo (CR 702.30): at the first upkeep after it came
            let owed = sym!("echo:{side}:{name}");
            t.inputs.push((owed, one()));
            let mut paid = beside(
                sym!("{id}:unmet"),
                sym!("{name} trigger (its echo was paid)"),
                "condition",
            );
            paid.guards = vec![none_in(owed)];
            self.net.add(paid);
        }
        if let Some(cost) = unless_paid(rule) {
            t.tell("unless", place); // (a reading of the position does not leave it to wait)
            self.paid_instead(&t, side, name, index, &cost);
        }
        if let Some((holds, fails)) = self.trigger_condition(&condition, side, name) {
            // "if <a player> controls no creatures" (an intervening if, CR 603.4): the trigger resolves only while it
            // holds, and otherwise does nothing
            t.guards.extend(holds);
            let mut unmet = beside(
                sym!("{id}:unmet"),
                sym!("{name} trigger (its condition fails)"),
                "condition",
            );
            unmet.guards = fails;
            self.net.add(unmet);
        } else if condition.truthy()
            && !matches!(condition.kind(), "sourceNeedsEcho" | "spellCastOrdinal")
        {
            self.said(sym!("condition:{}", condition.kind())); // it resolves as if the condition held
        }
        if let Some((decision, gives)) = copied_keywords(rule) {
            for made in self.keyword_copies(&t, side, (decision, &gives)) {
                self.net.add(made);
            }
            return;
        }
        let attach: Vec<&Ir> = walk(rule.get("effects"))
            .into_iter()
            .filter(|node| {
                node.kind() == "attachPermanent" && node.get("attachment").kind() == "self"
            })
            .collect();
        if !attach.is_empty() {
            let asked = self.attach_request(side, name); // an Equipment's "attach this to it"
            t.outputs.extend(asked);
        }
        // an Equipment asked to attach may stay where it is, which declines a "you may" with nothing to pay
        let stays = !attach.is_empty()
            && !rule
                .get("effects")
                .items()
                .iter()
                .any(|e| OPTIONAL_EFFECTS.contains(&e.kind()));
        let may = optional(rule) && !stays && !reveals_always(rule);
        if !attach.is_empty()
            && item.kind() == "permanentEntered"
            && self.net.equipment.contains_key(&(side, name))
            && attach
                .iter()
                .all(|node| node.get("to").kind() == "observedEventObject")
        {
            self.attach_to_entered(&t, place, side, name, item.get("where"), may);
        }
        if may {
            // "you may (pay to) ...": the trigger resolves doing nothing when its controller declines
            let mut declined = beside(
                sym!("{id}:declined"),
                sym!("{name} trigger declined"),
                "effects",
            );
            declined.tell("declined", true);
            self.net.add(declined);
        }
        if let Some((cost, made)) = &price {
            // paid, the trigger it makes goes on the stack, and its targets are chosen then (CR 603.12)
            let made = self.net.place_as(
                sym!("trig:{side}:{name}:{made}"),
                "event",
                Some(side),
                ONCE_PAID,
                true,
            );
            self.once_paid.push((made, side, name));
            let mut paid = variant(&t, sym!("{}:paid", t.id), sym!("{name} trigger (paid)"));
            paid.tell("paid", true);
            if self.pays(
                &mut paid,
                side,
                name,
                index,
                cost,
                vec![],
                vec![(made, one())],
            ) {
                self.net.add(paid);
            }
            return;
        }
        if let Some(most) = discards_to_draw(rule) {
            // as many drawn as discarded: none with no card in hand
            let (gone, drawn) = (sym!("discarded:{side}"), sym!("drawReq:{side}"));
            if let Some((_, thrown)) = t.outputs.iter().find(|(p, _)| *p == gone).copied() {
                for (p, n) in &mut t.outputs {
                    if *p == drawn {
                        *n = thrown;
                    }
                }
            }
            self.more_discards(&t, side, most);
        }
        if let Some(how) =
            turns_over_when_won(rule).filter(|_| self.backs[&side].contains_key(&name))
        {
            // what is left to do once the flip is won: the net flips no coin, only the Engine marks this place
            let won = self.rule_place(sym!("won:{side}:{name}:{index}"), side);
            let mut turned = beside(
                sym!("{id}:won"),
                sym!("{name} trigger (the flip is won)"),
                "effects",
            );
            turned.inputs.push((won, one()));
            for made in self.other_face(&turned, side, name, how) {
                self.net.add(made);
            }
        }
        // mana a trigger adds (CR 106.4: it stays in the pool until the step ends), one transition per colour of an "any
        // colour" choice
        let added = mana_added(rule);
        let mut colored: Vec<Transition> = added
            .iter()
            .map(|(choice, units)| {
                let how = choice.map_or(String::new(), |c| format!(":{c}"));
                let mut each = variant(&t, sym!("{}{how}", t.id), t.label);
                (each.generic, each.max_fires) = (None, None);
                each.outputs.extend(mana_arcs(side, units));
                each
            })
            .collect();
        if colored.is_empty() {
            colored.push(t);
        }
        if let Some(how) = turns_over(rule).filter(|_| self.backs[&side].contains_key(&name)) {
            colored = colored
                .iter()
                .flat_map(|one| self.other_face(one, side, name, how))
                .collect();
        }
        let amount = event_amount(item.kind()).map(Sym::new);
        // "you may pay any amount of life": one per amount
        let rules = std::slice::from_ref(rule);
        let colored: Vec<Transition> = colored
            .iter()
            .flat_map(|one| self.chosen_variants(one, side, rules, false, 0))
            .map(|(one, _)| one)
            .collect();
        for one in &colored {
            for made in self.expand_picks(one, picks) {
                let mut aimed = vec![];
                for player in self.player_variants(&made, side, name) {
                    aimed.extend(self.target_player_edict(
                        &player,
                        side,
                        name,
                        std::slice::from_ref(rule),
                    ));
                }
                for aimed in aimed {
                    for mut countered in self.counter_variants(&aimed, side, rule) {
                        let read = self.event_amount(&mut countered, place, amount);
                        self.net.add(read);
                    }
                }
            }
        }
        if let Some(pooled) = self.event_amounts.get(&place).copied() {
            // declined, or nothing to do: the event's value goes with its trigger
            for id in self.net.transitions.ids() {
                let t = self.net.transitions.need(id);
                if t.is("trigger") && t.takes(place) && !t.takes(pooled) {
                    self.at(id).inputs.push((pooled, tok(pooled)));
                }
            }
        }
    }

    /// Beside the trigger that discards one card to draw one, those that discard two or more to draw as many: one per set of
    /// cards of their controller's list. The sizes whose sets are too many to write are counted (`discardsToDraw:more`).
    fn more_discards(&mut self, t: &Transition, side: Sym, most: i64) {
        let (hand, yard) = (sym!("hand:{side}"), sym!("gy:{side}"));
        let (gone, drawn) = (sym!("discarded:{side}"), sym!("drawReq:{side}"));
        let mut base = t.clone();
        base.inputs.retain(|(p, _)| *p != hand);
        base.outputs
            .retain(|(p, _)| ![yard, gone, drawn].contains(p));
        base.tell("discardNamed", side);
        let names: Vec<Sym> = self
            .whole_cards(side)
            .into_iter()
            .filter(|name| self.net.has(sym!("hand:{side}:{name}")))
            .collect();
        let mut sets: Vec<Vec<usize>> = (0..names.len()).map(|at| vec![at]).collect();
        for size in 2..=most {
            // (in the order of the list, a card again or a later one)
            sets = sets
                .iter()
                .flat_map(|set| {
                    let last = set[set.len() - 1];
                    (last..names.len()).map(move |at| {
                        let mut set = set.clone();
                        set.push(at);
                        set
                    })
                })
                .take(DISCARD_SETS + 1)
                .collect();
            if sets.len() > DISCARD_SETS {
                self.said("discardsToDraw:more");
                return;
            }
            let mut base = base.clone();
            base.inputs.push((hand, constant(size as f64)));
            base.outputs
                .extend([yard, gone, drawn].map(|p| (p, constant(size as f64))));
            let mut hidden = variant(
                &base,
                sym!("{}~discards:hidden{size}", t.id),
                sym!("{}, discarding {size}", t.label),
            );
            let named = names
                .iter()
                .map(|card| (1.0, sym!("hand:{side}:{card}"), false));
            hidden
                .guards
                .push(Guard::ge(hand, lin(size as f64, named, 0.0)));
            self.net.add(hidden);
            for set in &sets {
                let cards: Vec<Sym> = set.iter().map(|at| names[*at]).collect();
                let told: Vec<&str> = cards.iter().map(|card| card.as_str()).collect();
                let mut made = variant(
                    &base,
                    sym!("{}~discards:{}", t.id, told.join("+")),
                    sym!("{}, discarding {}", t.label, told.join(" and ")),
                );
                let mut each: Map<Sym, f64> = Map::default();
                for card in &cards {
                    *each.entry(*card).or_insert(0.0) += 1.0;
                }
                for (card, n) in each {
                    let to = self.net.place(sym!("gy:{side}:{card}"), "card", Some(side));
                    made.inputs.push((sym!("hand:{side}:{card}"), constant(n)));
                    made.outputs.push((to, constant(n)));
                }
                made.tell("discardsBoth", Ir::list(cards));
                self.net.add(made);
            }
        }
    }

    /// `_paid_instead`: "Sacrifice this unless you pay ...": beside the trigger that sacrifices, the one whose controller
    /// pays, or begins to choose what to pay with (`toll`).
    pub fn paid_instead(&mut self, t: &Transition, side: Sym, name: Sym, index: i64, cost: &Ir) {
        let mut paid = Transition::new(
            sym!("{}:paid", t.id),
            "trigger",
            Some(side),
            Some(name),
            sym!("{name} trigger (its cost paid)"),
        );
        paid.inputs = t.inputs.clone();
        paid.outputs = t
            .outputs
            .iter()
            .filter(|(p, _)| !p.starts_with("sacReq:"))
            .copied()
            .collect();
        paid.guards = t.guards.clone();
        paid.provenance = t.provenance.with("paid", true);
        let refused: Arcs = t
            .outputs
            .iter()
            .filter(|(p, _)| p.starts_with("sacReq:"))
            .copied()
            .collect();
        if self.pays(&mut paid, side, name, index, cost, refused, vec![]) {
            self.net.add(paid);
        }
    }

    /// `paid`, as its cost is paid: `then` is what that gives, `refused` what is owed when a choice of objects begun is given
    /// up. False for a cost the net does not read.
    #[allow(clippy::too_many_arguments)]
    fn pays(
        &mut self,
        paid: &mut Transition,
        side: Sym,
        name: Sym,
        index: i64,
        cost: &Ir,
        refused: Arcs,
        then: Arcs,
    ) -> bool {
        // "pay {1} and 1 life": every part, or nothing
        let parts = if cost.kind() == "costSequence" {
            cost.get("costs").items()
        } else {
            std::slice::from_ref(cost)
        };
        let mut chosen = false;
        for cost in parts {
            match cost.kind() {
                "sacrificePermanent"
                    if !then.is_empty() && cost.get("permanent").kind() == "self" =>
                {
                    // itself, while it is there (`sacrifices_asked`)
                    let here = terms_of(self.on_battlefield(side, name)).map(|(_, p, _)| p);
                    let here: Vec<(f64, Sym, bool)> = here.map(|p| (-1.0, p, false)).collect();
                    if let Some((_, first, _)) = here.first().copied() {
                        let rest = here[1..].iter().copied();
                        paid.guards.push(Guard::ge(first, lin(1.0, rest, 0.0)));
                    }
                    let asked = self.rule_place(sym!("sacReq:{side}:{name}"), side);
                    paid.outputs.push((asked, one()));
                }
                "payMana" if paid.generic.is_none() => {
                    let (arcs, generic) =
                        self.mana_cost_arcs(side, cost.get("manaCost"), &[], false);
                    paid.inputs.extend(arcs);
                    paid.generic = generic;
                }
                "payPlayerCounters" => {
                    let count = self.quantity(cost.get("count"), side);
                    paid.inputs.push((sym!("counters:{side}"), count));
                }
                "payLife" => {
                    let amount = self.quantity(cost.get("amount"), side);
                    paid.outputs.push((sym!("lifeLost:{side}"), amount));
                    paid.guards.extend(life_payable(side, &[amount]));
                }
                _ => {
                    // (one choice of objects: beside another part, refusing it after that part is paid is no choice)
                    let asked = if chosen || parts.len() > 1 {
                        None
                    } else {
                        self.toll(side, name, index, cost, refused.clone(), then.clone())
                    };
                    let Some(asked) = asked else {
                        self.said(sym!("unlessPaid:{}", text_of(cost.get("kind"))));
                        return false;
                    };
                    chosen = true;
                    paid.outputs.push((asked, one()));
                }
            }
        }
        if !chosen {
            paid.outputs.extend(then);
        }
        true
    }

    /// `_state_trigger`: a state trigger ("when it has no ice counters on it", CR 603.8): it triggers as soon as its
    /// condition holds, once until it has left the stack.
    pub fn state_trigger(
        &mut self,
        side: Sym,
        name: Sym,
        index: i64,
        rule: &Ir,
        item: &Ir,
        arcs: &Entry,
    ) {
        let condition = item.get("condition");
        let Some((holds, _)) = self.condition_read(condition, side, name, index) else {
            self.said(sym!("stateTrigger:{}", text_of(condition.get("kind"))));
            return;
        };
        let place = self.net.place_as(
            sym!("trig:{side}:{name}:{index}"),
            "event",
            Some(side),
            "its state",
            true,
        );
        let request = self.rule_place(sym!("sacReq:{side}:{name}"), side);
        let there = if self.net.kinds.contains_key(&(side, name)) {
            self.count_guard(side, name, Op::Ge, 1.0)
        } else {
            Guard::ge(
                sym!("bf:{side}:{name}"),
                lin(1.0, [(-1.0, sym!("tapped:{side}:{name}"), false)], 0.0),
            )
        };
        self.net.add(Transition {
            urgent: true, outputs: vec![(place, one())],
            guards: [there].into_iter().chain(holds).chain([none_in(place), none_in(request)]).collect(),
            provenance: ir!({"card": name, "ability": index, "path": format!("rules[{index}].event")}),
            ..Transition::new(sym!("state:{side}:{name}:{index}"), "trigger", Some(side), Some(name), sym!("{name} triggers (its state)"))
        });
        self.trigger_moves(
            side,
            name,
            index,
            rule,
            item,
            place,
            Some("its state".into()),
            arcs,
            "",
        );
    }

    /// `sacrifices_asked`: a permanent an effect of its own sacrifices, as soon as it is asked (`sacReq:`): the one just
    /// arrived first, wherever it is; none left, nothing happens. An escaped one is not asked.
    pub fn sacrifices_asked(&mut self) {
        let mut escaped: Vec<(Sym, Sym, i64)> = self.unless_escaped.iter().copied().collect();
        escaped.sort();
        for (side, name, index) in escaped {
            let asked = [
                sym!("sacReq:{side}:{name}"),
                sym!("trig:{side}:{name}:{index}"),
            ];
            for t in self.net.transitions.all() {
                if t.card == Some(name)
                    && t.side == Some(side)
                    && t.is("cast")
                    && t.id.contains("@escape")
                {
                    self.at(t.id).outputs.retain(|(p, _)| !asked.contains(p));
                }
            }
        }
        for place in self.net.places_from("sacReq:") {
            let (_, side, name) = parts(place);
            let (side, name) = (Sym::new(side), Sym::new(name));
            let info = self.net.kinds.get(&(side, name));
            let creature = info.is_some();
            let zones: Vec<&str> = if creature {
                ["new", "bf", "tapped"]
                    .into_iter()
                    .chain(
                        IN_PLAY_ZONES
                            .iter()
                            .copied()
                            .filter(|z| !IDLE_ZONES.contains(z)),
                    )
                    .collect()
            } else {
                vec!["bf", "tapped"]
            };
            let token = self.is_piece(side, name) || info.is_some_and(|info| info.token);
            // (a kind made from a card, or another player's)
            let (owner, card) = (
                owner_of(side, name),
                info.map_or(name, |info| card_of(info, name)),
            );
            let base = |id: Sym, label: Sym, before: &[Guard]| Transition {
                urgent: true,
                inputs: vec![(place, one())],
                guards: before.to_vec(),
                provenance: ir!({"card": name, "request": place}),
                ..Transition::new(id, "trigger", Some(side), Some(name), label)
            };
            let mut before: Vec<Guard> = vec![];
            for zone in zones {
                let here = sym!("{zone}:{side}:{name}");
                let mut t = base(
                    sym!("sacrifice:{side}:{name}@{zone}"),
                    sym!("{name} is sacrificed"),
                    &before,
                );
                t.inputs
                    .extend([(here, one()), (sym!("perms:{side}"), one())]);
                if creature {
                    t.inputs.push((sym!("creatures:{side}"), one()));
                }
                if !token {
                    t.outputs = vec![
                        (sym!("gy:{owner}:{card}"), one()),
                        (sym!("gy:{owner}"), one()),
                    ];
                }
                t.tell("from", zone);
                self.net.add(t);
                before.push(none_in(here));
            }
            self.net.add(base(
                sym!("sacrifice:{side}:{name}@none"),
                sym!("{name} is no longer there"),
                &before,
            ));
        }
    }

    /// `land_copies`: "This becomes a copy of target land" (Thespian's Stage): it is that land from then on, tapped,
    /// without the counters that land came with. A legendary one of mine already there goes to the graveyard (CR 704.5j).
    pub fn land_copies(&mut self) {
        for side in self.net.players.clone() {
            let cards = self.sorted_definitions(side);
            for (name, definition) in &cards {
                let index = definition.get("rules").items().iter().position(|r| {
                    r.kind() == "activatedAbility"
                        && r.get("effects").items().iter().any(|e| {
                            e.kind() == "becomeCopyOfPermanent" && e.get("object").kind() == "self"
                        })
                });
                let base = index
                    .and_then(|index| self.net.transitions.get(sym!("act:{side}:{name}:{index}")));
                let own = sym!("tapped:{side}:{name}");
                let Some(base) = base.filter(|t| t.outputs.iter().any(|(p, _)| *p == own)) else {
                    continue;
                };
                self.net.transitions.remove(base.id);
                for (land, face) in &cards {
                    if land == name
                        || !is_type(face, "Land".into())
                        || is_type(face, "Creature".into())
                    {
                        continue;
                    }
                    let types = text_or(face.get("typeLine"));
                    let legendary = types
                        .as_str()
                        .split('—')
                        .next()
                        .unwrap_or("")
                        .split_whitespace()
                        .any(|word| word == "Legendary");
                    let outputs = renamed_arcs(
                        &base.outputs,
                        &Map::from_iter([(own, sym!("tapped:{side}:{land}"))]),
                    );
                    for q in self.net.players.clone() {
                        if q != side && !self.defines(q, *land) {
                            continue;
                        }
                        let mut t = (*base).clone();
                        t.outputs = outputs.clone();
                        t.tell("target", *land);
                        if q == side && legendary {
                            let counters: Vec<Sym> = self
                                .net
                                .places
                                .keys()
                                .copied()
                                .filter(|p| p.starts_with(&format!("pctr:{side}:{land}:")))
                                .collect();
                            t.resets.extend(counters);
                            t.outputs.extend([
                                (sym!("gy:{side}:{land}"), one()),
                                (sym!("gy:{side}"), one()),
                            ]);
                            t.label = sym!("{name} becomes {land}, the other one leaves");
                            for zone in ["bf", "tapped"] {
                                let mut t = t.clone();
                                t.id = sym!("{}@{land}:{zone}", base.id);
                                t.inputs.extend([
                                    (sym!("{zone}:{side}:{land}"), one()),
                                    (sym!("perms:{side}"), one()),
                                ]);
                                self.net.add(t);
                            }
                        } else {
                            t.id = sym!(
                                "{}@{land}{}",
                                base.id,
                                if q == side { "" } else { ":theirs" }
                            );
                            t.label = sym!("{name} becomes {land}");
                            t.guards.push(Guard::ge(
                                sym!("bf:{q}:{land}"),
                                lin(1.0, [(-1.0, sym!("tapped:{q}:{land}"), false)], 0.0),
                            ));
                            self.net.add(t);
                        }
                    }
                }
            }
        }
    }

    /// `Guard(place, ">=", const(1))`, its right side filled at the end of the build with the kind's other places.
    fn there_guard(&mut self, place: Sym, side: Sym, kind: Sym) -> Guard {
        let there = self.late(some_in(place));
        self.count_guards.push((there, side, kind, 1.0));
        there
    }

    /// `amasses` (CR 701.47): the Army a player controls gets the +1/+1 counters, one created first if there is none; one
    /// counter at a time, at once (`amassReq:side:Army`). A 0/0 is a kind of toughness 1 (`register_kind`): its first
    /// counter is that toughness, each further one adds to it.
    pub fn amasses(&mut self) {
        for place in self.net.places_from("amassReq:") {
            let (_, side, army) = parts(place);
            let (side, army) = (Sym::new(side), Sym::new(army));
            let zones = in_play_places(&self.net, side, army);
            let grown: Arcs = vec![
                (sym!("boost:{side}:{army}"), carried_const(1.0)),
                (sym!("tough:{side}:{army}"), carried_const(1.0)),
                (self.rule_place(sym!("ctr:{side}:{army}"), side), one()),
            ];
            let base = |how: &str, label: Sym| Transition {
                urgent: true,
                inputs: vec![(place, one())],
                provenance: ir!({"card": army, "request": place}),
                ..Transition::new(
                    sym!("amass:{side}:{army}:{how}"),
                    "trigger",
                    Some(side),
                    Some(army),
                    label,
                )
            };
            let mut new = base("new", sym!("{side} creates {army}"));
            new.outputs = vec![
                (sym!("creatures:{side}"), one()),
                (sym!("perms:{side}"), one()),
                (sym!("new:{side}:{army}"), one()),
            ];
            new.outputs.extend(
                grown
                    .iter()
                    .filter(|(p, _)| !p.starts_with("tough:"))
                    .copied(),
            );
            new.outputs
                .extend(self.tokens_enter(side, army, one(), &["Creature".into()]));
            new.guards = zones.iter().map(|z| none_in(*z)).collect();
            self.net.add(new);
            let there = self.there_guard(zones[0], side, army);
            self.net.add(Transition {
                outputs: grown,
                guards: vec![there],
                ..base("grows", sym!("{army} gets a counter"))
            });
        }
    }

    /// `earthbends`: earthbend N (`earthReq:side`, `earthSize:side`): a land of its player's becomes a 0/0 creature with
    /// haste that is still a land (its kind `land+earth`), with N +1/+1 counters; one already bent gets N more.
    pub fn earthbends(&mut self) {
        for side in self.net.players.clone() {
            let (request, size) = (sym!("earthReq:{side}"), sym!("earthSize:{side}"));
            if !self.net.has(request) {
                continue;
            }
            let lands: Vec<Sym> = self
                .sorted_kinds()
                .into_iter()
                .filter(|((q, kind), _)| *q == side && kind.ends_with(EARTH))
                .map(|(_, info)| who(info.card))
                .collect();
            let base = |id: Sym, label: Sym| Transition {
                inputs: vec![(request, one())],
                resets: vec![size],
                ..Transition::new(id, "trigger", Some(side), None, label)
            };
            // "earthbend X" where X may be 0: the 0/0 has no toughness and dies (CR 704.5f, `zero_toughness_dies`)
            let maybe_none = self
                .net
                .transitions
                .values()
                .flat_map(|t| &t.outputs)
                .any(|(p, w)| *p == size && !w.constant().is_some_and(|n| n > 0.0));
            let mut held: Vec<Sym> = vec![];
            for land in lands {
                let kind = sym!("{land}{EARTH}");
                if maybe_none {
                    self.shrunk.insert((side, kind));
                }
                let provenance = ir!({"target": land, "request": request});
                let grown: Arcs = vec![
                    (sym!("boost:{side}:{kind}"), tok(size)),
                    (sym!("tough:{side}:{kind}"), tok(size)),
                    (self.rule_place(sym!("ctr:{side}:{kind}"), side), tok(size)),
                ];
                // a 0/0 is a kind of toughness 1 (`register_kind`): the first of its first counters is that one
                let first: Arcs = grown
                    .iter()
                    .map(|(p, w)| {
                        (
                            *p,
                            if p.starts_with("tough:") {
                                lin(
                                    -1.0,
                                    [(1.0, size, false)],
                                    if maybe_none { -1e9 } else { 0.0 },
                                )
                            } else {
                                *w
                            },
                        )
                    })
                    .collect();
                for zone in ["bf", "tapped"] {
                    let here = sym!("{zone}:{side}:{land}");
                    held.push(here);
                    let mut t = base(
                        sym!("earthbend:{side}:{land}{}", tag(zone)),
                        sym!("{land} is earthbent"),
                    );
                    t.inputs.push((here, one()));
                    t.outputs = vec![
                        (sym!("{zone}:{side}:{kind}"), one()),
                        (sym!("creatures:{side}"), one()),
                    ];
                    t.outputs.extend(first.iter().copied());
                    t.provenance = provenance.clone();
                    self.net.add(t);
                }
                let bent = sym!("bf:{side}:{kind}");
                let there = self.there_guard(bent, side, kind);
                held.push(bent);
                let again = base(
                    sym!("earthbend:{side}:{kind}"),
                    sym!("{land} is earthbent again"),
                );
                self.net.add(Transition {
                    outputs: grown,
                    guards: vec![there],
                    provenance,
                    ..again
                });
                self.earth_moves(side, land);
            }
            let none = base(
                sym!("earthbend:{side}:none"),
                sym!("{side} has no land to earthbend"),
            );
            self.net.add(Transition {
                urgent: true,
                guards: held.into_iter().map(none_in).collect(),
                provenance: ir!({"request": request}),
                ..none
            });
            self.nobody_before(&[waits_for(request)]);
        }
    }

    /// `_earth_moves`: the mana and activated abilities of a land, by the creature it is once earthbent.
    pub fn earth_moves(&mut self, side: Sym, land: Sym) {
        let kind = sym!("{land}{EARTH}");
        let to: Map<Sym, Sym> = ["bf", "tapped"]
            .iter()
            .map(|zone| (sym!("{zone}:{side}:{land}"), sym!("{zone}:{side}:{kind}")))
            .collect();
        let bent = |arcs: &Arcs| {
            arcs.iter()
                .any(|(p, _)| to.values().any(|there| there == p))
        };
        for t in self.net.transitions.all() {
            if !matches!(t.kind.as_str(), "mana" | "activate")
                || t.side != Some(side)
                || t.card != Some(land)
                || !t
                    .inputs
                    .iter()
                    .chain(&t.reads)
                    .any(|(p, _)| to.contains_key(p))
            {
                continue;
            }
            let mut moved = (*t).clone();
            moved.id = sym!("{}^{kind}", t.id);
            moved.label = sym!("{} (earthbent)", t.label);
            moved.inputs = renamed_arcs(&t.inputs, &to);
            moved.outputs = renamed_arcs(&t.outputs, &to);
            moved.reads = renamed_arcs(&t.reads, &to);
            moved.tell("sourceKind", kind);
            if bent(&moved.inputs) && !bent(&moved.outputs) {
                moved.inputs.push((sym!("creatures:{side}"), one())); // it leaves the battlefield
            }
            self.net.add(moved);
        }
    }

    /// `earth_returns`: an earthbent land that dies or is exiled comes back tapped, a land only.
    pub fn earth_returns(&mut self) {
        if !self.net.places.keys().any(|p| p.contains(EARTH)) {
            return; // (no land is bent)
        }
        for t in self.net.transitions.all() {
            for (side, kind, zone) in self.leaving(&t) {
                if !kind.ends_with(EARTH) || !matches!(zone.as_str(), "gy" | "exile") {
                    continue;
                }
                let land = who(self.net.kinds.get(&(side, kind)).and_then(|info| info.card));
                // the lands bent are their player's own (`earthbends`): one another player took comes back to that player
                let owner = owner_of(side, kind);
                let back = self.rule_place(sym!("earthBack:{owner}:{land}:{zone}"), owner);
                self.at(t.id).outputs.push((back, one()));
                let id = sym!("{back}:return");
                if self.net.transitions.contains(id) {
                    continue;
                }
                let mut entered = self.enter_arcs(owner, land, &self.card_def(owner, land), false);
                let ready = sym!("bf:{owner}:{land}");
                entered
                    .iter_mut()
                    .filter(|(p, _)| *p == ready)
                    .for_each(|arc| arc.0 = sym!("tapped:{owner}:{land}"));
                let mut inputs = vec![(back, one())];
                if zone == "gy" {
                    inputs.extend([
                        (sym!("gy:{owner}:{land}"), one()),
                        (sym!("gy:{owner}"), one()),
                    ]);
                } else {
                    let exiled = sym!("exile:{owner}");
                    inputs.push((exiled, least(one(), tok(exiled))));
                }
                let made = self.net.add(Transition {
                    urgent: true,
                    inputs,
                    outputs: entered,
                    provenance: ir!({"card": land, "returns": land, "picks": land}),
                    ..Transition::new(
                        id,
                        "return",
                        Some(owner),
                        Some(land),
                        sym!("{land} returns tapped"),
                    )
                });
                self.picked_enter(made);
            }
        }
    }

    /// `tapped_creature_mana`: "Whenever you tap a creature for mana, add an additional {G}" (CR 605.1b): each mana move
    /// that taps a creature adds it, once per copy of the card in play.
    pub fn tapped_creature_mana(&mut self) {
        for side in self.net.players.clone() {
            for (name, definition) in self.sorted_definitions(side) {
                for (index, rule) in definition.get("rules").items().iter().enumerate() {
                    let event = rule.get("event");
                    if event.kind() != "controlledPermanentManaAbilityActivated" {
                        continue;
                    }
                    self.now_reading(side, name, index as i64);
                    let added = mana_added(rule);
                    let whose = event.get("player");
                    let [(_, units)] = &added[..] else {
                        self.said("trigger:controlledPermanentManaAbilityActivated");
                        continue;
                    };
                    if *event.get("where") != ir!({"kind": "cardTypeContains", "value": "Creature"})
                        || !(whose.is_null() || controller_of_self(whose))
                    {
                        self.said("trigger:controlledPermanentManaAbilityActivated");
                        continue;
                    }
                    let copies = self.on_battlefield(side, name);
                    let mut more: Arcs = units
                        .iter()
                        .map(|(c, n)| (sym!("mana:{side}:{c}"), per_copy(*n as f64, copies)))
                        .collect();
                    more.push((
                        sym!("mana:{side}"),
                        per_copy(units.values().sum::<i64>() as f64, copies),
                    ));
                    for t in self.net.transitions.all() {
                        let taps = |p: Sym| {
                            let (zone, q, kind) = parts(p);
                            zone == "tapped"
                                && side == *q
                                && self.net.kinds.contains_key(&(side, Sym::new(kind)))
                        };
                        if t.is("mana")
                            && t.side == Some(side)
                            && t.outputs.iter().any(|(p, _)| taps(*p))
                        {
                            self.at(t.id).outputs.extend(more.iter().copied());
                        }
                    }
                }
            }
        }
        self.reading = None;
    }

    /// `counter_locks`: "Whenever a player casts a spell with mana value equal to the number of charge counters on this,
    /// counter it": one place per mana value a spell here has (`lock:side:card:n`); no spell of that mana value is cast by
    /// anyone while one is there.
    pub fn counter_locks(&mut self) {
        let mut locks: Vec<(Sym, Sym)> = vec![];
        for side in self.net.players.clone() {
            locks.extend(
                self.sorted_definitions(side)
                    .into_iter()
                    .filter(|(_, d)| {
                        d.get("rules")
                            .items()
                            .iter()
                            .any(|r| r.is_map() && counter_lock(r).is_some())
                    })
                    .map(|(name, _)| (side, name)),
            );
        }
        if locks.is_empty() {
            return;
        }
        let most = self
            .net
            .players
            .iter()
            .flat_map(|side| self.definitions[side].values())
            .map(mana_value)
            .fold(0.0, f64::max) as i64;
        for (side, name) in &locks {
            for n in 0..=most {
                self.rule_place(sym!("lock:{side}:{name}:{n}"), *side);
            }
        }
        let place = |(side, name): (Sym, Sym), n: i64| sym!("lock:{side}:{name}:{n}");
        for t in self.net.transitions.all() {
            let key = (who(t.side), who(t.card));
            let x = t.told("x").num();
            let cast = t.is("cast");
            let entered = x
                .map(|x| x as i64)
                .filter(|n| cast && locks.contains(&key) && *n <= most);
            let left: Vec<(Sym, Sym)> = self
                .leaving(&t)
                .into_iter()
                .map(|(side, kind, _)| (side, kind))
                .filter(|held| locks.contains(held))
                .collect();
            let value = self
                .defined(key.0, key.1)
                .filter(|_| cast && t.side.is_some())
                .map(|d| {
                    (mana_value(d)
                        + text_or(d.get("manaCost")).matches("{X}").count() as f64
                            * x.unwrap_or(0.0)) as i64
                })
                .filter(|value| *value <= most);
            let saved = self.uncountered_by(key.0, key.1);
            let t = self.at(t.id);
            t.outputs.extend(entered.map(|n| (place(key, n), one())));
            t.resets.extend(
                left.into_iter()
                    .flat_map(|held| (0..=most).map(move |n| place(held, n))),
            );
            if let (Some(value), Some(saved)) = (value, saved) {
                // (no bound once something keeps it from being countered)
                let most = lin(0.0, saved.iter().map(|p| (BIG_GUARD, *p, false)), 0.0);
                t.guards.extend(locks.iter().map(|lock| {
                    let lock = place(*lock, value);
                    let guard = if saved.is_empty() {
                        none_in(lock)
                    } else {
                        Guard::le(lock, most.clone())
                    };
                    guard.family(Family::Prohibition)
                }));
            }
        }
    }

    /// `countered_triggers`: a spell that counters a triggered ability (Stifle): one cast per trigger that can wait, which
    /// it takes away. A trigger with nothing to choose resolves at once unless a player holds such a spell.
    pub fn countered_triggers(&mut self) {
        let mut waiting: Map<Sym, Vec<Sym>> = Map::default();
        for t in self.net.transitions.values().filter(|t| t.is("trigger")) {
            for (p, _) in t.inputs.iter().filter(|(p, _)| p.starts_with("trig:")) {
                waiting.entry(*p).or_default().push(t.id);
            }
        }
        self.counter_waiting(waiting);
    }

    /// `countered_triggers` for these: each trigger's place, and what resolves it.
    pub fn counter_waiting(&mut self, mut waiting: Map<Sym, Vec<Sym>>) {
        if self.ability_counters.is_empty() || waiting.is_empty() {
            return;
        }
        waiting.sort_keys();
        for t in self.net.transitions.all() {
            if !t.is("cast")
                || t.side.is_none()
                || t.told("countersTrigger").truthy()
                || !self.ability_counters.contains(&(who(t.side), who(t.card)))
            {
                continue;
            }
            for place in waiting.keys() {
                let mut each = (*t).clone();
                each.id = sym!("{}@{place}", t.id);
                each.label = sym!("{}, countering {}'s trigger", t.label, parts(*place).2);
                each.inputs.push((*place, one()));
                each.tell("countersTrigger", *place);
                self.net.add(each);
            }
        }
        let mut held: Vec<(Sym, Sym)> = self.ability_counters.iter().copied().collect();
        held.sort();
        let held: Vec<Sym> = held
            .into_iter()
            .map(|(side, name)| sym!("hand:{side}:{name}"))
            .collect();
        let others = |n: f64| lin(n, held[1..].iter().map(|p| (-1.0, *p, false)), -BIG_GUARD);
        let (none, some) = (
            Guard::le(held[0], others(0.0)),
            Guard::ge(held[0], others(1.0)),
        );
        for id in waiting.values().flatten() {
            let t = self.at(*id);
            if !t.urgent {
                continue;
            }
            let mut answerable = t.clone();
            t.guards.push(none);
            answerable.id = sym!("{id}~answerable");
            answerable.urgent = false;
            answerable.guards.push(some);
            self.net.add(answerable);
        }
        let waits: Vec<Guard> = waiting.keys().map(|p| waits_for(*p)).collect();
        for id in self.net.transitions.ids() {
            let t = self.at(id);
            if t.is("pass") {
                t.guards.extend(&waits);
            }
        }
    }

    /// `_enter_places`: "Whenever a creature (a land, a <filter>) enters": the players whose permanents entering it
    /// watches, each with the trigger place it feeds.
    pub fn enter_places(
        &mut self,
        side: Sym,
        name: Sym,
        index: i64,
        item: &Ir,
        rule: &Ir,
    ) -> Map<Sym, Sym> {
        let foe = other(side);
        let player = item.get("player").kind();
        let graveyard = rule.get("triggerZone").text() == "graveyard";
        let sides = if matches!(player, "opponent" | "opponentsOf") {
            vec![foe]
        } else if matches!(player, "eachPlayer" | "anyPlayer")
            || any_controller(item)
            || graveyard && item.get("anyController").truthy()
        {
            vec![side, foe]
        } else {
            vec![side]
        };
        let kind = text_of(item.get("kind"));
        let place = self.net.place_as(
            sym!("trig:{side}:{name}:{index}"),
            "event",
            Some(side),
            &kind,
            true,
        );
        let split = sides.len() > 1 && on_event_controller(rule.get("effects"));
        sides
            .into_iter()
            .map(|s| {
                let there = if s == side || !split {
                    place
                } else {
                    self.net.place_as(
                        sym!("{place}:{s}"),
                        "event",
                        Some(side),
                        &format!("{kind} ({s})"),
                        true,
                    )
                };
                (s, there)
            })
            .collect()
    }

    /// `lost_players_triggers`: a player who lost has left the game with everything they control (CR 800.4a): their
    /// triggered abilities no longer resolve.
    pub fn lost_players_triggers(&mut self) {
        let players = self.net.players.clone();
        for id in self.net.transitions.ids() {
            let t = self.at(id);
            if let Some(side) = t
                .side
                .filter(|side| t.is("trigger") && players.contains(side))
            {
                t.guards.push(none_in(sym!("Lost:{side}")));
            }
        }
    }

    /// `forced_triggers`: a triggered ability with nothing to choose resolves without its controller's say: its transition
    /// is urgent. Run last, once every transition exists.
    pub fn forced_triggers(&mut self) {
        let mut consumers: Map<Sym, Vec<Sym>> = Map::default();
        for t in self.net.transitions.values() {
            for (place, _) in t.inputs.iter().filter(|(p, _)| p.starts_with("trig:")) {
                consumers.entry(*place).or_default().push(t.id);
            }
        }
        for mut ids in consumers.into_values() {
            // its no-target removal waits on none
            ids.retain(|id| !self.net.transitions.need(*id).told("noTarget").truthy());
            // the card a discard takes (`named_discards`) is no choice of the trigger's
            let ways: Set<&str> = ids
                .iter()
                .map(|id| id.as_str().split("~discard:").next().unwrap_or(""))
                .collect();
            if ways.len() == 1
                && ids.iter().all(|id| {
                    id.starts_with("trigger:") && self.net.transitions.need(*id).is("trigger")
                })
            {
                for id in ids {
                    self.at(id).urgent = true;
                }
            }
        }
    }

    /// `_event_amount`: a trigger that reads its event's value ("whenever you gain life, ... that much") takes it from a
    /// place the event fills with that value beside the trigger's token (`player_signals`).
    pub fn event_amount(
        &mut self,
        t: &mut Transition,
        place: Sym,
        amount: Option<Sym>,
    ) -> Transition {
        let mut read = t.clone();
        let Some(amount) = amount else { return read };
        let placeholder = sym!("bound:event:{amount}");
        if !t
            .inputs
            .iter()
            .chain(&t.outputs)
            .any(|(_, w)| w.places().contains(&placeholder))
        {
            return read;
        }
        let pooled = self.net.place(sym!("{place}:amount"), "event", t.side);
        self.event_amounts.insert(place, pooled);
        let stats = Map::from_iter([(placeholder, tok(pooled))]);
        read.inputs = bind_arcs(&t.inputs, &stats);
        read.inputs.push((pooled, tok(pooled)));
        read.outputs = bind_arcs(&t.outputs, &stats);
        read
    }

    /// `_nth_draw`: a gate that holds as the Nth card of the turn is drawn: N - 1 were drawn before it.
    pub fn nth_draw(&mut self, place: Sym) -> Expr {
        let (side, n) = self.nth_draws[&place];
        Self::nth(sym!("drawnThisTurn:{side}"), n)
    }

    /// `turn_draws`: the place that counts a player's cards drawn this turn. Run before the turn is built, whose first step
    /// empties it.
    pub fn turn_draws(&mut self) {
        let mut sides: Vec<Sym> = self
            .nth_draws
            .values()
            .map(|(side, _)| *side)
            .chain(self.counted_draws.iter().copied())
            .collect();
        sides.sort();
        sides.dedup();
        for side in sides {
            self.net.place_as(
                sym!("drawnThisTurn:{side}"),
                "counter",
                Some(side),
                "",
                false,
            );
        }
    }

    /// `_other_face`: the permanent turned to its other face (`turns_over`), from each place it may be in: a new permanent
    /// when it was exiled and returned, else the same one, as tapped or ready as it was. Gone already, nothing happens.
    pub fn other_face(
        &mut self,
        t: &Transition,
        side: Sym,
        name: Sym,
        how: Sym,
    ) -> Vec<Transition> {
        let back = self.backs[&side][&name].clone();
        let after = text_of(back.get("name"));
        let creature = self.net.kinds.contains_key(&(side, name));
        let mut left = self.enter_arcs(side, name, &self.card_def(side, name), false);
        left.retain(|(p, _)| matches!(parts(*p).0, "perms" | "creatures" | "artifacts" | "lands"));
        let came = self.enter_arcs(side, after, &back, false);
        let mut gone = t.clone();
        gone.id = sym!("{}:gone", t.id);
        gone.label = sym!("{} (it is gone)", t.label);
        gone.guards.extend(self.none_left(side, name));
        gone.tell("declined", true);
        let mut out = vec![gone];
        for zone in if creature {
            &SACRIFICE_ZONES[..]
        } else {
            &["bf", "tapped"]
        } {
            let here = sym!("{zone}:{side}:{name}");
            if !self.net.has(here) && *zone != "bf" {
                continue;
            }
            let mut each = t.clone();
            each.id = sym!("{}{}", t.id, tag(zone));
            each.inputs.push((here, one()));
            each.inputs.extend(left.iter().copied());
            each.outputs.extend(came.iter().map(|(p, w)| {
                (
                    if how != "returns" && IDLE_ZONES.contains(&parts(*p).0) {
                        sym!("{zone}:{side}:{after}")
                    } else {
                        *p
                    },
                    *w,
                )
            }));
            each.tell("turnsOver", after);
            out.push(each);
        }
        out
    }

    /// `turned_by_digs`: the permanent a card looked at turns over: done at once, wherever it is on the battlefield.
    pub fn turned_by_digs(&mut self) {
        let places: Vec<Sym> = self
            .net
            .places
            .keys()
            .copied()
            .filter(|p| p.starts_with("turns:"))
            .collect();
        for place in places {
            let (_, side, name) = parts(place);
            let (side, name) = (Sym::new(side), Sym::new(name));
            if !self
                .backs
                .get(&side)
                .is_some_and(|backs| backs.contains_key(&name))
            {
                continue;
            }
            let t = Transition {
                urgent: true,
                inputs: vec![(place, one())],
                provenance: ir!({"card": name}),
                ..Transition::new(
                    sym!("turns:{side}:{name}"),
                    "clear",
                    Some(side),
                    Some(name),
                    sym!("{name} transforms"),
                )
            };
            for made in self.other_face(&t, side, name, "transforms".into()) {
                self.net.add(made);
            }
        }
    }

    /// `damage_dealt`: the damage dealt to a player this turn (`damaged:side`), for the abilities that ask how much: from
    /// every combat hit, and from every spell or ability that deals damage and makes that player lose life no other way.
    pub fn damage_dealt(&mut self) {
        let counted: Vec<Sym> = self
            .net
            .players
            .iter()
            .copied()
            .filter(|q| self.net.has(sym!("damaged:{q}")))
            .collect();
        for t in if counted.is_empty() {
            vec![]
        } else {
            self.net.transitions.all()
        } {
            let hits = matches!(t.kind.as_str(), "hit" | "strike");
            let rules = self.card_of_move(&t);
            let told = walk_effects(rules.get("rules"));
            let says = |kind: &str| told.iter().any(|e| e.kind() == kind);
            if !(hits || !t.is("pass") && says("dealDamage") && !says("loseLife")) {
                continue;
            }
            let mut more: Arcs = vec![];
            for q in counted.iter().filter(|q| Some(**q) != t.side || hits) {
                let lost = sym!("lifeLost:{q}");
                more.extend(
                    t.outputs
                        .iter()
                        .filter(|(p, _)| *p == lost)
                        .map(|(_, w)| (sym!("damaged:{q}"), *w)),
                );
            }
            self.at(t.id).outputs.extend(more);
        }
    }

    /// `_none_left`: no copy of the permanent is on the battlefield.
    pub fn none_left(&mut self, side: Sym, name: Sym) -> Vec<Guard> {
        if self.net.kinds.contains_key(&(side, name)) {
            return vec![self.count_guard(side, name, Op::Le, 0.0)];
        }
        ["bf", "tapped"]
            .iter()
            .map(|zone| none_in(sym!("{zone}:{side}:{name}")))
            .collect()
    }

    /// `draw_signals`: each card a player draws (CR 121.2) fires the triggers that listen to that player's draws. Every
    /// draw move gets it, whichever pass made it, and once. Run last.
    pub fn draw_signals(&mut self) {
        for t in self.net.transitions.all() {
            let Some(side) = t
                .side
                .filter(|side| t.is("draw") && self.net.players.contains(side))
            else {
                continue;
            };
            if ["digs", "gives", "exiles", "again"]
                .iter()
                .any(|key| t.provenance.has(key))
            {
                continue;
            }
            let mut fed = self.signal(sym!("cardDrawn:{side}"), None);
            for arc in &mut fed {
                if self.nth_draws.contains_key(&arc.0) {
                    arc.1 = least(arc.1, self.nth_draw(arc.0));
                }
            }
            let counted = self.counted_draws.contains(&side)
                || self.nth_draws.values().any(|(q, _)| *q == side);
            let t = self.at(t.id);
            if counted {
                t.outputs.push((sym!("drawnThisTurn:{side}"), one()));
            }
            if !fed
                .iter()
                .any(|(p, _)| t.outputs.iter().any(|(q, _)| q == p))
            {
                t.outputs.extend(fed);
            }
        }
    }

    /// `player_signals`: a player's life gain (each event, CR 119.9) and discard (each card discarded, CR 701.9a) fire the
    /// triggers that listen to that player. "One or more cards" once per move that discards. Draws: `draw_signals`.
    pub fn player_signals(&mut self) {
        let heard: Vec<Sym> = (self.net.players.iter())
            .flat_map(|side| [sym!("lifeGained:{side}"), sym!("discarded:{side}")])
            .collect();
        for t in self.net.transitions.all() {
            if !t.outputs.iter().any(|(p, _)| heard.contains(p)) {
                continue;
            }
            let mut outputs = t.outputs.clone();
            for side in &self.net.players {
                let (life, gone) = (sym!("lifeGained:{side}"), sym!("discarded:{side}"));
                let gained: Vec<Expr> = outputs
                    .iter()
                    .filter(|(p, w)| *p == life && w.constant() != Some(0.0))
                    .map(|(_, w)| *w)
                    .collect();
                if !gained.is_empty() {
                    outputs.extend(self.signal(life, None));
                    // the value, while a listener is there to take it (its trigger token's place)
                    for (place, s, card) in self.listeners.get(&life).into_iter().flatten() {
                        let Some(pooled) = self.event_amounts.get(place) else {
                            continue;
                        };
                        let there = per_copy(1e6, self.on_battlefield(*s, *card));
                        outputs.extend(gained.iter().map(|w| (*pooled, least(*w, there))));
                    }
                }
                let discarded: Vec<Expr> = outputs
                    .iter()
                    .filter(|(p, _)| *p == gone)
                    .map(|(_, w)| *w)
                    .collect();
                for w in discarded {
                    let plain = w.constant();
                    let cards = plain.or_else(|| {
                        if let Node::Least(a, _) = w.node() {
                            a.constant()
                        } else {
                            None
                        }
                    });
                    if cards == Some(0.0) {
                        continue;
                    }
                    let each = cards.unwrap_or(1.0);
                    outputs.extend(
                        self.signal(sym!("playerDiscardedCard:{side}"), None)
                            .into_iter()
                            .map(|(place, weight)| {
                                (
                                    place,
                                    weight.as_lin().map_or(weight, |l| {
                                        lin(
                                            0.0,
                                            l.terms
                                                .iter()
                                                .map(|t| (t.coef * each, t.place, t.harmful)),
                                            0.0,
                                        )
                                    }),
                                )
                            }),
                    );
                    outputs.extend(
                        self.signal(sym!("cardsDiscarded:{side}"), None)
                            .into_iter()
                            .map(|(place, weight)| {
                                (
                                    place,
                                    if plain.is_some() {
                                        weight
                                    } else {
                                        least(weight, w)
                                    },
                                )
                            }),
                    );
                }
            }
            if outputs.len() != t.outputs.len() {
                self.at(t.id).outputs = outputs;
            }
        }
    }

    /// `combat_signals`: a creature's own combat triggers (CR 508.1m, 510.3a) get a token from its attack, from each of its
    /// unblocked hits and from a strike that tramples over its blockers; its block triggers from the blocks.
    pub fn combat_signals(&mut self) {
        for (place, side, name, event) in self.combat_triggers.clone() {
            let (attacks, mine) = (event == "declaredAttacker", sym!("lifeLost:{side}"));
            let pooled = self.event_amounts.get(&place).copied();
            for t in self.net.transitions.all() {
                if t.side != Some(side) || t.card != Some(name) {
                    continue;
                }
                let excess: Vec<Expr> = t
                    .outputs
                    .iter()
                    .filter(|(p, _)| p.starts_with("lifeLost:") && *p != mine)
                    .map(|(_, w)| *w)
                    .collect();
                let hits = event == "combatDamageToPlayer";
                if attacks && t.is("attack")
                    || hits && t.is("hit") && t.id.starts_with(&format!("hit:{side}:"))
                {
                    let t = self.at(t.id);
                    t.outputs.push((place, one()));
                    if let Some(pooled) = pooled.filter(|_| !attacks) {
                        t.outputs.extend(excess.into_iter().map(|w| (pooled, w)));
                    }
                } else if let Some(excess) = excess.first().filter(|_| hits && t.is("strike")) {
                    // a blocked trampler's excess, or what it tramples over several blockers
                    let t = self.at(t.id);
                    t.outputs.push((place, least(one(), *excess)));
                    t.outputs.extend(pooled.map(|pooled| (pooled, *excess)));
                }
            }
        }
        self.damage_watchers();
        self.attack_signals();
        self.block_signals();
    }

    /// "Whenever a Ninja you control deals combat damage to a player" (CR 510.3a, 603.2): each hit, and each strike that
    /// tramples over, of a creature that passes the filter fires it once per copy of the watching card in play.
    fn damage_watchers(&mut self) {
        for (place, side, name, where_) in self.combat_watchers.clone() {
            let foe = other(side);
            let harmed = [sym!("lifeLost:{foe}"), sym!("poison:{foe}")];
            let kinds: Vec<Sym> = self
                .net
                .kinds
                .keys()
                .filter(|(q, _)| *q == side)
                .map(|(_, kind)| *kind)
                .collect();
            let watching = tok(sym!("{IN_PLAY}:{side}:{name}"));
            for t in self.net.transitions.all() {
                if t.side != Some(side) || !t.is("hit") && !t.is("strike") {
                    continue;
                }
                let Some(dealt) = t
                    .outputs
                    .iter()
                    .find(|(p, _)| harmed.contains(p))
                    .map(|(_, w)| *w)
                else {
                    continue;
                };
                let of = |kind: &Sym| {
                    ["hit", "strike", "trample"]
                        .iter()
                        .any(|move_| t.id.starts_with(&format!("{move_}:{side}:{kind}:")))
                };
                let Some(kind) = kinds
                    .iter()
                    .filter(|kind| of(*kind))
                    .max_by_key(|kind| kind.len())
                else {
                    continue;
                };
                if !self.block_partner(side, *kind, &where_) {
                    continue;
                }
                let fired = match dealt.constant() {
                    Some(amount) if amount > 0.0 => watching,
                    Some(_) => continue,
                    None => match dealt.as_lin() {
                        // some damage, however little: every copy watching
                        Some(sum) => least(
                            watching,
                            lin(
                                sum.constant * BIG_GUARD,
                                sum.terms
                                    .iter()
                                    .map(|t| (t.coef * BIG_GUARD, t.place, t.harmful)),
                                0.0,
                            ),
                        ),
                        None => least(watching, dealt),
                    },
                };
                let t = self.at(t.id);
                t.outputs.push((place, fired));
                fires(t, place);
            }
        }
    }

    /// `attack_signals`: "whenever you attack" triggers once for all the attackers declared together (CR 508.3a): the attack of
    /// the first creature it counts gives it, the next ones find that one attacking.
    fn attack_signals(&mut self) {
        for (place, side, where_) in self.attack_triggers.clone() {
            let counted: Vec<Sym> = self
                .sorted_kinds()
                .into_iter()
                .filter(|((q, kind), info)| {
                    let definition = self.definition_of(*q, *kind, info);
                    *q == side
                        && self.net.has(sym!("atk:{q}:{kind}"))
                        && (!where_.truthy() || self.kind_accepts(Some(&definition), info, &where_))
                })
                .map(|((_, kind), _)| kind)
                .collect();
            let there = counted
                .iter()
                .map(|kind| (-1.0, sym!("atk:{side}:{kind}"), false));
            let first = lin(1.0, there, 0.0);
            for kind in &counted {
                let attack = sym!("attack:{side}:{kind}");
                if self.net.transitions.contains(attack) {
                    self.at(attack).outputs.push((place, first));
                }
            }
        }
    }

    /// `block_signals`: a creature's own block triggers (`block_event`) get tokens from the blocks: "whenever this becomes
    /// blocked by a creature" one per creature blocking it (CR 509.3d), "by one or more" once, from the first block;
    /// "whenever this blocks" one per creature of the card that blocks.
    pub fn block_signals(&mut self) {
        for (place, side, name, (role, where_, once)) in self.block_triggers.clone() {
            for t in self
                .net
                .transitions
                .all()
                .into_iter()
                .filter(|t| t.is("block"))
            {
                let attacker = t
                    .inputs
                    .iter()
                    .chain(&t.reads)
                    .map(|(p, _)| parts(*p))
                    .find(|(zone, _, _)| matches!(*zone, "atk" | "blockedKind"));
                let Some((_, p, a)) = attacker.map(|(zone, p, a)| (zone, Sym::new(p), Sym::new(a)))
                else {
                    continue;
                };
                let blockers: Vec<(Sym, Sym, f64)> = t
                    .inputs
                    .iter()
                    .map(|(p, w)| (parts(*p), w))
                    .filter(|((zone, _, _), _)| *zone == "bf")
                    .map(|((_, q, b), w)| (q.into(), b.into(), w.constant().unwrap_or(0.0)))
                    .collect();
                let is_card = |q: Sym, kind: Sym| {
                    self.net
                        .kinds
                        .get(&(q, kind))
                        .is_some_and(|info| info.card == Some(name))
                };
                let mut count: f64;
                if role == "blockedBy" {
                    if p != side || !is_card(p, a) {
                        continue;
                    }
                    count = blockers
                        .iter()
                        .filter(|(q, b, _)| self.block_partner(*q, *b, &where_))
                        .map(|(_, _, n)| n)
                        .sum();
                    if once {
                        count = count.min(if t.id.ends_with("#help") { 0.0 } else { 1.0 });
                    }
                } else {
                    count = blockers
                        .iter()
                        .filter(|(q, b, _)| *q == side && is_card(*q, *b))
                        .map(|(_, _, n)| n)
                        .sum();
                    if !self.block_partner(p, a, &where_) {
                        count = 0.0;
                    }
                }
                if count != 0.0 {
                    self.at(t.id).outputs.push((place, constant(count)));
                }
            }
        }
    }

    /// `_block_partner`: whether the creature of `kind` passes a block trigger's filter on the other creature.
    pub fn block_partner(&self, side: Sym, kind: Sym, where_: &Ir) -> bool {
        if !where_.truthy() {
            return true;
        }
        let info = self
            .net
            .kinds
            .get(&(side, kind))
            .cloned()
            .unwrap_or_default();
        let definition = self.definition_of(side, kind, &info);
        !definition.is_null() && self.kind_accepts(Some(&definition), &info, where_)
    }

    /// `zone_change_signals`: a permanent leaving the battlefield fires the dies / leaves triggers that watch it, read from
    /// the arcs of every move once all are built: its own trigger (one per leaving copy) or a watcher (one per copy of the
    /// watching card in play; "another" leaves the watcher out when it is the one leaving).
    pub fn zone_change_signals(&mut self) {
        let watchers: Vec<Watcher> = self.watchers.iter().map(Watcher::read).collect();
        for t in if watchers.is_empty() {
            vec![]
        } else {
            self.net.transitions.all()
        } {
            for (side, kind, zone) in self.leaving(&t) {
                let info = self.net.kinds.get(&(side, kind)).cloned();
                let card = self.kind_card(side, kind);
                let creature = info.is_some()
                    || self
                        .defined(side, card)
                        .is_some_and(|d| is_type(d, "Creature".into()));
                let died = zone == "gy" && creature;
                // (a token is no card: most replacements leave it its death)
                let token = info.as_ref().is_some_and(|info| info.token);
                let dies = |b: &Self, w: &Watcher, weight: Expr| {
                    if w.died && !token {
                        b.if_it_arrives(owner_of(side, kind), weight)
                    } else {
                        weight
                    }
                };
                for w in &watchers {
                    if w.died && !died {
                        continue;
                    }
                    let leaving_self = side == w.side && card == w.card;
                    if let (Some(bare), Some(info)) = (w.bare, &info) {
                        if info.counted.unwrap_or(0) * if bare == "+1/+1" { 1 } else { -1 } > 0 {
                            continue; // it had +1/+1 counters (undying) or -1/-1 counters (persist) on it
                        }
                    }
                    if w.own {
                        if leaving_self {
                            // split per kind when it reads the kind that left
                            let held = sym!("mctr:{side}:{kind}");
                            let bare =
                                w.bare.is_some_and(|bare| bare == "-1/-1") && self.net.has(held);
                            let fired = w.kinds.get(&kind).sym().unwrap_or(w.place);
                            let weight = if bare { unless(held, one()) } else { one() };
                            let weight = dies(self, w, weight);
                            self.at(t.id).outputs.push((fired, weight));
                        }
                        continue;
                    }
                    if !w.sides.contains(&side) || !self.watched(side, card, creature, &w.where_) {
                        continue;
                    }
                    // the watcher's copies there as the event began: those that died with it in the same check too
                    // (`dying:`, CR 603.10a)
                    let dying = sym!("dying:{}:{}", w.side, w.card);
                    let copies = BATTLEFIELD_ZONES
                        .iter()
                        .map(|z| sym!("{z}:{}:{}", w.side, w.card))
                        .chain(self.net.has(dying).then_some(dying));
                    let mut presence = lin(
                        if w.another && leaving_self { -1.0 } else { 0.0 },
                        copies.map(|p| (1.0, p, false)).collect::<Vec<_>>(),
                        0.0,
                    );
                    if let Some(counter) = w.counter {
                        // "a creature with a counter on it": its kind's counters (`ctr:`, `mctr:`)
                        let held = sym!(
                            "{}:{side}:{kind}",
                            if counter == "+1/+1" { "ctr" } else { "mctr" }
                        );
                        if !self.net.has(held) {
                            continue;
                        }
                        presence = least(presence, lin(0.0, [(BIG_GUARD, held, false)], 0.0));
                    }
                    let mut fired = w.place;
                    if self.card_triggers.contains_key(&fired) {
                        // it acts on the card that left: none for a token (it ceases to exist)
                        if info
                            .as_ref()
                            .is_some_and(|info| info.token || !info.card_copy)
                        {
                            continue;
                        }
                        let Some(split) =
                            self.card_trigger(fired, side, card, zone, owner_of(side, kind))
                        else {
                            continue;
                        };
                        fired = split;
                    }
                    let presence = dies(self, w, presence);
                    let t = self.at(t.id);
                    t.outputs.push((fired, presence));
                    fires(t, fired);
                }
            }
        }
    }

    /// `from_elsewhere`: "Whenever you cast a spell from anywhere other than your hand" (`cast_origins`): the casts from
    /// another zone than the one asked do not fire it. Run once every cast is built.
    pub fn from_elsewhere(&mut self) {
        for t in if self.cast_origins.is_empty() {
            vec![]
        } else {
            self.net.transitions.all()
        } {
            let Some(side) = t.side.filter(|_| t.is("cast")) else {
                continue;
            };
            let held = format!("{side}:{}", who(t.card));
            let zones: Set<&str> = t
                .inputs
                .iter()
                .filter_map(|(p, _)| p.as_str().split_once(':'))
                .filter(|(_, rest)| rest.starts_with(&held))
                .filter_map(|(zone, _)| {
                    Some(match zone {
                        "hand" => "hand",
                        "gy" => "graveyard",
                        "lib" => "library",
                        "exile" => "exile",
                        _ => return None,
                    })
                })
                .collect();
            let mut outputs = t.outputs.clone();
            outputs.retain(|(p, _)| {
                self.cast_origins
                    .get(p)
                    .is_none_or(|(from, zone)| zones.contains(zone.as_str()) == *from)
            });
            self.at(t.id).outputs = outputs;
        }
    }

    /// `graveyard_arrivals`: cards put into a graveyard fire the triggers that watch it (`arrival`): each move that puts one
    /// there by name, one token per copy of the watching card. "One or more" fires once for the whole move (`:any`).
    /// `net.arrivals` says the same for the cards a mill turns over. Run once every move is built, before the forced
    /// triggers.
    pub fn graveyard_arrivals(&mut self) {
        let mut own: Set<Sym> = Set::default();
        for watch in self.arrivals.clone() {
            let (side, card, place) = (
                text_of(watch.get("side")),
                text_of(watch.get("card")),
                text_of(watch.get("place")),
            );
            let (itself, once, where_) = (
                watch.get("self").truthy(),
                watch.get("once").truthy(),
                watch.get("where"),
            );
            let here = if watch.get("yard").truthy() {
                tok(self.net.place(sym!("gy:{side}:{card}"), "card", Some(side)))
            } else {
                self.on_battlefield(side, card)
            };
            let whose = if itself {
                vec![side]
            } else if watch.get("owner").is_null() {
                self.net.players.clone()
            } else if matches!(watch.get("owner").text(), "opponentsOf" | "opponent") {
                vec![other(side)]
            } else {
                vec![side]
            };
            let mut watched: Vec<(Sym, Sym)> = vec![];
            for q in whose {
                watched.extend(
                    self.cards_of(q)
                        .into_iter()
                        .filter(|(name, d)| {
                            if itself {
                                *name == card
                            } else {
                                !where_.truthy() || self.matches(d, where_)
                            }
                        })
                        .map(|(name, _)| (q, name)),
                );
            }
            let mut fired = place;
            if once {
                fired = self.net.place(sym!("{place}:any"), "event", Some(side));
                let last = place.as_str().rsplit(':').next().unwrap_or("");
                self.net.add(Transition {
                    urgent: true,
                    inputs: vec![(fired, one())],
                    outputs: vec![(place, here)],
                    resets: vec![fired],
                    provenance: ir!({"card": card, "fires": Ir::list([place])}),
                    ..Transition::new(
                        sym!("trigger:{side}:{card}:any:{last}"),
                        "clear",
                        Some(side),
                        Some(card),
                        sym!("{card} triggers once"),
                    )
                });
            }
            let weight = if itself || once { one() } else { here };
            if itself && !once {
                own.insert(fired);
            }
            for key in watched {
                let weight = self.if_it_arrives(key.0, weight);
                let arrivals = self.net.arrivals.entry(key).or_default();
                arrivals.push((fired, weight, watch.get("from").sym()));
            }
        }
        for t in if self.net.arrivals.is_empty() {
            vec![]
        } else {
            self.net.transitions.all()
        } {
            let left: Set<&str> = t
                .inputs
                .iter()
                .filter(|(p, _)| p.starts_with("lib:") && p.matches(':').count() >= 2)
                .map(|(p, _)| rest_after(*p))
                .collect();
            let died: Set<(Sym, Sym)> = self
                .leaving(&t)
                .into_iter()
                .filter(|(_, _, zone)| *zone == "gy")
                .map(|(q, kind, _)| (owner_of(q, kind), self.kind_card(q, kind)))
                .collect();
            let mut more: Arcs = vec![];
            for (p, w) in &t.outputs {
                let (zone, q, name) = parts(*p);
                let key = (Sym::new(q), Sym::new(name));
                for (fired, weight, origin) in self
                    .net
                    .arrivals
                    .get(&key)
                    .into_iter()
                    .flatten()
                    .filter(|_| zone == "gy")
                {
                    let origin = origin.map_or("", |origin| origin.as_str());
                    if origin == "library" && !left.contains(&rest_after(*p))
                        || origin == "battlefield" && !died.contains(&key)
                    {
                        continue;
                    }
                    // its own: as many times as there are copies; another's: the watching copies, if any came
                    let weight = if w.constant() == Some(1.0) {
                        *weight
                    } else if own.contains(fired) {
                        self.if_it_arrives(key.0, *w)
                    } else {
                        least(times(*w, BIG_GUARD), *weight)
                    };
                    more.push((*fired, weight));
                }
            }
            if !more.is_empty() {
                self.at(t.id).outputs.extend(more);
            }
        }
    }

    /// `damage_signals`: "Whenever this creature is dealt damage" (CR 120.3, 603.2): a token on its trigger place from each
    /// move that deals damage to a creature of its card's kinds on its side. Run once every move that deals damage is built.
    pub fn damage_signals(&mut self) {
        for (place, side, card, event) in self.damage_triggers.clone() {
            let kinds: Set<Sym> = self
                .net
                .kinds
                .iter()
                .filter(|((s, kind), info)| *s == side && card_of(info, *kind) == card)
                .map(|((_, kind), _)| *kind)
                .collect();
            for t in self.net.transitions.all() {
                let combat = t.is("strike");
                if event.get("combatOnly").truthy() && !combat
                    || event.get("noncombatOnly").truthy() && combat
                {
                    continue;
                }
                if let Some(dealt) = self.damage_dealt_abilities(&t, side, &kinds) {
                    let t = self.at(t.id);
                    t.outputs.push((place, dealt));
                    fires(t, place);
                }
            }
        }
    }

    /// `_damage_dealt`: one when `t` deals damage to a creature of `kinds` of `side` (at most one per move; read on the
    /// amount when it may be 0), else None.
    pub fn damage_dealt_abilities(
        &self,
        t: &Transition,
        side: Sym,
        kinds: &Set<Sym>,
    ) -> Option<Expr> {
        for (place, weight) in &t.outputs {
            let (zone, q, kind) = parts(*place);
            if zone == "dmg" && side == *q && kinds.contains(&Sym::new(kind)) {
                return match weight.constant() {
                    Some(amount) => (amount > 0.0).then(one),
                    None => Some(least(one(), *weight)),
                };
            }
        }
        if let Some(target) = t
            .told("target")
            .sym()
            .filter(|target| t.told("effect").text() == "dealDamage" && kinds.contains(target))
        {
            let there = |p: Sym| {
                let (zone, q, kind) = parts(p);
                BATTLEFIELD_ZONES.contains(&zone) && side == *q && target == *kind
            };
            if t.inputs.iter().any(|(p, _)| there(*p)) {
                return Some(one()); // lethal: the creature it takes away was dealt the damage
            }
        }
        // damage to each creature, lethal
        let swept = t.id.starts_with("swept:")
            && kinds.iter().any(|kind| {
                ["dies", "finished"]
                    .iter()
                    .any(|fate| t.id.starts_with(&format!("swept:{side}:{kind}:{fate}")))
            });
        swept.then(one)
    }

    /// `sagas` (CR 714): `lore:side:Saga:n` counts the Sagas of a kind with n lore counters. One enters with a counter; each
    /// precombat main phase of its controller adds one; once its last chapter has triggered and left the stack, it is
    /// sacrificed (CR 714.4). An ability a chapter gave it is used from that chapter on.
    pub fn sagas(&mut self) {
        let mut held: Vec<_> = self
            .saga_chapters
            .iter()
            .map(|(key, chapters)| (*key, chapters.clone()))
            .collect();
        held.sort();
        for ((side, name), chapters) in held {
            let definition = self.card_def(side, name);
            let rules = definition.get("rules").items();
            let last = rules
                .iter()
                .filter(|rule| rule.get("marker").text() == "sagaProgression")
                .map(|rule| number(rule.get("finalChapter").get("value")) as i64)
                .max()
                .unwrap_or_else(|| chapters.iter().map(|(c, _)| *c).max().unwrap_or(0));
            let last = last.max(0) as usize;
            let lore: Vec<Sym> = (0..=last).map(|n| sym!("lore:{side}:{name}:{n}")).collect();
            for place in &lore[1..] {
                self.net.place(*place, "counter", Some(side));
            }
            let fills = |n: usize, weight: Expr| {
                chapters
                    .iter()
                    .filter(move |(chapter, _)| *chapter == n as i64)
                    .map(move |(_, place)| (*place, weight))
            };
            let here: Set<Sym> = BATTLEFIELD_ZONES
                .iter()
                .map(|zone| sym!("{zone}:{side}:{name}"))
                .collect();
            for t in self.net.transitions.all() {
                if t.is("pass") || t.inputs.iter().any(|(p, _)| here.contains(p)) {
                    continue;
                }
                let mut more: Arcs = vec![];
                for (_, weight) in t.outputs.iter().filter(|(p, _)| here.contains(p)) {
                    // it enters with its first lore counter
                    more.push((lore[1], *weight));
                    more.extend(fills(1, *weight));
                }
                if !more.is_empty() {
                    self.at(t.id).outputs.extend(more);
                }
            }
            let passed = sym!("pass:{side}:draw");
            if self.net.transitions.contains(passed) {
                // precombat main: a lore counter on each (CR 714.3b), last chapter first so a Saga moves one chapter only
                let passed = self.at(passed);
                for n in (1..last).rev() {
                    passed.outputs.extend(fills(n + 1, tok(lore[n])));
                    passed.transfers.push((lore[n], lore[n + 1]));
                }
            }
            for t in self.net.transitions.all() {
                if t.card != Some(name) || t.side != Some(side) {
                    continue;
                }
                if t.told("turnsOver").truthy() {
                    self.at(t.id).inputs.push((lore[last], one())); // its counters go with it
                }
                // an ability a chapter gave it asks for one that has come that far (`with_chapter_abilities`)
                let index = if let Ir::Int(index) = t.told("ability") {
                    usize::try_from(*index).ok()
                } else {
                    None
                };
                let since = index
                    .filter(|_| matches!(t.kind.as_str(), "mana" | "activate"))
                    .and_then(|index| rules.get(index))
                    .map(|rule| rule.get("fromChapter"));
                if let Some(Ir::Int(since)) = since {
                    let since = *since as usize;
                    if since <= last {
                        let later = lin(
                            1.0,
                            lore[since + 1..].iter().map(|p| (-1.0, *p, false)),
                            0.0,
                        );
                        self.at(t.id).guards.push(Guard::ge(lore[since], later));
                    }
                }
            }
            let ended: Vec<Guard> = chapters
                .iter()
                .filter(|(chapter, _)| *chapter == last as i64)
                .map(|(_, place)| none_in(*place))
                .collect();
            let mut there: Vec<Sym> = here.into_iter().filter(|p| self.net.has(*p)).collect();
            there.sort();
            for place in there {
                // (tapped too, once a chapter gave it a use)
                let zone = parts(place).0;
                let how = if zone == "bf" {
                    String::new()
                } else {
                    format!(":{zone}")
                };
                let mut inputs = vec![
                    (lore[last], one()),
                    (place, one()),
                    (sym!("perms:{side}"), one()),
                ];
                if is_type(&definition, "Land".into()) {
                    inputs.push((sym!("lands:{side}"), one()));
                }
                self.net.add(Transition {
                    urgent: true,
                    guards: ended.clone(),
                    inputs,
                    outputs: vec![
                        (sym!("gy:{side}:{name}"), one()),
                        (sym!("gy:{side}"), one()),
                    ],
                    provenance: ir!({"card": name, "saga": last as i64}),
                    ..Transition::new(
                        sym!("saga:{side}:{name}:sacrificed{how}"),
                        "sacrifice",
                        Some(side),
                        Some(name),
                        sym!("{name} is sacrificed (last chapter)"),
                    )
                });
            }
        }
    }

    /// `attached_death_signals`: "When the creature this is attached to dies": every move that puts a creature of a kind
    /// into the graveyard fires the trigger of each Aura (`enchants:`) or Equipment (`carry:`) of that name linked to the
    /// kind, once. Run once every move that takes a creature away is built.
    pub fn attached_death_signals(&mut self) {
        let deaths = self.attached_deaths.clone();
        for t in if deaths.is_empty() {
            vec![]
        } else {
            self.net.transitions.all()
        } {
            for (q, kind, zone) in self.leaving(&t) {
                let Some(info) = self.net.kinds.get(&(q, kind)).cloned() else {
                    continue;
                };
                for (place, side, name) in &deaths {
                    if !self
                        .attached_zones
                        .get(place)
                        .map_or(zone == "gy", |zones| zones.contains(&zone))
                    {
                        continue;
                    }
                    let links: Vec<(f64, Sym, bool)> = [sym!("enchants:{side}:{name}:{q}:{kind}")]
                        .into_iter()
                        .chain((q == *side).then(|| sym!("carry:{side}:{name}:{kind}")))
                        .filter(|p| self.net.has(*p))
                        .map(|p| (1.0, p, false))
                        .collect();
                    if links.is_empty() || q != *side && enchants_own(&self.card_def(*side, *name))
                    {
                        continue; // not attached, or an Aura on its controller's creatures only
                    }
                    let mut fired = *place;
                    if self.card_triggers.contains_key(place) {
                        // "return that card": the card the creature was (none for a token)
                        if info.token || !info.card_copy {
                            continue;
                        }
                        let Some(split) =
                            self.card_trigger(*place, q, who(info.card), zone, owner_of(q, kind))
                        else {
                            continue;
                        };
                        fired = split;
                    }
                    let mut weight = least(one(), lin(0.0, links, 0.0));
                    // (one that watches it leave for anywhere sees the exile)
                    let leaves = self.attached_zones.get(place);
                    let dies = leaves.is_none_or(|zones| !zones.contains(&Sym::new("exile")));
                    if dies && !info.token {
                        weight = self.if_it_arrives(owner_of(q, kind), weight);
                    }
                    let t = self.at(t.id);
                    t.outputs.push((fired, weight));
                    fires(t, fired);
                }
            }
        }
    }

    /// `copy_token_kinds`: the kinds of the token copies a trigger makes of the card its event names: one per creature card
    /// of its controller's the event may name, registered with the cards' own kinds.
    pub fn copy_token_kinds(&mut self) {
        for side in [Sym::from("me"), Sym::from("opponent")] {
            let cards = self.cards_of(side);
            for rule in cards
                .iter()
                .flat_map(|(_, d)| d.get("rules").items())
                .filter(|rule| rule.kind() == "triggeredAbility")
            {
                let Some(plan) = event_card_plan(rule).filter(|plan| plan.copied) else {
                    continue;
                };
                let events = events_of(rule);
                for (card, copied) in &cards {
                    if self
                        .net
                        .kinds
                        .get(&(side, *card))
                        .is_none_or(|info| info.token || !info.card_copy)
                        || !is_type(copied, "Creature".into())
                        || !events.is_empty()
                            && !events
                                .iter()
                                .map(|item| item.get("where"))
                                .any(|w| !w.truthy() || self.matches(copied, w))
                    {
                        continue;
                    }
                    self.copy_kind(side, *card, plan.copy, !plan.not_legendary);
                }
            }
        }
    }

    /// `_enter_triggers`: the enter triggers of `card` as it enters by a move that is not its cast: the arcs of those with
    /// nothing to choose, and a place on the stack for each with a target or a condition (`pending_enter`).
    pub fn enter_triggers(&mut self, side: Sym, card: Sym) -> (Arcs, Arcs) {
        let key = sym!("{side}:{card}");
        let (mut inputs, mut outputs) = (vec![], vec![]);
        for (k, entry) in self
            .etb
            .get(&key)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .enumerate()
        {
            if entry.2.is_empty() {
                inputs.extend(entry.0);
                outputs.extend(entry.1);
            } else {
                outputs.push((
                    self.pending_enter(side, card, &k.to_string(), &entry, None, false),
                    one(),
                ));
            }
        }
        for (k, (entry, check)) in self
            .etb_if
            .get(&key)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .enumerate()
        {
            if check.0 != WAS_CAST {
                outputs.push((
                    self.pending_enter(side, card, &format!("if{k}"), &entry, Some(check), false),
                    one(),
                ));
            }
        }
        (inputs, outputs)
    }

    /// `card_trigger`: the trigger place of `place` (a trigger acting on the card its event names, `card_triggers`) for the
    /// card `card` of `q` that left the battlefield to `zone` of its `owner`, and its resolution, built once. None (not
    /// built) for another player's card, a card in another zone than the graveyard or exile, or a copy of a noncreature
    /// card.
    pub fn card_trigger(
        &mut self,
        place: Sym,
        q: Sym,
        card: Sym,
        zone: Sym,
        owner: Sym,
    ) -> Option<Sym> {
        let CardTrigger {
            side,
            card: name,
            index,
            plan,
        } = self.card_triggers[&place].clone();
        let definition = self.defined(q, card).cloned();
        let to = plan.to.map_or("", |to| to.as_str());
        let built = definition.filter(|d| {
            q == side
                && matches!(zone.as_str(), "gy" | "exile")
                && (!plan.copied || is_type(d, "Creature".into()))
                && (owner == q || matches!(to, "" | "exile" | "hand"))
        });
        let Some(definition) = built else {
            if self.not_built.insert((place, q, card, zone)) {
                self.said("trigger:eventCard:notBuilt"); // once, not per move that reaches it
            }
            return None;
        };
        let yard = zone == "gy";
        let named = if owner == q {
            card
        } else {
            sym!("stolen:{card}")
        };
        let suffix = format!(
            "@{named}{}",
            if yard {
                String::new()
            } else {
                format!(":{zone}")
            }
        );
        let at = sym!("{place}{suffix}");
        if self.net.has(at) {
            return Some(at);
        }
        let label = format!("{} ({card})", self.net.places[&place].label);
        self.net.place_as(at, "event", Some(side), &label, true);
        let held: Arcs = if yard {
            vec![
                (sym!("gy:{owner}:{card}"), one()),
                (sym!("gy:{owner}"), one()),
            ]
        } else {
            vec![(sym!("exile:{owner}"), one())]
        };
        let gone = held[0].0;
        let (mut inputs, mut outputs): (Arcs, Arcs) = (vec![(at, one())], vec![]);
        if plan.to.is_some() {
            inputs.extend(held);
        }
        match to {
            "" => {}
            "exile" => outputs.push((sym!("exile:{owner}"), one())),
            "hand" => outputs.extend([
                (sym!("hand:{owner}:{card}"), one()),
                (sym!("hand:{owner}"), one()),
            ]),
            _ => {
                // the battlefield, under its controller's control: it enters as itself
                let (ins, outs) = self.enter_triggers(q, card);
                inputs.extend(ins);
                outputs.extend(self.enter_arcs(q, card, &definition, false));
                outputs.extend(outs);
            }
        }
        if plan.copied {
            let token = self.copy_kind(q, card, plan.copy, !plan.not_legendary);
            let ready = self.net.kinds[&(q, token)].keywords.has("haste");
            let (ins, outs) = self.enter_triggers(q, card);
            inputs.extend(ins);
            let mut made = vec![
                (sym!("creatures:{q}"), one()),
                (sym!("perms:{q}"), one()),
                (
                    sym!("{}:{q}:{token}", if ready { "bf" } else { "new" }),
                    one(),
                ),
            ];
            if is_type(&definition, "Artifact".into()) {
                made.push((sym!("artifacts:{q}"), one()));
            }
            let mut types = permanent_types(&definition);
            types.insert("Creature".into());
            made.extend(self.tokens_enter(q, token, one(), &types.into_iter().collect::<Vec<_>>()));
            made.extend(outs);
            outputs.extend(self.times_tokens(q, &made));
        }
        let provenance = ir!({"card": name, "ability": index, "path": format!("rules[{index}].effects"), "eventCard": card});
        let id = self.net.add(Transition {
            inputs,
            outputs,
            urgent: !plan.optional,
            provenance: provenance.clone(),
            ..Transition::new(
                sym!("trigger:{side}:{name}:{index}{suffix}"),
                "trigger",
                Some(side),
                Some(name),
                sym!(
                    "{name} trigger ({card}{})",
                    if yard {
                        String::new()
                    } else {
                        format!(", {zone}")
                    }
                ),
            )
        });
        let nothing = |how: &str, label: Sym| Transition {
            inputs: vec![(at, one())],
            provenance: provenance.with("declined", true),
            ..Transition::new(sym!("{id}:{how}"), "trigger", Some(side), Some(name), label)
        };
        if plan.optional {
            self.net.add(nothing(
                "declined",
                sym!("{name} trigger declined ({card})"),
            ));
        } else if plan.to.is_some() {
            // the card has left the zone it was put into: the trigger does nothing (CR 400.7)
            let t = nothing("gone", sym!("{name} trigger ({card} gone)"));
            self.net.add(Transition {
                urgent: true,
                guards: vec![none_in(gone)],
                ..t
            });
        }
        Some(at)
    }

    /// `installed_triggers`: the resolution of each trigger an effect created (`installs`): its effects' arcs, one variant
    /// per target.
    pub fn installed_triggers(&mut self) {
        for (listener, spec) in self.installed.clone() {
            let (side, name, path) = (
                text_of(spec.get("side")),
                text_of(spec.get("card")),
                text_of(spec.get("path")),
            );
            let (index, pending) = (
                number(spec.get("index")) as i64,
                text_of(spec.get("pending")),
            );
            self.only_path = Some(sym!("{path}.effects"));
            let (ins, outputs, picks) = self.effect_arcs(side, name, index);
            self.only_path = None;
            let mut inputs = vec![(pending, one())];
            inputs.extend(ins);
            let last = pending.as_str().rsplit(':').next().unwrap_or("");
            let label = self.net.places[&pending].label;
            let base = Transition {
                inputs,
                outputs,
                provenance: ir!({"card": name, "ability": index, "path": path, "installed": listener}),
                ..Transition::new(
                    sym!("trigger:{side}:{name}:{index}:{last}"),
                    "trigger",
                    Some(side),
                    Some(name),
                    sym!("{name} created trigger ({label})"),
                )
            };
            for made in self.expand_picks(&base, &picks) {
                self.net.add(made);
            }
            if optional_effects(spec.get("effects").get("effects")) {
                self.net.add(Transition {
                    inputs: vec![(pending, one())],
                    provenance: base.provenance.with("declined", true),
                    ..Transition::new(
                        sym!("{}:declined", base.id),
                        "trigger",
                        Some(side),
                        Some(name),
                        sym!("{} declined", base.label),
                    )
                });
            }
        }
    }

    /// `installed_signals`: a permanent leaving the battlefield fires each created trigger whose event it matches, once per
    /// listener set (`installs`). Run once every move that takes a permanent away is built.
    pub fn installed_signals(&mut self) {
        // (one fired by the casts: `cast_signal`)
        let installed: Vec<(Sym, Ir)> = self
            .installed
            .iter()
            .filter(|(_, spec)| spec.get("event").kind() != "spellCast")
            .map(|(listener, spec)| (*listener, spec.clone()))
            .collect();
        for t in if installed.is_empty() {
            vec![]
        } else {
            self.net.transitions.all()
        } {
            for (q, kind, zone) in self.leaving(&t) {
                let card = self.kind_card(q, kind);
                let creature = self.is_creature(q, kind)
                    || self
                        .defined(q, card)
                        .is_some_and(|d| is_type(d, "Creature".into()));
                for (listener, spec) in &installed {
                    let (event, side, pending) = (
                        spec.get("event"),
                        text_of(spec.get("side")),
                        text_of(spec.get("pending")),
                    );
                    if event.kind() == "permanentDied" && !(zone == "gy" && creature) {
                        continue;
                    }
                    let (where_, _) = counter_filter(event.get("where"));
                    if !Self::event_sides(event, side).contains(&q)
                        || !self.watched(q, card, creature, &where_)
                        || event.get("excludeSource").truthy()
                            && q == side
                            && spec.get("card").sym() == Some(card)
                    {
                        continue;
                    }
                    let t = self.at(t.id);
                    t.outputs.push((pending, tok(*listener)));
                    fires(t, pending);
                }
            }
        }
    }
}
