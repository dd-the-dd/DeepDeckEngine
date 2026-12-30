//! Port of `petri_builder.py` (396 live lines): the build order, and `build_petri_net`.
//!
//! `Builder::build` calls every rule family's passes in the order the net needs: card places, statics (they change casts),
//! triggers and abilities, casts, the control net.

use super::core::{Builder, counters_entered_with};
use super::tools::{parts, text_of, type_line};
use super::unread::{answers, text_gaps, unmapped};
use crate::cards::cast_profile::{TURNS_AHEAD, entering_options};
use crate::cards::graph::other;
use crate::cards::readers::{
    animation, counter_lock, damage_lifegain, earthbent, effect_paths, free_lock, is_type,
    keywords, number, own_counter, power, split_faces, toughness, untaps_entered, x_entering,
};
use crate::expr::Node;
use crate::kinds::{
    ANIMATED, EARTH, LIFE_ON_DAMAGE, UNKNOWN_KINDS, is_combat_keyword, register_kind,
};
use crate::net::{CardInfo, Gear, count, merge_duplicates};
use crate::zones::COMBAT_ZONES;
use crate::{Ir, Kind, Map, PetriNet, Set, Sym, Transition, ir, sym};
use std::sync::Arc;

/// Builds of a net at most (`build_petri_net`): the first makes the derived kinds, the next see them all; a third covers a
/// kind derived from one only the second made.
const KIND_PASSES: usize = 3;
const SIDES: [&str; 2] = ["me", "opponent"];

/// The rules of a card that are mappings.
fn rules_of(definition: &Ir) -> Vec<Ir> {
    definition
        .get("rules")
        .items()
        .iter()
        .filter(|r| r.is_map())
        .cloned()
        .collect()
}

impl Builder {
    /// A whole graveyard exiled ("exile all graveyards", "exile target player's graveyard"): every card of it leaves, however
    /// many there are, on the move that resolves the ability.
    pub fn graveyards_exiled(&mut self) {
        let graves: Vec<Sym> = self.net.players.iter().map(|q| sym!("gy:{q}")).collect();
        for t in self.net.transitions.all() {
            let (Some(side), Some(card)) = (t.side, t.card) else {
                continue;
            };
            if !matches!(t.kind.as_str(), "activate" | "trigger" | "cast" | "resolve") {
                continue;
            }
            let players = self
                .defined(side, card)
                .map_or(vec![], |d| graveyards_exiled(d.get("rules").items(), &t));
            if players.is_empty() {
                continue;
            }
            let mut v = (*t).clone();
            // the graph reads the effect as one card exiled from each graveyard it may be (a cost's arc is no `Least`)
            for read in t
                .inputs
                .iter()
                .filter(|(p, w)| graves.contains(p) && matches!(w.node(), Node::Least(..)))
            {
                let at = v
                    .inputs
                    .iter()
                    .position(|arc| arc == read)
                    .expect("an arc of the move");
                v.inputs.remove(at);
                let gone: Sym = read.0.replace("gy:", "exile:").into();
                if let Some(at) = v.outputs.iter().position(|(p, _)| *p == gone) {
                    v.outputs.remove(at);
                }
            }
            for player in players {
                let sides: Vec<Sym> = match player.as_str() {
                    "eachPlayer" => SIDES.map(Sym::from).to_vec(),
                    "controllerOf" => vec![side],
                    "opponentsOf" => vec![other(side)],
                    _ if t.told("targetPlayer").truthy() => vec![text_of(t.told("targetPlayer"))],
                    _ => vec![other(side)],
                };
                for q in sides {
                    let held = format!("gy:{q}:");
                    let more: Vec<Sym> = self
                        .net
                        .places
                        .keys()
                        .copied()
                        .filter(|p| p.starts_with(&held) && !v.resets.contains(p))
                        .collect();
                    v.resets.extend(more);
                    let moved = (sym!("gy:{q}"), sym!("exile:{q}"));
                    if !v.transfers.contains(&moved)
                        && self.net.has(moved.0)
                        && self.net.has(moved.1)
                    {
                        v.transfers.push(moved);
                    }
                }
            }
            *self.at(t.id) = v;
        }
    }

