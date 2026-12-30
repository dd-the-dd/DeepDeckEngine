//! Port of `petri_build_core.py`: the state every rule family shares, the IR quantities as arc weights, the
//! filters on cards and kinds, the enter and event signals, and what a permanent leaving takes with it.

use crate::build::statics::card_types;
use crate::build::tools::Entry;
use crate::build::turn::rules_net;
use crate::cards::card_fields::symbols;
use crate::cards::cast_profile::{self, cast_profile};
use crate::cards::face_down::{FACE_DOWN, face_down_card};
use crate::cards::game_pieces::{game_piece, inline_tokens, named_tokens, popped};
use crate::cards::graph::{build_effect_graph, other};
use crate::cards::quantities::evaluate_quantity;
use crate::cards::readers::{self as read, RETURNED_AS, X_DECISION, own_counter_elsewhere};
use crate::cards::walker::battlefield_resource;
use crate::expr::{Node, Term, constant, least, lin, tokens};
use crate::kinds::{
    ANY, Body, Keywords, Kind, PROTECTION, UNKNOWN_KINDS, color_word, derive_kind, in_play_places,
    is_model, joined_parents, lineage, made_token, owner_of, power_of, protected_colors,
    register_kind, same_kind, toughness_of,
};
use crate::net::{BIG_GUARD, Family, Op, Paid, count};
use crate::pynum::{fmt_g, round_to};
use crate::zones::{BATTLEFIELD_ZONES, IN_PLAY_ZONES, KNOWN_DEPTH, KNOWN_DEPTH_CAP, WUBRG};
use crate::{Expr, Guard, Ir, Map, PetriNet, Set, Sym, Transition, ir, sym};
use rustc_hash::FxHashMap;
use std::sync::Arc;

/// The kinds of a `bind` value read as a number (`bindings`), not as objects.
pub const BOUND_COUNTS: [&str; 10] = [
    "countPermanents",
    "countCards",
    "countPlayerCounters",
    "countOpponentCounters",
    "integer",
    "add",
    "multiply",
    "subtract",
    "devotion",
    "manaValueOf",
];
/// The suffix of a split card's fused spell: `<card> (fused)`.
pub const FUSED: &str = " (fused)";
/// The places a static holds while its source is on the battlefield (`anthems_leave` takes them back).
pub const STATIC_FLAGS: [&str; 2] = ["entersTapped:", "staticKw:"];
/// The amount of a life gain equal to the target's power, until `expand_targets` knows the target.
pub const TARGET_POWER: &str = "bound:target:power";
pub const TARGET_MANA: &str = "bound:target:manaValue";
/// The mana spent to cast the source, known once the cast's whole cost is (`mana_spent`).
pub const MANA_SPENT: &str = "bound:spent";
pub const TOKEN_TIMES: &str = "tokenTimes:";

/// `CREATURES`: the filter "creature".
pub fn creatures() -> Ir {
    ir!({"kind": "cardTypeContains", "value": "Creature"})
}

/// `str(d.get("name", ""))`.
pub fn name_of(definition: &Ir) -> Sym {
    definition
        .find("name")
        .map_or("".into(), |n| n.py_str().into())
}
/// `str(value or "")`.
pub fn str_or(value: &Ir) -> String {
    if value.truthy() {
        value.py_str()
    } else {
        String::new()
    }
}
/// A card's definition with the colours an effect set on its kind, for `card_colors`.
pub fn colored(definition: &Ir, info: &Kind) -> Ir {
    match &info.colors_set {
        Some(colors) => definition.with("colorsSet", Ir::list(colors.iter())),
        None => definition.clone(),
    }
}
/// `str(info.get("card") or kind)`.
pub fn card_of(info: &Kind, kind: Sym) -> Sym {
    info.card.filter(|c| !c.is_empty()).unwrap_or(kind)
}
/// `place.partition(":")` twice: the zone, the owner and the rest ("" where there is none).
pub fn parts_of(place: Sym) -> (&'static str, &'static str, &'static str) {
    place.parts()
}

pub fn pips(cost: Sym, colors: &[Sym]) -> i64 {
    symbols(&cost)
        .iter()
        .filter(|symbol| {
            symbol
                .split('/')
                .any(|part| colors.iter().any(|c| c.as_str() == part))
        })
        .count() as i64
}

pub fn namespaced(node: &Ir, ids: &Map<Sym, Sym>) -> Ir {
    match node {
        Ir::Str(text) => Ir::Str(ids.get(text).copied().unwrap_or(*text)),
        Ir::Map(entries) => Ir::map(
            entries
                .iter()
                .map(|(key, value)| (*key, namespaced(value, ids))),
        ),
        Ir::List(items) => Ir::list(items.iter().map(|value| namespaced(value, ids))),
        _ => node.clone(),
    }
}

pub fn fused_definition(definition: &Ir) -> Option<Ir> {
    let faces = read::split_faces(definition);
    let fuses = |face: &Ir| {
        face.get("rules")
            .items()
            .iter()
            .any(|r| r.kind() == "keywordAbility" && r.get("ability").kind() == "fuse")
    };
    if faces.len() < 2 || !faces.iter().all(fuses) {
        return None;
    }
    let mut rules = Vec::new();
    for (index, face) in faces.iter().enumerate() {
        for rule in face.get("rules").items().iter().filter(|r| r.is_map()) {
            let ids: Map<Sym, Sym> = rule
                .get("declaration")
                .get("decisions")
                .items()
                .iter()
                .filter_map(|d| d.get("id").sym())
                .map(|id| (id, sym!("fuse{index}:{id}")))
                .collect();
            rules.push(namespaced(rule, &ids));
        }
    }
    let sorcery = faces
        .iter()
        .any(|face| str_or(face.get("typeLine")).contains("Sorcery"));
    let line = faces[0].get("typeLine");
    let line = if sorcery {
        "Sorcery".to_owned()
    } else if line.truthy() {
        line.py_str()
    } else {
        "Instant".to_owned()
    };
    let name = definition.get("name").py_str();
    Some(ir!({
        "name": format!("{name}{FUSED}"), "typeLine": line,
        "manaCost": faces.iter().map(|face| str_or(face.get("manaCost"))).collect::<String>(), "rules": rules, "fusedFrom": name
    }))
}

pub fn granted_abilities(definition: &Ir) -> Vec<(Ir, Set<Sym>)> {
    let mut found = Vec::new();
    for (index, rule) in definition.get("rules").items().iter().enumerate() {
        if rule.kind() != "spellAbility" {
            continue;
        }
        for (position, effect) in rule.get("effects").items().iter().enumerate() {
            for node in effect.walk() {
                let ability = node.get("ability");
                if node.kind() == "grantAbility"
                    && ability.kind() == "activatedAbility"
                    && node.get("object").kind() == "chosenTarget"
                    && node.get("duration").truthy()
                {
                    let holders = if std::ptr::eq(node, effect) {
                        read::target_controllers(
                            definition,
                            sym!("rules[{index}].effects[{position}]"),
                        )
                    } else {
                        Set::from_iter([Sym::from("own")])
                    };
                    found.push((ability.clone(), holders));
                }
            }
        }
    }
    found
}

/// The rules a card has with this face shown, each at the place the Engine gives it (`abilityRuleIndex`): it keeps those of the
/// face, and those that name none.
pub fn face_rules(definition: &Ir, face: i64) -> Vec<Ir> {
    definition
        .get("rules")
        .items()
        .iter()
        .filter(|r| r.is_map())
        .filter_map(|r| match r.find("activeFaceIndex") {
            Some(own) if *own == Ir::Int(face) => Some(r.without(&["activeFaceIndex"])),
            Some(_) => None,
            // (a rule of both faces is the front's here, and keeps its place)
            None if face == 0 => Some(r.clone()),
            None => Some(ir!({"kind": "rulesMarker", "marker": "otherFace"})),
        })
        .collect()
}

/// `str(value or "").split(" // ")[0]`.
fn front(value: &Ir) -> String {
    let text = str_or(value);
    text.split(" // ").next().unwrap_or("").to_owned()
}

pub fn front_face(definition: &Ir) -> Ir {
    if back_face(definition).is_none() {
        return definition.clone();
    }
    definition
        .with("typeLine", front(definition.get("typeLine")))
        .with("rules", face_rules(definition, 0))
}

pub fn back_face(definition: &Ir) -> Option<Ir> {
    for rule in definition.get("rules").items() {
        let faces = if rule.kind() == "rulesMarker" {
            rule.get("transformFaces").items()
        } else {
            &[]
        };
        if faces.len() < 2 || !faces[1].get("name").truthy() {
            continue;
        }
        let shown = Ir::map(
            ["name", "typeLine", "power", "toughness", "loyalty"]
                .map(|key| (key, faces[1].get(key))),
        );
        return Some(
            shown
                .with("manaCost", "")
                .with("rules", face_rules(definition, 1))
                .with("transformedFrom", definition.get("name")),
        );
    }
    None
}

pub fn aura_granted_abilities(definition: &Ir) -> Vec<Ir> {
    definition
        .get("rules")
        .items()
        .iter()
        .filter(|r| r.kind() == "staticAbility")
        .flat_map(|r| r.get("modifiers").items())
        .filter(|m| {
            m.kind() == "grantActivatedAbility"
                && m.get("objects").kind() == "attachedPermanent"
                && m.get("ability").is_map()
        })
        .map(|m| m.get("ability").clone())
        .collect()
}

pub fn printed_tests(where_: &Ir) -> bool {
    let kind = where_.kind();
    if matches!(kind, "and" | "or" | "not") {
        let one = std::slice::from_ref(where_.get("operand"));
        let operands = if kind == "not" {
            one
        } else {
            where_.get("operands").items()
        };
        return operands.iter().all(|o| {
            matches!(o.kind(), "cardTypeContains" | "subtypeContains") || printed_tests(o)
        }) && operands.iter().any(printed_tests);
    }
    let left = where_.get("left");
    let of = left.get("object");
    kind == "compare"
        && matches!(left.kind(), "powerOf" | "toughnessOf" | "manaValueOf")
        && (!of.truthy() || of.kind() == "candidate")
        && where_.get("right").kind() == "integer"
}

pub fn types_accept(types: &Set<Sym>, where_: &Ir) -> Option<bool> {
    let value = where_.get("value");
    match where_.kind() {
        "cardTypeContains" => Some(types.contains(&Sym::from(value.py_str()))),
        "subtypeContains"
            if ["Plains", "Island", "Swamp", "Mountain", "Forest"].contains(&value.text()) =>
        {
            if types.contains(&Sym::from("Land")) {
                None
            } else {
                Some(false)
            } // a basic land type is a land's
        }
        "not" => types_accept(types, where_.get("operand")).map(|inner| !inner),
        kind @ ("and" | "or") => {
            let found: Vec<Option<bool>> = where_
                .get("operands")
                .items()
                .iter()
                .map(|w| types_accept(types, w))
                .collect();
            let settled = kind != "and";
            if found.contains(&Some(settled)) {
                return Some(settled);
            }
            (!found.is_empty() && found.iter().all(|r| *r == Some(!settled))).then_some(!settled)
        }
        _ => None,
    }
}

pub fn starting_loyalty(definition: &Ir) -> Option<i64> {
    for rule in definition.get("rules").items() {
        let marker = rule.get("startingLoyalty");
        if marker.kind() == "integer" {
            return Some(read::number(marker.get("value")) as i64);
        }
    }
    let printed = definition.get("loyalty");
    let text = printed.py_str();
    let text = text.trim();
    if !printed.is_null() && crate::cards::card_fields::is_digits(text) {
        text.parse().ok()
    } else {
        None
    }
}

/// `_bindings`: a card's bound values.
#[derive(Clone, Debug, Default)]
pub struct Bindings {
    /// The decision ids an additional sacrifice binds to the sacrificed creature's power or toughness.
    pub stats: Map<Sym, Sym>,
    /// The bindings of the objects its effects sacrifice.
    pub sacrificed: Set<Sym>,
    /// The bindings of the damage its effects deal, to their amount.
    pub dealt: Map<Sym, Ir>,
    /// The bindings of the numbers its effects choose as they resolve.
    pub chosen: Set<Sym>,
    /// The numbers a `bind` names, to their quantity.
    pub values: Map<Sym, Ir>,
}

pub fn bindings(definition: &Ir) -> Bindings {
    let mut out = Bindings::default();
    let of = |value: &Ir| Sym::from(value.py_str());
    for node in popped(definition.get("rules")) {
        let bind = node.get("bind");
        match node.kind() {
            "sacrificePermanent" => {
                for (key, stat) in [("bindPowerAs", "power"), ("bindToughnessAs", "toughness")] {
                    if node.get(key).truthy() {
                        out.stats.insert(of(node.get(key)), stat.into());
                    }
                }
            }
            "sacrificePermanents" if bind.truthy() => {
                out.sacrificed.insert(of(bind));
            }
            "chooseNumber" if bind.truthy() => {
                out.chosen.insert(of(bind));
            }
            "dealDamage" if node.get("bindDealtAs").truthy() && !node.get("amount").is_null() => {
                out.dealt
                    .insert(of(node.get("bindDealtAs")), node.get("amount").clone());
            }
            "loseLife" if bind.truthy() && !node.get("amount").is_null() => {
                out.dealt.insert(of(bind), node.get("amount").clone()); // "you gain life equal to the life lost"
            }
            "bind"
                if node.get("id").truthy() && BOUND_COUNTS.contains(&node.get("value").kind()) =>
            {
                out.values
                    .insert(of(node.get("id")), node.get("value").clone());
            }
            _ => {}
        }
    }
    out
}

