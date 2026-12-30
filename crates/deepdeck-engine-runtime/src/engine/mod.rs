//! The rules engine. `GameEngine` (game_engine.rs) owns the game state; its
//! methods live in split `impl GameEngine` blocks of the domain modules
//! (setup, players, zones, targeting, evaluation, statics, casting, actions,
//! priority, stack, triggers, replacements, references, effects, decisions,
//! combat, turn, sba and the flat rule files). This file only declares
//! modules, shared imports, constants and re-exports;
//! scripts/check-engine-structure.ps1 keeps it under 400 lines.

#[cfg(test)]
#[path = "generic_trigger_combat_tests.rs"]
mod generic_trigger_combat_tests;

use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, RngCore, SeedableRng};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

use self::quantity_replacement::QuantityOrigin;

use crate::game_rules::GameRules;

const GAME_SCHEMA_VERSION: &str = "mtg-game/v1";
const MAX_PRIORITY_ACTIONS: usize = 512;
const MAX_REPEATED_PRIORITY_STATES: usize = 3;
const MAX_OPTIONAL_LOOP_ITERATIONS: i32 = 100;
const MAX_TOKEN_CREATIONS_PER_EVENT: usize = 1_024;
const MAX_DECLARATION_OPTIONS: usize = 4096;
const MAX_REPLICATE_PAYMENTS: usize = 20;
const COMMANDER_DAMAGE_LIMIT: i32 = 21;