    /// Drop the moves that can never be made: a sorcery on an attacking or a blocking creature.
    pub fn combat_is_over(&mut self) {
        for t in self.net.transitions.all() {
            if never_in_a_main_phase(&t) {
                self.net.transitions.remove(t.id);
            }
        }
    }

    pub fn kind_mut(&mut self, side: Sym, kind: Sym) -> &mut Kind {
        self.net
            .kinds_mut()
            .get_mut(&(side, kind))
            .expect("a registered kind")
    }

    /// The places of a card, its own counters', and its kind when it is or becomes a creature.
    fn card_and_kind(&mut self, side: Sym, name: Sym, definition: &Ir) {
        self.card_places(side, name);
        for (_, node) in effect_paths(definition.get("rules"), "rules".into()) {
            // its own counters, there before any ability counts them (a trigger may come before the ability that puts them)
            if let Some(own) = own_counter(&node) {
                self.net
                    .place(sym!("pctr:{side}:{name}:{own}"), "counter", Some(side));
            }
            let from = node.get("from").items();
            if node.kind() == "grantPlayerProtection"
                && from.len() == 1
                && from[0].text() == "everything"
            {
                self.protections(side); // (there before any damage is read)
            }
        }
        let creature = is_type(definition, "Creature".into());
        Arc::make_mut(&mut self.net.cards).insert(
            sym!("{side}:{name}"),
            CardInfo {
                power: power(definition),
                creature,
                land: is_type(definition, "Land".into()),
                rules: rules_of(definition),
                ..CardInfo::default()
            },
        );
        let borrowed = self.borrowed[&side].contains(&name);
        if creature && split_faces(definition).is_empty() && !borrowed {
            // (its faces are the kinds; a borrowed card has none)
            let strength = if x_entering(definition, 10).is_empty() {
                entering_power(definition)
            } else {
                power(definition)
            };
            let counters = counters_entered_with(definition, true)
                .iter()
                .fold(0.0, |held, (c, n)| {
                    held + if *c == "+1/+1" { *n } else { -*n }
                });
            register_kind(
                &mut self.net,
                side,
                name,
                strength,
                toughness(definition) + counters,
                keywords(definition),
                None,
            );
            if definition.get("transformedFrom").truthy() {
                self.kind_mut(side, name).card = Some(text_of(definition.get("transformedFrom"))); // dies as its card
            } else if self.is_piece(side, name)
                || definition.get("isToken").truthy()
                || type_line(definition)
                    .split_whitespace()
                    .any(|word| word == "Token")
            {
                // a token: no card goes to a zone, and it ceases to exist there (CR 111.7)
                let kind = self.kind_mut(side, name);
                (kind.card_copy, kind.token) = (false, true);
            } else if let Some(card) = self.faces[&side].get(&name).copied() {
                self.kind_mut(side, name).card = Some(card); // a face dies as its card
            }
        } else if let Some((_, power, toughness, keywords)) =
            animation(definition).filter(|_| !borrowed)
        {
            // a land (or artifact) that becomes a creature until end of turn: a kind of its own, the permanent again in
            // cleanup (`base`)
            let creature = register_kind(
                &mut self.net,
                side,
                sym!("{name}{ANIMATED}"),
                power,
                toughness,
                keywords,
                Some(name),
            );
            let kind = self.kind_mut(side, creature);
            (kind.base, kind.animated) = (Some(name), true);
        }
    }