/// "The amount of mana spent to cast it", all of it (CR 601.2h): the source's own cast.
pub fn counts_mana_spent(quantity: &Ir) -> bool {
    quantity.kind() == "manaSpentToCast"
        && quantity.get("spell").kind() == "self"
        && quantity
            .entries()
            .iter()
            .all(|(key, _)| matches!(key.as_str(), "kind" | "spell"))
}

pub fn paid_x(definition: &Ir) -> bool {
    definition
        .get("rules")
        .items()
        .iter()
        .any(|rule| rule.kind() == "activatedAbility" && read::x_in_costs(rule) != 0)
}

pub fn worked_out(kind: Sym, left: Expr, right: Expr) -> Option<Expr> {
    if kind == "multiply" {
        let (by, counted) = match left.constant() {
            Some(by) => (by, right),
            None => (right.constant()?, left),
        };
        if by < 0.0 {
            return None;
        }
        return match counted.node() {
            Node::Least(a, b) => Some(least(
                worked_out(kind, constant(by), *a)?,
                worked_out(kind, constant(by), *b)?,
            )),
            Node::Lin(held) => Some(lin(
                by * held.constant,
                held.terms.iter().map(|t| Term {
                    coef: by * t.coef,
                    ..*t
                }),
                by * held.floor,
            )),
            Node::Unless(..) => None,
        };
    }
    let (left, right) = (left.as_lin()?, right.as_lin()?);
    let sign = if kind == "subtract" { -1.0 } else { 1.0 };
    Some(lin(
        left.constant + sign * right.constant,
        left.terms
            .iter()
            .copied()
            .chain(right.terms.iter().map(|t| Term {
                coef: sign * t.coef,
                ..*t
            })),
        0.0,
    ))
}

pub fn token_extra(weight: Expr) -> bool {
    matches!(weight.node(), Node::Least(_, b) if b.as_lin().is_some_and(|b| b.terms.iter().any(|t| t.place.starts_with(TOKEN_TIMES))))
}

pub fn counters_entered_with(definition: &Ir, sizes: bool) -> Vec<(Sym, f64)> {
    let mut out = Vec::new();
    for rule in definition.get("rules").items() {
        let event = rule.get("event");
        if rule.kind() != "replacementEffect"
            || event.kind() != "wouldEnterBattlefield"
            || event.get("object").kind() != "self"
            || rule.get("condition").truthy()
        {
            continue;
        }
        for effect in rule.get("replacement").items() {
            let counter = effect.get("counter");
            let kept = if sizes {
                matches!(counter.text(), "+1/+1" | "-1/-1")
            } else {
                !own_counter_elsewhere(counter.text())
            };
            if effect.kind() == "putEnteringCounters"
                && kept
                && effect.get("count").kind() == "integer"
            {
                out.push((
                    counter.py_str().into(),
                    read::number(effect.get("count").get("value")),
                ));
            }
        }
    }
    out
}

/// The sum of the tokens of `places`, plus `held` (`Lin(held, ((1.0, p, False), ...), floor=0.0)`).
pub fn counted(held: f64, places: impl IntoIterator<Item = Sym>) -> Expr {
    lin(held, places.into_iter().map(|p| (1.0, p, false)), 0.0)
}

/// What a "destroy each" reaches (`each_destroyed`): the sides, the filter, the mode it belongs to, and the condition it is
/// behind (whether it must hold, and its rule's index).
pub type EachDestroyed = (Vec<Sym>, Ir, Option<Sym>, Option<(Ir, bool, i64)>);

/// `petri_build_core.py:322`
#[derive(Default)]
pub struct Builder {
    /// The protections one creature may be given, each set of them written as a kind of its own: the whole net, for the
    /// proof of the short one. None: one model kind for all of them (`shields`).
    pub written: Option<usize>,
    /// A sacrifice made as an ability resolves and the trigger that follows it, in one move for each pair of choices: the
    /// product, for the proof of the two moves (`reflexes`).
    pub together: bool,
    /// The abilities in two moves: what the first one leaves owed, whose, of which card.
    pub reflexes: Vec<(Sym, Sym, Sym)>,
    /// The enter triggers owed by a cast (`enters_then_aims`).
    pub entered: Vec<Sym>,
    pub etb: Map<Sym, Vec<Entry>>,
    pub etb_if: Map<Sym, Vec<(Entry, (Sym, f64))>>,
    pub untapped_lands: Set<Sym>,
    pub target_bases: Map<Sym, Arc<Transition>>,
    /// The moves of `target_bases` whose base is an object of its own in Python, not the net's move of that id
    /// (`derive_target_base`; a move remade under the same id before it was listed): one number per object.
    pub own_bases: Map<Sym, u32>,
    /// The bases `expand_targets` made, until their moves are listed (`settle_bases`).
    pub fresh_bases: Vec<Sym>,
    pub holdable: Set<(Sym, Sym, i64)>,
    pub enter_targets: Set<Sym>,
    pub definitions: Map<Sym, Map<Sym, Ir>>,
    pub pieces: Map<Sym, Set<Sym>>,
    pub token_kinds: Map<(Sym, Sym), Sym>,
    pub adventures: Map<Sym, Map<Sym, Sym>>,
    pub faces: Map<Sym, Map<Sym, Sym>>,
    /// Per pending sweep place, its filter.
    pub sweep_filters: Map<Sym, Ir>,
    pub swept_kinds: Vec<(Sym, Sym)>,
    pub smaller_cant_block: Set<(Sym, Sym)>,
    /// `side:symbol`: the `lasting:` places that keep that player's unspent mana of this symbol while they hold (`mana_kept`).
    pub mana_keepers: Map<Sym, Vec<Sym>>,
    /// What creatures can't attack, or can't block which others, while a permanent is there (`combat_rules`).
    pub combat_rules: Vec<super::statics::CombatRule>,
    pub shrunk: Set<(Sym, Sym)>,
    pub own_shrinks: Set<(Sym, Sym)>,
    pub zero_dies_done: Set<(Sym, Sym)>,
    pub only_mode: Option<(Sym, Set<Sym>)>,
    /// The X of a spell whose mana cost is not paid (CR 107.3b): what its alternative cost says, else 0.
    pub fixed_x: Option<i64>,
    pub kicked: bool,
    pub cast_filters: Map<Sym, Ir>,
    pub target_cast_triggers: Vec<(Sym, Sym, Vec<Sym>, Ir, Ir)>,
    pub stack_copies: Map<Sym, (Sym, Sym, Ir, bool)>,
    pub dies_returns: Map<(Sym, Sym), Vec<(Sym, bool)>>,
    pub each_destroys: Map<Sym, EachDestroyed>,
    pub ready_etb: Map<Sym, Vec<(i64, Entry, bool)>>,
    pub given_waits: Vec<Guard>,
    /// What lets cards of the graveyard be cast (`flashReq:side:card:path`): whose, the cards it may name, all of them, the
    /// mark they get (`flashback_targets`).
    pub flash_requests: Map<Sym, (Sym, Ir, bool, Sym)>,
    /// The cards with suspend (side, card), and the time counters they are exiled with (`suspend`).
    pub suspended: Map<(Sym, Sym), i64>,
    pub offered: Map<Sym, (Sym, Sym, Ir, i64)>,
    pub gives: Map<Sym, (Sym, Sym, crate::cards::readers::Give)>,
    pub nth_draws: Map<Sym, (Sym, i64)>,
    pub nth_casts: Map<Sym, (Sym, i64)>,
    pub free_when: Vec<(Sym, Sym, Sym, Ir)>,
    pub cast_origins: Map<Sym, (bool, Sym)>,
    pub graveyard_etb: Map<Sym, Vec<(i64, Entry, bool)>>,
    pub arrivals: Vec<Ir>,
    pub untapped_entries: Vec<(Sym, Sym, i64)>,
    pub counted_draws: Set<Sym>,
    pub more_drawn: Vec<(Sym, Sym, f64, f64)>,
    pub targeted: Vec<(Sym, Sym, Sym, Ir)>,
    pub finders: Map<Sym, Sym>,
    pub owed_picks: Map<Sym, (Ir, Sym, Sym, Sym)>,
    pub untargetable: Vec<(Sym, Sym, Ir, Option<Sym>, bool)>,
    pub lent: Map<Sym, Map<Sym, Vec<Sym>>>,
    pub lent_by: Map<(Sym, Sym), Sym>,
    pub aura_lent: Map<(Sym, Sym), Vec<(Sym, Sym)>>,
    /// The mana abilities static abilities give to permanents (`granted_mana`).
    pub mana_grants: Vec<crate::build::granted_mana::ManaGrant>,
    pub enchanted_lands: Map<(Sym, Sym), Sym>,
    pub borrowed: Map<Sym, Set<Sym>>,
    pub returned_as: Map<Sym, Map<Sym, Sym>>,
    pub recasts: Map<Sym, (Sym, Sym, Sym)>,
    pub face: Map<(Sym, Sym), (Sym, Expr)>,
    pub fuse_choices: Set<Sym>,
    pub edges: Map<Sym, Vec<Ir>>,
    pub listeners: Map<Sym, Vec<(Sym, Sym, Sym)>>,
    pub enter_suppressions: Vec<(Sym, Sym, Sym, Sym, Ir)>,
    pub given_up_if: Map<Sym, (Sym, Ir)>,
    pub abilities_lost: Set<Sym>,
    pub putting: Map<usize, (Ir, bool)>,
    pub quiet: bool,
    pub digs: Map<Sym, crate::cards::readers::Dig>,
    pub hunts: Map<Sym, (Sym, Ir)>,
    pub until_links: Set<Sym>,
    pub presence_guards: Vec<(Guard, Sym, Sym, bool)>,
    pub count_guards: Vec<(Guard, Sym, Sym, f64)>,
    pub tally_guards: Vec<(Guard, Sym, Option<Sym>, Ir, f64)>,
    pub departed_arcs: Map<Sym, Vec<(Sym, Ir, Vec<(Sym, Expr)>)>>,
    /// The arcs of an ability that its costs make, among those of `effect_arcs`: a card discarded, exiled or milled.
    pub cost_arcs: Map<Sym, Paid>,
    pub event_arcs: Map<Sym, Vec<(Sym, (Sym, Expr))>>,
    pub damage_triggers: Vec<(Sym, Sym, Sym, Ir)>,
    pub enter_listeners: Map<Sym, Vec<(Sym, Sym, Sym, Ir)>>,
    pub per_kind: Set<Sym>,
    pub from_graveyard: Set<Sym>,
    pub filtered: Set<Sym>,
    pub graveyard_entries: Vec<(Sym, Sym, i64, Sym, Ir, bool)>,
    pub event_amounts: Map<Sym, Sym>,
    pub not_built: Set<(Sym, Sym, Sym, Sym)>,
    pub keyword_flags: Vec<(Sym, Sym, Sym, Ir, Option<Sym>, Option<Sym>)>,
    pub enter_tapped: Vec<(Sym, Sym, Ir)>,
    pub token_times: Map<Sym, (i64, i64)>,
    pub watchers: Vec<Ir>,
    pub attached_deaths: Vec<(Sym, Sym, Sym)>,
    pub attached_zones: Map<Sym, Set<Sym>>,
    pub card_triggers: Map<Sym, super::abilities::CardTrigger>,
    pub installed: Map<Sym, Ir>,
    pub only_path: Option<Sym>,
    pub saga_chapters: Map<(Sym, Sym), Vec<(i64, Sym)>>,
    pub delayed_exiles: Set<(Sym, Sym, Sym)>,
    pub delayed_returns: Set<(Sym, Sym, Sym)>,
    pub delayed_flickers: Map<Sym, (Sym, Sym, Sym, Option<Sym>, f64)>,
    pub graveyard_type_counts: Set<Sym>,
    pub type_thresholds: Set<(Sym, i64)>,
    pub entering: Option<(Sym, Sym)>,
    pub dying: Option<(Sym, Sym)>,
    pub leaving_triggers: Vec<(Sym, Sym, Sym)>,
    /// By place (`edict_place`): what may be sacrificed.
    pub edict_filters: Map<Sym, Ir>,
    pub discard_unless: Map<Sym, (Sym, Expr, Ir)>,
    /// The payments of chosen objects a trigger asks for as it resolves (`toll`).
    pub tolls: Vec<super::tolls::Toll>,
    /// The triggers on its controller's attacks: where each waits, whose it is, the attackers it counts.
    pub attack_triggers: Vec<(Sym, Sym, Ir)>,
    /// The triggers a payment makes, each with the place of what is paid and has not left yet (`toll_paid`).
    pub paid_first: Vec<(Sym, Sym)>,
    /// The triggers a payment makes: where each waits, whose it is, the card.
    /// The keywords the target of the counters being read gains, for a move that gives them to no creature
    /// (`counters_on_kinds`).
    pub ungranted: Vec<Sym>,
    /// Where the creature is that such a move gives them to.
    pub granted: Option<Sym>,
    pub once_paid: Vec<(Sym, Sym, Sym)>,
    pub later: Map<Sym, (Sym, Sym, i64, Sym, Sym, bool)>,
    pub delayed_how: Map<(Sym, Sym, Sym), Sym>,
    pub combat_triggers: Vec<(Sym, Sym, Sym, Sym)>,
    /// "Whenever a Ninja you control deals combat damage to a player": (its trigger place, side, card, which creatures).
    pub combat_watchers: Vec<(Sym, Sym, Sym, Ir)>,
    pub block_triggers: Vec<(Sym, Sym, Sym, (Sym, Ir, bool))>,
    pub statics: Vec<(Sym, Sym, Ir)>,
    pub scope: Option<(Sym, Sym)>,
    /// The counters the ability has put on its own permanent before the effect being read (`counters_put_before`).
    pub put_before: Map<Sym, f64>,
    pub locked: Option<bool>,
    pub highest: Option<i64>,
    pub chosen: Map<Sym, f64>,
    /// The X a spell has when it is cast by exiling a card whose mana value it is; None when X is paid.
    pub pitched_x: Option<Vec<i64>>,
    /// Per ability (side, card, rule) that makes a chosen permanent a creature: per permanent card it may choose (side, card)
    /// the kind it becomes, None when it has no toughness (`targets_animated`).
    pub animating: Map<(Sym, Sym, i64), Map<(Sym, Sym), Option<Sym>>>,
    pub grant_pump: bool,
    pub bare_pumps: Set<Sym>,
    pub convoke_colors: Map<Sym, Set<Sym>>,
    /// The sides with a waterbend cost (`waterbend_taps`).
    pub waterbends: Set<Sym>,
    pub spent_counters: Set<Sym>,
    pub unless_escaped: Set<(Sym, Sym, i64)>,
    pub player_arcs: Map<Sym, Map<Sym, Map<Sym, Vec<(Sym, Expr)>>>>,
    pub copy_arcs: Vec<(Sym, Expr)>,
    pub named_effects: Map<(Sym, Sym), Vec<crate::build::names::NamedEffect>>,
    pub named_moves: Map<(Sym, Sym), Map<Sym, Set<Sym>>>,
    /// The kind a creature leaves and the one it goes to as an Aura falls off it: one creature, though neither kind is in the
    /// lineage of the other (`same_object_moved`).
    pub shed_kinds: Set<((Sym, Sym), (Sym, Sym))>,
    pub reducers: Map<Sym, Vec<(Ir, (f64, Sym, bool))>>,
    pub bans: Vec<(Sym, Sym, Sym, Ir)>,
    /// What counts its source in play, its player, and the static that gives permanents a card type.
    pub given_types: Vec<(Sym, Sym, Ir)>,
    /// The statics that change what a land tapped for mana makes: the marker of their source, the modifier (`land_mana_replaced`).
    pub land_mana: Vec<(Sym, Ir)>,
    /// Per `perCast:` place: the spells it counts, and the marker of its source (`taxes_per_spell`).
    pub taxed_per_cast: Map<Sym, (Sym, Sym)>,
    pub holds: Vec<(Sym, Sym, Sym, Sym, i64, Ir)>,
    pub flash: Map<Sym, Vec<(Ir, Sym)>>,
    /// Per side and card, what its effects let happen, or forbid, for a time: (path of the effect, the place it fills).
    pub lasting: Map<(Sym, Sym), Vec<(Sym, Sym)>>,
    pub prohibited: Map<Sym, Vec<Sym>>,
    pub attached_prohibitions: Vec<(Sym, Sym)>,
    pub attack_filters: Map<Sym, Ir>,
    pub attack_taxes: Map<Sym, Vec<(f64, Sym)>>,
    pub permissions: Map<Sym, Sym>,
    pub attached: Map<Sym, Ir>,
    pub life_gain_plus: Vec<(Sym, Sym, Sym, f64)>,
    pub anthem_others: Vec<(Sym, Sym, f64, f64, Vec<Sym>)>,
    pub attach_arcs:
        Map<(Sym, Sym), Vec<(Sym, Vec<(Sym, Expr)>, Vec<(Sym, Expr)>, Vec<(Sym, Expr)>)>>,
    pub activation_conditions: Vec<(Sym, Sym, i64, Ir)>,
    pub count_filters: Map<Sym, (Vec<Sym>, Ir)>,
    pub count_bonuses_of: Vec<(Sym, Sym, Sym, Sym, f64, f64)>,
    pub gy_exile: Set<Sym>,
    /// Per side, what an effect lets its player play from their graveyard for a time: the zone's modifier, what it accepts,
    /// the place that holds while it lasts (`reads_lasting`).
    pub yard_ways: Map<Sym, Vec<(Sym, Ir, Sym)>>,
    /// While the casts from the graveyard of a cast from the hand are made (`cast`).
    pub in_yard: bool,
    pub gated_grants: Vec<(Sym, Sym, Vec<Sym>, (Guard, Guard))>,
    pub counter_plus: Map<Sym, f64>,
    pub branches: Map<Sym, bool>,
    pub cost_sacrifice: Option<(Ir,)>,
    pub entry_paid: Option<Sym>,
    pub legends: Vec<crate::build::legends::Legend>,
    pub legend_swaps: Map<Sym, (Vec<Sym>, Sym)>,
    pub legend_plain: Map<Sym, (Sym, Sym)>,
    pub legend_choices: Map<Sym, (Sym, Option<Sym>)>,
    /// The arrivals of a copy (`legendIn:`) that an earlier build of the same net saw (`legend_rule`).
    pub legend_marks: Set<Sym>,
    /// The arrivals this build wrote no move for, and those of them that a later stage turned out to make.
    pub legend_skipped: Set<Sym>,
    pub legend_missed: Set<Sym>,
    pub seed_kinds: Map<(Sym, Sym), crate::Kind>,
    pub known_depth: usize,
    pub main: Map<Sym, Vec<Ir>>,
    pub wished: Map<Sym, Map<Sym, i64>>,
    pub decks: Map<Sym, Vec<Ir>>,
    pub backs: Map<Sym, Map<Sym, Ir>>,
    pub graph: Ir,
    pub counts: Map<Sym, Map<Sym, i64>>,
    pub net: PetriNet,
    pub searches_matter: bool,
    pub ability_counters: Set<(Sym, Sym)>,
    pub base_kinds: Set<(Sym, Sym)>,
    /// The tickets given to the guards filled at the end of the build (`late`).
    pub tickets: u32,
    /// The mana added at each main phase, once a turn: its place, whose, the copies left to do it (`step_mana`).
    pub main_phases: Vec<(Sym, Sym, Expr)>,
    // lot B
    /// `_attach_payoff`, once read.
    pub payoff: Map<Sym, bool>,
    /// The card being read, and the rule of it (-1: the whole card), for what is said unread meanwhile (`said`).
    pub reading: Option<(Sym, i64)>,
    /// What was said unread of a card, `key@rules[i]`: `PetriNet.unread`.
    pub unread_parts: Vec<(Sym, Sym)>,
}