mod ability_signals;
mod action_result_readers;
mod action_selection_frame;
mod activated_rule_execution;
mod additional_phase;
mod adventure;
mod announced_x_prohibition;
mod as_transforms;
mod attack_defender_restriction;
mod attack_tax;
mod attacking_entry;
mod attractions;
mod band_gate;
mod battlefield_departure;
mod battlefield_entry_batch;
mod card_color_effects;
mod card_movement;
mod card_zone_observers;
mod card_zone_transition;
mod cast_events;
mod casting_cost;
mod casting_payment_schema;
mod casting_permission_modes;
mod chance;
mod characteristic_observation;
mod choice_procedures;
mod chosen_object_costs;
mod cipher;
mod city_blessing;
mod combat_history;
mod combat_requirements;
mod command_zone;
mod condition_durations;
mod contraptions;
mod copy_program;
mod cost_paid_card_properties;
mod cost_payment;
mod cost_query;
mod counter_placement;
mod counter_protection;
mod counter_selection;
mod creature_tap_cost;
mod damage_events;
mod damage_execution;
mod damage_preparation;
mod damage_replacement;
mod day_night;
mod death_trigger_batch;
mod deck_construction_keywords;
mod declaration_result;
mod declared_target_controllers;
mod defending_player_restriction;
mod described_object_anchor;
mod destruction_batch;
mod draw_replacement;
mod effect_domains;
mod effective_rules;
mod end_of_combat;
mod event_batch;
mod event_card_batch;
mod event_model;
mod graveyard_departure_history;
mod invariants;
mod keyword_actions;
mod keyword_programs;
mod land_mana_replacement;
mod landwalk;
mod library_shuffle;
mod life;
mod life_gain_replacement;
mod linked_card_exile;
mod linked_exile_return;
mod linked_spell_part;
mod mana;
mod mana_ability_execution;
mod mana_postcost;
mod mana_postcost_ordered;
mod mana_postcost_preview;
mod miracle;
mod monarch_exile_duration;
mod myriad;
mod observed_state_events;
mod regeneration;
mod remaining_casts;
mod replacement_pipeline;
mod trigger_multiplicity;
mod trigger_observer_presence;
mod turn_designations;
mod zone_change_events;
#[cfg(test)]
use mana_postcost_ordered::OrderedManaChoice;
use mana_postcost_ordered::OrderedManaState;
mod card_reference_stats;
mod card_selection;
mod color_set_query;
mod cost_reservations;
mod entry_observation;
mod equip_cost;
mod evasion_exception;
mod event_object;
mod granted_mana_program;
mod granting_source;
mod graveyard_position;
mod hidden_visibility;
mod mana_activation_actions;
mod mana_activation_costs;
mod mana_activation_execution;
mod mana_checked_discovery;
mod mana_declaration_budget;
mod mana_discovery_session;
mod mana_distribution;
#[cfg(test)]
mod mana_legacy_test_adapter;
mod mana_payment;
mod mana_payment_flow;
mod static_affected_object;
mod static_damage_prevention;
mod static_modifier_site;
mod static_object_prohibitions;
mod static_player_permissions;
mod static_related_selector;
use granted_mana_program::ManaProgramOrigin;
mod aura_entry;
mod captured_binding;
mod counter_kinds;
mod created_trigger_matchers;
mod created_trigger_sites;
mod effect_created_rules;
mod effect_performer;
mod entry_player_number;
mod event_history;
mod extra_turn;
mod face_up_prohibition;
mod initiative;
mod mana_payment_substitutions;
mod mana_payment_validation;
mod mana_production;
mod mana_projection_context;
mod mana_projection_contract;
mod mana_projection_fixed_point;
mod mana_provenance;
#[cfg(test)]
mod mana_public_path_tests;
mod mana_retention;
mod mana_spend_prohibition;
mod mana_spending_policy;
mod mana_tapped_others;
mod mana_value_execution;
mod nominal_choices;
mod numeric_aggregate;
mod numeric_evaluation;
mod numeric_quantities;
mod object_condition;
mod object_context;
mod object_event_history;
mod object_identity;
mod object_identity_initialization;
#[cfg(test)]
mod object_identity_test_setup;
mod object_predicate;
mod object_predicate_eval;
mod object_relation_eval;
mod object_set_constraints;
mod object_snapshot;
mod off_battlefield_characteristics;
mod off_timing_cast;
mod offered_action;
mod once_per_turn;
mod one_shot_modifier;
mod opponent_extremum;
mod optional_action;
mod optional_payment;
mod permanent_presence_query;
mod permanent_subject;
mod perpetual_modifications;
mod phase_ordinal;
mod player_action_events;
mod player_damage_batch;
mod player_damage_observation;
mod player_damage_replacement_order;
mod player_event_matchers;
mod player_event_replacement;
mod player_iteration;
mod player_protection;
mod player_quantifier;
mod player_query;
mod player_static_modifiers;
mod prepared_card_atoms;
mod prevention_rider;
mod previous_turn_events;
mod program_iteration;
mod quantity_cost_payers;
mod quantity_preflight;
mod quantity_replacement;
mod random_outcome;
mod rebound;
mod referenced_object;
mod resolution_casting;
mod resolution_checkpoint;
mod resolution_cost_paid_object;
mod resolution_costs;
mod resolution_permissions;
mod resolution_preflight;
mod resolution_records;
mod riot;
mod rule_executability;
mod rule_execution;
mod runtime_collections;
mod runtime_object_filter;
mod sacrifice;
mod saga;
mod source_damage_observation;
mod source_lki;
mod speed;
#[cfg(test)]
#[path = "spell_cast_event_tests.rs"]
mod spell_cast_event_tests;
mod state_condition_atoms;
mod static_condition_capability;
mod stored_choice_binding;
mod subtypes;
mod suspend_keyword;
mod target_incarnation;
mod tribute;

mod candidate_numeric_operands;
mod candidate_player_amounts;
mod echo_upkeep;
mod enlist;
mod entering_attacking;
mod entering_keywords;
mod face_up_cost;
#[cfg(test)]
mod object_identity_casting_tests;
#[cfg(test)]
mod object_identity_initialization_tests;
#[cfg(test)]
mod object_identity_tests;
mod object_lki;
mod object_relation_lki;
mod phasing;
mod source_bound_operands;
mod target_chooser;
mod target_legality;
mod target_numeric_runtime;
mod target_prompts;
mod target_reassignment;
mod targeting_triggers;
mod token_creation;
mod training;
use echo_upkeep::{ECHO_DUE_FLAG, ECHO_UPKEEP_FLAG};
mod turns;
mod untap_attempt;
mod validation;
mod zone_of_function;
use zone_of_function::ZoneOfFunction;
mod zone_change_triggers;
mod zone_entry;

