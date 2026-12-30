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
thread_local! {
    /// What each stage of the builds of this thread took: its name, ms, the moves after it.
    pub static TIMES: std::cell::RefCell<Vec<(&'static str, f64, usize)>> = const { std::cell::RefCell::new(Vec::new()) };
}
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

    fn kind_mut(&mut self, side: Sym, kind: Sym) -> &mut Kind {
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
    fn step<R>(&mut self, name: &'static str, stage: impl FnOnce(&mut Self) -> R) -> R {
        let before = std::time::Instant::now();
        let out = stage(self);
        let ms = before.elapsed().as_secs_f64() * 1000.0;
        TIMES.with_borrow_mut(|all| all.push((name, ms, self.net.transitions.len())));
        out
    }
    pub fn build(&mut self) -> PetriNet {
        let sides = SIDES.map(Sym::from);
        for side in sides {
            for (name, definition) in self.cards_of(side) {
                self.card_and_kind(side, name, &definition);
            }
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
        self.step("copy_token_kinds", Self::copy_token_kinds);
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
        self.step("classify_statics", Self::classify_statics);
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
        self.step("watch_enters", Self::watch_enters);
        self.step("watch_created_triggers", Self::watch_created_triggers);
        for side in sides {
            for (name, definition) in self.cards_of(side) {
                for (index, rule) in rules_of(&definition).iter().enumerate() {
                    if rule.kind() == "triggeredAbility"
                        && !damage_lifegain(rule)
                        && counter_lock(rule).is_none()
                        && free_lock(rule).is_none()
                        && !untaps_entered(rule)
                    {
                        self.step("trigger", |b| b.trigger(side, name, index as i64, rule));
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
                        ("manaAbility", _) => self.step("mana_ability", |b| {
                            b.mana_ability(side, name, index, rule, &definition)
                        }),
                        ("activatedAbility", _) => {
                            self.step("activated", |b| b.activated(side, name, index, rule))
                        }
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
                            self.step("activated", |b| b.activated(side, name, index, &whole));
                        }
                        _ => {}
                    }
                }
                if is_type(&definition, "Land".into()) {
                    self.basic_mana(side, name, &definition, &rules);
                }
            }
        }
        self.step("settle_bases", Self::settle_bases);
        self.step("given_land_types", Self::given_land_types);
        self.step("casts", Self::casts);
        self.step("settle_bases", Self::settle_bases);
        self.step("granted_flashbacks", Self::granted_flashbacks);
        self.step("settle_bases", Self::settle_bases);
        self.step("given_casts", Self::given_casts);
        self.step("settle_bases", Self::settle_bases);
        self.step("play_exiled", Self::play_exiled);
        self.step("settle_bases", Self::settle_bases);
        self.step("entry_discards", Self::entry_discards);
        self.step("settle_bases", Self::settle_bases);
        self.step("animated_variants", Self::animated_variants);
        self.step("settle_bases", Self::settle_bases);
        self.step("installed_triggers", Self::installed_triggers);
        self.step("settle_bases", Self::settle_bases);
        self.step("owed_pick_moves", Self::owed_pick_moves);
        self.step("settle_bases", Self::settle_bases);
        self.step("recast_casts", Self::recast_casts);
        self.step("settle_bases", Self::settle_bases);
        self.step("picked_enters", |b| b.picked_enters(None));
        self.step("settle_bases", Self::settle_bases);
        self.step("granted_abilities", Self::granted_abilities);
        self.step("settle_bases", Self::settle_bases);
        self.step("granted_returns", Self::granted_returns);
        self.step("settle_bases", Self::settle_bases);
        self.step("copies_for_each_target", Self::copies_for_each_target);
        self.step("named_searches", Self::named_searches);
        self.step("derived_abilities", Self::derived_abilities);
        self.step("fights", Self::fights);
        self.step("untargetable_targets", Self::untargetable_targets);
        self.step("searches_of_the_target", Self::searches_of_the_target);
        self.step("blank_moves", Self::blank_moves);
        self.step("prowess", Self::prowess);
        self.step("equipment_moves", Self::equipment_moves);
        self.step("exile_instead", Self::exile_instead);
        self.step("sweeps", Self::sweeps);
        self.step("destroy_each", Self::destroy_each);
        self.step("add_land_untaps", |b| b.add_land_untaps(None));
        self.step("poison_grants", Self::poison_grants);
        self.step("kind_colors", Self::kind_colors);
        self.step("graveyard_types", Self::graveyard_types);
        self.step("turn_draws", Self::turn_draws);
        self.step("control_net", |b| super::turn::add_control_net(&mut b.net));
        self.step("time_counters", Self::time_counters);
        self.step("later_triggers", Self::later_triggers);
        self.step("target_mana_values", Self::target_mana_values);
        self.step("converge_targets", Self::converge_targets);
        self.step("blocked_targets", Self::blocked_targets);
        self.step("sweep_fates", Self::sweep_fates);
        self.step("convoke_taps", Self::convoke_taps);
        self.step("blocked_attacker_shrinks", Self::blocked_attacker_shrinks);
        self.step("blocked_grants", Self::blocked_grants);
        self.step("proliferates", Self::proliferates);
        self.step("sagas", Self::sagas);
        self.step("land_copies", Self::land_copies);
        self.step("amasses", Self::amasses);
        self.step("earthbends", Self::earthbends);
        self.step("tapped_creature_mana", Self::tapped_creature_mana);
        self.step("sacrifices_asked", Self::sacrifices_asked);
        self.step("edicts", Self::edicts);
        self.step("offered_sacrifices", Self::offered_sacrifices);
        self.step("attack_restrictions", Self::attack_restrictions);
        self.step("power_block_restrictions", Self::power_block_restrictions);
        self.step("regenerations", Self::regenerations);
        self.step("zero_toughness_dies", Self::zero_toughness_dies);
        self.step("damage_leaves", Self::damage_leaves);
        self.step("damage_regenerations", Self::damage_regenerations);
        self.step("dooms", Self::dooms);
        self.step("legend_rule", Self::legend_rule);
        self.step("aura_links", Self::aura_links);
        self.step("aura_abilities", Self::aura_abilities);
        self.step(
            "attached_activation_prohibitions",
            Self::attached_activation_prohibitions,
        );
        self.step("chosen_names", Self::chosen_names);
        self.step("auras_fall", Self::auras_fall);
        self.step("auras_leave", Self::auras_leave);
        self.step("count_bonuses", Self::count_bonuses);
        self.step("artifacts_leave", Self::artifacts_leave);
        self.step("permanent_counters_leave", Self::permanent_counters_leave);
        self.step("anthems_leave", Self::anthems_leave);
        self.step("suppressions_leave", Self::suppressions_leave);
        self.step("chosen_names_leave", Self::chosen_names_leave);
        self.step("left_this_turn", Self::left_this_turn);
        self.step("activation_gates", Self::activation_gates);
        self.step("free_cost_gates", Self::free_cost_gates);
        self.step("mana_while", Self::mana_while);
        self.step("mana_counted", Self::mana_counted);
        self.step("emptied_sources", Self::emptied_sources);
        self.step("stay_tapped", Self::stay_tapped);
        let keepable = self.step("keepable_spells", |b| b.keepable_spells());
        self.step("held_targets", Self::held_targets);
        self.step("kept_spells", |b| b.kept_spells(&keepable));
        self.step("copy_stack_items", |b| b.copy_stack_items(&keepable));
        self.step("held_activations", Self::held_activations);
        self.step("exile_returns", Self::exile_returns);
        self.step("graveyard_enter_returns", Self::graveyard_enter_returns);
        self.step("until_returns", Self::until_returns);
        self.step("draws_at_once", Self::draws_at_once);
        self.step("targeting_paid", Self::targeting_paid);
        self.step("discard_requests", Self::discard_requests);
        self.step("put_back_requests", Self::put_back_requests);
        self.step("look_requests", Self::look_requests);
        self.step("dig_requests", Self::dig_requests);
        self.step("turned_by_digs", Self::turned_by_digs);
        self.step("given_first", Self::given_first);
        self.step("exiled_first", Self::exiled_first);
        self.step("damage_dealt", Self::damage_dealt);
        self.step("own_entries", Self::own_entries);
        self.step("counted_entries", Self::counted_entries);
        self.step("enters_attached", Self::enters_attached);
        self.step("owed_picks_first", Self::owed_picks_first);
        self.step("player_protection", Self::player_protection);
        self.step("dredges", Self::dredges);
        self.step("delayed_exile_moves", Self::delayed_exile_moves);
        self.step("undying_returns", Self::undying_returns);
        self.step("persist_returns", Self::persist_returns);
        self.step("targeted_signals", Self::targeted_signals);
        self.step("damage_signals", Self::damage_signals);
        self.step("delayed_return_moves", Self::delayed_return_moves);
        self.step("delayed_flicker_moves", Self::delayed_flicker_moves);
        self.step("earth_returns", Self::earth_returns);
        self.step("leaving_kinds", Self::leaving_kinds);
        self.step("zone_change_signals", Self::zone_change_signals);
        self.step("attached_death_signals", Self::attached_death_signals);
        self.step("granted_return_deaths", Self::granted_return_deaths);
        self.step("installed_signals", Self::installed_signals);
        self.step("combat_signals", Self::combat_signals);
        self.step("life_gain_bonuses", Self::life_gain_bonuses);
        self.step("player_signals", Self::player_signals);
        self.step("repeated_processes", Self::repeated_processes);
        self.step("library_seen_leaves", Self::library_seen_leaves);
        self.step("milled_names", Self::milled_names);
        self.step("known_library_order", Self::known_library_order);
        self.step("from_elsewhere", Self::from_elsewhere);
        self.step("graveyard_arrivals", Self::graveyard_arrivals);
        self.step("unseen_draws", Self::unseen_draws);
        self.step("triggered_untaps", Self::triggered_untaps);
        self.step("forced_triggers", Self::forced_triggers);
        self.step("countered_triggers", Self::countered_triggers);
        self.step("attach_at_once", Self::attach_at_once);
        self.step("untaps_at_once", Self::untaps_at_once);
        self.step("annihilators", Self::annihilators);
        self.step("symbol_ways", Self::symbol_ways);
        self.step("colors_spent_counters", Self::colors_spent_counters);
        self.step("sunbursts", Self::sunbursts);
        self.step("own_discards_named", Self::own_discards_named);
        self.step("target_controller_draws", Self::target_controller_draws);
        self.step("targeted_pumps", Self::targeted_pumps);
        self.step("walkers_die", Self::walkers_die);
        self.step("self_pumps_shared", Self::self_pumps_shared);
        self.step("lost_players_triggers", Self::lost_players_triggers);
        self.step("flashback_targets", Self::flashback_targets);
        self.step("offers_paid", Self::offers_paid);
        self.step("delves", Self::delves);
        self.step("manaless_casts", Self::manaless_casts);
        self.step("graveyard_leave_counters", Self::graveyard_leave_counters);
        self.step("attacks_declared_first", Self::attacks_declared_first);
        self.step(
            "conditions_read_after_costs",
            Self::conditions_read_after_costs,
        );
        self.step("marks_follow", Self::marks_follow);
        self.step("read_flags", Self::read_flags);
        self.step("enters_tapped", Self::enters_tapped);
        self.step("untaps_entered", Self::untaps_entered);
        self.step("life_gain_prohibited", Self::life_gain_prohibited);
        // the presence, count and tally guards: every kind of the card is now known
        let late = self.step("late_guards", |b| b.late_guards());
        self.step("settle_guards", |b| b.net.settle_guards(&late));
        self.step("draws_replaced", Self::draws_replaced);
        self.step("draw_signals", Self::draw_signals);
        self.step("hunts_go_on", Self::hunts_go_on);
        self.step("land_names", Self::land_names);
        self.step("restricted_mana", Self::restricted_mana);
        self.step("mana_kept", Self::mana_kept);
        self.step("searches_forgotten", Self::searches_forgotten);
        self.step("counter_locks", Self::counter_locks);
        self.step("locks", Self::locks);
        self.step("land_mana_replaced", Self::land_mana_replaced);
        self.step("free_locks", Self::free_locks);
        self.step("untap_locks", Self::untap_locks);
        self.step("draw_locks", Self::draw_locks);
        self.step("sources_in_play", Self::sources_in_play);
        self.step("legend_arrivals", Self::legend_arrivals);
        self.step("stack_waits", Self::stack_waits);
        self.step("draws_atomic", Self::draws_atomic);
        for side in self.net.players.clone() {
            // what a player gave up by its own plays, for a reading several turns long (`turn_tree`): no move reads it
            for own in ["paid", "drew"] {
                self.rule_place(sym!("{own}:{side}"), side);
            }
        }
        self.step("graveyards_exiled", Self::graveyards_exiled);
        self.step("exiles_counted", Self::exiles_counted);
        self.step("own_attacks_counted", Self::own_attacks_counted);
        self.step("combat_is_over", Self::combat_is_over);
        self.step("whole_zones_left", Self::whole_zones_left);
        self.step("merge_duplicates", |b| merge_duplicates(&mut b.net));
        self.step("close", |b| b.net.transitions.close());
        self.step("attach", |b| crate::moves::attach(&mut b.net));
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
    let mut made = |seed: Option<&Map<(Sym, Sym), Kind>>, graph: Option<&Ir>| {
        loop {
            let mut builder =
                Builder::new(deck_a, deck_b, zero_test_library, seed, known_depth, graph);
            builder.net.most = most;
            builder.net.breath = breath.clone();
            builder.legend_marks = legend_marks.clone();
            let net = builder.build();
            TIMES.with_borrow_mut(|all| all.push(("-- pass", 0.0, net.transitions.len())));
            println!(
                "PASS missed {} of {} skipped",
                builder.legend_missed.len(),
                builder.legend_skipped.len()
            );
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