impl Builder {
    pub fn new(
        deck_a: &[Ir],
        deck_b: &[Ir],
        zero_test_library: bool,
        seed_kinds: Option<&Map<(Sym, Sym), Kind>>,
        known_depth: usize,
        graph: Option<&Ir>,
    ) -> Self {
        let mut b = Self {
            seed_kinds: seed_kinds.cloned().unwrap_or_default(),
            known_depth: known_depth.max(KNOWN_DEPTH).min(KNOWN_DEPTH_CAP),
            ..Self::default()
        };
        let sides = [Sym::from("me"), Sym::from("opponent")];
        let decks = [deck_a, deck_b];
        let mut in_play: Map<Sym, Vec<Ir>> = Map::default();
        for (side, deck) in sides.into_iter().zip(decks) {
            // a token given with the lists (one in play): a kind of its own, in no library
            let (tokens, main): (Vec<Ir>, Vec<Ir>) = read::main_deck(deck)
                .into_iter()
                .partition(|d| d.get("isToken").truthy());
            let wished = read::wished(deck);
            let mut copies: Map<Sym, i64> = Map::default();
            let known: Set<Sym> = main.iter().map(name_of).collect();
            let mut more: Map<Sym, Ir> = Map::default();
            for d in &wished {
                count(&mut copies, name_of(d));
                if !known.contains(&name_of(d)) {
                    more.insert(name_of(d), d.clone());
                }
            }
            let cards: Vec<Ir> = main.iter().cloned().chain(more.into_values()).collect();
            // a transforming card (CR 712) is its front face; its back face is a kind of its own, made below
            b.backs.insert(
                side,
                cards
                    .iter()
                    .filter_map(|d| back_face(d).map(|back| (name_of(d), back)))
                    .collect(),
            );
            let cards: Vec<Ir> = cards.iter().map(front_face).collect();
            b.definitions.insert(
                side,
                cards.iter().map(|d| (name_of(d), d.clone())).collect(),
            );
            in_play.insert(side, tokens);
            b.main.insert(side, main);
            b.wished.insert(side, copies);
            b.decks.insert(side, cards);
            b.pieces.insert(side, Set::default());
            b.adventures.insert(side, Map::default());
            b.faces.insert(side, Map::default());
            b.lent.insert(side, Map::default());
            b.borrowed.insert(side, Set::default());
            b.returned_as.insert(side, Map::default());
        }
        let decks = b.decks.clone();
        // the predefined tokens the cards make (a Clue, a Treasure): walked like a card, in no list
        let own = |controller: &Ir| {
            controller.kind() == "controllerOf" && controller.get("object").kind() == "self"
        };
        for (side, deck) in &decks {
            for definition in deck {
                for (token, controller) in named_tokens(definition.get("rules")) {
                    for owner in if own(&controller) {
                        vec![*side]
                    } else {
                        sides.to_vec()
                    } {
                        if let Some(piece) = game_piece(token).filter(|_| !b.defines(owner, token))
                        {
                            b.piece(owner, token, piece);
                        }
                    }
                }
            }
        }
        // the tokens a card describes inline: a kind named as the Engine names it
        for (side, deck) in &decks {
            for definition in deck {
                for (token, controller, spec) in inline_tokens(definition.get("rules")) {
                    let name = name_of(&token);
                    let owner = if !controller.is_map() || own(&controller) {
                        *side
                    } else {
                        other(*side)
                    };
                    match b.definitions[&owner].get(&name) {
                        None => b.piece(owner, name, token),
                        Some(known) if *known != token => continue,
                        Some(_) => {}
                    }
                    b.token_kinds.insert((owner, read::token_key(&spec)), name);
                }
            }
        }
        // a card put there face down: a creature of its own, whatever card it is
        for (side, deck) in &decks {
            let hidden = deck.iter().find_map(|d| face_down_card(d.get("rules")));
            if let Some(hidden) = hidden {
                b.piece(*side, FACE_DOWN.into(), hidden);
            }
        }
        // tokens given in play: a kind of their own, unless a card makes a token of that name
        for side in sides {
            for token in &in_play[&side] {
                let name = name_of(token);
                if !name.is_empty() && !b.defines(side, name) {
                    b.piece(side, name, token.clone());
                }
            }
        }
        // an Adventure (CR 715), each face of a split card or of a modal double-faced one (CR 709, 712), and a
        // fused spell (CR 702.102): spells of their own, walked like cards, cast from the hand as the card
        for (side, deck) in &decks {
            for definition in deck {
                let card: Sym = definition.get("name").py_str().into();
                for face in read::split_faces(definition) {
                    let name: Sym = face.get("name").py_str().into();
                    if !b.defines(*side, name) {
                        let shown = Ir::map(
                            ["name", "typeLine", "manaCost", "power", "toughness"]
                                .map(|key| (key, face.get(key))),
                        );
                        b.define(
                            *side,
                            name,
                            shown
                                .with("rules", Ir::list(face.get("rules").items().iter().cloned())),
                        );
                        b.faces[side].insert(name, card);
                    }
                }
                if let Some(fused) =
                    fused_definition(definition).filter(|f| !b.defines(*side, name_of(f)))
                {
                    b.faces[side].insert(name_of(&fused), card);
                    b.define(*side, name_of(&fused), fused);
                }
                for rule in definition.get("rules").items() {
                    let spell = rule.get("spell");
                    if rule.kind() != "adventureSpell" || !spell.get("name").truthy() {
                        continue;
                    }
                    let adventure: Sym = spell.get("name").py_str().into();
                    if b.defines(*side, adventure) {
                        continue;
                    }
                    let (line, cost) = (Ir::from("Sorcery — Adventure"), Ir::from(""));
                    b.define(*side, adventure, ir!({
                        "name": adventure, "typeLine": spell.get("typeLine").or(&line), "manaCost": spell.get("manaCost").or(&cost),
                        "rules": Ir::list(spell.get("rules").items().iter().cloned())
                    }));
                    b.adventures[side].insert(adventure, card);
                    b.faces[side].insert(adventure, card);
                    // the card itself is its front face (the creature): its type line and cost
                    b.define(
                        *side,
                        card,
                        definition
                            .with("typeLine", front(definition.get("typeLine")))
                            .with("manaCost", front(definition.get("manaCost"))),
                    );
                }
            }
        }
        let piece = |name: Sym, ability: Ir| ir!({"name": name, "typeLine": "Ability", "manaCost": "", "rules": Ir::list([ability])});
        // an activated ability a spell grants a creature until end of turn: a piece of its own (`Card:granted:n`)
        for (side, deck) in &decks {
            for definition in deck {
                for (ability, holders) in granted_abilities(definition) {
                    let mut holders: Vec<Sym> = holders
                        .iter()
                        .map(|h| if *h == "own" { *side } else { other(*side) })
                        .collect();
                    holders.sort_unstable();
                    for holder in holders {
                        let name: Sym = definition.get("name").py_str().into();
                        let held = b.lent[&holder].entry(name).or_default();
                        let lent = sym!("{name}:granted:{}", held.len());
                        held.push(lent);
                        b.lent_by.insert((holder, name), *side);
                        b.piece(holder, lent, piece(lent, ability.clone()));
                    }
                }
            }
        }
        // an activated ability an Aura grants the creature it enchants (CR 613.1f): a piece of each side
        for (side, deck) in &decks {
            for definition in deck {
                let name = name_of(definition);
                if b.aura_lent.contains_key(&(*side, name))
                    || !str_or(definition.get("typeLine")).contains("Aura")
                {
                    continue;
                }
                for ability in aura_granted_abilities(definition) {
                    let index = b.aura_lent.get(&(*side, name)).map_or(0, Vec::len) / sides.len();
                    for q in sides {
                        let lent = sym!("{name}:aura:{index}");
                        b.definitions[&q]
                            .entry(lent)
                            .or_insert_with(|| piece(lent, ability.clone()));
                        b.pieces[&q].insert(lent);
                        b.aura_lent
                            .entry((*side, name))
                            .or_default()
                            .push((q, lent));
                    }
                }
            }
        }
        // the other side's creatures a side's cards can take control of: walked as that side's too
        for (side, deck) in &decks {
            if !deck.iter().any(|d| {
                d.get("rules")
                    .walk()
                    .iter()
                    .any(|n| n.kind() == "gainControlPermanent")
            }) {
                continue;
            }
            for theirs in &decks[&other(*side)] {
                let name = name_of(theirs);
                if read::is_type(theirs, "Creature".into())
                    && !name.is_empty()
                    && !b.defines(*side, name)
                {
                    b.piece(*side, name, theirs.clone());
                    b.borrowed[side].insert(name);
                }
            }
        }
        // a transforming card's back face (CR 712): a kind of its own with that face's rules
        for side in sides {
            for back in b.backs[&side].clone().into_values() {
                if !b.defines(side, name_of(&back)) {
                    b.piece(side, name_of(&back), back);
                }
            }
        }
        // a card that comes back as no creature (`returned_types`): a permanent of its own, in no list
        for (side, deck) in &decks {
            for definition in deck {
                let name = name_of(definition);
                let rules = definition.get("rules").items();
                let back = sym!("{name}{RETURNED_AS}");
                let Some(types) = rules
                    .iter()
                    .find_map(read::returned_types)
                    .filter(|_| !b.defines(*side, back))
                else {
                    continue;
                };
                let types: Vec<&str> = types.iter().map(|t| t.as_str()).collect();
                let kept: Vec<Ir> = rules
                    .iter()
                    .filter(|r| read::returned_types(r).is_none() && r.kind() != "keywordAbility")
                    .cloned()
                    .collect();
                b.piece(
                    *side,
                    back,
                    definition
                        .without(&["power", "toughness"])
                        .with("name", back)
                        .with("typeLine", types.join(" "))
                        .with("manaCost", "")
                        .with("rules", kept),
                );
                b.returned_as[side].insert(back, name);
            }
        }
        // a card cast for its impending cost (CR 702.176): a permanent of its own for each number of time counters left
        for (side, deck) in &decks {
            for definition in deck {
                let name = name_of(definition);
                let Some((_, counters)) = read::impending(definition) else {
                    continue;
                };
                for n in 1..=counters {
                    let waiting = read::impending_name(name, n);
                    if !b.defines(*side, waiting) {
                        let whole = n == counters;
                        b.piece(
                            *side,
                            waiting,
                            read::impending_definition(definition, n, whole),
                        );
                        b.returned_as[side].insert(waiting, name);
                    }
                }
            }
        }
        // a mana ability a static ability gives to permanents (CR 604.1): a piece of the player whose permanents have it
        let cards = sides.map(|side| (side, b.sorted_definitions(side)));
        let (grants, given) = crate::build::granted_mana::mana_grants(&cards);
        b.mana_grants = grants;
        for (holder, name, ability) in given {
            b.piece(holder, name, piece(name, ability));
        }
        b.graph = match graph {
            Some(graph) => graph.clone(), // (an earlier pass's: the same lists)
            None => {
                let walked = |side: Sym, deck: &[Ir]| -> Vec<Ir> {
                    let added = b.decks[&side][b.main[&side].len()..]
                        .iter()
                        .map(|d| d.with("isSideboard", false).with("section", "main"));
                    let mut names: Vec<Sym> = b.pieces[&side]
                        .iter()
                        .chain(b.faces[&side].keys())
                        .copied()
                        .collect::<Set<Sym>>()
                        .into_iter()
                        .collect();
                    names.sort_unstable();
                    deck.iter()
                        .cloned()
                        .chain(added)
                        .chain(names.iter().map(|t| b.definitions[&side][t].clone()))
                        .collect()
                };
                build_effect_graph(&walked(sides[0], deck_a), &walked(sides[1], deck_b))
            }
        };
        for (side, deck) in &b.main {
            let mut held: Map<Sym, i64> = Map::default();
            deck.iter().for_each(|d| count(&mut held, name_of(d)));
            b.counts.insert(*side, held);
        }
        b.net = rules_net(&sides, Some(&b.counts), zero_test_library);
        for edge in b.graph.get("edges").items() {
            if let Some(end) = ["from", "to", "via"]
                .iter()
                .filter_map(|k| edge.get(k).sym())
                .find(|e| e.starts_with("ability:"))
            {
                b.edges.entry(end).or_default().push(edge.clone());
            }
        }
        b.searches_matter = b.definitions.values().flat_map(Map::values).any(|d| {
            cast_profile(d)
                .get("alternativeCosts")
                .items()
                .iter()
                .any(|alt| {
                    read::event_cost(alt.get("when"), sides[1])
                        == Some(("searched:opponent".into(), 1.0))
                })
        });
        for side in sides {
            for (name, d) in &b.definitions[&side] {
                if read::counters_abilities(d) {
                    b.ability_counters.insert((side, *name));
                }
            }
        }
        b
    }