pub use activated_rule_execution::{CanonicalActivatedAbilityActivation, CanonicalTargetSelection};
use activated_rule_execution::{
    activation_limit_flag, activation_limit_use_count, activation_limit_use_prefix,
};
use deepdeck_engine_state::restore_printed_values;
pub use deepdeck_engine_state::state::*;
pub use deepdeck_engine_state::{CardDefinitionSource, SelectionConstraint, card_source};
use invariants::LoopResourceSnapshot;
use mana::*;
pub use rule_execution::{
    CanonicalLandPlay, CanonicalManaAbilityActivation, CanonicalRuleExecution, CanonicalSpellCast,
};
use saga::{SagaChapterPolicy, saga_chapter_rule_is_final, saga_final_chapter};
use turns::count_turns_taken;

mod actions;
mod card_facts;
mod casting;
mod combat;
mod decisions;
mod definition_source;
mod effects;
mod evaluation;
mod filters;
mod game_engine;
mod game_position;
mod player_control;
mod players;
mod pregame_actions;
mod priority;
mod references;
mod replacements;
mod sba;
mod setup;
mod simulation;
mod stack;
mod statics;
mod support;
mod targeting;
mod triggered_mana;
mod triggers;
mod turn;
mod zones;

pub use attractions::attach_attraction_lights;
use card_facts::*;
use casting::{
    CastManaBill, CastingDeclaration, DELVE_CARDS, STAGED_TARGETS, SpellCastOrigin, TargetStaging,
    TargetingSource, declared_delve_payment, declared_payment_count, has_delve, payment_count_key,
    payment_deferred_key, spell_grant_origin_admits, spell_grant_origin_supported,
    with_assist_receipt,
};
use combat::*;
use cost_reservations::CostReservations;
pub use decisions::{
    DecisionProvider, RandomAi, decision_number_bounds, stated_card_name,
    validate_decision_card_instance_ids,
};
use decisions::{ObjectChoice, ObjectSets, SetOrder};
pub use deepdeck_engine_state::{
    ActionSelection, EngineError, OpenNumber, OpenPayment, OpenedCard, PaymentProposal,
    PaymentSource, PlayableCard, PriorityProposal, PriorityProposalRequest, ProposalRefusal,
};
use filters::*;
pub use game_engine::{GameEngine, deck_card_instance};
#[cfg(test)]
use mana_payment::phyrexian_life_payment;
use mana_payment::{
    ManaActivation, ManaChoice, ManaPayment, mana_colors_spent_from_cast_decisions,
    mana_payment_decision, mana_spent_from_cast_decisions,
};
use priority::*;
use references::RuntimeBinding;
use simulation::*;
pub use simulation::{
    ClientDecisionTrace, ClientPlayerStateSummary, DecisionStateSummary, GameRunSummary,
    RandomClientPool, RandomSimulationRequest, RandomSimulationSummary, SimulationAuditFinding,
    TracedGameRun, simulate_random_games, simulate_traced_random_game,
};
use stack::stack_object_is_spell;
use support::*;
pub use support::{effect_supported, rule_is_executable};

use effective_rules::PrintedRules;
use phase_ordinal::main_phase_ordinal_of_step;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

#[cfg(test)]
#[path = "mana_tests.rs"]
mod mana_tests;

#[cfg(test)]
#[path = "optional_program_runtime_tests.rs"]
mod optional_program_runtime_tests;

#[cfg(test)]
#[path = "static_source_combat_restriction_tests.rs"]
mod static_source_combat_restriction_tests;

#[cfg(test)]
#[path = "source_tapped_observer_tests.rs"]
mod source_tapped_observer_tests;