    /// Order: card places, statics (they change casts), triggers and abilities, casts, control.
    pub fn build(&mut self) -> PetriNet {
        let sides = SIDES.map(Sym::from);
        for side in sides {
            for (name, definition) in self.cards_of(side) {
                self.card_and_kind(side, name, &definition);
            }
            self.targets_animated(side);
            for unknown in UNKNOWN_KINDS {
                register_kind(&mut self.net, side, unknown.into(), 0.0, 1.0, [], None);
            }
            let cards = self.cards_of(side);
            if cards
                .iter()
                .any(|(_, d)| rules_of(d).iter().any(|rule| !earthbent(rule).is_null()))
            {
                for (name, definition) in &cards {
                    if is_type(definition, "Land".into())
                        && !is_type(definition, "Creature".into())
                        && !self.borrowed[&side].contains(name)
                    {
                        register_kind(
                            &mut self.net,
                            side,
                            sym!("{name}{EARTH}"),
                            0.0,
                            0.0,
                            ["haste".into()],
                            Some(*name),
                        );
                    }
                }
            }
        }
        self.copy_token_kinds();
        self.base_kinds = self.net.kinds.keys().copied().collect();
        for ((side, kind), info) in self.seed_kinds.clone() {
            if !self.net.kinds.contains_key(&(side, kind)) {
                register_kind(
                    &mut self.net,
                    side,
                    kind,
                    info.power,
                    info.toughness,
                    info.keywords.iter(),
                    info.card,
                );
                *self.kind_mut(side, kind) = info;
            }
        }
        self.etb = Map::default();
        self.etb_if = Map::default();
        self.untapped_lands = Set::default();
        for side in sides {
            for (name, definition) in self.cards_of(side) {
                let rules = rules_of(&definition);
                self.statics.extend(
                    rules
                        .into_iter()
                        .filter(|r| r.kind() == "staticAbility")
                        .map(|rule| (side, name, rule)),
                );
            }
        }
        self.classify_statics();
        for side in sides {
            for (name, definition) in self.cards_of(side) {
                if definition.get("rules").items().iter().any(damage_lifegain) {
                    // "whenever enchanted creature deals damage, you gain that much life": a keyword of the creature it
                    // enchants (`LIFE_ON_DAMAGE`), read in combat as lifelink
                    count(&mut self.net.families, "attached:lifeOnDamage");
                    let held = self.attached.entry(sym!("{side}:{name}"))
                        .or_insert_with(|| ir!({"power": 0.0, "toughness": 0.0, "keywords": Ir::list([] as [Ir; 0])}));
                    let mut given: Vec<Ir> = held.get("keywords").items().to_vec();
                    if !given.iter().any(|k| *k.text() == *LIFE_ON_DAMAGE) {
                        given.push(LIFE_ON_DAMAGE.into());
                    }
                    *held = held.with("keywords", Ir::list(given));
                }
            }
        }
        let mut attached: Vec<(Sym, Ir)> = self
            .attached
            .iter()
            .map(|(key, held)| (*key, held.clone()))
            .collect();
        attached.sort_by_key(|(key, _)| *key);
        for (key, held) in attached {
            let (side, name) = key.as_str().split_once(':').expect("side:name");
            let (side, name): (Sym, Sym) = (side.into(), name.into());
            let given: Vec<Sym> = held
                .get("keywords")
                .items()
                .iter()
                .filter_map(Ir::sym)
                .collect();
            let (power, toughness) = (number(held.get("power")), number(held.get("toughness")));
            if is_type(&self.card_def(side, name), "Equipment".into())
                && (power != 0.0 || toughness != 0.0 || !given.is_empty())
            {
                // the combat keywords it gives move with it (haste only lifts summoning sickness)
                let mut kept: Vec<Sym> = given
                    .iter()
                    .copied()
                    .filter(|k| is_combat_keyword(k) && *k != *"haste")
                    .collect();
                kept.sort_unstable();
                let hasty = given.iter().any(|k| *k == *"haste");
                self.net.equipment.insert(
                    (side, name),
                    Gear {
                        power,
                        toughness,
                        keywords: kept,
                        hasty,
                    },
                );
            }
        }
        self.watch_enters();
        self.watch_created_triggers();
        for side in sides {
            for (name, definition) in self.cards_of(side) {
                for (index, rule) in rules_of(&definition).iter().enumerate() {
                    if rule.kind() == "triggeredAbility"
                        && !damage_lifegain(rule)
                        && counter_lock(rule).is_none()
                        && free_lock(rule).is_none()
                        && !untaps_entered(rule)
                    {
                        self.trigger(side, name, index as i64, rule);
                    }
                }
            }
        }
        for side in sides {
            for (name, definition) in self.cards_of(side) {
                let rules = rules_of(&definition);
                for (index, rule) in rules.iter().enumerate() {
                    let (index, ability) = (index as i64, rule.get("ability"));
                    match (rule.kind(), ability.kind()) {
                        ("manaAbility", _) => {
                            self.mana_ability(side, name, index, rule, &definition)
                        }
                        ("activatedAbility", _) => self.activated(side, name, index, rule),
                        ("keywordAbility", "equip") => self.equip(side, name, index, ability),
                        ("keywordAbility", "cycling") => {
                            // an ability activated from the hand: its mana cost, discarding the card, its effects (CR 702.29a)
                            let costs = [ability.get("cost")]
                                .into_iter()
                                .filter(|c| c.is_map())
                                .chain(ability.get("costs").items())
                                .cloned();
                            let whole = ability
                                .with("kind", "activatedAbility")
                                .with("costs", Ir::list(costs));
                            self.activated(side, name, index, &whole);
                        }
                        _ => {}
                    }
                }
                if is_type(&definition, "Land".into()) {
                    self.basic_mana(side, name, &definition, &rules);
                }
            }
        }
        self.settle_bases();
        self.given_land_types();
        self.casts();
        self.settle_bases();
        self.granted_flashbacks();
        self.settle_bases();
        self.given_casts();
        self.settle_bases();
        self.play_exiled();
        self.settle_bases();
        self.entry_discards();
        self.settle_bases();
        self.animations();
        self.settle_bases();
        self.animated_variants();
        self.settle_bases();
        self.installed_triggers();
        self.settle_bases();
        self.owed_pick_moves();
        self.settle_bases();
        self.recast_casts();
        self.settle_bases();
        self.picked_enters(None);
        self.settle_bases();
        self.granted_abilities();
        self.settle_bases();
        self.granted_returns();
        self.settle_bases();
        self.copies_for_each_target();
        self.named_searches();
        self.derived_abilities();
        self.fights();
        self.untargetable_targets();
        self.searches_of_the_target();
        self.blank_moves();
        self.prowess();
        self.equipment_moves();
        self.exile_instead();
        self.sweeps();
        self.destroy_each();
        self.add_land_untaps(None);
        self.poison_grants();
        self.kind_colors();
        self.graveyard_types();
        self.turn_draws();
        super::turn::add_control_net(&mut self.net);
        self.time_counters();
        self.later_triggers();
        self.target_mana_values();
        self.converge_targets();
        self.blocked_targets();
        self.sweep_fates();
        self.convoke_taps();
        self.blocked_attacker_shrinks();
        self.blocked_grants();
        self.proliferates();
        self.sagas();
        self.land_copies();
        self.amasses();
        self.earthbends();
        self.tapped_creature_mana();
        self.sacrifices_asked();
        self.edicts();
        self.offered_sacrifices();
        self.attack_restrictions();
        self.power_block_restrictions();
        self.regenerations();
        self.zero_toughness_dies();
        self.damage_leaves();
        self.damage_regenerations();
        self.dooms();
        self.legend_rule();
        self.aura_links();
        self.aura_abilities();
        self.attached_activation_prohibitions();
        self.chosen_names();
        self.auras_fall();
        self.auras_leave();
        self.count_bonuses();
        self.artifacts_leave();
        self.permanent_counters_leave();
        self.anthems_leave();
        self.suppressions_leave();
        self.chosen_names_leave();
        self.left_this_turn();
        self.activation_gates();
        self.free_cost_gates();
        self.own_graveyard_gates();
        self.mana_while();
        self.mana_counted();
        self.emptied_sources();
        self.stay_tapped();
        let keepable = self.keepable_spells();
        self.held_targets();
        self.kept_spells(&keepable);
        self.copy_stack_items(&keepable);
        self.held_activations();
        self.exile_returns();
        self.graveyard_enter_returns();
        self.until_returns();
        self.draws_at_once();
        self.targeting_paid();
        self.discard_requests();
        self.put_back_requests();
        self.look_requests();
        self.dig_requests();
        self.turned_by_digs();
        self.given_first();
        self.exiled_first();
        self.damage_dealt();
        self.own_entries();
        self.counted_entries();
        self.enters_attached();
        self.owed_picks_first();
        self.player_protection();
        self.dredges();
        self.delayed_exile_moves();
        self.undying_returns();
        self.persist_returns();
        self.targeted_signals();
        self.damage_signals();
        self.delayed_return_moves();
        self.delayed_flicker_moves();
        self.earth_returns();
        self.leaving_kinds();
        self.zone_change_signals();
        self.attached_death_signals();
        self.granted_return_deaths();
        self.installed_signals();
        self.combat_signals();
        self.life_gain_bonuses();
        self.player_signals();
        self.repeated_processes();
        self.library_seen_leaves();
        self.milled_names();
        self.known_library_order();
        self.from_elsewhere();
        self.graveyard_arrivals();
        self.unseen_draws();
        self.triggered_untaps();
        self.forced_triggers();
        self.countered_triggers();
        self.attach_at_once();
        self.untaps_at_once();
        self.annihilators();
        self.symbol_ways();
        self.colors_spent_counters();
        self.sunbursts();
        self.own_discards_named();
        self.target_controller_draws();
        self.targeted_pumps();
        self.walkers_die();
        self.self_pumps_shared();
        self.lost_players_triggers();
        self.flashback_targets();
        self.offers_paid();
        self.delves();
        self.manaless_casts();
        self.graveyard_leave_counters();
        self.attacks_declared_first();
        self.conditions_read_after_costs();
        self.marks_follow();
        self.read_flags();
        self.enters_tapped();
        self.untaps_entered();
        self.life_gain_prohibited();
        // the presence, count and tally guards: every kind of the card is now known
        let late = self.late_guards();
        self.net.settle_guards(&late);
        self.draws_replaced();
        self.draw_signals();
        self.hunts_go_on();
        self.land_names();
        self.restricted_mana();
        self.mana_kept();
        self.searches_forgotten();
        self.counter_locks();
        self.locks();
        self.land_mana_replaced();
        self.free_locks();
        self.untap_locks();
        self.draw_locks();
        self.sources_in_play();
        self.legend_arrivals();
        self.stack_waits();
        self.draws_atomic();
        for side in self.net.players.clone() {
            // what a player gave up by its own plays, for a reading several turns long (`turn_tree`): no move reads it
            for own in ["paid", "drew"] {
                self.rule_place(sym!("{own}:{side}"), side);
            }
        }
        self.graveyards_exiled();
        self.exiles_counted();
        self.own_attacks_counted();
        self.combat_is_over();
        self.whole_zones_left();
        merge_duplicates(&mut self.net);
        self.net.transitions.close();
        crate::moves::attach(&mut self.net);
        self.net.builder_base_kinds = std::mem::take(&mut self.base_kinds);
        std::mem::take(&mut self.net)
    }
}