    /// `name in self.definitions[side]`.
    pub fn defines(&self, side: Sym, name: Sym) -> bool {
        self.definitions
            .get(&side)
            .is_some_and(|d| d.contains_key(&name))
    }
    /// `self.definitions.get(side, {}).get(name)`.
    pub fn defined(&self, side: Sym, name: Sym) -> Option<&Ir> {
        self.definitions.get(&side)?.get(&name)
    }
    /// `sorted(self.definitions.get(side, {}).items())`.
    pub fn sorted_definitions(&self, side: Sym) -> Vec<(Sym, Ir)> {
        let mut out: Vec<(Sym, Ir)> = self
            .definitions
            .get(&side)
            .into_iter()
            .flatten()
            .map(|(name, d)| (*name, d.clone()))
            .collect();
        out.sort_by_key(|(name, _)| *name);
        out
    }
    fn define(&mut self, side: Sym, name: Sym, definition: Ir) {
        self.definitions
            .entry(side)
            .or_default()
            .insert(name, definition);
    }
    /// A definition walked like a card's but in no list (`self.pieces`).
    fn piece(&mut self, side: Sym, name: Sym, definition: Ir) {
        self.define(side, name, definition);
        self.pieces.entry(side).or_default().insert(name);
    }
    /// The kinds of the net in the order of their (side, name).
    pub fn sorted_kinds(&self) -> Vec<((Sym, Sym), Kind)> {
        let mut out: Vec<((Sym, Sym), Kind)> = self
            .net
            .kinds
            .iter()
            .map(|(key, info)| (*key, info.clone()))
            .collect();
        out.sort_by_key(|(key, _)| *key);
        out
    }
    /// `sorted(self.net.places)`.
    pub fn sorted_places(&self) -> Vec<Sym> {
        self.net.places_from("")
    }
    /// A guard whose right side is read again at the end of the build (`late_guards`), with its ticket.
    pub fn late(&mut self, guard: Guard) -> Guard {
        self.tickets += 1;
        Guard {
            late: Some(self.tickets),
            ..guard
        }
    }
    /// The end of `NetBuilder.build`'s passes: the right side of every guard given a ticket, for `net.settle_guards`.
    pub fn late_guards(&self) -> FxHashMap<u32, Expr> {
        let mut out = FxHashMap::default();
        for (guard, side, card, present) in &self.presence_guards {
            out.extend(
                guard
                    .late
                    .map(|ticket| (ticket, self.presence_rhs(*side, *card, *present))),
            );
        }
        for (guard, side, kind, n) in &self.count_guards {
            // its creatures in play, blocked attackers in their pair places included
            let others = in_play_places(&self.net, *side, *kind)
                .into_iter()
                .filter(|p| *p != guard.place);
            out.extend(guard.late.map(|ticket| {
                (
                    ticket,
                    lin(*n, others.map(|p| (-1.0, p, false)), -BIG_GUARD),
                )
            }));
        }
        for (guard, side, card, where_, n) in &self.tally_guards {
            out.extend(guard.late.map(|ticket| {
                (
                    ticket,
                    self.tally_rhs(guard.place, *side, *card, where_, *n),
                )
            }));
        }
        out
    }

