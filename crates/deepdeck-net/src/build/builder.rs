//! Port of `petri_builder.py` (396 live lines): the build order, and `build_petri_net`.
//!
//! `Builder::build` calls every rule family's passes in the order the net needs: card places, statics (they change casts),
//! triggers and abilities, casts, the control net.

use super::core::{Builder, counters_entered_with};
use super::tools::{parts, text_of, type_line};
use super::unread::{answers, color_changes, text_gaps, unmapped};
use crate::cards::cast_profile::{TURNS_AHEAD, entering_options};
use crate::cards::face_down::FACE_DOWN;
use crate::cards::graph::other;
use crate::cards::readers::{
    animation, animation_colors, counter_lock, counter_tax, damage_lifegain, earthbent,
    effect_paths, free_lock, is_type, keywords, number, own_counter, power, split_faces, toughness,
    untaps_entered, x_entering,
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
/// The colours one creature is given protection from in the net v5 reads, each set of them a kind of its own.
const STACKED_PROTECTIONS: usize = 2;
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
            } else if name == *FACE_DOWN {
                self.kind_mut(side, name).card_copy = false; // a card, but which one is not known (`gone_to`)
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
            kind.colors_set = animation_colors(definition).map(|(_, colors)| colors);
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
        self.net.breath.stage("copy_token_kinds", &self.net);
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
        self.net.breath.stage("classify_statics", &self.net);
        self.cards_given_time();
        self.net.breath.stage("cards_given_time", &self.net);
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
        self.mass_returns_there();
        self.watch_enters();
        self.net.breath.stage("watch_enters", &self.net);
        self.watch_created_triggers();
        self.net.breath.stage("watch_created_triggers", &self.net);
        for side in sides {
            for (name, definition) in self.cards_of(side) {
                for (index, rule) in rules_of(&definition).iter().enumerate() {
                    if rule.kind() == "triggeredAbility"
                        && !damage_lifegain(rule)
                        && counter_lock(rule).is_none()
                        && free_lock(rule).is_none()
                        && counter_tax(rule).is_none()
                        && !untaps_entered(rule)
                    {
                        self.now_reading(side, name, index as i64);
                        self.trigger(side, name, index as i64, rule);
                    }
                }
            }
        }
        self.declared_parts();
        self.net.breath.stage("declared_parts", &self.net);
        for side in sides {
            for (name, definition) in self.cards_of(side) {
                let rules = rules_of(&definition);
                for (index, rule) in rules.iter().enumerate() {
                    let (index, ability) = (index as i64, rule.get("ability"));
                    self.now_reading(side, name, index);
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
                self.reading = None;
                if is_type(&definition, "Land".into()) {
                    self.basic_mana(side, name, &definition, &rules);
                }
            }
        }
        self.settle_bases();
        self.given_land_types();
        self.net.breath.stage("given_land_types", &self.net);
        self.command_zones();
        self.casts();
        self.net.breath.stage("casts", &self.net);
        self.settle_bases();
        self.granted_flashbacks();
        self.net.breath.stage("granted_flashbacks", &self.net);
        self.settle_bases();
        self.given_time_suspends();
        self.net.breath.stage("given_time_suspends", &self.net);
        self.given_casts();
        self.net.breath.stage("given_casts", &self.net);
        self.settle_bases();
        self.play_exiled();
        self.net.breath.stage("play_exiled", &self.net);
        self.filtered_exiles();
        self.net.breath.stage("filtered_exiles", &self.net);
        self.settle_bases();
        self.entry_discards();
        self.net.breath.stage("entry_discards", &self.net);
        self.settle_bases();
        self.animations();
        self.settle_bases();
        self.animated_variants();
        self.net.breath.stage("animated_variants", &self.net);
        self.settle_bases();
        self.installed_triggers();
        self.net.breath.stage("installed_triggers", &self.net);
        self.settle_bases();
        self.owed_pick_moves();
        self.net.breath.stage("owed_pick_moves", &self.net);
        self.settle_bases();
        self.recast_casts();
        self.net.breath.stage("recast_casts", &self.net);
        self.settle_bases();
        self.picked_enters(None);
        self.net.breath.stage("picked_enters", &self.net);
        self.settle_bases();
        self.granted_abilities();
        self.net.breath.stage("granted_abilities", &self.net);
        self.settle_bases();
        self.granted_returns();
        self.net.breath.stage("granted_returns", &self.net);
        self.settle_bases();
        self.copies_for_each_target();
        self.net.breath.stage("copies_for_each_target", &self.net);
        self.named_searches();
        self.net.breath.stage("named_searches", &self.net);
        self.derived_abilities();
        self.net.breath.stage("derived_abilities", &self.net);
        self.fights();
        self.net.breath.stage("fights", &self.net);
        self.untargetable_targets();
        self.net.breath.stage("untargetable_targets", &self.net);
        self.searches_of_the_target();
        self.net.breath.stage("searches_of_the_target", &self.net);
        self.blank_moves();
        self.net.breath.stage("blank_moves", &self.net);
        self.prowess();
        self.net.breath.stage("prowess", &self.net);
        self.enchanted_costs_less();
        self.net.breath.stage("enchanted_costs_less", &self.net);
        self.equipment_moves();
        self.shrouded_equips();
        self.net.breath.stage("equipment_moves", &self.net);
        self.exile_instead();
        self.net.breath.stage("exile_instead", &self.net);
        self.sweeps();
        self.net.breath.stage("sweeps", &self.net);
        self.destroy_each();
        self.net.breath.stage("destroy_each", &self.net);
        self.add_land_untaps(None);
        self.net.breath.stage("add_land_untaps", &self.net);
        self.poison_grants();
        self.net.breath.stage("poison_grants", &self.net);
        self.speeds();
        self.net.breath.stage("speeds", &self.net);
        self.kind_colors();
        self.net.breath.stage("kind_colors", &self.net);
        self.graveyard_types();
        self.net.breath.stage("graveyard_types", &self.net);
        self.turn_draws();
        self.net.breath.stage("turn_draws", &self.net);
        super::turn::add_control_net(&mut self.net);
        self.second_main_phases();
        self.time_counters();
        self.net.breath.stage("time_counters", &self.net);
        self.later_triggers();
        self.net.breath.stage("later_triggers", &self.net);
        self.mana_of_the_countered();
        self.net.breath.stage("mana_of_the_countered", &self.net);
        self.target_mana_values();
        self.net.breath.stage("target_mana_values", &self.net);
        self.converge_targets();
        self.net.breath.stage("converge_targets", &self.net);
        self.blocked_targets();
        self.net.breath.stage("blocked_targets", &self.net);
        self.sweep_fates();
        self.net.breath.stage("sweep_fates", &self.net);
        self.typed_bonus_fades();
        self.net.breath.stage("typed_bonus_fades", &self.net);
        self.convoke_taps();
        self.net.breath.stage("convoke_taps", &self.net);
        self.waterbend_taps();
        self.net.breath.stage("waterbend_taps", &self.net);
        self.blocked_attacker_shrinks();
        self.net.breath.stage("blocked_attacker_shrinks", &self.net);
        self.blocked_grants();
        self.net.breath.stage("blocked_grants", &self.net);
        self.proliferates();
        self.net.breath.stage("proliferates", &self.net);
        self.sagas();
        self.net.breath.stage("sagas", &self.net);
        self.land_copies();
        self.net.breath.stage("land_copies", &self.net);
        self.amasses();
        self.net.breath.stage("amasses", &self.net);
        self.earthbends();
        self.net.breath.stage("earthbends", &self.net);
        self.granted_mana();
        self.net.breath.stage("granted_mana", &self.net);
        self.tapped_creature_mana();
        self.net.breath.stage("tapped_creature_mana", &self.net);
        self.tolls_paid();
        self.net.breath.stage("tolls_paid", &self.net);
        self.sacrifices_asked();
        self.net.breath.stage("sacrifices_asked", &self.net);
        self.mass_returns();
        self.net.breath.stage("mass_returns", &self.net);
        self.edicts();
        self.net.breath.stage("edicts", &self.net);
        self.offered_sacrifices();
        self.net.breath.stage("offered_sacrifices", &self.net);
        self.attack_restrictions();
        self.net.breath.stage("attack_restrictions", &self.net);
        self.power_block_restrictions();
        self.net.breath.stage("power_block_restrictions", &self.net);
        self.combat_restrictions();
        self.net.breath.stage("combat_restrictions", &self.net);
        self.attacks_alone();
        self.net.breath.stage("attacks_alone", &self.net);
        self.regenerations();
        self.net.breath.stage("regenerations", &self.net);
        self.zero_toughness_dies();
        self.net.breath.stage("zero_toughness_dies", &self.net);
        self.damage_leaves();
        self.net.breath.stage("damage_leaves", &self.net);
        self.damage_regenerations();
        self.net.breath.stage("damage_regenerations", &self.net);
        self.dooms();
        self.net.breath.stage("dooms", &self.net);
        self.legend_rule();
        self.net.breath.stage("legend_rule", &self.net);
        self.aura_links();
        self.net.breath.stage("aura_links", &self.net);
        self.aura_abilities();
        self.net.breath.stage("aura_abilities", &self.net);
        self.attached_activation_prohibitions();
        self.net
            .breath
            .stage("attached_activation_prohibitions", &self.net);
        self.chosen_names();
        self.net.breath.stage("chosen_names", &self.net);
        self.auras_fall();
        self.net.breath.stage("auras_fall", &self.net);
        self.auras_leave();
        self.net.breath.stage("auras_leave", &self.net);
        self.count_bonuses();
        self.net.breath.stage("count_bonuses", &self.net);
        self.enchanted_sizes_kept();
        self.net.breath.stage("enchanted_sizes_kept", &self.net);
        self.artifacts_leave();
        self.net.breath.stage("artifacts_leave", &self.net);
        self.permanent_counters_leave();
        self.net.breath.stage("permanent_counters_leave", &self.net);
        self.anthems_leave();
        self.net.breath.stage("anthems_leave", &self.net);
        self.suppressions_leave();
        self.net.breath.stage("suppressions_leave", &self.net);
        self.chosen_names_leave();
        self.net.breath.stage("chosen_names_leave", &self.net);
        self.left_this_turn();
        self.net.breath.stage("left_this_turn", &self.net);
        self.activation_gates();
        self.net.breath.stage("activation_gates", &self.net);
        self.free_cost_gates();
        self.net.breath.stage("free_cost_gates", &self.net);
        self.casts_counted();
        self.net.breath.stage("casts_counted", &self.net);
        self.spells_set_aside();
        self.net.breath.stage("spells_set_aside", &self.net);
        self.next_spells_copied();
        self.net.breath.stage("next_spells_copied", &self.net);
        self.own_graveyard_gates();
        self.net.breath.stage("own_graveyard_gates", &self.net);
        self.mana_while();
        self.net.breath.stage("mana_while", &self.net);
        self.mana_counted();
        self.net.breath.stage("mana_counted", &self.net);
        self.mana_colors();
        self.net.breath.stage("mana_colors", &self.net);
        self.emptied_sources();
        self.net.breath.stage("emptied_sources", &self.net);
        self.stay_tapped();
        self.net.breath.stage("stay_tapped", &self.net);
        self.copies_aimed();
        self.net.breath.stage("copies_aimed", &self.net);
        let keepable = self.keepable_spells();
        self.enters_then_aims();
        self.net.breath.stage("enters_then_aims", &self.net);
        self.held_targets();
        self.net.breath.stage("held_targets", &self.net);
        self.kept_spells(&keepable);
        self.net.breath.stage("kept_spells", &self.net);
        self.copy_stack_items(&keepable);
        self.net.breath.stage("copy_stack_items", &self.net);
        self.held_activations();
        self.net.breath.stage("held_activations", &self.net);
        self.exile_returns();
        self.net.breath.stage("exile_returns", &self.net);
        self.graveyard_enter_returns();
        self.net.breath.stage("graveyard_enter_returns", &self.net);
        self.until_returns();
        self.net.breath.stage("until_returns", &self.net);
        self.draws_at_once();
        self.net.breath.stage("draws_at_once", &self.net);
        self.targeting_paid();
        self.net.breath.stage("targeting_paid", &self.net);
        self.discard_requests();
        self.random_discards();
        self.net.breath.stage("discard_requests", &self.net);
        self.put_back_requests();
        self.net.breath.stage("put_back_requests", &self.net);
        self.look_requests();
        self.net.breath.stage("look_requests", &self.net);
        self.dig_requests();
        self.net.breath.stage("dig_requests", &self.net);
        self.turned_by_digs();
        self.net.breath.stage("turned_by_digs", &self.net);
        self.given_first();
        self.net.breath.stage("given_first", &self.net);
        self.exiled_first();
        self.net.breath.stage("exiled_first", &self.net);
        self.damage_dealt();
        self.net.breath.stage("damage_dealt", &self.net);
        self.own_entries();
        self.net.breath.stage("own_entries", &self.net);
        self.counted_entries();
        self.net.breath.stage("counted_entries", &self.net);
        self.arrivals_from_no_library();
        self.net.breath.stage("arrivals_from_no_library", &self.net);
        self.enters_attached();
        self.net.breath.stage("enters_attached", &self.net);
        self.owed_picks_first();
        self.net.breath.stage("owed_picks_first", &self.net);
        self.player_protection();
        self.net.breath.stage("player_protection", &self.net);
        self.dredges();
        self.net.breath.stage("dredges", &self.net);
        self.delayed_exile_moves();
        self.net.breath.stage("delayed_exile_moves", &self.net);
        self.undying_returns();
        self.net.breath.stage("undying_returns", &self.net);
        self.persist_returns();
        self.net.breath.stage("persist_returns", &self.net);
        self.targeted_signals();
        self.net.breath.stage("targeted_signals", &self.net);
        self.damage_signals();
        self.net.breath.stage("damage_signals", &self.net);
        self.delayed_return_moves();
        self.net.breath.stage("delayed_return_moves", &self.net);
        self.delayed_flicker_moves();
        self.net.breath.stage("delayed_flicker_moves", &self.net);
        self.earth_returns();
        self.net.breath.stage("earth_returns", &self.net);
        self.leaving_kinds();
        self.net.breath.stage("leaving_kinds", &self.net);
        self.zone_change_signals();
        self.net.breath.stage("zone_change_signals", &self.net);
        self.attached_death_signals();
        self.net.breath.stage("attached_death_signals", &self.net);
        self.granted_return_deaths();
        self.net.breath.stage("granted_return_deaths", &self.net);
        self.installed_signals();
        self.net.breath.stage("installed_signals", &self.net);
        self.combat_signals();
        self.net.breath.stage("combat_signals", &self.net);
        self.attack_declarations();
        self.net.breath.stage("attack_declarations", &self.net);
        self.destructions_watched();
        self.net.breath.stage("destructions_watched", &self.net);
        self.life_gain_bonuses();
        self.net.breath.stage("life_gain_bonuses", &self.net);
        self.player_signals();
        self.net.breath.stage("player_signals", &self.net);
        self.repeated_processes();
        self.net.breath.stage("repeated_processes", &self.net);
        self.library_seen_leaves();
        self.net.breath.stage("library_seen_leaves", &self.net);
        self.milled_names();
        self.net.breath.stage("milled_names", &self.net);
        self.commanders_on_top();
        self.known_library_order();
        self.net.breath.stage("known_library_order", &self.net);
        self.from_elsewhere();
        self.net.breath.stage("from_elsewhere", &self.net);
        self.graveyard_arrivals();
        self.net.breath.stage("graveyard_arrivals", &self.net);
        self.unseen_draws();
        self.net.breath.stage("unseen_draws", &self.net);
        self.triggered_untaps();
        self.net.breath.stage("triggered_untaps", &self.net);
        self.triggers_by_value();
        self.net.breath.stage("triggers_by_value", &self.net);
        self.forced_triggers();
        self.net.breath.stage("forced_triggers", &self.net);
        self.countered_triggers();
        self.net.breath.stage("countered_triggers", &self.net);
        self.attach_at_once();
        self.net.breath.stage("attach_at_once", &self.net);
        self.untaps_at_once();
        self.net.breath.stage("untaps_at_once", &self.net);
        self.chosen_untaps();
        self.net.breath.stage("chosen_untaps", &self.net);
        self.annihilators();
        self.net.breath.stage("annihilators", &self.net);
        self.symbol_ways();
        self.net.breath.stage("symbol_ways", &self.net);
        self.colors_spent_counters();
        self.net.breath.stage("colors_spent_counters", &self.net);
        self.sunbursts();
        self.net.breath.stage("sunbursts", &self.net);
        self.own_discards_named();
        self.net.breath.stage("own_discards_named", &self.net);
        self.target_controller_draws();
        self.net.breath.stage("target_controller_draws", &self.net);
        self.targeted_pumps();
        self.net.breath.stage("targeted_pumps", &self.net);
        self.walkers_die();
        self.net.breath.stage("walkers_die", &self.net);
        self.self_pumps_shared();
        self.net.breath.stage("self_pumps_shared", &self.net);
        self.lost_players_triggers();
        self.net.breath.stage("lost_players_triggers", &self.net);
        self.flashback_targets();
        self.net.breath.stage("flashback_targets", &self.net);
        self.offers_paid();
        self.net.breath.stage("offers_paid", &self.net);
        self.delves();
        self.net.breath.stage("delves", &self.net);
        self.manaless_casts();
        self.net.breath.stage("manaless_casts", &self.net);
        self.graveyard_stays();
        self.net.breath.stage("graveyard_stays", &self.net);
        self.graveyard_leave_counters();
        self.net.breath.stage("graveyard_leave_counters", &self.net);
        self.life_payments();
        self.net.breath.stage("life_payments", &self.net);
        self.attacks_declared_first();
        self.net.breath.stage("attacks_declared_first", &self.net);
        self.attack_requirements();
        self.net.breath.stage("attack_requirements", &self.net);
        self.conditions_read_after_costs();
        self.net
            .breath
            .stage("conditions_read_after_costs", &self.net);
        self.marks_follow();
        self.net.breath.stage("marks_follow", &self.net);
        self.read_flags();
        self.net.breath.stage("read_flags", &self.net);
        self.sources_enter_tapped();
        self.net.breath.stage("sources_enter_tapped", &self.net);
        self.lands_set_enter();
        self.net.breath.stage("lands_set_enter", &self.net);
        self.enters_tapped();
        self.net.breath.stage("enters_tapped", &self.net);
        self.untaps_entered();
        self.net.breath.stage("untaps_entered", &self.net);
        self.tapped_arrivals();
        self.net.breath.stage("tapped_arrivals", &self.net);
        self.life_gain_prohibited();
        self.net.breath.stage("life_gain_prohibited", &self.net);
        // the presence, count and tally guards: every kind of the card is now known
        let late = self.late_guards();
        self.net.settle_guards(&late);
        self.draws_replaced();
        self.net.breath.stage("draws_replaced", &self.net);
        self.draw_signals();
        self.net.breath.stage("draw_signals", &self.net);
        self.hunts_go_on();
        self.net.breath.stage("hunts_go_on", &self.net);
        self.land_names();
        self.net.breath.stage("land_names", &self.net);
        self.restricted_mana();
        self.net.breath.stage("restricted_mana", &self.net);
        self.colors_kept();
        self.net.breath.stage("colors_kept", &self.net);
        self.mana_kept();
        self.net.breath.stage("mana_kept", &self.net);
        self.searches_forgotten();
        self.net.breath.stage("searches_forgotten", &self.net);
        self.counter_locks();
        self.net.breath.stage("counter_locks", &self.net);
        self.locks();
        self.net.breath.stage("locks", &self.net);
        self.mana_multiplied();
        self.net.breath.stage("mana_multiplied", &self.net);
        self.lands_set();
        self.net.breath.stage("lands_set", &self.net);
        self.land_mana_replaced();
        self.net.breath.stage("land_mana_replaced", &self.net);
        self.free_locks();
        self.net.breath.stage("free_locks", &self.net);
        self.untap_locks();
        self.net.breath.stage("untap_locks", &self.net);
        self.draw_locks();
        self.net.breath.stage("draw_locks", &self.net);
        self.sources_in_play();
        self.net.breath.stage("sources_in_play", &self.net);
        self.legend_arrivals();
        self.net.breath.stage("legend_arrivals", &self.net);
        self.legendary_spells();
        self.net.breath.stage("legendary_spells", &self.net);
        self.mana_spent();
        self.net.breath.stage("mana_spent", &self.net);
        self.typed_counters();
        self.net.breath.stage("typed_counters", &self.net);
        self.marks_leave();
        self.net.breath.stage("marks_leave", &self.net);
        self.stack_waits();
        self.net.breath.stage("stack_waits", &self.net);
        self.draws_atomic();
        self.net.breath.stage("draws_atomic", &self.net);
        for side in self.net.players.clone() {
            // what a player gave up by its own plays, for a reading several turns long (`turn_tree`): no move reads it
            for own in ["paid", "drew"] {
                self.rule_place(sym!("{own}:{side}"), side);
            }
        }
        self.graveyards_exiled();
        self.net.breath.stage("graveyards_exiled", &self.net);
        self.exiled_by_name();
        self.net.breath.stage("exiled_by_name", &self.net);
        self.exiles_counted();
        self.net.breath.stage("exiles_counted", &self.net);
        self.graveyards_counted();
        self.net.breath.stage("graveyards_counted", &self.net);
        self.own_attacks_counted();
        self.net.breath.stage("own_attacks_counted", &self.net);
        self.reflexes_end();
        self.net.breath.stage("reflexes_end", &self.net);
        self.combat_is_over();
        self.net.breath.stage("combat_is_over", &self.net);
        self.whole_zones_left();
        self.net.breath.stage("whole_zones_left", &self.net);
        self.commander_damage();
        self.commanders_leave();
        self.command_abilities();
        self.net.breath.stage("commanders", &self.net);
        self.nameless_places();
        for (card, part) in std::mem::take(&mut self.unread_parts) {
            self.net.unread.entry(card).or_default().push(part);
        }
        merge_duplicates(&mut self.net);
        self.net.transitions.close();
        crate::moves::attach(&mut self.net);
        self.net.builder_base_kinds = std::mem::take(&mut self.base_kinds);
        std::mem::take(&mut self.net)
    }

    /// A place whose zone has no name is a mistake of the net: what goes there is nowhere any move looks for it. Each is
    /// said, as what is not read is.
    fn nameless_places(&mut self) {
        let lost: Vec<Sym> = self
            .net
            .places
            .keys()
            .copied()
            .filter(|place| place.starts_with(':'))
            .collect();
        debug_assert!(lost.is_empty(), "places without a zone: {lost:?}");
        for place in lost {
            self.said(sym!("no zone{place}"));
        }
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
    built(
        deck_a,
        deck_b,
        zero_test_library,
        known_depth,
        most,
        &Form {
            written: Some(STACKED_PROTECTIONS),
            together: true,
            proof: false,
        },
        breath,
    )
}

/// The compact net, which no agent reads yet: one model kind for a creature given any protections, whose moves are written
/// when a position holds it (`shields`), and a sacrifice and the trigger it makes in two moves (`reflexes`).
pub fn build_short_net(
    deck_a: &[Ir],
    deck_b: &[Ir],
    zero_test_library: bool,
    known_depth: usize,
    most: Option<usize>,
    breath: &crate::stop::Breath,
) -> PetriNet {
    built(
        deck_a,
        deck_b,
        zero_test_library,
        known_depth,
        most,
        &Form {
            written: None,
            together: false,
            proof: false,
        },
        breath,
    )
}

/// How a net is written.
struct Form {
    /// The protections one creature is given at most, each set a kind (`Builder::written`).
    written: Option<usize>,
    /// `Builder::together`.
    together: bool,
    /// The reference of the compact net: a creature given protection once blocked stays blocked (`PetriNet::written`).
    proof: bool,
}

/// The whole net the compact one is compared with: each set of at most `colors` protections written out as a kind of its own (`Builder::written`).
pub fn build_written_net(deck_a: &[Ir], deck_b: &[Ir], colors: usize) -> PetriNet {
    built(
        deck_a,
        deck_b,
        false,
        0,
        None,
        &Form {
            written: Some(colors),
            together: false,
            proof: true,
        },
        &crate::stop::Breath::default(),
    )
}

/// The net with a sacrifice and the trigger it makes in one move for each pair of choices (`Builder::together`).
pub fn build_net_together(deck_a: &[Ir], deck_b: &[Ir]) -> PetriNet {
    built(
        deck_a,
        deck_b,
        false,
        0,
        None,
        &Form {
            written: None,
            together: true,
            proof: false,
        },
        &crate::stop::Breath::default(),
    )
}

fn built(
    deck_a: &[Ir],
    deck_b: &[Ir],
    zero_test_library: bool,
    known_depth: usize,
    most: Option<usize>,
    form: &Form,
    breath: &crate::stop::Breath,
) -> PetriNet {
    let mut legend_marks: Set<Sym> = Set::default();
    let mut made = |seed: Option<&Map<(Sym, Sym), Kind>>, graph: Option<&Ir>| {
        loop {
            let mut builder =
                Builder::new(deck_a, deck_b, zero_test_library, seed, known_depth, graph);
            builder.net.most = most;
            builder.written = form.written;
            builder.together = form.together;
            builder.net.written = form.proof;
            builder.net.breath = breath.clone();
            builder.legend_marks = legend_marks.clone();
            let net = builder.build();
            if builder.legend_missed.is_empty() {
                return (net, builder.graph);
            }
            // a legendary card arrives in a way no move made when the legend rule was written: its moves are missing
            legend_marks.extend(builder.legend_missed);
        }
    };
    let (mut net, graph) = made(None, None);
    let mut known: Set<(Sym, Sym)> = net.builder_base_kinds.clone();
    for _ in 1..KIND_PASSES {
        if net.kinds.keys().all(|key| known.contains(key)) {
            break;
        }
        let seed = net.kinds.clone();
        known = seed.keys().copied().collect();
        drop(std::mem::take(&mut net)); // (one net at a time in memory)
        net = made(Some(&seed), Some(&graph)).0;
    }
    net.most = None;
    let cards: Vec<Ir> = deck_a.iter().chain(deck_b).cloned().collect();
    // what the build said of each card, but what it took back since, and a search no card of the deck answers: that is read
    let mut said = std::mem::replace(&mut net.unread, text_gaps(&cards));
    for parts in said.values_mut() {
        parts.retain(|part| {
            let key = part.split("@rules[").next().unwrap_or_default();
            !key.ends_with(":noMatch")
                && net
                    .unclassified
                    .get(&Sym::from(key))
                    .is_some_and(|n| *n > 0)
        });
    }
    said.retain(|_, parts| !parts.is_empty());
    for told in [
        unmapped(&graph),
        color_changes(&cards),
        answers(&cards, None).0,
        said,
    ] {
        for (name, parts) in told {
            let held = net.unread.entry(name).or_default();
            // (a part of a rule the graph told already, by its whole path; the part alone stays)
            let new: Vec<Sym> = parts
                .into_iter()
                .filter(|part| {
                    let told = |known: &Sym| known.starts_with(part.as_str());
                    !held.contains(part) && !(part.contains("@rules[") && held.iter().any(told))
                })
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