/// Whose graveyards the ability this move resolves exiles whole: the kinds of player its rule names.
pub fn graveyards_exiled(rules: &[Ir], t: &Transition) -> Vec<Sym> {
    let (spell, ability) = (t.is("cast") || t.is("resolve"), t.told("ability"));
    if spell && ((t.told("held").truthy() && t.is("cast")) || !ability.is_null()) {
        return vec![]; // (a spell that waits on the stack does it as it resolves)
    }
    let (numbered, chosen) = (text_of(ability), text_of(t.told("mode")));
    let mut found = Vec::new();
    for (index, rule) in rules.iter().enumerate().filter(|(_, r)| r.is_map()) {
        if if spell {
            rule.kind() != "spellAbility"
        } else {
            numbered != *index.to_string()
        } {
            continue;
        }
        for whole in rule.get("effects").items().iter().filter(|e| e.is_map()) {
            let effects = if whole.get("condition").kind() != "selectionContains" {
                std::slice::from_ref(whole)
            } else if text_of(whole.get("condition").get("value")) == chosen {
                whole.get("then").items()
            } else {
                &[]
            };
            for effect in effects.iter().filter(|e| e.kind() == "moveCards") {
                let (cards, to) = (effect.get("cards"), effect.get("to").kind());
                let zone = cards.get("zone");
                if cards.kind() == "cardsInZone"
                    && zone.kind() == "graveyard"
                    && !cards.get("where").truthy()
                    && to == "exile"
                {
                    found.push(text_of(
                        zone.get("players").or(zone.get("player")).get("kind"),
                    ));
                }
            }
        }
    }
    found
}