    pub fn card_places(&mut self, side: Sym, name: Sym) {
        for zone in ["hand", "lib", "bf", "tapped", "new", "gy"] {
            self.net
                .place(sym!("{zone}:{side}:{name}"), "card", Some(side));
        }
        if let Some(copies) = self.wished[&side].get(&name).copied().filter(|n| *n != 0) {
            let place = self.net.place_as(
                sym!("side:{side}:{name}"),
                "card",
                Some(side),
                "outside the game",
                true,
            );
            self.net.wished.insert(place, copies as f64);
        }
    }
    /// Per card type, the places of the cards of `side`'s deck that have it, in the graveyard.
    pub fn graveyard_cards_by_type(&mut self, side: Sym) -> Map<Sym, Vec<Sym>> {
        let mut found: Map<Sym, Vec<Sym>> = Map::default();
        for (name, definition) in self.sorted_definitions(side) {
            if self.is_piece(side, name)
                || self
                    .faces
                    .get(&side)
                    .is_some_and(|held| held.contains_key(&name))
                || definition.get("isToken").truthy()
            {
                continue;
            }
            let mut types: Vec<Sym> = card_types(&definition).into_iter().collect();
            types.sort();
            for card_type in types {
                let place = self.net.place(sym!("gy:{side}:{name}"), "card", Some(side));
                found.entry(card_type).or_default().push(place);
            }
        }
        found
    }
    pub fn graveyard_types_of(&mut self, quantity: &Ir, side: Sym) -> Option<Sym> {
        let zone = quantity.get("zone");
        if !zone.truthy()
            || quantity.kind() != "countDistinctCardTypes"
            || quantity.get("where").truthy()
        {
            return None;
        }
        let player = zone.get("player").or(quantity.get("player")).kind();
        let q: Sym = match zone.kind() {
            "anyGraveyard" => "any".into(),
            "graveyard" => match player {
                "controllerOf" | "you" => side,
                "opponentsOf" | "opponent" => other(side),
                _ => return None,
            },
            _ => return None,
        };
        self.graveyard_type_counts.insert(q);
        Some(self.net.place_as(
            sym!("gyTypes:{q}"),
            "rule",
            (q != "any").then_some(q),
            "",
            false,
        ))
    }
    pub fn quantity(&mut self, quantity: &Ir, side: Sym) -> Expr {
        if !quantity.is_map() {
            return constant(1.0);
        }
        let kind = quantity.kind();
        let decided = match kind {
            "boundValue" => quantity.get("id"),
            "decisionResult" => quantity.get("decisionId"),
            _ => &Ir::Null,
        };
        if !decided.is_null()
            && let Some(value) = self.chosen.get(&Sym::from(decided.py_str()))
        {
            return constant(*value);
        }
        if let Some(bound) = self.bound_quantity(quantity, side) {
            return bound;
        }
        if kind == "integer" {
            if let value @ (Ir::Int(_) | Ir::Float(_)) = quantity.get("value") {
                return constant(value.num().unwrap_or(0.0));
            }
            self.said("quantity:integerNotANumber"); // read as 1, like any unknown
            return constant(1.0);
        }
        if let Some(types) = self.graveyard_types_of(quantity, side) {
            return tokens(types, 1.0);
        }
        if matches!(kind, "countPermanents" | "countObjects" | "countCards")
            && let Some(read) = self.objects_counted(quantity, side)
        {
            return read;
        }
        let who = quantity.get("player").kind();
        let mine = matches!(who, "controllerOf" | "you");
        let event = quantity.get("event").text();
        let amount = quantity.get("measure").text() == "amount";
        let where_ = quantity.get("where");
        let of_creatures = || !where_.truthy() || *where_ == creatures();
        if kind == "spellsCastThisTurn" {
            return tokens(sym!("storm:{side}"), 1.0);
        }
        if kind == "devotion" {
            let colors: Vec<Sym> = quantity
                .get("colors")
                .items()
                .iter()
                .map(|c| {
                    let name = c.py_str();
                    let letter = cast_profile::color_letter(&name);
                    if letter.is_empty() {
                        name.into()
                    } else {
                        letter.into()
                    }
                })
                .collect();
            let q = self.player_side(quantity.get("player"), side);
            return self.devotion(q, &colors);
        }
        if matches!(kind, "countOpponentCounters" | "countPlayerCounters")
            && quantity.get("counter").text() == "poison"
        {
            // poison counters on a player (an opponent of `player`, or `player`)
            let whose = if mine { side } else { other(side) };
            return tokens(
                sym!(
                    "poison:{}",
                    if kind == "countOpponentCounters" {
                        other(whose)
                    } else {
                        whose
                    }
                ),
                1.0,
            );
        }
        if kind == "countPlayerCounters" && quantity.get("counter").text() == super::speed::SPEED {
            let whose = if mine { side } else { other(side) };
            let place = sym!("{}:{whose}", super::speed::SPEED);
            return tokens(
                self.net.place_as(place, "counter", Some(whose), "", false),
                1.0,
            );
        }
        if kind == "countEventsThisTurn" && event == "lifeLost" && amount && !where_.truthy() {
            // the life a player lost this turn: what the net counts lost, less what it had lost when the turn started
            let q = if mine {
                Some(side)
            } else if matches!(who, "opponentsOf" | "opponent") {
                Some(other(side))
            } else {
                None
            };
            if let Some(q) = q {
                return lin(
                    0.0,
                    [
                        (1.0, sym!("lifeLost:{q}"), false),
                        (-1.0, sym!("lostAtTurn:{q}"), false),
                    ],
                    0.0,
                );
            }
        }
        if matches!(kind, "lifeGainedThisTurn" | "lifeLostThisTurn")
            && matches!(who, "controllerOf" | "you" | "opponentsOf" | "opponent")
        {
            // what a player gained, or lost, less what they had when the turn started
            let q = self.player_side(quantity.get("player"), side);
            let (measure, before) = if kind == "lifeGainedThisTurn" {
                ("lifeGained", "gainedAtTurn")
            } else {
                ("lifeLost", "lostAtTurn")
            };
            let at_start = self
                .net
                .place_as(sym!("{before}:{q}"), "rule", Some(q), "", false);
            return lin(
                0.0,
                [(1.0, sym!("{measure}:{q}"), false), (-1.0, at_start, false)],
                0.0,
            );
        }
        if kind == "countEventsThisTurn"
            && event == "damageDealt"
            && amount
            && !where_.truthy()
            && matches!(who, "controllerOf" | "opponentsOf")
        {
            // the damage dealt to a player this turn (`damage_dealt`), which is not all the life they lost
            let q = self.player_side(quantity.get("player"), side);
            return tokens(
                self.net
                    .place_as(sym!("damaged:{q}"), "counter", Some(q), "", false),
                1.0,
            );
        }
        if kind == "sumPowers" && of_creatures() {
            // the total power of a side's creatures: each kind's, by how many are in play, and their +1/+1 counters
            let q = self.player_side(quantity.get("player"), side);
            let mut terms = Vec::new();
            for ((s, name), info) in self.sorted_kinds() {
                if s == q && info.power != 0.0 {
                    terms.extend(
                        in_play_places(&self.net, q, name)
                            .into_iter()
                            .map(|place| (info.power, place, false)),
                    );
                }
            }
            terms.extend(
                self.net
                    .places_from(&format!("ctr:{q}:"))
                    .into_iter()
                    .map(|place| (1.0, place, false)),
            );
            return lin(0.0, terms, 0.0);
        }
        if kind == "countEventsThisTurn" && event == "permanentLeftBattlefield" && of_creatures() {
            // the permanents, or the creatures, that left under a player's control this turn (`left_this_turn`)
            let q = self.player_side(quantity.get("player"), side);
            let place = if where_.truthy() {
                self.net
                    .place_as(sym!("creaturesLeft:{q}"), "counter", Some(q), "", false)
            } else {
                sym!("leftThisTurn:{q}")
            };
            return tokens(place, 1.0);
        }
        if kind == "countCounters"
            && quantity.get("object").kind() == "self"
            && let Some((owner, name)) = self.scope
        {
            // the counters on the source: none yet as it enters, but those it enters with
            if self.entering == self.scope {
                return constant(0.0);
            }
            let one = sym!("ctr:{owner}:{name}");
            let own = format!("pctr:{owner}:{name}:");
            let counter = str_or(quantity.get("counter"));
            if !counter.is_empty() && !own_counter_elsewhere(&counter) {
                // those of that kind, the ones just put included
                let place = self
                    .net
                    .place(sym!("{own}{counter}"), "counter", Some(owner));
                return lin(
                    self.put_before
                        .get(&Sym::from(&*counter))
                        .copied()
                        .unwrap_or(0.0),
                    [(1.0, place, false)],
                    0.0,
                );
            }
            return counted(
                0.0,
                self.sorted_places()
                    .into_iter()
                    .filter(|p| *p == one || counter.is_empty() && p.starts_with(&own)),
            );
        }
        if matches!(kind, "add" | "subtract" | "multiply") && quantity.get("left").is_map() {
            let (left, right) = (
                self.quantity(quantity.get("left"), side),
                self.quantity(quantity.get("right"), side),
            );
            if let Some(worked) = worked_out(kind.into(), left, right) {
                return worked;
            }
        }
        if let Some(value) = evaluate_quantity(
            quantity,
            self.main.get(&side).map_or(&[], Vec::as_slice),
            None,
        ) {
            return constant(round_to(value, 3));
        }
        self.said(sym!("quantity:{}", quantity.get("kind").py_str()));
        constant(1.0)
    }
    /// The part of `quantity` that counts permanents, objects or cards; None when no branch reads it.
    fn objects_counted(&mut self, quantity: &Ir, side: Sym) -> Option<Expr> {
        let kind = quantity.kind();
        let objects = quantity.get("objects").or(quantity);
        let held = objects.get("zone").or(quantity.get("zone"));
        let zone = held.kind();
        let where_ = objects.get("where").or(quantity.get("where"));
        let controller = quantity.get("player").or(objects.get("controller"));
        if kind == "countPermanents" && where_.repr().contains("'powerOf'") {
            // "a creature with power 7 or more": the kinds that have it as printed
            let q = self.player_side(quantity.get("player"), side);
            let mut found = self.permanent_terms(q, where_, None);
            if found.is_empty() {
                found.push((
                    1.0,
                    self.net
                        .place_as(sym!("none:{side}"), "rule", Some(side), "", false),
                    false,
                ));
            }
            return Some(lin(0.0, found, 0.0));
        }
        if kind == "countPermanents" || zone == "battlefield" {
            if let Some(attached) = self.attached_count(where_) {
                return Some(attached);
            }
            let others =
                quantity.get("excludeSource").truthy() || objects.get("excludeSource").truthy();
            let named = self.named_count(where_, controller, side, others);
            let resource = battlefield_resource(where_);
            let name = if matches!(resource, "lands" | "creatures" | "artifacts") {
                resource
            } else {
                "perms"
            };
            if quantity.get("allPlayers").truthy() {
                // "for each Locus on the battlefield": both sides'
                let theirs = self.named_count(where_, &ir!({"kind": "opponentsOf"}), side, false);
                let mine = self.named_count(where_, &Ir::Null, side, others);
                if let (Some(mine), Some(theirs)) =
                    (mine.and_then(Expr::as_lin), theirs.and_then(Expr::as_lin))
                {
                    return Some(lin(
                        mine.constant,
                        mine.terms.iter().chain(theirs.terms.iter()).copied(),
                        0.0,
                    ));
                }
                return Some(counted(
                    0.0,
                    self.net.players.iter().map(|q| sym!("{name}:{q}")),
                ));
            }
            return Some(named.unwrap_or_else(|| tokens(sym!("{name}:{side}"), 1.0)));
        }
        let short = match zone {
            "hand" => "hand",
            "graveyard" => "gy",
            "library" => "lib",
            "exile" => "exile",
            _ => return None,
        };
        let whose = self.player_side(held.get("player"), side);
        if where_.truthy() && zone != "exile" {
            // those a filter accepts: by name
            let accepted: Vec<Sym> = self
                .sorted_definitions(whose)
                .into_iter()
                .filter(|(_, d)| self.matches(d, where_))
                .map(|(card, _)| card)
                .collect();
            let places: Vec<Sym> = accepted
                .into_iter()
                .map(|card| {
                    self.net
                        .place(sym!("{short}:{whose}:{card}"), "card", Some(whose))
                })
                .collect();
            return Some(counted(0.0, places));
        }
        Some(tokens(sym!("{short}:{whose}"), 1.0))
    }
    pub fn attached_count(&self, where_: &Ir) -> Option<Expr> {
        let (side, name) = self.scope?;
        if !where_
            .walk()
            .iter()
            .any(|n| n.kind() == "attachedTo" && n.get("object").kind() == "self")
        {
            return None;
        }
        let mut kinds: Vec<Sym> = self
            .net
            .kinds
            .iter()
            .filter(|((q, kind), info)| *q == side && card_of(info, *kind) == name)
            .map(|((_, k), _)| *k)
            .collect();
        kinds.sort_unstable();
        let text = where_.json(false);
        let mut owners: Vec<Sym> = self.definitions.keys().copied().collect();
        owners.sort_unstable();
        let mut places = Vec::new();
        for owner in owners {
            for (card, definition) in self.sorted_definitions(owner) {
                let aura = text.contains("\"Aura\"")
                    && str_or(definition.get("typeLine")).contains("Aura");
                let equipment = text.contains("\"Equipment\"")
                    && read::is_type(&definition, "Equipment".into())
                    && owner == side;
                if aura || equipment {
                    places.extend(kinds.iter().map(|kind| {
                        if aura {
                            sym!("enchants:{owner}:{card}:{side}:{kind}")
                        } else {
                            sym!("carry:{owner}:{card}:{kind}")
                        }
                    }));
                }
            }
        }
        Some(counted(0.0, places))
    }
    pub fn player_side(&self, player: &Ir, side: Sym) -> Sym {
        let own = self.scope.map_or(side, |(side, _)| side);
        match player.kind() {
            "controllerOf" | "you" => own,
            "opponentsOf" | "opponent" => other(own),
            _ => side,
        }
    }
    pub fn devotion(&self, side: Sym, colors: &[Sym]) -> Expr {
        let symbols = |d: &Ir| pips(str_or(d.get("manaCost")).into(), colors) as f64;
        let mut terms = Vec::new();
        for (card, definition) in self.sorted_definitions(side) {
            let held = symbols(&definition);
            if held == 0.0 {
                continue;
            }
            let mut kinds: Vec<Sym> = self
                .net
                .kinds
                .iter()
                .filter(|((q, kind), info)| *q == side && card_of(info, *kind) == card)
                .map(|((_, kind), _)| *kind)
                .chain([card])
                .collect();
            kinds.sort_unstable();
            kinds.dedup();
            for kind in kinds {
                terms.extend(
                    BATTLEFIELD_ZONES
                        .iter()
                        .map(|zone| (held, sym!("{zone}:{side}:{kind}"), false)),
                );
            }
        }
        let own = self
            .entering
            .filter(|(s, _)| *s == side)
            .and_then(|(_, card)| self.defined(side, card))
            .map_or(0.0, symbols);
        lin(own, terms, 0.0)
    }
    pub fn named_count(&self, where_: &Ir, player: &Ir, side: Sym, others: bool) -> Option<Expr> {
        if !where_.is_map() || where_.get("kind").is_null() || where_.kind() == "cardTypeContains" {
            return None;
        }
        let q = if matches!(player.kind(), "opponentsOf" | "opponent") {
            other(side)
        } else {
            side
        };
        let mut places = Vec::new();
        for place in self.sorted_places() {
            let (zone, owner, name) = parts_of(place);
            if !BATTLEFIELD_ZONES.contains(&zone) || q != *owner || name.is_empty() {
                continue;
            }
            let name = Sym::from(name);
            let card = self
                .net
                .kinds
                .get(&(q, name))
                .map_or(name, |info| card_of(info, name));
            if self
                .defined(q, card)
                .is_some_and(|d| self.matches(d, where_))
            {
                places.push(place);
            }
        }
        let empty = Ir::empty();
        let there = !others
            && self.entering.is_some_and(|(s, card)| {
                s == q && self.matches(self.defined(q, card).unwrap_or(&empty), where_)
            });
        Some(counted(if there { 1.0 } else { 0.0 }, places))
    }
    pub fn bound_quantity(&mut self, quantity: &Ir, side: Sym) -> Option<Expr> {
        let (owner, name) = self.scope?;
        let scoped = self.defined(owner, name).cloned().unwrap_or_else(Ir::empty);
        let kind = quantity.kind();
        let obj = quantity.get("object");
        let body = matches!(kind, "powerOf" | "toughnessOf");
        let stat = if kind == "powerOf" {
            "power"
        } else {
            "toughness"
        };
        if body && obj.kind() == "sacrificed" {
            let told = quantity.get("stat");
            let stat: Sym = if told.truthy() {
                told.py_str().into()
            } else {
                stat.into()
            };
            let where_ = quantity.get("where");
            if where_.truthy() {
                // nothing unless the creature given up passes the filter ("if it was a Hamster, draw X")
                let place = sym!("bound:{stat}:if:{}", where_.repr());
                self.given_up_if.insert(place, (stat, where_.clone()));
                return Some(tokens(place, 1.0));
            }
            return Some(tokens(sym!("bound:{stat}"), 1.0));
        }
        let decision: Sym = quantity.get("decisionId").py_str().into();
        let id: Sym = quantity.get("id").py_str().into();
        let asked = kind == "decisionResult";
        if asked && decision == X_DECISION && (paid_x(&scoped) || read::spell_x(&scoped)) {
            return Some(tokens(sym!("bound:chosen:{X_DECISION}"), 1.0)); // one value per variant (`chosen_variants`)
        }
        if asked
            && read::EVENT_AMOUNTS
                .iter()
                .any(|(_, held)| decision == *held)
        {
            return Some(tokens(sym!("bound:event:{decision}"), 1.0)); // the trigger's event (`trigger`)
        }
        let bound = bindings(&scoped);
        if asked && let Some(stat) = bound.stats.get(&decision) {
            return Some(tokens(sym!("bound:{stat}"), 1.0));
        }
        if body
            && obj.kind() == "singleBoundObject"
            && bound
                .sacrificed
                .contains(&Sym::from(obj.get("binding").py_str()))
        {
            return Some(tokens(sym!("bound:{stat}"), 1.0));
        }
        if counts_mana_spent(quantity) {
            return Some(tokens(MANA_SPENT.into(), 1.0));
        }
        if kind == "boundValue" {
            if bound.chosen.contains(&id) {
                return Some(tokens(sym!("bound:chosen:{id}"), 1.0)); // one value per variant (`chosen_variants`)
            }
            // "where X is ...": X counted as the effect resolves (CR 107.3, 608.2h)
            if let Some(held) = bound.dealt.get(&id).or_else(|| bound.values.get(&id)) {
                return Some(self.quantity(held, side));
            }
        }
        if (kind == "boundValue" || kind == "powerOf" && obj.kind() == "chosenTarget")
            && read::target_power_life(&scoped)
        {
            return Some(tokens(TARGET_POWER.into(), 1.0)); // one value per target (`expand_targets`)
        }
        if kind == "manaValueOf" && matches!(obj.kind(), "chosenTarget" | "singleBoundObject") {
            return Some(tokens(TARGET_MANA.into(), 1.0)); // one value per target (`target_mana_values`)
        }
        if body && obj.kind() == "self" {
            // the source's own power or toughness: its creature kind's when the net tracks one, else the printed value
            let own: Vec<(Sym, &Kind)> = self
                .net
                .kinds
                .iter()
                .filter(|((q, _), info)| *q == owner && info.card == Some(name))
                .map(|((_, k), info)| (*k, info))
                .collect();
            if !own.is_empty() && self.dying == self.scope {
                // its own leave trigger: the kind that left, one variant each once every kind is known (`leaving_kinds`)
                return Some(tokens(sym!("bound:self:{stat}"), 1.0));
            }
            if let [(kind, info)] = own[..] {
                return Some(if stat == "power" {
                    power_of(owner, kind, info)
                } else {
                    toughness_of(owner, kind, info)
                });
            }
            return scoped.get(stat).py_str().trim().parse().ok().map(constant); // None: none printed, or a star
        }
        None
    }
    pub fn blank_kind(
        &mut self,
        q: Sym,
        kind: Sym,
        info: &Kind,
        colors: Option<Sym>,
        power: Option<f64>,
        toughness: Option<f64>,
    ) -> Sym {
        let root = info.ends_as(kind);
        let (p, t) = (
            power.unwrap_or(info.power),
            toughness.unwrap_or(info.toughness),
        );
        let colors: Option<String> = match (colors, &info.colors_set) {
            (Some(colors), _) => Some(colors.to_string()),
            (None, Some(held)) => {
                Some(WUBRG.chars().filter(|c| held.has(&c.to_string())).collect())
            }
            (None, None) => None,
        };
        let shown = match &colors {
            None => "",
            Some(colors) if colors.is_empty() => "C",
            Some(colors) => colors,
        };
        let name = sym!("{root}+blank:{shown}:{}/{}", fmt_g(p), fmt_g(t));
        let parents = lineage(kind, info);
        if !self.net.kinds.contains_key(&(q, name)) {
            register_kind(&mut self.net, q, name, p, t, [], info.card);
            let made = &mut self.net.kinds_mut()[&(q, name)];
            made.card_copy = info.card_copy;
            made.token = info.token;
            made.parents = parents;
            made.base = Some(root);
            made.blank = true;
            if let Some(colors) = colors {
                made.colors_set = Some(colors.chars().map(|c| Sym::from(c.to_string())).collect());
            }
        } else if name != kind {
            let made = &mut self.net.kinds_mut()[&(q, name)];
            made.parents = joined_parents(
                &made.parents,
                parents.into_iter().filter(|k| *k != name),
                root,
            );
        }
        name
    }
    /// The kind a creature of `kind` is until end of turn once an effect sets its colours to `letters`, or adds them to its
    /// own (CR 105.3, 613.7: the latest one wins). Itself when nothing changes, the kind it was when its colours are again
    /// those it ends the turn with. One name whatever came first: `<card's kind>+coloured:<letters>`, then what else it was
    /// given.
    pub fn coloured_kind(
        &mut self,
        q: Sym,
        kind: Sym,
        info: &Kind,
        letters: &Keywords,
        adds: bool,
    ) -> Sym {
        const COLOURED: &str = "+coloured:";
        let printed = self.printed_colors(q, card_of(info, kind));
        let now = info.colors_set.clone().or_else(|| printed.clone());
        let wanted = match &now {
            Some(now) if adds => now.with(letters.iter()),
            None if adds => {
                self.said("colour:addedToUnknown");
                return kind;
            }
            _ => letters.clone(),
        };
        if now.as_ref() == Some(&wanted) {
            return kind;
        }
        let shown: String = WUBRG
            .chars()
            .filter(|c| wanted.has(&c.to_string()))
            .collect();
        if info.blank {
            let body = (Some(info.power), Some(info.toughness));
            let bare = Kind {
                colors_set: None,
                ..info.clone()
            };
            let given = (printed.as_ref() != Some(&wanted)).then(|| shown.into());
            let made = self.blank_kind(q, kind, &bare, given, body.0, body.1);
            let held = &mut self.net.kinds_mut()[&(q, made)];
            held.may_attack = held.may_attack.or(info.may_attack);
            held.turn_of = held.turn_of.or(info.turn_of);
            return made;
        }
        let ends = info.ends_as(kind);
        let lasting = self
            .net
            .kinds
            .get(&(q, ends))
            .and_then(|info| info.colors_set.clone());
        let set = if lasting.clone().or(printed).as_ref() == Some(&wanted) {
            lasting
        } else {
            Some(wanted)
        };
        let line = lineage(kind, info);
        let root = line[line.len() - 1];
        let body = Body {
            card: info.card,
            token: info.token,
            stolen: kind.starts_with("stolen:"),
            keywords: info.keywords.clone(),
            power: info.power,
            toughness: info.toughness,
            pumped: info.pumped,
            colors_set: set.clone(),
        };
        if let Some(other) = same_kind(&self.net, q, &body) {
            let held = &mut self.net.kinds_mut()[&(q, other)];
            if !held.parents.is_empty() && !line.contains(&other) {
                held.parents = joined_parents(&held.parents, line, root);
            }
            return other;
        }
        // (what it was given, without the colours of an earlier one)
        let given = kind.as_str().strip_prefix(root.as_str()).unwrap_or("");
        let given = given
            .strip_prefix(COLOURED)
            .map_or(given, |rest| rest.find('+').map_or("", |at| &rest[at..]));
        let shown = if shown.is_empty() { "C" } else { &shown };
        let name = register_kind(
            &mut self.net,
            q,
            sym!("{root}{COLOURED}{shown}{given}"),
            info.power,
            info.toughness,
            info.keywords.iter(),
            info.card,
        );
        let made = &mut self.net.kinds_mut()[&(q, name)];
        (made.card_copy, made.token) = (info.card_copy, info.token);
        (made.pumped, made.colors_set) = (info.pumped, set);
        (made.parents, made.base) = (line, Some(ends));
        if info.until.is_none() {
            // (a creature until end of turn: it ends as none. Until a later turn: it ends as that creature)
            (made.animated, made.animators) = (info.animated, info.animators.clone());
        }
        name
    }
    pub fn keyword_derived(&mut self, q: Sym, kind: Sym, info: &Kind, keyword: Sym) -> Sym {
        let shields = self.written.is_none() && keyword.starts_with(PROTECTION);
        if shields && is_model(info) {
            return kind;
        }
        let keyword = if shields { ANY.into() } else { keyword };
        let derived = derive_kind(
            &mut self.net,
            q,
            kind,
            &[keyword],
            info.power,
            info.toughness,
        );
        self.net.kinds_mut()[&(q, derived)]
            .base
            .get_or_insert(info.ends_as(kind));
        derived
    }
    pub fn count_guard(&mut self, side: Sym, kind: Sym, op: Op, n: f64) -> Guard {
        let others = IN_PLAY_ZONES
            .iter()
            .filter(|z| **z != "bf")
            .map(|zone| (-1.0, sym!("{zone}:{side}:{kind}"), false));
        let family = if op == Op::Le {
            Family::Prohibition
        } else {
            Family::Structural
        };
        let guard = self.late(Guard::new(
            sym!("bf:{side}:{kind}"),
            op,
            lin(n, others, -BIG_GUARD),
            family,
        ));
        self.count_guards.push((guard, side, kind, n));
        guard
    }
    pub fn several(&self, side: Sym, kind: Sym, info: &Kind) -> bool {
        info.token
            || self
                .counts
                .get(&side)
                .is_none_or(|held| held.get(&card_of(info, kind)) != Some(&1))
    }
    pub fn presence_guard(&mut self, side: Sym, card: Sym, present: bool) -> Guard {
        let rhs = self.presence_rhs(side, card, present);
        let op = if present { Op::Ge } else { Op::Le };
        let guard = self.late(Guard::new(
            sym!("bf:{side}:{card}"),
            op,
            rhs,
            Family::Structural,
        ));
        self.presence_guards.push((guard, side, card, present));
        guard
    }
    pub fn presence_rhs(&self, side: Sym, card: Sym, present: bool) -> Expr {
        let anchor = sym!("bf:{side}:{card}");
        // a copy attacking, blocked (its pair place) or done striking is still there
        let mut places: Set<Sym> = in_play_places(&self.net, side, card).into_iter().collect();
        for ((s, kind), info) in self.sorted_kinds() {
            if kind != card
                && card_of(&info, kind) == card
                && (s == side) != kind.starts_with("stolen:")
            {
                places.extend(in_play_places(&self.net, s, kind));
            }
        }
        let terms = places
            .into_iter()
            .filter(|p| *p != anchor && self.net.has(*p))
            .map(|p| (-1.0, p, false));
        lin(if present { 1.0 } else { 0.0 }, terms, -BIG_GUARD)
    }
    /// `where_`: Null for any permanent.
    pub fn permanent_terms(
        &self,
        side: Sym,
        where_: &Ir,
        without: Option<Sym>,
    ) -> Vec<(f64, Sym, bool)> {
        let mut places: Set<Sym> = Set::default();
        for ((q, kind), info) in self.sorted_kinds() {
            let card = card_of(&info, kind);
            let mut definition = self.defined(side, card).filter(|d| d.truthy());
            if definition.is_none() && kind.starts_with("stolen:") {
                definition = self.defined(other(side), card);
            }
            if q == side
                && definition.is_some()
                && Some(card) != without
                && (where_.is_null() || self.kind_accepts(definition, &info, where_))
            {
                places.extend(in_play_places(&self.net, side, kind));
            }
        }
        for (card, definition) in self.sorted_definitions(side) {
            if Some(card) != without
                && !read::is_type(&definition, "Creature".into())
                && self.matches(&definition, where_)
            {
                places.extend(
                    ["bf", "tapped"]
                        .map(|zone| sym!("{zone}:{side}:{card}"))
                        .into_iter()
                        .filter(|p| self.net.has(*p)),
                );
            }
        }
        places
            .into_iter()
            .map(|place| (1.0, place, false))
            .collect()
    }
    pub fn tally_guard(
        &mut self,
        side: Sym,
        where_: &Ir,
        op: Op,
        least: f64,
        without: Option<Sym>,
    ) -> Guard {
        let anchor = match self.permanent_terms(side, where_, without).first() {
            Some((_, place, _)) => *place,
            None => self
                .net
                .place_as(sym!("none:{side}"), "rule", Some(side), "", false),
        };
        let rhs = self.tally_rhs(anchor, side, without, where_, least);
        let guard = self.late(Guard::new(anchor, op, rhs, Family::Structural));
        self.tally_guards
            .push((guard, side, without, where_.clone(), least));
        guard
    }
    pub fn tally_rhs(
        &self,
        anchor: Sym,
        side: Sym,
        without: Option<Sym>,
        where_: &Ir,
        least: f64,
    ) -> Expr {
        let terms = self
            .permanent_terms(side, where_, without)
            .into_iter()
            .filter(|(_, place, _)| *place != anchor);
        lin(least, terms.map(|(c, place, h)| (-c, place, h)), -BIG_GUARD)
    }
    pub fn stolen_kind(&mut self, side: Sym, owner: Sym, kind: Sym) -> Sym {
        let info = self.net.kinds[&(owner, kind)].clone();
        let body = Body {
            card: info.card,
            token: info.token,
            stolen: true,
            keywords: info.keywords.clone(),
            power: info.power,
            toughness: info.toughness,
            pumped: false,
            colors_set: info.colors_set.clone(),
        };
        if let Some(equal) = same_kind(&self.net, side, &body) {
            return equal;
        }
        // its lineage is its kind's, stolen: its parents' lasting bonuses come along
        let parents: Vec<Sym> = info
            .parents
            .iter()
            .map(|parent| self.stolen_kind(side, owner, *parent))
            .collect();
        let name = register_kind(
            &mut self.net,
            side,
            sym!("stolen:{kind}"),
            info.power,
            info.toughness,
            info.keywords.iter(),
            info.card,
        );
        // a creature that lost its abilities until end of turn stays so under my control, its base the stolen base
        let base = info.blank.then(|| {
            self.stolen_kind(
                side,
                owner,
                info.base.filter(|b| !b.is_empty()).unwrap_or(kind),
            )
        });
        let made = &mut self.net.kinds_mut()[&(side, name)];
        made.token = info.token;
        made.card_copy = info.card_copy;
        made.colors_set = info.colors_set;
        if !parents.is_empty() {
            made.parents = parents;
        }
        if base.is_some() {
            made.blank = true;
            made.base = base;
            made.may_attack = info.may_attack;
            made.turn_of = info.turn_of;
        }
        name
    }
    pub fn enter_arcs(
        &mut self,
        side: Sym,
        name: Sym,
        definition: &Ir,
        _cast: bool,
    ) -> Vec<(Sym, Expr)> {
        let one = constant(1.0);
        let is = |card_type: &str| read::is_type(definition, card_type.into());
        let mut arcs = vec![(sym!("perms:{side}"), one)];
        let creature = is("Creature");
        let haste = read::keywords(definition).contains(&Sym::from("haste"));
        let tapped = is("Land") && cast_profile(definition).get("mana").get("tapped").truthy();
        let zone = if creature && !haste {
            "new"
        } else if tapped {
            "tapped"
        } else {
            "bf"
        };
        arcs.push((sym!("{zone}:{side}:{name}"), one));
        for (card_type, place) in [
            ("Land", "lands"),
            ("Creature", "creatures"),
            ("Artifact", "artifacts"),
        ] {
            if is(card_type) {
                arcs.push((sym!("{place}:{side}"), one));
            }
        }
        if let Some(card) = self.net.cards.get(&sym!("{side}:{name}")) {
            arcs.extend(card.presence.iter().copied());
        }
        for (counter, n) in counters_entered_with(definition, false) {
            arcs.push((
                self.net
                    .place(sym!("pctr:{side}:{name}:{counter}"), "counter", Some(side)),
                constant(n),
            ));
        }
        if creature {
            // the +1/+1 or -1/-1 counters its kind's size already counts: they may be removed or doubled
            for (counter, n) in counters_entered_with(definition, true) {
                let zone = if counter == "+1/+1" { "ctr" } else { "mctr" };
                arcs.push((
                    self.net
                        .place(sym!("{zone}:{side}:{name}"), "rule", Some(side)),
                    constant(n),
                ));
            }
        }
        if definition
            .get("rules")
            .items()
            .iter()
            .any(|r| r.get("condition").kind() == "sourceNeedsEcho")
        {
            arcs.push((
                self.net
                    .place_as(sym!("echo:{side}:{name}"), "rule", Some(side), "", false),
                one,
            ));
        }
        if let Some(printed) = starting_loyalty(definition).filter(|_| is("Planeswalker")) {
            arcs.push((
                self.net
                    .place(sym!("loyalty:{side}:{name}"), "counter", Some(side)),
                constant(printed as f64),
            ));
            arcs.push((
                self.net
                    .place(sym!("loyaltyKnown:{side}:{name}"), "rule", Some(side)),
                one,
            ));
        }
        if self.net.equipment.contains_key(&(side, name)) {
            arcs.push((
                self.net
                    .place_as(sym!("loose:{side}:{name}"), "rule", Some(side), "", false),
                one,
            ));
        }
        let types: Vec<Sym> = read::permanent_types(definition).into_iter().collect();
        arcs.extend(self.enters_signal(side, &types, Some(name)));
        arcs
    }
    pub fn tokens_enter(
        &self,
        side: Sym,
        token: Sym,
        amount: Expr,
        types: &[Sym],
    ) -> Vec<(Sym, Expr)> {
        let mut out = Vec::new();
        let count = amount.constant();
        for (place, weight) in self.enters_signal(side, types, Some(token)) {
            let Some(held) = weight.as_lin() else {
                continue;
            };
            let times = |n: f64| {
                lin(
                    held.constant * n,
                    held.terms.iter().map(|t| Term {
                        coef: t.coef * n,
                        ..*t
                    }),
                    0.0,
                )
            };
            match count {
                Some(count) if count > 0.0 => out.push((place, times(count))),
                Some(_) => {}
                None => out.push((place, least(amount, times(1e6)))),
            }
        }
        out
    }
    pub fn times_tokens(&self, side: Sym, arcs: &[(Sym, Expr)]) -> Vec<(Sym, Expr)> {
        let mut out = arcs.to_vec();
        let Some((factor, most)) = self.token_times.get(&side).copied() else {
            return out;
        };
        let place = sym!("{TOKEN_TIMES}{side}");
        for copy in 0..most {
            let there = lin(-BIG_GUARD * copy as f64, [(BIG_GUARD, place, false)], 0.0); // 0 without this copy
            for _ in 0..(factor - 1) * factor.pow(copy as u32) {
                out.extend(arcs.iter().map(|(p, w)| (*p, least(*w, there))));
            }
        }
        out
    }
    pub fn signal(&self, event: Sym, entering: Option<Sym>) -> Vec<(Sym, Expr)> {
        self.listeners
            .get(&event)
            .into_iter()
            .flatten()
            .filter_map(|(place, s, card)| self.fed(*place, *s, *card, entering))
            .collect()
    }
    pub fn enters_signal(
        &self,
        side: Sym,
        types: &[Sym],
        entering: Option<Sym>,
    ) -> Vec<(Sym, Expr)> {
        let kinds: Set<Sym> = types.iter().copied().collect();
        let land = kinds.contains(&Sym::from("Land")) && !kinds.contains(&Sym::from("Creature"));
        let mut out = Vec::new();
        for (place, s, card, where_) in self.enter_listeners.get(&side).into_iter().flatten() {
            if types_accept(&kinds, where_) == Some(false) {
                continue;
            }
            let Some(mut arc) = self.fed(*place, *s, *card, entering) else {
                continue;
            };
            let mut quiet = Vec::new();
            if let Some(entering) = entering {
                if printed_tests(where_) {
                    // a filter the card itself settles, its printed body read as it enters
                    let named = self
                        .net
                        .kinds
                        .get(&(side, entering))
                        .map_or(entering, |info| card_of(info, entering));
                    let body = self
                        .defined(side, named)
                        .filter(|d| d.truthy())
                        .or_else(|| self.defined(side, entering));
                    if body.is_some_and(|body| !self.matches(body, where_)) {
                        continue;
                    }
                }
                let (places, always) = self.quiet_places(side, entering, *s, land);
                if always {
                    continue;
                }
                quiet = places;
            }
            // a creature without abilities notices nothing; what enters without its own still sets off the others'
            quiet.retain(|q| !self.abilities_lost.contains(q));
            if self.is_creature(*s, *card) {
                let mut lost: Vec<Sym> = self.abilities_lost.iter().copied().collect();
                lost.sort_unstable();
                quiet.extend(lost);
            }
            if !quiet.is_empty()
                && let Some(weight) = arc.1.as_lin()
            {
                let stops = quiet.iter().map(|q| Term {
                    coef: -BIG_GUARD,
                    place: *q,
                    harmful: false,
                });
                arc.1 = lin(
                    weight.constant,
                    weight.terms.iter().copied().chain(stops),
                    0.0,
                );
            }
            out.push(arc);
        }
        out
    }
    pub fn is_creature(&self, side: Sym, card: Sym) -> bool {
        self.net.kinds.contains_key(&(side, card))
            || self
                .defined(side, card)
                .is_some_and(|d| read::is_type(d, "Creature".into()))
    }
    /// `entering`: None is named "None" in Python, which no place has.
    pub fn fed(
        &self,
        place: Sym,
        side: Sym,
        card: Sym,
        entering: Option<Sym>,
    ) -> Option<(Sym, Expr)> {
        let weight = if self.from_graveyard.contains(&place) {
            tokens(sym!("gy:{side}:{card}"), 1.0)
        } else {
            self.on_battlefield(side, card)
        };
        if self.per_kind.contains(&place)
            && let Some(entering) = entering
        {
            let split = sym!("{place}@{entering}");
            if self.net.has(split) {
                return Some((split, weight));
            }
        }
        (!self.filtered.contains(&place)).then_some((place, weight))
    }
    pub fn cast_signal(&self, side: Sym, definition: &Ir) -> Vec<(Sym, Expr)> {
        let mut out = Vec::new();
        for (place, weight) in self.signal(sym!("spellCast:{side}"), None) {
            let whole = Sym::from(place.split('@').next().unwrap_or(""));
            if self
                .cast_filters
                .get(&whole)
                .is_none_or(|filter| self.matches(definition, filter))
            {
                let weight = match self.nth_casts.get(&place) {
                    Some((counted, n)) => least(weight, Self::nth(*counted, *n)),
                    None => weight,
                };
                out.push((place, weight));
            }
        }
        for (listener, spec) in &self.installed {
            let event = spec.get("event");
            if event.kind() == "spellCast"
                && Self::event_sides(event, spec.get("side").py_str().into()).contains(&side)
                && self.matches(definition, event.get("where"))
            {
                out.push((spec.get("pending").py_str().into(), tokens(*listener, 1.0)));
            }
        }
        out
    }
    pub fn nth(counted: Sym, n: i64) -> Expr {
        least(
            lin(
                BIG_GUARD * (2 - n) as f64,
                [(BIG_GUARD, counted, false)],
                0.0,
            ),
            lin(BIG_GUARD * n as f64, [(-BIG_GUARD, counted, false)], 0.0),
        )
    }
    pub fn count_casts(&mut self, side: Sym, period: Sym, where_: &Ir) -> Sym {
        let game = period == "game";
        if !game && !where_.truthy() {
            return sym!("storm:{side}");
        }
        let names: Option<Vec<Sym>> = where_.truthy().then(|| {
            self.sorted_definitions(side)
                .into_iter()
                .filter(|(_, d)| self.matches(d, where_))
                .map(|(name, _)| name)
                .collect()
        });
        let key = names.as_ref().map_or(String::new(), |names| {
            format!(":{}", Ir::list(names.iter().copied()).repr())
        });
        let what = if game { "castThisGame" } else { "castOf" };
        let place = self
            .net
            .place_as(sym!("{what}:{side}{key}"), "counter", Some(side), "", false);
        self.net.cast_counts.insert(
            place,
            (side, game, names.map(|names| names.into_iter().collect())),
        );
        place
    }
    pub fn event_sides(event: &Ir, side: Sym) -> Vec<Sym> {
        match event.get("player").kind() {
            "opponent" | "opponentsOf" => vec![other(side)],
            "controllerOf" | "you" => vec![side],
            _ => vec![side, other(side)],
        }
    }
    pub fn quiet_places(
        &self,
        side: Sym,
        entering: Sym,
        listener: Sym,
        land: bool,
    ) -> (Vec<Sym>, bool) {
        if self.enter_suppressions.is_empty() {
            return (vec![], false);
        }
        let card = self
            .net
            .kinds
            .get(&(side, entering))
            .map_or(entering, |info| card_of(info, entering));
        let card = card.strip_prefix("stolen:").map_or(card, Sym::from);
        let known = [side, other(side)]
            .iter()
            .find_map(|q| self.defined(*q, card).filter(|d| d.truthy()))
            .cloned();
        let definition = known.unwrap_or_else(|| {
            if land {
                ir!({"name": entering, "typeLine": "Land", "types": Ir::list(["Land"]), "rules": Ir::list(Vec::<Ir>::new())})
            } else {
                made_token()
            }
        });
        let (mut quiet, mut always) = (Vec::new(), false);
        for (place, stopped, source_side, source, where_) in &self.enter_suppressions {
            if *stopped == listener && self.matches(&definition, where_) {
                quiet.push(*place);
                always = always || (*source_side, *source) == (side, card);
            }
        }
        (quiet, always)
    }
    pub fn quiet_guards(&self, quiet: &[Sym]) -> (Guard, Guard) {
        let rest = |least: f64| {
            lin(
                least,
                quiet[1..].iter().map(|q| (-1.0, *q, false)),
                -BIG_GUARD,
            )
        };
        (
            Guard::le(quiet[0], rest(0.0)).family(Family::Prohibition),
            Guard::ge(quiet[0], rest(1.0)).family(Family::Prohibition),
        )
    }
    pub fn on_battlefield(&self, side: Sym, card: Sym) -> Expr {
        counted(
            0.0,
            IN_PLAY_ZONES
                .iter()
                .map(|z| (*z, sym!("{z}:{side}:{card}")))
                .filter(|(z, p)| *z == "bf" || self.net.has(*p))
                .map(|(_, p)| p),
        )
    }
    /// `where_`: Null for no filter.
    pub fn matches(&self, definition: &Ir, where_: &Ir) -> bool {
        if where_.kind() == "self" {
            return where_.get("name").sym() == Some(name_of(definition));
        }
        !where_.is_map() || cast_profile::matches(definition, where_)
    }
    pub fn givable(&self, side: Sym, where_: &Ir) -> Vec<Sym> {
        self.sorted_definitions(side)
            .into_iter()
            .filter(|(c, d)| {
                !self.pieces[&side].contains(c)
                    && !self.faces[&side].contains_key(c)
                    && !self.borrowed[&side].contains(c)
                    && read::split_faces(d).is_empty()
                    && !read::is_type(d, "Land".into())
                    && !str_or(d.get("manaCost")).contains("{X}")
                    && (!where_.truthy() || self.matches(d, where_))
            })
            .map(|(c, _)| c)
            .collect()
    }
    /// Null when no list defines it.
    pub fn definition_of(&self, side: Sym, kind: Sym, info: &Kind) -> Ir {
        let card = card_of(info, kind);
        self.defined(side, card)
            .filter(|d| d.truthy())
            .or_else(|| self.defined(owner_of(side, kind), card))
            .map(|d| colored(d, info))
            .unwrap_or_default()
    }
    pub fn kind_accepts(&self, definition: Option<&Ir>, info: &Kind, where_: &Ir) -> bool {
        definition
            .filter(|d| !d.is_null())
            .is_some_and(|definition| {
                read::kind_matches(
                    &colored(definition, info).with("isToken", info.token),
                    &info.keywords,
                    where_,
                    &|d, w| self.matches(d, w),
                )
            })
    }
    pub fn kind_colors(&mut self) {
        let mut read: Vec<((Sym, Sym), Keywords)> = Vec::new();
        for ((q, kind), info) in self.net.kinds.iter() {
            let colors = if let Some(set) = &info.colors_set {
                set.clone() // an effect set its colours (`blank_kind`)
            } else {
                match self.printed_colors(*q, card_of(info, *kind)) {
                    Some(colors) if !UNKNOWN_KINDS.contains(&kind.as_str()) => colors,
                    _ => continue,
                }
            };
            read.push(((*q, *kind), colors));
        }
        for (key, colors) in read {
            self.net.kinds_mut()[&key].colors = Some(colors);
        }
        let named = |b: &Self, held: &dyn Fn(&Kind) -> bool| {
            let mut kinds = b.net.kinds.iter();
            kinds.any(|((_, kind), info)| !UNKNOWN_KINDS.contains(&kind.as_str()) && held(info))
        };
        if named(self, &|info| {
            !protected_colors(info.keywords.iter()).is_empty()
        }) && named(self, &|info| info.colors.is_none())
        {
            self.said("protection:colorsNotKnown");
        }
    }
    /// The colours of a card or token; None for a token the net has no description of, or two of one name that differ.
    fn printed_colors(&self, side: Sym, card: Sym) -> Option<Keywords> {
        let mut described = self
            .token_kinds
            .iter()
            .filter(|((owner, _), name)| *owner == side && **name == card)
            .map(|((_, spec), _)| {
                let token = Ir::parse(spec).unwrap_or_default();
                let words = token.get("colors").items().iter();
                words
                    .filter_map(|word| color_word(&word.text().to_lowercase()))
                    .map(|c| Sym::from(c.to_string()))
                    .collect::<Keywords>()
            });
        if let Some(first) = described.next() {
            return described.all(|other| other == first).then_some(first);
        }
        let mut lists = self.definitions.values();
        self.defined(side, card)
            .filter(|d| d.truthy())
            .or_else(|| lists.find_map(|d| d.get(&card).filter(|d| d.truthy())))
            .map(|d| cast_profile::card_colors(d).into_iter().collect())
    }
    pub fn copy_kind(
        &mut self,
        side: Sym,
        card: Sym,
        body: Option<(f64, f64)>,
        legendary: bool,
    ) -> Sym {
        let definition = self.defined(side, card).cloned().unwrap_or_else(Ir::empty);
        let (power, toughness) =
            body.unwrap_or_else(|| (read::power(&definition), read::toughness(&definition)));
        let kind = sym!(
            "token:{card}:copy:{}x{}{}",
            fmt_g(power),
            fmt_g(toughness),
            if legendary { "" } else { ":notLegendary" }
        );
        if !self.net.kinds.contains_key(&(side, kind)) {
            register_kind(
                &mut self.net,
                side,
                kind,
                power,
                toughness,
                read::keywords(&definition),
                Some(card),
            );
            let made = &mut self.net.kinds_mut()[&(side, kind)];
            made.copy_of = Some(card);
            made.not_legendary = !legendary;
        }
        kind
    }
    pub fn leaving(&self, t: &Transition) -> Vec<(Sym, Sym, Sym)> {
        let mut out = Vec::new();
        let on = |place: Sym| place.on_battlefield() && place.colons() > 0;
        let held_in: Vec<(Sym, Expr)> = t.inputs.iter().copied().filter(|(p, _)| on(*p)).collect();
        if held_in.is_empty() && !t.inputs.iter().any(|(p, _)| p.starts_with("perms:")) {
            return out; // (it takes no permanent: asked of every move by several passes)
        }
        // `w.constant() or 1.0`, `(w.constant() or 0) > 0`
        let or_one = |w: Expr| w.constant().filter(|c| *c != 0.0).unwrap_or(1.0);
        let some = |w: Expr| w.constant().unwrap_or(0.0) > 0.0;
        for side in self.net.players.iter().copied() {
            // (`perms:{side}`, not made for each move)
            let perms = |p: Sym| p.colons() == 1 && p.parts() == ("perms", side.as_str(), "");
            let taken: f64 = t
                .inputs
                .iter()
                .filter(|(p, _)| perms(*p))
                .fold(0.0, |sum, (_, w)| sum + or_one(*w));
            let given: f64 = t
                .outputs
                .iter()
                .filter(|(p, w)| perms(*p) && !token_extra(*w))
                .fold(0.0, |sum, (_, w)| sum + or_one(*w));
            if taken <= given {
                // another permanent entering as one leaves: the one taken from the battlefield to a named zone has left
                for (p, w) in &held_in {
                    let (_, owner, held) = parts_of(*p);
                    if side != *owner || held.is_empty() || !some(*w) {
                        continue;
                    }
                    let held = Sym::from(held);
                    let card = self
                        .net
                        .kinds
                        .get(&(side, held))
                        .map_or(held, |info| card_of(info, held));
                    let whose = owner_of(side, held);
                    let gone = ["hand", "gy", "lib"].into_iter().find(|z| {
                        let place = sym!("{z}:{whose}:{card}");
                        t.outputs.iter().any(|(o, _)| *o == place)
                    });
                    out.extend(gone.map(|gone| (side, held, gone.into())));
                }
                continue;
            }
            // the kinds it puts back on the battlefield, and those it takes and does not put back
            let back: Set<&str> = t
                .outputs
                .iter()
                .filter(|(p, _)| on(*p) && side == *parts_of(*p).1)
                .map(|(p, _)| parts_of(*p).2)
                .collect();
            let several: Vec<Sym> = held_in
                .iter()
                .filter(|(p, w)| {
                    side == *parts_of(*p).1 && some(*w) && !back.contains(parts_of(*p).2)
                })
                .map(|(p, _)| parts_of(*p).2.into())
                .collect();
            if taken - given >= 2.0 && several.len() >= 2 {
                for k in several.into_iter().take((taken - given) as usize) {
                    if !self.changes_control(t, side, k) {
                        out.push((side, k, Self::left_to(t, side, k)));
                    }
                }
                continue;
            }
            // the one that leaves: not a kind put back, unless every kind taken is put back
            // (an attacker past combat damage, `struck`/`done`, is still on the battlefield)
            let taken_kinds: Vec<&str> = t
                .inputs
                .iter()
                .filter(|(p, w)| {
                    (on(*p) || p.starts_with("struck:") || p.starts_with("done:"))
                        && side == *parts_of(*p).1
                        && some(*w)
                })
                .map(|(p, _)| parts_of(*p).2)
                .collect();
            let kind = taken_kinds
                .iter()
                .find(|k| !back.contains(**k))
                .or(taken_kinds.first())
                .map(|k| Sym::from(*k))
                // a blocked attacker taken from its pair place, or one between or after its strikes
                .or_else(|| {
                    t.inputs.iter().find_map(|(p, w)| {
                        self.in_combat(*p)
                            .filter(|seat| seat.0 == side && some(*w))
                            .map(|seat| seat.1)
                    })
                })
                .or_else(|| {
                    t.inputs
                        .iter()
                        .find(|(p, _)| {
                            p.starts_with("dmg:") && side == *parts_of(*p).1 && p.colons() >= 2
                        })
                        .map(|(p, _)| parts_of(*p).2.into())
                })
                .or_else(|| t.card.filter(|c| t.side == Some(side) && !c.is_empty()));
            if let Some(kind) = kind.filter(|kind| !self.changes_control(t, side, *kind)) {
                out.push((side, kind, Self::left_to(t, side, kind)));
            }
        }
        out
    }
    pub fn left_to(t: &Transition, side: Sym, kind: Sym) -> Sym {
        let owner = owner_of(side, kind);
        ["exile", "hand", "lib"]
            .into_iter()
            .find(|z| {
                let (whole, each) = (format!("{z}:{owner}"), format!("{z}:{owner}:"));
                t.outputs
                    .iter()
                    .any(|(p, _)| *p == *whole || p.starts_with(&each))
            })
            .unwrap_or("gy")
            .into()
    }
    pub fn in_combat(&self, place: Sym) -> Option<(Sym, Sym)> {
        if let Some(seat) = self.net.pairs.get(&place) {
            return Some(*seat);
        }
        let (zone, side, kind) = parts_of(place);
        let side = self.net.players.iter().find(|q| **q == *side)?;
        (matches!(zone, "struck" | "done") && !kind.is_empty()).then(|| (*side, kind.into()))
    }
    pub fn changes_control(&self, t: &Transition, side: Sym, kind: Sym) -> bool {
        let card = self
            .net
            .kinds
            .get(&(side, kind))
            .map_or(kind, |info| card_of(info, kind));
        t.outputs.iter().any(|(place, _)| {
            let (zone, whose, arrived) = parts_of(*place);
            let Some(whose) = self
                .net
                .players
                .iter()
                .find(|q| **q == *whose && **q != side)
            else {
                return false;
            };
            if !BATTLEFIELD_ZONES.contains(&zone) || arrived.is_empty() {
                return false;
            }
            let named = Sym::from(arrived);
            let known = self
                .net
                .kinds
                .get(&(*whose, named))
                .and_then(|info| info.card)
                .filter(|c| !c.is_empty());
            card == *known.map_or(
                arrived.strip_prefix("stolen:").unwrap_or(arrived),
                Sym::as_str,
            )
        })
    }
    pub fn watched(&self, side: Sym, card: Sym, creature: bool, where_: &Ir) -> bool {
        if !where_.truthy() {
            return true;
        }
        match self.defined(side, card) {
            Some(definition) => self.matches(definition, where_),
            // a token or an unlisted creature: only its being a creature is known
            None => self.matches(
                &ir!({"name": card, "typeLine": if creature { "Creature" } else { "" }}),
                where_,
            ),
        }
    }
}