/// A move made only in a main phase that takes a creature from where it is only during a combat.
pub fn never_in_a_main_phase(t: &Transition) -> bool {
    t.reads
        .iter()
        .chain(&t.inputs)
        .any(|(p, _)| p.starts_with("window:sorcery:"))
        && t.inputs
            .iter()
            .any(|(p, _)| COMBAT_ZONES.contains(&parts(*p).0))
}

/// Pure function: two compiled decklists (with Engine `rules`) to an executable Petri net. `deck_a` is side "me", `deck_b`
/// side "opponent".
///
/// The creature kinds form a lattice: a card's kind, and the kinds derived from it, each knowing its parents (`lineage`). A
/// move that enumerates kinds must see every kind of the lattice, but a derived kind is made while some move is expanded,
/// possibly after a move that enumerated the kinds. So the net is built again with the kinds the last build made, until no
/// build makes a new one (at most `KIND_PASSES` builds).
///
/// `known_depth`: how many cards on top of a library the net keeps known in order (`known_library_depth` reads it from a
/// decision). `most`: `Stop::TooLarge` is raised as soon as a build has more transitions (before the duplicates merge).
/// `breath`: taken once per transition added.
pub fn build_petri_net(
    deck_a: &[Ir],
    deck_b: &[Ir],
    zero_test_library: bool,
    known_depth: usize,
    most: Option<usize>,
    breath: &crate::stop::Breath,
) -> PetriNet {
    let mut legend_marks: Set<Sym> = Set::default();
    // Temporary: (ms, moves, kinds, seeded) of each build
    let told = std::cell::RefCell::new(Vec::<(f64, usize, usize, usize)>::new());
    let base = std::cell::RefCell::new(Set::<(Sym, Sym)>::default());
    let mut made = |seed: Option<&Map<(Sym, Sym), Kind>>, graph: Option<&Ir>| {
        loop {
            let mut builder =
                Builder::new(deck_a, deck_b, zero_test_library, seed, known_depth, graph);
            builder.net.most = most;
            builder.net.breath = breath.clone();
            builder.legend_marks = legend_marks.clone();
            let began = std::time::Instant::now();
            let net = builder.build();
            told.borrow_mut().push((
                1000.0 * began.elapsed().as_secs_f64(),
                net.transitions.len(),
                net.kinds.len(),
                seed.map_or(0, |s| s.len()),
            ));
            *base.borrow_mut() = net.builder_base_kinds.clone();
            if builder.legend_missed.is_empty() {
                return (net, builder.graph);
            }
            // a legendary card arrives in a way no move made when the legend rule was written: its moves are missing
            legend_marks.extend(builder.legend_missed);
        }
    };
    let (mut net, graph) = made(None, None);
    let mut known: Set<(Sym, Sym)> = net.builder_base_kinds.clone();
    let mut last: Map<(Sym, Sym), Kind> = Map::default();
    for _ in 1..KIND_PASSES {
        if net.kinds.keys().all(|key| known.contains(key)) {
            break;
        }
        let seed = net.kinds.clone();
        known = seed.keys().copied().collect();
        last = (*seed).clone();
        drop(std::mem::take(&mut net)); // (one net at a time in memory)
        net = made(Some(&seed), Some(&graph)).0;
    }
    net.most = None;
    let old_marks = legend_marks.clone();
    grown(
        (deck_a, deck_b, zero_test_library, known_depth, most, breath),
        &net,
        &graph,
        (&last, &old_marks, &base.into_inner()),
        told.into_inner(),
    );
    let cards: Vec<Ir> = deck_a.iter().chain(deck_b).cloned().collect();
    net.unread = text_gaps(&cards);
    for told in [unmapped(&graph), answers(&cards, None).0] {
        for (name, parts) in told {
            let held = net.unread.entry(name).or_default();
            let new: Vec<Sym> = parts
                .into_iter()
                .filter(|part| !held.contains(part))
                .collect();
            held.extend(new);
        }
    }
    net
}

/// Printed power, plus the counters it enters with at its best X (as the v1 graph's clock).
pub fn entering_power(definition: &Ir) -> f64 {
    let printed = power(definition);
    let options = entering_options(definition, TURNS_AHEAD);
    let best = options
        .iter()
        .map(|o| number(o.get("power")))
        .reduce(|a, b| if b > a { b } else { a });
    best.map_or(printed, |best| {
        if printed + best > 0.0 {
            printed + best
        } else {
            0.0
        }
    })
}

type Asked<'a> = (
    &'a [Ir],
    &'a [Ir],
    bool,
    usize,
    Option<usize>,
    &'a crate::stop::Breath,
);
struct Before {
    cards: std::collections::BTreeSet<(usize, String)>,
    depth: usize,
    kinds: Map<(Sym, Sym), Kind>,
    marks: Set<Sym>,
}

/// Temporary: what a build that starts from the kinds of the net made before with the most cards of this one would give.
fn grown(
    (deck_a, deck_b, zero, depth, most, breath): Asked<'_>,
    net: &PetriNet,
    graph: &Ir,
    (seed, marks, base): (&Map<(Sym, Sym), Kind>, &Set<Sym>, &Set<(Sym, Sym)>),
    told: Vec<(f64, usize, usize, usize)>,
) {
    static BEFORE: std::sync::Mutex<Vec<Before>> = std::sync::Mutex::new(vec![]);
    let cards: std::collections::BTreeSet<(usize, String)> = [deck_a, deck_b]
        .iter()
        .enumerate()
        .flat_map(|(i, deck)| {
            deck.iter()
                .map(move |c| (i, c.get("name").py_str().to_string()))
        })
        .collect();
    let mut before = BEFORE.lock().unwrap_or_else(|held| held.into_inner());
    let near = before
        .iter()
        .max_by_key(|b| {
            let both = b.cards.intersection(&cards).count() as i64;
            both - b.cards.difference(&cards).count() as i64
        })
        .filter(|b| b.cards.intersection(&cards).count() > 0);
    let mut out = String::from("null");
    if let Some(near) = near {
        let names: Set<String> = cards.iter().map(|c| c.1.clone()).collect();
        // the kinds of cards that are not here go
        let there: Map<(Sym, Sym), Kind> = near
            .kinds
            .iter()
            .filter(|(_, k)| {
                k.card.is_none_or(|c| {
                    let c = c.as_str();
                    names.iter().any(|n| {
                        n == c
                            || n.starts_with(&format!("{c} //"))
                            || n.ends_with(&format!("// {c}"))
                    }) || net
                        .kinds
                        .values()
                        .any(|k| k.card.is_some_and(|o| o.as_str() == c))
                })
            })
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        let new = net.kinds.keys().filter(|k| !base.contains(*k)).count();
        let lacking = net
            .kinds
            .keys()
            .filter(|k| !base.contains(*k) && !there.contains_key(*k))
            .count();
        let extra = there.keys().filter(|k| !net.kinds.contains_key(*k)).count();
        let apart = there
            .iter()
            .filter(|(k, v)| !base.contains(*k) && seed.get(*k).is_some_and(|s| s != *v))
            .count();
        let mut tried = String::from("null");
        if net.transitions.len() < 12_000 {
            let mut marks_now = near.marks.clone();
            let mut from = there.clone();
            let mut passes = vec![];
            let mut last;
            loop {
                let began = std::time::Instant::now();
                let mut builder =
                    Builder::new(deck_a, deck_b, zero, Some(&from), depth, Some(graph));
                builder.net.most = most;
                builder.net.breath = breath.clone();
                builder.legend_marks = marks_now.clone();
                last = builder.build();
                passes.push(format!("{:.1}", 1000.0 * began.elapsed().as_secs_f64()));
                if passes.len() > 6 {
                    break;
                }
                if !builder.legend_missed.is_empty() {
                    marks_now.extend(builder.legend_missed);
                    continue;
                }
                if last
                    .kinds
                    .keys()
                    .all(|k| from.contains_key(k) || last.builder_base_kinds.contains(k))
                {
                    break;
                }
                from = (*last.kinds).clone();
            }
            let moves = |n: &PetriNet| -> std::collections::HashMap<Sym, String> {
                n.transitions
                    .iter()
                    .map(|(id, t)| (id, t.to_ir().json(false)))
                    .collect()
            };
            let (mine, theirs) = (moves(net), moves(&last));
            let gone = mine.keys().filter(|k| !theirs.contains_key(*k)).count();
            let more = theirs.keys().filter(|k| !mine.contains_key(*k)).count();
            let other = mine
                .iter()
                .filter(|(k, v)| theirs.get(*k).is_some_and(|t| t != *v))
                .count();
            let order = net
                .transitions
                .iter()
                .map(|(id, _)| id)
                .eq(last.transitions.iter().map(|(id, _)| id));
            let marking = net.to_ir().json(false) == last.to_ir().json(false);
            tried = format!(
                "{{\"ms\":[{}],\"gone\":{gone},\"more\":{more},\"other\":{other},\"sameOrder\":{order},\"samePrint\":{marking},\"kinds\":{},\"sameKinds\":{}}}",
                passes.join(","),
                last.kinds.len(),
                net.kinds.len() == last.kinds.len()
                    && net.kinds.keys().all(|k| last.kinds.contains_key(k))
            );
        }
        out = format!(
            "{{\"added\":{},\"left\":{},\"sameDepth\":{},\"derived\":{new},\"lacking\":{lacking},\"extra\":{extra},\"apart\":{apart},\"tried\":{tried}}}",
            cards.difference(&near.cards).count(),
            near.cards.difference(&cards).count(),
            near.depth == depth
        );
    }
    let list: Vec<String> = told
        .iter()
        .map(|(ms, moves, kinds, from)| format!("[{ms:.1},{moves},{kinds},{from}]"))
        .collect();
    println!(
        "PASSES|{{\"cards\":{},\"builds\":[{}],\"marks\":{},\"old\":{out}}}",
        cards.len(),
        list.join(","),
        marks.len()
    );
    if before.len() == 12 {
        before.remove(0);
    }
    before.push(Before {
        cards,
        depth,
        kinds: (*net.kinds).clone(),
        marks: marks.clone(),
    });
}
