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
use std::fmt;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

use self::quantity_replacement::QuantityOrigin;

use crate::game_rules::GameRules;
use crate::model::{
    compile_named_card_definition, compile_named_token_definition, compile_related_token_definition,
};

const GAME_SCHEMA_VERSION: &str = "mtg-game/v1";
const MAX_PRIORITY_ACTIONS: usize = 512;
const MAX_REPEATED_PRIORITY_STATES: usize = 3;
const MAX_OPTIONAL_LOOP_ITERATIONS: i32 = 100;
const MAX_TOKEN_CREATIONS_PER_EVENT: usize = 1_024;
const MAX_DECLARATION_OPTIONS: usize = 4096;
const MAX_REPLICATE_PAYMENTS: usize = 20;
const DEFAULT_MAX_HAND_SIZE: usize = 7;
const COMMANDER_DAMAGE_LIMIT: i32 = 21;

fn positive_integer_compositions(
    total: i32,
    parts: usize,
    minimum: i32,
    maximum: usize,
) -> Vec<Vec<i32>> {
    fn build(
        remaining: i32,
        parts_left: usize,
        minimum: i32,
        current: &mut Vec<i32>,
        results: &mut Vec<Vec<i32>>,
        maximum: usize,
    ) {
        if results.len() >= maximum {
            return;
        }
        if parts_left == 1 {
            if remaining >= minimum {
                current.push(remaining);
                results.push(current.clone());
                current.pop();
            }
            return;
        }
        let reserved = minimum.saturating_mul(parts_left.saturating_sub(1) as i32);
        for value in minimum..=remaining.saturating_sub(reserved) {
            current.push(value);
            build(
                remaining - value,
                parts_left - 1,
                minimum,
                current,
                results,
                maximum,
            );
            current.pop();
            if results.len() >= maximum {
                return;
            }
        }
    }

    if parts == 0 || minimum < 1 || total < minimum.saturating_mul(parts as i32) {
        return Vec::new();
    }
    let mut results = Vec::new();
    build(
        total,
        parts,
        minimum,
        &mut Vec::new(),
        &mut results,
        maximum,
    );
    results
}

mod ability_signals;
mod activated_rule_execution;
mod additional_phase;
mod adventure;
mod attack_defender_restriction;
mod attack_tax;
mod attacking_entry;
mod band_gate;
mod battlefield_departure;
mod battlefield_entry_batch;
mod card_movement;
mod card_zone_transition;
mod cast_events;
mod casting_cost;
mod casting_permission_modes;
mod characteristic_observation;
mod chosen_object_costs;
mod city_blessing;
mod combat_history;
mod combat_requirements;
mod condition_durations;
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
mod death_trigger_batch;
mod deck_construction_keywords;
mod declaration_result;
mod defending_player_restriction;
mod described_object_anchor;
mod destruction_batch;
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
mod myriad;
mod observed_state_events;
mod regeneration;
mod replacement_pipeline;
mod trigger_multiplicity;
mod trigger_observer_presence;
mod zone_change_events;
#[cfg(test)]
use mana_postcost_ordered::OrderedManaChoice;
use mana_postcost_ordered::OrderedManaState;
mod card_selection;
mod color_set_query;
mod entry_observation;
mod evasion_exception;
mod event_object;
mod granted_mana_program;
mod graveyard_position;
mod hidden_visibility;
mod mana_activation_actions;
mod mana_activation_costs;
mod mana_activation_execution;
mod mana_checked_discovery;
mod mana_declaration_budget;
mod mana_discovery_session;
#[cfg(test)]
mod mana_legacy_test_adapter;
mod mana_payment;
mod static_damage_prevention;
mod static_modifier_site;
mod static_object_prohibitions;
mod static_player_permissions;
use granted_mana_program::ManaProgramOrigin;
mod aura_entry;
mod captured_binding;
mod created_trigger_matchers;
mod created_trigger_sites;
mod effect_created_rules;
mod effect_performer;
mod event_history;
mod extra_turn;
mod initiative;
mod mana_payment_substitutions;
mod mana_payment_validation;
mod mana_production;
mod mana_projection_context;
mod mana_projection_contract;
mod mana_projection_fixed_point;
#[cfg(test)]
mod mana_public_path_tests;
mod mana_retention;
mod mana_spend_prohibition;
mod mana_spending_policy;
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
mod offered_action;
mod once_per_turn;
mod one_shot_modifier;
mod opponent_extremum;
mod optional_action;
mod optional_payment;
mod permanent_presence_query;
mod permanent_subject;
mod phase_ordinal;
mod player_action_events;
mod player_damage_batch;
mod player_damage_observation;
mod player_damage_replacement_order;
mod player_event_matchers;
mod player_iteration;
mod player_quantifier;
mod player_query;
mod player_static_modifiers;
mod prepared_card_atoms;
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
#[cfg(test)]
#[path = "spell_cast_event_tests.rs"]
mod spell_cast_event_tests;
mod state;
mod state_condition_atoms;
mod static_condition_capability;
mod stored_choice_binding;
mod subtypes;
mod suspend_keyword;
mod target_incarnation;

mod candidate_numeric_operands;
mod echo_upkeep;
mod entering_attacking;
mod entering_keywords;
#[cfg(test)]
mod object_identity_casting_tests;
#[cfg(test)]
mod object_identity_initialization_tests;
#[cfg(test)]
mod object_identity_tests;
mod object_lki;
mod object_relation_lki;
mod source_bound_operands;
mod target_chooser;
mod target_legality;
mod target_numeric_runtime;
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
use invariants::LoopResourceSnapshot;
use mana::*;
pub use rule_execution::{
    CanonicalLandPlay, CanonicalManaAbilityActivation, CanonicalRuleExecution, CanonicalSpellCast,
};
use saga::{SagaChapterPolicy, saga_chapter_rule_is_final, saga_final_chapter};
pub use state::*;
use turns::count_turns_taken;

mod card_facts;
mod casting;
mod combat;
mod decisions;
mod error;
mod filters;
mod players;
mod priority;
mod sba;
mod setup;
mod simulation;
mod support;
mod triggers;
mod turn;
mod zones;

use card_facts::*;
use combat::*;
pub use decisions::{
    DecisionProvider, RandomAi, decision_number_bounds, validate_decision_card_instance_ids,
};
pub use error::EngineError;
use filters::*;
#[cfg(all(test, feature = "oracle-compilation"))]
use mana_payment::phyrexian_life_payment;
use mana_payment::{
    ManaActivation, ManaChoice, ManaPayment, mana_colors_spent_from_cast_decisions,
    mana_payment_decision, mana_spent_from_cast_decisions,
};
use priority::*;
use simulation::*;
pub use simulation::{
    ClientDecisionTrace, ClientPlayerStateSummary, DecisionStateSummary, GameRunSummary,
    RandomClientPool, RandomSimulationRequest, RandomSimulationSummary, SimulationAuditFinding,
    TracedGameRun,
};
use support::*;
pub use support::{effect_supported, rule_is_executable};

#[derive(Clone, Debug)]
struct CastingDeclaration {
    decisions: BTreeMap<String, Value>,
    targets: BTreeMap<String, TargetRef>,
    target_order: Vec<String>,
}

#[derive(Clone, Debug)]
enum RuntimeBinding {
    Player(String),
    Target(TargetRef),
    Integer(i32),
    Objects(Vec<String>),
}

#[derive(Clone)]
pub struct GameEngine {
    state: GameState,
    starting_player: usize,
    opening_hand_size: usize,
    rng: StdRng,
    stack_sequence: usize,
    copy_sequence: usize,
    pending_empty_draws: BTreeSet<String>,
    commander_last_zones: BTreeMap<String, String>,
    branching_decision_sequence: Cell<u64>,
    /// Set while layer-6 grants are being collected (see `effective_rules`).
    collecting_rule_grants: Cell<bool>,
    quantity_transaction: quantity_replacement::QuantityTransactionState,
    target_numeric_contexts: object_lki::TargetNumericContexts,
    source_lki_contexts: source_lki::SourceLkiContexts,
    force_end_turn: bool,
    event_batches: event_batch::EventBatchState,
    /// Effective characteristics of departed objects, per incarnation (LKI).
    departure_characteristics: BTreeMap<String, object_snapshot::EffectiveCharacteristics>,
    /// While a simultaneous battlefield-departure event publishes, the cards
    /// that were in graveyards before it began (CR 603.10a look-back). A card
    /// put there by the same event is not yet an observer of that event.
    graveyard_observer_frame: Option<BTreeSet<String>>,
}

fn default_opening_hand_size() -> usize {
    7
}

fn default_max_hand_size() -> usize {
    DEFAULT_MAX_HAND_SIZE
}

/// CR 103.4: a two-player game's starting life total, for a state recorded
/// before the player kept their own.
fn default_starting_life() -> i32 {
    20
}

fn is_default_starting_life(value: &i32) -> bool {
    *value == default_starting_life()
}

fn is_false(value: &bool) -> bool {
    !value
}

fn stack_object_is_spell(object: &StackObject) -> bool {
    object.ability_kind.is_none() && object.ability_rule.is_none()
}

use phase_ordinal::main_phase_ordinal_of_step;

impl GameEngine {
    pub fn new(setup: GameSetup, seed: u64) -> Result<Self, EngineError> {
        Self::new_with_mode(setup, seed, GameMode::Free)
    }

    pub fn new_with_mode(
        mut setup: GameSetup,
        seed: u64,
        game_mode: GameMode,
    ) -> Result<Self, EngineError> {
        GameRules::for_format(game_mode)
            .apply(&mut setup)
            .map_err(|error| EngineError::new(error.to_string()))?;
        if !(2..=4).contains(&setup.players.len()) {
            return Err(EngineError::new(
                "the game engine supports two to four players",
            ));
        }
        if setup.starting_player >= setup.players.len() {
            return Err(EngineError::new("starting player index is out of range"));
        }
        let mut player_ids = BTreeSet::new();
        for player in &setup.players {
            if player.id.is_empty() || !player_ids.insert(player.id.clone()) {
                return Err(EngineError::new("player IDs must be non-empty and unique"));
            }
            if player
                .cards
                .iter()
                .filter(|card| is_deck_library_card_for_mode(card, game_mode))
                .count()
                < setup.opening_hand_size
            {
                return Err(EngineError::new(format!(
                    "{} has fewer deck cards than the opening hand size after excluding sideboard and game pieces",
                    player.name
                )));
            }
        }

        let mut rng = StdRng::seed_from_u64(seed);
        let mut unsupported_rules = Vec::new();
        let mut players = Vec::new();
        let mut commanders = Vec::new();
        let game_pieces = setup
            .players
            .iter()
            .flat_map(|player| player.cards.iter())
            .filter(|definition| definition.is_game_piece && has_card_type(definition, "Dungeon"))
            .fold(BTreeMap::new(), |mut pieces, definition| {
                pieces
                    .entry(definition.id.clone())
                    .or_insert_with(|| definition.clone());
                pieces
            })
            .into_values()
            .collect::<Vec<_>>();
        for definition in &game_pieces {
            for rule in definition.printed_rules() {
                if !rule_supported(rule) {
                    unsupported_rules.push(UnsupportedRule {
                        card_id: definition.id.clone(),
                        card_name: definition.name.clone(),
                        rule_kind: rule_kind_for_coverage(rule),
                    });
                }
            }
        }
        for player in &setup.players {
            let main_deck_size = player
                .cards
                .iter()
                .filter(|definition| is_deck_library_card_for_mode(definition, game_mode))
                .count();
            let mut sideboard = player
                .cards
                .iter()
                .enumerate()
                .filter(|(_, definition)| is_sideboard_card(definition))
                .map(|(index, definition)| card_instance(&player.id, definition, index))
                .collect::<Vec<_>>();
            for card in &mut sideboard {
                if companion_ability(&card.definition).is_some_and(|ability| {
                    companion_deck_condition_met(ability, main_deck_size, game_mode, &player.cards)
                }) {
                    card.flags.insert("companionEligible".to_string(), true);
                }
            }
            let mut library = player
                .cards
                .iter()
                .enumerate()
                .filter(|(_, definition)| is_deck_library_card_for_mode(definition, game_mode))
                .map(|(index, definition)| {
                    for rule in definition.printed_rules() {
                        if !rule_supported(rule) {
                            unsupported_rules.push(UnsupportedRule {
                                card_id: definition.id.clone(),
                                card_name: definition.name.clone(),
                                rule_kind: rule_kind_for_coverage(rule),
                            });
                        }
                    }
                    card_instance(&player.id, definition, index)
                })
                .collect::<Vec<_>>();
            let command_zone = if game_mode != GameMode::Training {
                player
                    .cards
                    .iter()
                    .enumerate()
                    .filter(|(_, definition)| is_deck_commander_card(definition))
                    .map(|(index, definition)| {
                        for rule in definition.printed_rules() {
                            if !rule_supported(rule) {
                                unsupported_rules.push(UnsupportedRule {
                                    card_id: definition.id.clone(),
                                    card_name: definition.name.clone(),
                                    rule_kind: rule_kind_for_coverage(rule),
                                });
                            }
                        }
                        let card = card_instance(&player.id, definition, index);
                        commanders.push(CommanderState {
                            card_instance_id: card.instance_id.clone(),
                            name: definition.name.clone(),
                            owner_id: player.id.clone(),
                            casts_from_command_zone: 0,
                        });
                        card
                    })
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            library.shuffle(&mut rng);
            match game_mode {
                GameMode::Training => {
                    library.truncate(crate::game_rules::TRAINING_DECK_SIZE);
                }
                GameMode::Training2 => {
                    library.truncate(crate::game_rules::TRAINING2_DECK_SIZE);
                }
                GameMode::Free
                | GameMode::Legacy
                | GameMode::Commander
                | GameMode::DuelCommander => {}
            }
            let mut hand = Vec::new();
            for _ in 0..setup.opening_hand_size {
                hand.push(library.pop().expect("opening hand was validated"));
            }
            let starting_deck_size = library.len() + hand.len() + command_zone.len();
            players.push(EnginePlayer {
                id: player.id.clone(),
                name: player.name.clone(),
                life: player.starting_life,
                has_lost: false,
                library,
                hand,
                battlefield: Vec::new(),
                graveyard: Vec::new(),
                exile: Vec::new(),
                sideboard,
                command_zone,
                commander_damage: Vec::new(),
                mana_pool: Vec::new(),
                counters: BTreeMap::new(),
                starting_deck_size,
                land_plays_remaining: 0,
                max_hand_size: default_max_hand_size(),
                starting_life: player.starting_life,
            });
        }
        unsupported_rules.sort_by(|left, right| {
            (&left.card_id, &left.rule_kind).cmp(&(&right.card_id, &right.rule_kind))
        });
        unsupported_rules.dedup_by(|left, right| {
            left.card_id == right.card_id && left.rule_kind == right.rule_kind
        });
        let commander_last_zones = commanders
            .iter()
            .map(|commander| {
                (
                    commander.card_instance_id.clone(),
                    "commandZone".to_string(),
                )
            })
            .collect();

        let mut engine = Self {
            state: GameState {
                schema_version: GAME_SCHEMA_VERSION.to_string(),
                battlefield_incarnation_sequence: 0,
                game_mode,
                status: GameStatus::InProgress,
                turn_number: 1,
                active_player: setup.starting_player,
                priority_player: None,
                step: GameStep::Untap,
                players,
                game_pieces,
                commanders,
                stack: Vec::new(),
                combat: CombatState::default(),
                permissions: Vec::new(),
                rule_modifiers: Vec::new(),
                events: Vec::new(),
                unsupported_rules,
                outcome: None,
            },
            starting_player: setup.starting_player,
            opening_hand_size: setup.opening_hand_size,
            rng,
            stack_sequence: 0,
            copy_sequence: 0,
            pending_empty_draws: BTreeSet::new(),
            commander_last_zones,
            branching_decision_sequence: Cell::new(0),
            collecting_rule_grants: Cell::new(false),
            quantity_transaction: quantity_replacement::QuantityTransactionState::default(),
            target_numeric_contexts: object_lki::TargetNumericContexts::default(),
            source_lki_contexts: source_lki::SourceLkiContexts::default(),
            force_end_turn: false,
            event_batches: event_batch::EventBatchState::default(),
            departure_characteristics: BTreeMap::new(),
            graveyard_observer_frame: None,
        };
        engine.admit_initial_object_identities()?;
        Ok(engine)
    }

    pub fn state(&self) -> &GameState {
        &self.state
    }

    pub fn effective_power_toughness(
        state: &GameState,
    ) -> BTreeMap<String, EffectivePowerToughness> {
        let evaluator = Self {
            state: state.clone(),
            starting_player: state.active_player,
            opening_hand_size: default_opening_hand_size(),
            rng: StdRng::seed_from_u64(0),
            stack_sequence: 0,
            copy_sequence: 0,
            pending_empty_draws: BTreeSet::new(),
            commander_last_zones: BTreeMap::new(),
            branching_decision_sequence: Cell::new(0),
            collecting_rule_grants: Cell::new(false),
            quantity_transaction: quantity_replacement::QuantityTransactionState::default(),
            target_numeric_contexts: object_lki::TargetNumericContexts::default(),
            source_lki_contexts: source_lki::SourceLkiContexts::default(),
            force_end_turn: false,
            event_batches: event_batch::EventBatchState::default(),
            departure_characteristics: BTreeMap::new(),
            graveyard_observer_frame: None,
        };

        evaluator
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|permanent| {
                evaluator.permanent_is_creature(permanent)
                    || permanent.definition.power.is_some()
                    || permanent.definition.toughness.is_some()
            })
            .map(|permanent| {
                (
                    permanent.instance_id.clone(),
                    EffectivePowerToughness {
                        current_power: evaluator.current_power(permanent),
                        current_toughness: evaluator.current_toughness(permanent),
                    },
                )
            })
            .collect()
    }

    pub fn rng_fingerprint_for_search(&self) -> u64 {
        let mut clone = self.rng.clone();
        let mut hasher = DefaultHasher::new();
        for _ in 0..4 {
            clone.next_u64().hash(&mut hasher);
        }
        hasher.finish()
    }

    fn target_selection_satisfies_constraint(
        &self,
        selection: &[TargetRef],
        constraint: &Value,
        assignment: &CastingDeclaration,
    ) -> bool {
        match value_kind(constraint) {
            Some("allOf") => constraint["constraints"].as_array().is_some_and(|all| {
                all.iter().all(|one| {
                    self.target_selection_satisfies_constraint(selection, one, assignment)
                })
            }),
            Some("distinctValues" | "totalAtMost" | "sharedValue") => {
                self.target_selection_satisfies_set_constraint(selection, constraint)
            }
            Some("sameZoneOwner") => {
                let Some(zone_name) = constraint["zone"].as_str() else {
                    return false;
                };
                let mut owner = None;
                selection.iter().all(|target| {
                    let TargetRef::Card { instance_id } = target else {
                        return false;
                    };
                    let Some(candidate_owner) = self.card_zone_owner_id(instance_id, zone_name)
                    else {
                        return false;
                    };
                    owner.is_none_or(|owner| owner == candidate_owner) && {
                        owner = Some(candidate_owner);
                        true
                    }
                })
            }
            Some("zoneOwnerMatchesTargetController") => {
                let Some(zone_name) = constraint["zone"].as_str() else {
                    return false;
                };
                let Some(target_id) = constraint["targetId"].as_str() else {
                    return false;
                };
                let Some(target) = assignment.targets.get(target_id) else {
                    return false;
                };
                let target_controller = match target {
                    TargetRef::Player { player_id } => Some(player_id.as_str()),
                    TargetRef::Permanent { instance_id } => self
                        .permanent_position(instance_id)
                        .map(|(player_index, card_index)| {
                            self.state.players[player_index].battlefield[card_index]
                                .controller
                                .as_str()
                        }),
                    TargetRef::Card { instance_id } => self
                        .card_outside_battlefield(instance_id)
                        .map(|card| card.owner.as_str()),
                    TargetRef::StackObject { stack_id } => self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == *stack_id)
                        .map(|object| object.controller.as_str()),
                };
                target_controller.is_some_and(|target_controller| {
                    selection.iter().all(|target| {
                        let TargetRef::Card { instance_id } = target else {
                            return false;
                        };
                        self.card_zone_owner_id(instance_id, zone_name) == Some(target_controller)
                    })
                })
            }
            Some("targetControllerMatchesTargetPlayer") => {
                let Some(target_id) = constraint["targetId"].as_str() else {
                    return false;
                };
                let Some(TargetRef::Player { player_id }) = assignment.targets.get(target_id)
                else {
                    return false;
                };
                selection.iter().all(|target| {
                    let TargetRef::Permanent { instance_id } = target else {
                        return false;
                    };
                    self.permanent_position(instance_id).is_some_and(
                        |(player_index, card_index)| {
                            self.state.players[player_index].battlefield[card_index].controller
                                == *player_id
                        },
                    )
                })
            }
            Some(object_set_constraints::SAME_PERMANENT_CONTROLLER) => {
                self.selection_has_same_permanent_controller(selection)
            }
            Some("distinctPermanentControllers") => {
                let mut controllers = BTreeSet::new();
                selection.iter().all(|target| {
                    let TargetRef::Permanent { instance_id } = target else {
                        return false;
                    };
                    self.permanent_position(instance_id).is_some_and(
                        |(player_index, card_index)| {
                            controllers.insert(
                                self.state.players[player_index].battlefield[card_index]
                                    .controller
                                    .clone(),
                            )
                        },
                    )
                })
            }
            Some("distinctCardNames") => {
                let mut names = BTreeSet::new();
                selection.iter().all(|target| {
                    let definition = match target {
                        TargetRef::Permanent { instance_id } => self
                            .permanent_position(instance_id)
                            .map(|(player_index, card_index)| {
                                &self.state.players[player_index].battlefield[card_index].definition
                            }),
                        TargetRef::Card { instance_id } => self
                            .card_outside_battlefield(instance_id)
                            .map(|card| &card.definition),
                        TargetRef::StackObject { stack_id } => self
                            .state
                            .stack
                            .iter()
                            .find(|object| object.id == *stack_id)
                            .map(|object| &object.card.definition),
                        TargetRef::Player { .. } => None,
                    };
                    definition.is_some_and(|definition| {
                        names.insert(definition.name.to_ascii_lowercase())
                    })
                })
            }
            Some("shareCardType") => {
                if selection.len() != 2 {
                    return false;
                }
                let permanents = selection
                    .iter()
                    .map(|target| {
                        let TargetRef::Permanent { instance_id } = target else {
                            return None;
                        };
                        self.permanent_position(instance_id)
                            .map(|(player_index, card_index)| {
                                &self.state.players[player_index].battlefield[card_index]
                            })
                    })
                    .collect::<Option<Vec<_>>>();
                let Some(permanents) = permanents else {
                    return false;
                };
                [
                    "Artifact",
                    "Battle",
                    "Creature",
                    "Enchantment",
                    "Land",
                    "Planeswalker",
                ]
                .into_iter()
                .any(|card_type| {
                    permanents
                        .iter()
                        .all(|permanent| self.permanent_has_card_type(permanent, card_type))
                })
            }
            _ => false,
        }
    }

    fn target_exists(&self, target: &TargetRef) -> bool {
        match target {
            TargetRef::Player { player_id } => self
                .state
                .players
                .iter()
                .any(|player| player.id == *player_id && !player.has_lost),
            TargetRef::Permanent { instance_id } => self.permanent_position(instance_id).is_some(),
            TargetRef::Card { instance_id } => self.card_outside_battlefield(instance_id).is_some(),
            TargetRef::StackObject { stack_id } => {
                self.state.stack.iter().any(|object| object.id == *stack_id)
            }
        }
    }

    fn permanent_is_legal_target_for_source(
        &self,
        permanent: &CardInstance,
        targeting_controller: &str,
        source: &CardDefinition,
    ) -> bool {
        !permanent.flags.get("phasedOut").copied().unwrap_or(false)
            && !self.permanent_has_effective_keyword(permanent, "shroud")
            && !self.permanent_is_protected_from_card(permanent, source)
            && (permanent.controller == targeting_controller
                || (!self.permanent_has_effective_keyword(permanent, "hexproof")
                    && !self.permanent_has_effective_keyword(permanent, "protectionFromOpponents")
                    && !self.permanent_has_hexproof_from_own_colors_against(permanent, source)
                    && !self.temporary_hexproof_from_card_for_permanent(permanent, source)))
    }

    fn target_is_legal_for_stack_object(
        &self,
        target_id: &str,
        target: &TargetRef,
        stack_object: &StackObject,
    ) -> bool {
        if !self.target_incarnation_is_current(stack_object, target_id, target) {
            return false;
        }
        if self
            .declared_stack_target_candidates(stack_object, target_id)
            .is_some_and(|candidates| !candidates.contains(target))
        {
            return false;
        }
        // CR 303.4a, 608.2b: an Aura spell's target must still satisfy the
        // enchant restriction on resolution, or the spell does not resolve.
        if target_id == "enchantTarget"
            && stack_object_is_spell(stack_object)
            && let Some(enchant_ability) = enchant_ability_of(&stack_object.card.definition)
            && enchant_ability.get("where").is_some()
            && self
                .target_candidates(
                    &stack_object.controller,
                    &enchant_candidates_shape(enchant_ability),
                )
                .is_none_or(|candidates| !candidates.contains(target))
        {
            return false;
        }
        match target {
            TargetRef::Permanent { instance_id } => self
                .permanent_position(instance_id)
                .is_some_and(|(player_index, card_index)| {
                    let permanent = &self.state.players[player_index].battlefield[card_index];
                    self.permanent_is_legal_target_for_source(
                        permanent,
                        &stack_object.controller,
                        &stack_object.card.definition,
                    ) && !self.static_targeting_prohibited(
                        permanent,
                        &stack_object.controller,
                        &stack_object.card.definition,
                        stack_object_is_spell(stack_object),
                    )
                }),
            TargetRef::Player { player_id } => {
                self.target_exists(target)
                    && !self.player_has_battlefield_static_modifier(player_id, "playerShroud")
                    && (player_id == &stack_object.controller
                        || (!self
                            .player_has_battlefield_static_modifier(player_id, "playerHexproof")
                            && !self.temporary_hexproof_from_card_for_player(
                                player_id,
                                &stack_object.card.definition,
                            )))
            }
            TargetRef::Card { .. } | TargetRef::StackObject { .. } => self.target_exists(target),
        }
    }

    fn condition_value(
        &self,
        condition: &Value,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        self.condition_value_with_source(condition, controller_id, decisions, None)
    }

    fn permission_condition_met(&self, permission: &Value, player_id: &str) -> bool {
        let source_linked_permission = matches!(
            value_kind(permission),
            Some("nullSummonerPermission" | "maralenPermission")
        );
        let linked_source_present = !source_linked_permission
            || permission["sourceCardInstanceId"]
                .as_str()
                .and_then(|source_id| self.permanent_position(source_id))
                .is_some_and(|(owner_index, card_index)| {
                    self.state.players[owner_index].battlefield[card_index].controller == player_id
                });
        let maralen_condition = value_kind(permission) != Some("maralenPermission")
            || permission["sourceCardInstanceId"]
                .as_str()
                .zip(permission["cardInstanceId"].as_str())
                .is_some_and(|(source_id, card_id)| {
                    let matching_creatures = self
                        .player_index(player_id)
                        .ok()
                        .map(|player_index| {
                            self.state.players[player_index]
                                .battlefield
                                .iter()
                                .filter(|permanent| {
                                    type_line_contains(&permanent.definition.type_line, "Elf")
                                        || type_line_contains(
                                            &permanent.definition.type_line,
                                            "Faerie",
                                        )
                                })
                                .count() as i32
                        })
                        .unwrap_or(0);
                    let mana_value_allowed = self
                        .card_outside_battlefield(card_id)
                        .is_some_and(|card| mana_value(&card.definition) <= matching_creatures);
                    let unused_this_turn = !self.state.events.iter().any(|event| {
                        event.turn_number == self.state.turn_number
                            && event.kind == "spellCast"
                            && event.player_id.as_deref() == Some(player_id)
                            && event.detail["decisions"]["maralenPermissionSource"].as_str()
                                == Some(source_id)
                    });
                    mana_value_allowed && unused_this_turn
                });
        linked_source_present
            && maralen_condition
            && permission.get("condition").is_none_or(|condition| {
                self.condition_value(condition, player_id, &BTreeMap::new())
            })
    }

    fn runtime_condition_value(
        &self,
        condition: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        match value_kind(condition) {
            Some("objectOnBattlefield") => {
                self.resolved_object_is_on_battlefield(&condition["object"], stack_object, bindings)
            }
            Some("bindingNotEmpty") => condition["binding"]
                .as_str()
                .and_then(|id| bindings.get(id))
                .is_some_and(|binding| match binding {
                    RuntimeBinding::Objects(objects) => !objects.is_empty(),
                    RuntimeBinding::Player(_)
                    | RuntimeBinding::Target(_)
                    | RuntimeBinding::Integer(_) => true,
                }),
            Some("departedObjectMatches") => {
                self.departed_object_matches(condition, stack_object, bindings)
            }
            Some("noManaSpentToCastTargetSpell") => self
                .resolve_target(&condition["spell"], stack_object, bindings)
                .and_then(|target| match target {
                    TargetRef::StackObject { stack_id } => {
                        self.state.stack.iter().find(|object| object.id == stack_id)
                    }
                    _ => None,
                })
                .is_some_and(|spell| mana_spent_from_cast_decisions(&spell.decisions) == 0),
            Some("not") => !self.runtime_condition_value(
                &condition["operand"],
                stack_object,
                bindings,
                decisions,
            ),
            Some("or") => condition["operands"].as_array().is_some_and(|values| {
                values.iter().any(|value| {
                    self.runtime_condition_value(value, stack_object, bindings, decisions)
                })
            }),
            Some("and") => condition["operands"].as_array().is_some_and(|values| {
                values.iter().all(|value| {
                    self.runtime_condition_value(value, stack_object, bindings, decisions)
                })
            }),
            Some("compare") => {
                let Some(left) = self.runtime_numeric_expression(
                    &condition["left"],
                    stack_object,
                    bindings,
                    decisions,
                ) else {
                    return false;
                };
                let Some(right) = self.runtime_numeric_expression(
                    &condition["right"],
                    stack_object,
                    bindings,
                    decisions,
                ) else {
                    return false;
                };
                match condition["operator"].as_str() {
                    Some("<=") => left <= right,
                    Some("<") => left < right,
                    Some(">=") => left >= right,
                    Some(">") => left > right,
                    Some("==") => left == right,
                    Some("!=") => left != right,
                    _ => false,
                }
            }
            Some("playersEqual") => self
                .resolve_player(&condition["left"], stack_object, bindings)
                .zip(self.resolve_player(&condition["right"], stack_object, bindings))
                .is_some_and(|(left, right)| left == right),
            Some("objectMatchesFilter") => {
                self.object_condition_matches(condition, stack_object, bindings, decisions)
            }
            Some("objectIsAttacking") => self
                .resolve_target(&condition["object"], stack_object, bindings)
                .and_then(|target| match target {
                    TargetRef::Permanent { instance_id } => self
                        .permanent_position(&instance_id)
                        .map(|(player_index, card_index)| {
                            self.state.players[player_index].battlefield[card_index]
                                .flags
                                .get("attacking")
                                .copied()
                                .unwrap_or(false)
                        }),
                    _ => None,
                })
                .unwrap_or(false),
            Some("wasCastWithAlternativeCost") => {
                stack_object
                    .decisions
                    .get("useAlternativeCost")
                    .and_then(Value::as_bool)
                    == Some(true)
                    && stack_object
                        .decisions
                        .get("alternativeCostMode")
                        .and_then(Value::as_str)
                        == condition["mode"].as_str()
            }
            Some(kind) if state_condition_atoms::owns(kind) => self
                .state_condition_atom_at_resolution(condition, stack_object, bindings, decisions),
            _ => self.condition_value_with_source(
                condition,
                &stack_object.controller,
                decisions,
                Some(&stack_object.card),
            ),
        }
    }

    fn condition_value_with_source(
        &self,
        condition: &Value,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
        source: Option<&CardInstance>,
    ) -> bool {
        match value_kind(condition) {
            Some("wasCastWithAlternativeCost") => {
                decisions.get("useAlternativeCost").and_then(Value::as_bool) == Some(true)
                    && decisions.get("alternativeCostMode").and_then(Value::as_str)
                        == condition["mode"].as_str()
            }
            // CR 603.4: an intervening `if` over an object is checked when
            // the trigger would be put on the stack, with the same evaluator
            // and references as on resolution (the source, its decisions).
            Some("objectMatchesFilter") => source.is_some_and(|source| {
                let mut pending = StackObject {
                    id: "pending-trigger-condition".to_string(),
                    controller: controller_id.to_string(),
                    card: source.clone(),
                    cant_be_countered: false,
                    exile_on_leave_stack: false,
                    ability_kind: Some("triggeredAbility".to_string()),
                    ability_rule: None,
                    decisions: decisions.clone(),
                    targets: BTreeMap::new(),
                };
                // A look-back trigger of a departed source (CR 603.10a).
                if let Some(departed) = self.departed_trigger_source(source) {
                    pending.card = departed.card;
                    for (key, value) in departed.decisions {
                        pending.decisions.entry(key).or_insert(value);
                    }
                }
                self.object_condition_matches(
                    condition,
                    &pending,
                    &BTreeMap::new(),
                    &pending.decisions,
                )
            }),
            Some("sourceOnBattlefield") => {
                source.is_some_and(|source| self.permanent_position(&source.instance_id).is_some())
            }
            Some("sourceIsSuspended") => {
                source.is_some_and(|source| self.source_is_suspended(source))
            }
            Some("sourceInZone") => source.is_some_and(|source| {
                condition["zone"]
                    .as_str()
                    .is_some_and(|zone| self.source_in_zone(source, zone))
            }),
            Some("sourceFlagSet") => source.is_some_and(|source| {
                condition["flag"].as_str().is_some_and(|flag| {
                    source.flags.get(flag).copied().unwrap_or_else(|| {
                        self.permanent_position(&source.instance_id)
                            .map(|(player_index, card_index)| {
                                self.state.players[player_index].battlefield[card_index]
                                    .flags
                                    .get(flag)
                                    .copied()
                                    .unwrap_or(false)
                            })
                            .unwrap_or(false)
                    })
                })
            }),
            Some("sourceIsModified") => source.is_some_and(|source| {
                self.permanent_position(&source.instance_id)
                    .map(|(player_index, card_index)| {
                        let permanent = &self.state.players[player_index].battlefield[card_index];
                        !permanent.counters.is_empty()
                            || self
                                .state
                                .players
                                .iter()
                                .flat_map(|player| player.battlefield.iter())
                                .any(|attachment| {
                                    attachment.attached_to.as_deref()
                                        == Some(permanent.instance_id.as_str())
                                        && (type_line_contains(
                                            &attachment.definition.type_line,
                                            "Equipment",
                                        ) || type_line_contains(
                                            &attachment.definition.type_line,
                                            "Aura",
                                        ))
                                })
                    })
                    .unwrap_or(false)
            }),
            Some("sourceIsCreature") => source.is_some_and(|source| {
                self.permanent_position(&source.instance_id)
                    .map(|(player_index, card_index)| {
                        self.permanent_is_creature(
                            &self.state.players[player_index].battlefield[card_index],
                        )
                    })
                    .unwrap_or(false)
            }),
            Some("notYourTurn") => self.state.players[self.state.active_player].id != controller_id,
            Some("triggeringSpellManaSourceMatches") => decisions
                .get("triggeringSpellManaSourceDefinitions")
                .and_then(Value::as_array)
                .is_some_and(|definitions| {
                    definitions.iter().any(|definition| {
                        serde_json::from_value::<CardDefinition>(definition.clone()).is_ok_and(
                            |definition| matches_card_filter(&definition, &condition["where"]),
                        )
                    })
                }),
            Some("manaSymbolsSpentToCastSource") => {
                let Some(source) = source else {
                    return false;
                };
                let mut required = BTreeMap::<&str, usize>::new();
                for symbol in condition["symbols"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    *required.entry(symbol).or_default() += 1;
                }
                required.into_iter().all(|(symbol, count)| {
                    source
                        .flags
                        .get(&format!("manaSpent:{symbol}:{count}"))
                        .copied()
                        .unwrap_or(false)
                })
            }
            Some("not") => !self.condition_value_with_source(
                &condition["operand"],
                controller_id,
                decisions,
                source,
            ),
            Some("or") => condition["operands"].as_array().is_some_and(|values| {
                values.iter().any(|value| {
                    self.condition_value_with_source(value, controller_id, decisions, source)
                })
            }),
            Some("and") => condition["operands"].as_array().is_some_and(|values| {
                values.iter().all(|value| {
                    self.condition_value_with_source(value, controller_id, decisions, source)
                })
            }),
            Some("controlsPermanent") => {
                let Ok(player_index) = self.player_index(controller_id) else {
                    return false;
                };
                self.state.players[player_index]
                    .battlefield
                    .iter()
                    .any(|card| {
                        !(condition["excludeSource"].as_bool() == Some(true)
                            && source.is_some_and(|source| source.instance_id == card.instance_id))
                            && condition["excludeName"]
                                .as_str()
                                .is_none_or(|name| !card.definition.name.eq_ignore_ascii_case(name))
                            && self.permanent_state_matches(card, &condition["where"])
                    })
            }
            Some("playerQuantifier") => {
                self.player_quantifier_holds(condition, controller_id, decisions, source)
            }
            Some("hasEnduringStory") => self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("enduringStory")
                    && modifier["playerId"].as_str() == Some(controller_id)
            }),
            Some("hasCityBlessing") => self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("cityBlessing")
                    && modifier["playerId"].as_str() == Some(controller_id)
            }),
            Some("compare") => {
                let left = self.numeric_expression_with_source_and_decisions(
                    &condition["left"],
                    controller_id,
                    source,
                    decisions,
                );
                let right = self.numeric_expression_with_source_and_decisions(
                    &condition["right"],
                    controller_id,
                    source,
                    decisions,
                );
                match (condition["operator"].as_str(), left, right) {
                    (Some(">="), Some(left), Some(right)) => left >= right,
                    (Some(">"), Some(left), Some(right)) => left > right,
                    (Some("<="), Some(left), Some(right)) => left <= right,
                    (Some("<"), Some(left), Some(right)) => left < right,
                    (Some("=="), Some(left), Some(right)) => left == right,
                    _ => false,
                }
            }
            Some("decisionWas" | "costWasPaid") => {
                condition["decisionId"]
                    .as_str()
                    .and_then(|id| decisions.get(id))
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                    == condition["value"].as_bool().unwrap_or(true)
            }
            Some("selectionContains") => {
                let Some(decision_id) = condition["selection"]["decisionId"].as_str() else {
                    return false;
                };
                let Some(expected) = condition["value"].as_str() else {
                    return false;
                };
                decisions.get(decision_id).is_some_and(|selection| {
                    selection
                        .as_array()
                        .is_some_and(|values| values.iter().any(|value| value == expected))
                        || selection.as_str() == Some(expected)
                })
            }
            Some("selectionCountAtLeast") => {
                let Some(decision_id) = condition["selection"]["decisionId"].as_str() else {
                    return false;
                };
                let Some(expected) = condition["value"].as_str() else {
                    return false;
                };
                let Some(minimum) = integer_value(&condition["minimum"])
                    .and_then(|minimum| usize::try_from(minimum).ok())
                else {
                    return false;
                };
                decisions
                    .get(decision_id)
                    .and_then(Value::as_array)
                    .is_some_and(|values| {
                        values
                            .iter()
                            .filter(|value| value.as_str() == Some(expected))
                            .count()
                            >= minimum
                    })
            }
            Some("selectionNotEmpty") => {
                let Some(decision_id) = condition["selection"]["decisionId"].as_str() else {
                    return false;
                };
                decisions
                    .get(decision_id)
                    .is_some_and(|selection| match selection {
                        Value::Array(values) => !values.is_empty(),
                        Value::Null => false,
                        Value::String(value) => !value.is_empty(),
                        _ => true,
                    })
            }
            Some("wasKicked") => casting_cost::was_kicked(source, decisions),
            Some("kickerCostWasPaid") => condition["cost"]
                .as_str()
                .is_some_and(|cost| casting_cost::kicker_cost_paid(cost, source, decisions)),
            Some("wasCast") => source
                .and_then(|card| card.flags.get("wasCast"))
                .copied()
                .unwrap_or(false),
            Some("wasCastFromHand") => source
                .and_then(|card| card.flags.get("wasCastFromHand"))
                .copied()
                .unwrap_or(false),
            Some(cast_events::CAST_DURING_MAIN_PHASE_FLAG) => source
                .and_then(|card| card.flags.get(cast_events::CAST_DURING_MAIN_PHASE_FLAG))
                .copied()
                .unwrap_or(false),
            Some("wasCastFromZone") => {
                decisions.get("castSourceZone").and_then(Value::as_str)
                    == condition["zone"].as_str()
            }
            // CR 702.30a: true during the upkeep that began after this
            // permanent came under its controller's control.
            Some("sourceNeedsEcho") => source.is_some_and(|source| {
                self.permanent_position(&source.instance_id)
                    .map(|(player_index, card_index)| {
                        self.state.players[player_index].battlefield[card_index]
                            .flags
                            .get(ECHO_UPKEEP_FLAG)
                            .copied()
                            .unwrap_or(false)
                    })
                    .unwrap_or_else(|| source.flags.get(ECHO_UPKEEP_FLAG).copied().unwrap_or(false))
            }),
            Some("isPrepared") => source.is_some_and(|source| {
                self.permanent_position(&source.instance_id)
                    .map(|(player_index, card_index)| {
                        self.state.players[player_index].battlefield[card_index]
                            .flags
                            .get("prepared")
                            .copied()
                            .unwrap_or(false)
                    })
                    .unwrap_or_else(|| source.flags.get("prepared").copied().unwrap_or(false))
            }),
            Some("hasCardType") => {
                let Some(expected_type) = condition["value"].as_str() else {
                    return false;
                };
                source.is_some_and(|source| {
                    self.permanent_position(&source.instance_id)
                        .map(|(player_index, card_index)| {
                            has_card_type(
                                &self.state.players[player_index].battlefield[card_index]
                                    .definition,
                                expected_type,
                            )
                        })
                        .unwrap_or_else(|| has_card_type(&source.definition, expected_type))
                })
            }
            Some("sorceryTiming") => {
                let jace_instant_override = source.is_some_and(|source| {
                    source.controller == controller_id
                        && has_card_type(&source.definition, "Planeswalker")
                        && type_line_contains(&source.definition.type_line, "Jace")
                        && self.state.rule_modifiers.iter().any(|modifier| {
                            value_kind(modifier) == Some("jaceLoyaltyAtInstantSpeed")
                                && modifier["playerId"].as_str() == Some(controller_id)
                                && modifier["expiresAfterTurn"].as_u64()
                                    == Some(u64::from(self.state.turn_number))
                        })
                });
                jace_instant_override
                    || self.player_index(controller_id).is_ok_and(|player_index| {
                        player_index == self.state.active_player
                            && matches!(
                                self.state.step,
                                GameStep::PrecombatMain | GameStep::PostcombatMain
                            )
                            && self.state.stack.is_empty()
                    })
            }
            // CR 702.49a/509.1h: an unblocked attacker you control exists,
            // read through the shared block-status atom.
            Some("ninjutsuTiming") => self.state.combat.attackers.iter().any(|attacker| {
                self.permanent_position(&attacker.attacker_id).is_some_and(
                    |(player_index, card_index)| {
                        let permanent = &self.state.players[player_index].battlefield[card_index];
                        permanent.controller == controller_id
                            && self.combat_block_status_matches(permanent, "isUnblockedAttacker")
                                == Some(true)
                    },
                )
            }),
            Some("duringControllerMainPhase") => {
                self.state.players[self.state.active_player].id == controller_id
                    && matches!(
                        self.state.step,
                        GameStep::PrecombatMain | GameStep::PostcombatMain
                    )
            }
            Some("duringControllerTurn") => {
                self.state.players[self.state.active_player].id == controller_id
            }
            Some("duringSteps") => {
                activated_rule_execution::during_steps_holds(&self.state.step, condition)
            }
            Some("isTapped") => source.is_some_and(|source| {
                self.permanent_position(&source.instance_id).is_some_and(
                    |(player_index, card_index)| {
                        self.state.players[player_index].battlefield[card_index].tapped
                    },
                )
            }),
            Some("isBlocking") => source.is_some_and(|source| {
                self.state
                    .combat
                    .blockers
                    .iter()
                    .any(|blocker| blocker.blocker_id == source.instance_id)
            }),
            Some("isAttacking") => {
                source.is_some_and(|source| source.flags.get("attacking").copied().unwrap_or(false))
            }
            Some("classLevelIs") => {
                let expected = integer_value(&condition["value"]).unwrap_or(1);
                source.is_some_and(|source| {
                    self.permanent_position(&source.instance_id)
                        .map(|(player_index, card_index)| {
                            self.state.players[player_index].battlefield[card_index]
                                .counters
                                .get("classLevel")
                                .copied()
                                .unwrap_or(1)
                        })
                        .unwrap_or(1)
                        == expected
                })
            }
            Some("delirium") => {
                let player_id = match value_kind(&condition["player"]) {
                    Some("controller") | None => controller_id,
                    _ => return false,
                };
                let Ok(player_index) = self.player_index(player_id) else {
                    return false;
                };
                self.state.players[player_index]
                    .graveyard
                    .iter()
                    .flat_map(|card| {
                        card.definition
                            .type_line
                            .split(" - ")
                            .next()
                            .unwrap_or_default()
                            .split_whitespace()
                    })
                    .filter(|card_type| {
                        matches!(
                            card_type.to_ascii_lowercase().as_str(),
                            "artifact"
                                | "battle"
                                | "creature"
                                | "enchantment"
                                | "instant"
                                | "kindred"
                                | "land"
                                | "planeswalker"
                                | "sorcery"
                        )
                    })
                    .map(|card_type| card_type.to_ascii_lowercase())
                    .collect::<BTreeSet<_>>()
                    .len()
                    >= 4
            }
            Some("completedDungeon") => self.state.events.iter().any(|event| {
                event.kind == "dungeonRoomEntered"
                    && event.player_id.as_deref() == Some(controller_id)
                    && event.detail["completed"].as_bool() == Some(true)
                    && condition["name"].as_str().is_none_or(|name| {
                        event.detail["dungeon"]
                            .as_str()
                            .is_some_and(|completed| completed.eq_ignore_ascii_case(name))
                    })
            }),
            Some("targetsShareCreatureType") => {
                let cards = condition["targets"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter_map(|decision_id| decisions.get(decision_id))
                    .filter_map(|selection| selection.as_array()?.first())
                    .filter_map(|target| serde_json::from_value::<TargetRef>(target.clone()).ok())
                    .filter_map(|target| match target {
                        TargetRef::Permanent { instance_id } => {
                            let (player_index, card_index) =
                                self.permanent_position(&instance_id)?;
                            Some(
                                self.state.players[player_index].battlefield[card_index]
                                    .definition
                                    .type_line
                                    .split(" - ")
                                    .nth(1)
                                    .unwrap_or_default()
                                    .split_whitespace()
                                    .map(ToOwned::to_owned)
                                    .collect::<BTreeSet<_>>(),
                            )
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                cards.len() == 2 && !cards[0].is_disjoint(&cards[1])
            }
            Some("controllerIsBeingAttacked") => self.state.combat.attackers.iter().any(|attack| {
                matches!(
                    &attack.defender,
                    TargetRef::Player { player_id } if player_id == controller_id
                )
            }),
            Some("sourceAttackingAlone") => {
                source.is_some_and(|source| self.permanent_is_attacking_alone(source))
            }
            Some("controlledCreatureAttackingAlone") => {
                self.state
                    .combat
                    .attackers
                    .iter()
                    .filter(|assignment| {
                        self.permanent_position(&assignment.attacker_id)
                            .is_some_and(|(player_index, card_index)| {
                                self.state.players[player_index].battlefield[card_index].controller
                                    == controller_id
                            })
                    })
                    .count()
                    == 1
            }
            Some(kind) if state_condition_atoms::owns(kind) => {
                self.state_condition_atom_with_source(condition, controller_id, source, decisions)
            }
            _ => false,
        }
    }

    fn numeric_expression(&self, expression: &Value, controller_id: &str) -> Option<i32> {
        if let Some(value) = self.numeric_quantity(expression, controller_id) {
            return value;
        }
        if let Some(value) = self.source_numeric_aggregate(expression, controller_id, None) {
            return value;
        }
        if let Some(value) = integer_value(expression) {
            return Some(value);
        }
        // A relation count reads its anchor from a source: undefined here.
        if let Some(count) =
            self.related_permanent_count_with_source(expression, controller_id, None)
        {
            return count;
        }
        match value_kind(expression) {
            Some("opponentExtremum") => self.opponent_extremum(expression, controller_id),
            Some("cardsDiscardedThisTurn") => Some(
                self.state
                    .events
                    .iter()
                    .filter(|event| {
                        event.turn_number == self.state.turn_number
                            && event.kind == "cardDiscarded"
                            && event.player_id.as_deref() == Some(controller_id)
                    })
                    .count()
                    .min(i32::MAX as usize) as i32,
            ),
            Some("startingDeckSizeAtLeast") => {
                let threshold = usize::try_from(integer_value(&expression["threshold"])?).ok()?;
                let amount = integer_value(&expression["amount"])?;
                let player_index = self.player_index(controller_id).ok()?;
                Some(
                    (self.state.players[player_index].starting_deck_size >= threshold)
                        .then_some(amount)
                        .unwrap_or(0),
                )
            }
            Some("negate") => self
                .numeric_expression(&expression["operand"], controller_id)
                .map(|value| value.saturating_neg()),
            Some("multiply") => self
                .numeric_expression(
                    expression.get("left").unwrap_or(&expression["value"]),
                    controller_id,
                )
                .zip(self.numeric_expression(
                    expression.get("right").unwrap_or(&expression["factor"]),
                    controller_id,
                ))
                .map(|(value, factor)| value.saturating_mul(factor)),
            Some("subtract") => self
                .numeric_expression(&expression["left"], controller_id)
                .zip(self.numeric_expression(&expression["right"], controller_id))
                .map(|(left, right)| left.saturating_sub(right)),
            Some("add") => self
                .numeric_expression(&expression["left"], controller_id)
                .zip(self.numeric_expression(&expression["right"], controller_id))
                .map(|(left, right)| left.saturating_add(right)),
            Some("divide") => self
                .numeric_expression(&expression["left"], controller_id)
                .zip(self.numeric_expression(&expression["right"], controller_id))
                .and_then(|(left, right)| divide_integer(left, right, &expression["round"])),
            Some("countPermanents") => {
                let ownership_matches =
                    |card: &CardInstance, player_id: &str| match expression["ownership"].as_str() {
                        Some("owned") => card.owner == player_id,
                        Some("notOwned") => card.owner != player_id,
                        _ => true,
                    };
                if expression["allPlayers"].as_bool() == Some(true) {
                    return Some(
                        self.state
                            .players
                            .iter()
                            .filter(|player| !player.has_lost)
                            .flat_map(|player| player.battlefield.iter())
                            .filter(|card| {
                                ownership_matches(card, controller_id)
                                    && self.permanent_state_matches(card, &expression["where"])
                            })
                            .count() as i32,
                    );
                }
                let player_index = self.player_index(controller_id).ok()?;
                Some(
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|card| {
                            ownership_matches(card, controller_id)
                                && self.permanent_state_matches(card, &expression["where"])
                        })
                        .count() as i32,
                )
            }
            Some("countPermanentsControlledByOpponents") => Some(
                self.state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost && player.id != controller_id)
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|card| self.permanent_state_matches(card, &expression["where"]))
                    .count() as i32,
            ),
            Some("greatestSharedCreatureTypeCount") => {
                let player_index = self.player_index(controller_id).ok()?;
                let mut counts = BTreeMap::<String, i32>::new();
                for permanent in self.state.players[player_index]
                    .battlefield
                    .iter()
                    .filter(|permanent| self.permanent_is_creature(permanent))
                {
                    if let Some((_, subtypes)) = permanent.definition.type_line.split_once(" - ") {
                        for subtype in subtypes.split_whitespace() {
                            *counts.entry(subtype.to_ascii_lowercase()).or_default() += 1;
                        }
                    }
                }
                Some(counts.values().copied().max().unwrap_or(0))
            }
            Some("countDistinctPowers") => self.distinct_power_count(expression, controller_id),
            Some("countDistinctPermanentNames") => {
                let player_index = self.player_index(controller_id).ok()?;
                Some(
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                        .map(|card| card.definition.name.to_ascii_lowercase())
                        .collect::<BTreeSet<_>>()
                        .len() as i32,
                )
            }
            Some("countDistinctCardTypes") => {
                let cards = if value_kind(&expression["zone"]) == Some("anyGraveyard") {
                    self.state
                        .players
                        .iter()
                        .flat_map(|player| player.graveyard.iter())
                        .collect::<Vec<_>>()
                } else {
                    let player_index = self.player_index(controller_id).ok()?;
                    self.state.players[player_index]
                        .graveyard
                        .iter()
                        .collect::<Vec<_>>()
                };
                Some(
                    cards
                        .into_iter()
                        .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                        .flat_map(|card| {
                            card.definition
                                .type_line
                                .split(['-', '\u{2014}'])
                                .next()
                                .unwrap_or_default()
                                .split_whitespace()
                        })
                        .filter_map(|card_type| {
                            let normalized = card_type.to_ascii_lowercase();
                            matches!(
                                normalized.as_str(),
                                "artifact"
                                    | "battle"
                                    | "creature"
                                    | "enchantment"
                                    | "instant"
                                    | "kindred"
                                    | "land"
                                    | "planeswalker"
                                    | "sorcery"
                            )
                            .then_some(normalized)
                        })
                        .collect::<BTreeSet<_>>()
                        .len() as i32,
                )
            }
            Some("domainCount") => {
                let player_index = self.player_index(controller_id).ok()?;
                let basic_types = self.state.players[player_index]
                    .battlefield
                    .iter()
                    .filter(|card| is_land(&card.definition))
                    .flat_map(|card| self.static_basic_land_mana(card))
                    .flatten()
                    .collect::<BTreeSet<_>>();
                Some(basic_types.len() as i32)
            }
            Some("greatestPower" | "greatestToughness") => {
                let player_index = self.player_index(controller_id).ok()?;
                self.state.players[player_index]
                    .battlefield
                    .iter()
                    .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                    .map(|card| {
                        if value_kind(expression) == Some("greatestPower") {
                            self.current_power(card)
                        } else {
                            self.current_toughness(card)
                        }
                    })
                    .max()
                    .or(Some(0))
            }
            Some("greatestPowerAmongCards") => {
                let player_id = match value_kind(&expression["zone"]["player"]) {
                    Some("controller" | "abilityController") => controller_id.to_string(),
                    _ => return None,
                };
                let player_index = self.player_index(&player_id).ok()?;
                self.state.players[player_index]
                    .graveyard
                    .iter()
                    .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                    .filter_map(|card| {
                        card.definition
                            .power
                            .as_deref()
                            .and_then(|power| power.parse::<i32>().ok())
                    })
                    .max()
                    .or(Some(0))
            }
            Some("sumPowers") => {
                let player_index = self.player_index(controller_id).ok()?;
                Some(
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|card| {
                            self.permanent_matches_effective_filter(card, &expression["where"])
                        })
                        .map(|card| self.current_power(card))
                        .sum(),
                )
            }
            Some("countOpponents") => Some(
                self.state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost && player.id != controller_id)
                    .count() as i32,
            ),
            // CR 506.2, 702.121a: the active player is the attacking player;
            // the opponents its declared attackers attacked this combat (a
            // player, not one of that player's planeswalkers or battles).
            Some("countOpponentsAttackedThisCombat") => Some(
                if self
                    .state
                    .players
                    .get(self.state.active_player)
                    .is_some_and(|active| active.id == controller_id)
                {
                    self.state
                        .players
                        .iter()
                        .filter(|player| !player.has_lost && player.id != controller_id)
                        .filter(|player| {
                            self.state.combat.attackers.iter().any(|attack| {
                                matches!(
                                    &attack.defender,
                                    TargetRef::Player { player_id } if *player_id == player.id
                                )
                            })
                        })
                        .count() as i32
                } else {
                    0
                },
            ),
            Some("greatestOpponentPermanentCount") => Some(
                self.state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost && player.id != controller_id)
                    .map(|player| {
                        player
                            .battlefield
                            .iter()
                            .filter(|card| {
                                matches_card_filter(&card.definition, &expression["where"])
                            })
                            .count() as i32
                    })
                    .max()
                    .unwrap_or(0),
            ),
            Some("countPlayerZonesByCardCount") => {
                let threshold = i64::from(integer_value(&expression["count"])?);
                let operator = expression["operator"].as_str()?;
                Some(
                    self.state
                        .players
                        .iter()
                        .filter(|player| !player.has_lost)
                        .filter(|player| {
                            let count = match expression["zone"].as_str() {
                                Some("graveyard") => player.graveyard.len(),
                                Some("hand") => player.hand.len(),
                                Some("library") => player.library.len(),
                                _ => return false,
                            };
                            i64::try_from(count)
                                .ok()
                                .is_some_and(|count| match operator {
                                    ">=" => count >= threshold,
                                    "<=" => count <= threshold,
                                    _ => false,
                                })
                        })
                        .count() as i32,
                )
            }
            Some("minimumHandSize") => self
                .state
                .players
                .iter()
                .filter(|player| !player.has_lost)
                .map(|player| player.hand.len() as i32)
                .min()
                .or(Some(0)),
            Some("greatestHandSize") => Some(
                self.state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost)
                    .map(|player| player.hand.len() as i32)
                    .max()
                    .unwrap_or(0),
            ),
            Some("greatestOpponentHandSize") => Some(
                self.state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost && player.id != controller_id)
                    .map(|player| player.hand.len() as i32)
                    .max()
                    .unwrap_or(0),
            ),
            Some("manaPoolSize") => {
                let player_index = self.player_index(controller_id).ok()?;
                Some(self.state.players[player_index].mana_pool.len() as i32)
            }
            Some("manaPoolSymbolCount") => {
                let player_index = self.player_index(controller_id).ok()?;
                let symbol = expression["symbol"].as_str()?;
                Some(
                    self.state.players[player_index]
                        .mana_pool
                        .iter()
                        .filter(|mana| mana.symbol == symbol)
                        .count() as i32,
                )
            }
            Some("lifeGainedThisTurn" | "lifeLostThisTurn") => {
                let expected_event = if value_kind(expression) == Some("lifeLostThisTurn") {
                    "lifeLost"
                } else {
                    "lifeGained"
                };
                Some(
                    self.state
                        .events
                        .iter()
                        .filter(|event| {
                            event.turn_number == self.state.turn_number
                                && event.kind == expected_event
                                && event.player_id.as_deref() == Some(controller_id)
                        })
                        .filter_map(|event| integer_value(&event.detail["amount"]))
                        .sum(),
                )
            }
            Some("countEvents" | "countEventsThisTurn" | "countEventsPreviousTurn") => {
                self.event_history_count(expression, controller_id, None)
            }
            Some("devotion") => {
                let symbols = devotion_symbols(&expression["colors"])?;
                let player_index = self.player_index(controller_id).ok()?;
                // CR 700.5, 700.5a: each mana symbol in the mana costs of the
                // player's permanents that is any of the colors, counted once
                // (a hybrid of two listed colors is one symbol); not the
                // number of permanents of those colors.
                Some(
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .flat_map(|card| parse_mana_symbols(&card.definition.mana_cost))
                        .filter(|mana| mana.split('/').any(|part| symbols.contains(&part)))
                        .count() as i32,
                )
            }
            Some("commanderColorIdentityCount") => {
                let player_index = self.player_index(controller_id).ok()?;
                Some(
                    self.state.players[player_index]
                        .library
                        .iter()
                        .chain(&self.state.players[player_index].hand)
                        .chain(&self.state.players[player_index].battlefield)
                        .chain(&self.state.players[player_index].graveyard)
                        .chain(&self.state.players[player_index].exile)
                        .chain(&self.state.players[player_index].sideboard)
                        .chain(&self.state.players[player_index].command_zone)
                        .filter(|card| is_commander_definition(&card.definition))
                        .flat_map(|card| card_color_symbols(&card.definition))
                        .collect::<BTreeSet<_>>()
                        .len() as i32,
                )
            }
            Some("countCards") => {
                if expression["allPlayers"].as_bool() == Some(true) {
                    let count = self
                        .state
                        .players
                        .iter()
                        .filter(|player| !player.has_lost)
                        .map(|player| {
                            let cards = match value_kind(&expression["zone"]) {
                                Some("hand") => &player.hand,
                                Some("graveyard") => &player.graveyard,
                                Some("library") => &player.library,
                                _ => return 0,
                            };
                            cards
                                .iter()
                                .filter(|card| {
                                    matches_card_filter(&card.definition, &expression["where"])
                                })
                                .count()
                        })
                        .sum::<usize>();
                    return i32::try_from(count).ok();
                }
                let player_index = self.player_index(controller_id).ok()?;
                let cards = match value_kind(&expression["zone"]) {
                    Some("hand") => &self.state.players[player_index].hand,
                    Some("graveyard") => &self.state.players[player_index].graveyard,
                    Some("library") => &self.state.players[player_index].library,
                    _ => return None,
                };
                Some(
                    cards
                        .iter()
                        .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                        .count() as i32,
                )
            }
            Some("sumManaValues") => {
                let player_index = self.player_index(controller_id).ok()?;
                let cards = match value_kind(&expression["zone"]) {
                    Some("battlefield") => &self.state.players[player_index].battlefield,
                    Some("graveyard") => &self.state.players[player_index].graveyard,
                    Some("hand") => &self.state.players[player_index].hand,
                    _ => return None,
                };
                Some(
                    cards
                        .iter()
                        .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                        .map(|card| mana_value(&card.definition))
                        .sum(),
                )
            }
            Some("greatestManaValue") => {
                let player_index = self.player_index(controller_id).ok()?;
                let cards = match value_kind(&expression["zone"]) {
                    Some("graveyard") => &self.state.players[player_index].graveyard,
                    Some("hand") => &self.state.players[player_index].hand,
                    Some("library") => &self.state.players[player_index].library,
                    None => &self.state.players[player_index].battlefield,
                    _ => return None,
                };
                cards
                    .iter()
                    .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                    .map(|card| mana_value(&card.definition))
                    .max()
                    .or(Some(0))
            }
            Some("countCountersOnPermanents") => {
                let player_index = self.player_index(controller_id).ok()?;
                let counter = expression["counter"].as_str()?;
                Some(
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                        .map(|card| card.counters.get(counter).copied().unwrap_or(0))
                        .sum(),
                )
            }
            Some("countPlayerCounters") => {
                let player_index = self.player_index(controller_id).ok()?;
                let counter = expression["counter"].as_str()?;
                Some(
                    self.state.players[player_index]
                        .counters
                        .get(counter)
                        .copied()
                        .unwrap_or(0),
                )
            }
            Some("lifeTotal") => {
                let player_id = match value_kind(&expression["player"]) {
                    Some("controller") | None => controller_id,
                    _ => return None,
                };
                let player_index = self.player_index(player_id).ok()?;
                Some(self.state.players[player_index].life)
            }
            _ => None,
        }
    }

    fn numeric_expression_with_source(
        &self,
        expression: &Value,
        controller_id: &str,
        source: Option<&CardInstance>,
    ) -> Option<i32> {
        if let Some(value) = self.source_numeric_aggregate(expression, controller_id, source) {
            return value;
        }
        if let Some(count) =
            self.related_permanent_count_with_source(expression, controller_id, source)
        {
            return count;
        }
        if matches!(
            value_kind(expression),
            Some("countEvents" | "countEventsThisTurn" | "countEventsPreviousTurn")
        ) {
            return self.event_history_count(expression, controller_id, source);
        }
        if value_kind(expression) == Some("lifeTotal") {
            let player_id = numeric_evaluation::source_relative_numeric_player(
                &expression["player"],
                controller_id,
                source,
            )?;
            return self
                .player_index(player_id)
                .ok()
                .map(|index| self.state.players[index].life);
        }

        if value_kind(expression) == Some("countCards")
            && value_kind(&expression["zone"]) == Some("exile")
        {
            // A linked exile zone needs its source object; without one the
            // count is undefined rather than zero.
            let source = source?;
            let count = self
                .cards_exiled_with(source)
                .into_iter()
                .filter(|card| {
                    expression
                        .get("where")
                        .is_none_or(|filter| matches_card_filter(&card.definition, filter))
                })
                .count();
            return i32::try_from(count).ok();
        }

        if value_kind(expression) == Some("countTurnsTaken") {
            let player_id = match value_kind(&expression["player"]) {
                Some("abilityController") => controller_id,
                Some("controllerOf")
                    if matches!(
                        value_kind(&expression["player"]["object"]),
                        Some("self" | "abilitySource")
                    ) =>
                {
                    source.map_or(controller_id, |source| source.controller.as_str())
                }
                Some("ownerOf")
                    if matches!(
                        value_kind(&expression["player"]["object"]),
                        Some("self" | "abilitySource")
                    ) =>
                {
                    source?.owner.as_str()
                }
                _ => return None,
            };
            return Some(count_turns_taken(&self.state.events, player_id));
        }
        if value_kind(expression) == Some("countPermanents")
            && expression["excludeSource"].as_bool() == Some(true)
        {
            let count = self.numeric_expression(expression, controller_id)?;
            return self.exclude_current_source_from_count(
                count,
                source,
                false,
                |current, player_id| {
                    let player_in_scope = if expression["allPlayers"].as_bool() == Some(true) {
                        self.player_index(player_id)
                            .ok()
                            .is_some_and(|index| !self.state.players[index].has_lost)
                    } else {
                        player_id == controller_id
                    };
                    let ownership_matches = match expression["ownership"].as_str() {
                        Some("owned") => current.owner == controller_id,
                        Some("notOwned") => current.owner != controller_id,
                        _ => true,
                    };
                    player_in_scope
                        && ownership_matches
                        && self.permanent_state_matches(current, &expression["where"])
                },
            );
        }
        if value_kind(expression) == Some("manaValueOf")
            && value_kind(&expression["object"]) == Some("cardExiledWithSource")
        {
            let source = source?;
            let linked_card_id = self.state.rule_modifiers.iter().find(|modifier| {
                value_kind(modifier) == Some("exiledWithSource")
                    && modifier["sourceCardInstanceId"].as_str()
                        == Some(source.instance_id.as_str())
            })?["cardInstanceId"]
                .as_str()?;
            return self
                .card_outside_battlefield(linked_card_id)
                .map(|card| mana_value(&card.definition));
        }
        if value_kind(expression) == Some("countCounters")
            && matches!(
                value_kind(&expression["object"]),
                Some("self" | "abilitySource")
            )
        {
            let source = source?;
            // One kind, or every kind when the expression names none.
            let counter = expression["counter"].as_str();
            return self
                .permanent_position(&source.instance_id)
                .map(|(player_index, card_index)| {
                    numeric_quantities::counter_total(
                        &self.state.players[player_index].battlefield[card_index].counters,
                        counter,
                    )
                })
                .or_else(|| Some(numeric_quantities::counter_total(&source.counters, counter)));
        }
        if value_kind(expression) == Some("countAttachments")
            && matches!(
                value_kind(&expression["object"]),
                Some("self" | "abilitySource")
            )
        {
            let source = source?;
            return Some(
                self.state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|permanent| {
                        permanent.attached_to.as_deref() == Some(source.instance_id.as_str())
                            && matches_card_filter(
                                object_predicate::DefinitionView::for_permanent(permanent),
                                &expression["where"],
                            )
                    })
                    .count() as i32,
            );
        }
        if matches!(value_kind(expression), Some("powerOf" | "toughnessOf"))
            && matches!(
                value_kind(&expression["object"]),
                Some("self" | "abilitySource")
            )
        {
            let source = source?;
            return Some(if value_kind(expression) == Some("powerOf") {
                self.current_power(source)
            } else {
                self.current_toughness(source)
            });
        }
        self.numeric_expression(expression, controller_id)
    }

    fn numeric_expression_with_source_and_decisions(
        &self,
        expression: &Value,
        controller_id: &str,
        source: Option<&CardInstance>,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<i32> {
        match value_kind(expression) {
            Some("negate") => self
                .numeric_expression_with_source_and_decisions(
                    &expression["operand"],
                    controller_id,
                    source,
                    decisions,
                )
                .map(|value| value.saturating_neg()),
            Some("decisionResult") => expression["decisionId"]
                .as_str()
                .and_then(|decision_id| decisions.get(decision_id))
                .and_then(|value| {
                    value
                        .as_i64()
                        .and_then(|value| i32::try_from(value).ok())
                        .or_else(|| self.deferred_card_characteristic(value))
                }),
            Some("triggeringSpellManaValue") => decisions
                .get("triggeringSpellManaValue")
                .and_then(Value::as_i64)
                .and_then(|value| i32::try_from(value).ok()),
            Some("triggeringSpellManaSpent") => decisions
                .get("triggeringSpellManaSpent")
                .and_then(Value::as_i64)
                .and_then(|value| i32::try_from(value).ok()),
            Some("manaSpentToCastSource") => Some(mana_spent_from_cast_decisions(decisions)),
            Some("manaSpentToCast") => self.mana_spent_to_cast(expression, source, decisions),
            Some("kickCount") => Some(casting_cost::kick_count(
                expression,
                source,
                Some(decisions),
            )),
            Some("additionalCostPaymentCount") => Some(
                casting_cost::additional_cost_payment_count(source, Some(decisions)),
            ),
            Some("colorsOfManaSpentToCastSource") => {
                Some(mana_colors_spent_from_cast_decisions(decisions))
            }
            Some("countDecisionCardsMatching") => {
                let decision_id = expression["decisionId"].as_str()?;
                let count = decisions
                    .get(decision_id)?
                    .as_array()?
                    .iter()
                    .filter_map(Value::as_str)
                    .filter_map(|instance_id| self.card_outside_battlefield(instance_id))
                    .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                    .count();
                i32::try_from(count).ok()
            }
            Some("conditionalValue") => {
                let branch =
                    if self.condition_value(&expression["condition"], controller_id, decisions) {
                        &expression["ifTrue"]
                    } else {
                        &expression["ifFalse"]
                    };
                self.numeric_expression_with_source_and_decisions(
                    branch,
                    controller_id,
                    source,
                    decisions,
                )
            }
            Some("multiply") => self
                .numeric_expression_with_source_and_decisions(
                    expression.get("left").unwrap_or(&expression["value"]),
                    controller_id,
                    source,
                    decisions,
                )
                .zip(self.numeric_expression_with_source_and_decisions(
                    expression.get("right").unwrap_or(&expression["factor"]),
                    controller_id,
                    source,
                    decisions,
                ))
                .map(|(value, factor)| value.saturating_mul(factor)),
            Some("subtract") => self
                .numeric_expression_with_source_and_decisions(
                    &expression["left"],
                    controller_id,
                    source,
                    decisions,
                )
                .zip(self.numeric_expression_with_source_and_decisions(
                    &expression["right"],
                    controller_id,
                    source,
                    decisions,
                ))
                .map(|(left, right)| left.saturating_sub(right)),
            Some("add") => self
                .numeric_expression_with_source_and_decisions(
                    &expression["left"],
                    controller_id,
                    source,
                    decisions,
                )
                .zip(self.numeric_expression_with_source_and_decisions(
                    &expression["right"],
                    controller_id,
                    source,
                    decisions,
                ))
                .map(|(left, right)| left.saturating_add(right)),
            Some("divide") => self
                .numeric_expression_with_source_and_decisions(
                    &expression["left"],
                    controller_id,
                    source,
                    decisions,
                )
                .zip(self.numeric_expression_with_source_and_decisions(
                    &expression["right"],
                    controller_id,
                    source,
                    decisions,
                ))
                .and_then(|(left, right)| divide_integer(left, right, &expression["round"])),
            _ => self.numeric_expression_with_source(expression, controller_id, source),
        }
    }

    fn static_modifier_matches_permanent_name(
        source: &CardInstance,
        modifier: &Value,
        permanent: &CardInstance,
    ) -> bool {
        let stored_reference = match value_kind(modifier) {
            Some("prohibitActivation") => &modifier["abilities"]["sourceWhere"]["value"],
            Some("grantAbility") => &modifier["objects"]["where"]["operands"][1]["value"],
            _ => return false,
        };
        let Some(decision_id) = stored_reference["decisionId"].as_str() else {
            return false;
        };
        stored_decision_value(&source.definition, decision_id)
            .is_some_and(|name| permanent.definition.name.eq_ignore_ascii_case(name))
    }

    fn static_card_filter_matches(
        source: &CardInstance,
        definition: &CardDefinition,
        filter: &Value,
    ) -> bool {
        if value_kind(filter) == Some("nameEquals")
            && value_kind(&filter["value"]) == Some("storedDecision")
        {
            return filter["value"]["decisionId"]
                .as_str()
                .and_then(|decision_id| stored_decision_value(&source.definition, decision_id))
                .is_some_and(|name| definition.name.eq_ignore_ascii_case(name));
        }
        matches_card_filter(definition, filter)
    }

    fn static_selector_relations_match(
        source: &CardInstance,
        selector: &Value,
        permanent: &CardInstance,
    ) -> bool {
        let controller_matches = match value_kind(&selector["controller"]) {
            None => true,
            Some("controllerOf") => permanent.controller == source.controller,
            Some("opponentsOf") => permanent.controller != source.controller,
            Some("playersExcept") => permanent.controller != source.controller,
            _ => false,
        };
        let ownership_matches = match selector.get("ownership").and_then(Value::as_str) {
            None => !selector.get("ownership").is_some(),
            Some("owned") => permanent.owner == source.controller,
            Some("notOwned") => permanent.owner != source.controller,
            _ => false,
        };
        controller_matches && ownership_matches
    }

    fn static_selector_matches(
        source: &CardInstance,
        selector: &Value,
        permanent: &CardInstance,
    ) -> bool {
        match value_kind(selector) {
            Some("self") => source.instance_id == permanent.instance_id,
            Some("attachedPermanent") => {
                value_kind(&selector["attachment"]) == Some("self")
                    && source.attached_to.as_deref() == Some(permanent.instance_id.as_str())
            }
            Some("permanents") => {
                let filter_matches = if value_kind(&selector["where"]) == Some("chosenCreatureType")
                {
                    Self::chosen_creature_type_matches(
                        source,
                        object_predicate::DefinitionView::for_permanent(permanent),
                        &selector["where"],
                    )
                } else {
                    matches_permanent_filter(permanent, &selector["where"])
                };
                Self::static_selector_relations_match(source, selector, permanent)
                    && !(selector["excludeSource"].as_bool().unwrap_or(false)
                        && source.instance_id == permanent.instance_id)
                    && filter_matches
            }
            _ => false,
        }
    }

    /// Matches selectors used by combat block restrictions against effective
    /// battlefield characteristics. In particular, `hasKeyword` must observe
    /// granted and lost abilities at the moment blockers are declared rather
    /// than only the printed definition.
    fn block_restriction_selector_matches(
        &self,
        source: &CardInstance,
        selector: &Value,
        permanent: &CardInstance,
    ) -> bool {
        let bound = self.bind_static_source_selector(selector, source);
        let selector = bound.as_ref();
        if value_kind(selector) != Some("permanents") {
            return Self::static_selector_matches(source, selector, permanent);
        }
        let controller_matches = match value_kind(&selector["controller"]) {
            None => true,
            Some("controllerOf") => permanent.controller == source.controller,
            Some("opponentsOf") => permanent.controller != source.controller,
            _ => false,
        };
        controller_matches
            && !(selector["excludeSource"].as_bool().unwrap_or(false)
                && source.instance_id == permanent.instance_id)
            && self.permanent_matches_effective_filter(permanent, &selector["where"])
    }

    fn static_keyword_selector_matches(
        &self,
        source: &CardInstance,
        selector: &Value,
        permanent: &CardInstance,
    ) -> bool {
        if value_kind(selector) == Some("spells") {
            let controller_matches = match value_kind(&selector["controller"]) {
                None => true,
                Some("controllerOf") => permanent.controller == source.controller,
                Some("opponentsOf") => permanent.controller != source.controller,
                _ => false,
            };
            return controller_matches
                && self
                    .state
                    .stack
                    .iter()
                    .any(|object| object.card.instance_id == permanent.instance_id)
                && matches_card_filter(
                    object_predicate::DefinitionView::for_permanent(permanent),
                    &selector["where"],
                );
        }
        if value_kind(selector) != Some("permanents")
            || !rule_contains_kind(&selector["where"], "isEquipped")
        {
            return Self::static_selector_matches(source, selector, permanent)
                && self.static_selector_history_matches(source, selector, permanent);
        }
        let controller_matches = match value_kind(&selector["controller"]) {
            None => true,
            Some("controllerOf") => permanent.controller == source.controller,
            Some("opponentsOf") => permanent.controller != source.controller,
            _ => false,
        };
        controller_matches
            && !(selector["excludeSource"].as_bool().unwrap_or(false)
                && source.instance_id == permanent.instance_id)
            && self.permanent_matches_effective_filter(permanent, &selector["where"])
            && self.static_selector_history_matches(source, selector, permanent)
    }

    fn static_selector_history_matches(
        &self,
        source: &CardInstance,
        selector: &Value,
        permanent: &CardInstance,
    ) -> bool {
        let Some(history) = selector.get("history") else {
            return true;
        };
        match value_kind(history) {
            Some("receivedCountersPlacedBy") => {
                let minimum = integer_value(&history["minimum"]).unwrap_or(1).max(1);
                let counter = history["counter"].as_str().unwrap_or_default();
                self.state
                    .events
                    .iter()
                    .filter(|event| {
                        event.turn_number == self.state.turn_number
                            && event.kind == "countersPlaced"
                            && event.card_instance_id.as_deref()
                                == Some(permanent.instance_id.as_str())
                            && event.detail["counter"].as_str() == Some(counter)
                            && event.detail["placedByPlayerId"].as_str()
                                == Some(source.controller.as_str())
                    })
                    .filter_map(|event| event.detail["count"].as_i64())
                    .map(|count| count as i32)
                    .sum::<i32>()
                    >= minimum
            }
            _ => false,
        }
    }

    fn chosen_creature_type_matches<'a>(
        source: &CardInstance,
        object: impl Into<object_predicate::DefinitionView<'a>>,
        filter: &Value,
    ) -> bool {
        let object = object.into();
        let decision_id = filter["decisionId"]
            .as_str()
            .unwrap_or("chosenCreatureType");
        stored_decision_value(&source.definition, decision_id).is_some_and(|chosen_type| {
            object.has_keyword("changeling")
                || type_line_contains(&object.definition().type_line, chosen_type)
        })
    }

    fn battlefield_static_modifiers(&self) -> Vec<(CardInstance, Value)> {
        self.with_granted_static_modifiers(
            self.battlefield_static_modifier_sites()
                .into_iter()
                .filter(|site| self.static_modifier_site_is_active(site))
                .map(|site| (site.source, site.modifier))
                .collect(),
        )
    }

    fn eminence_static_modifiers(&self) -> Vec<(CardInstance, Value)> {
        self.state
            .players
            .iter()
            .flat_map(|player| player.command_zone.iter())
            .flat_map(|source| {
                source
                    .definition
                    .printed_rules()
                    .iter()
                    .filter(|rule| eminence_static_rule_supported(rule))
                    .flat_map(|rule| rule["modifiers"].as_array().into_iter().flatten())
                    .cloned()
                    .map(|modifier| (source.clone(), modifier))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn activation_mana_can_be_spent_as_any_color(
        &self,
        player_id: &str,
        permanent: &CardInstance,
    ) -> bool {
        self.battlefield_static_modifiers()
            .into_iter()
            .any(|(source, modifier)| {
                source.controller == player_id
                    && value_kind(&modifier) == Some("spendManaAsAnyColorForActivatedAbilities")
                    && Self::static_selector_matches(&source, &modifier["objects"], permanent)
            })
    }

    fn effective_flashback_cost(&self, card: &CardInstance) -> Option<Value> {
        flashback_cost(&card.definition).cloned().or_else(|| {
            self.battlefield_static_modifiers()
                .into_iter()
                .find(|(source, modifier)| {
                    value_kind(modifier) == Some("grantFlashbackInGraveyard")
                        && source.controller == card.owner
                        && (!modifier["duringControllerTurnOnly"]
                            .as_bool()
                            .unwrap_or(false)
                            || self.state.players[self.state.active_player].id == source.controller)
                        && matches_card_filter(&card.definition, &modifier["where"])
                })
                .map(|(_, modifier)| {
                    if value_kind(&modifier["cost"]) == Some("manaCostOfCard") {
                        json!({ "kind": "payMana", "manaCost": card.definition.mana_cost })
                    } else {
                        modifier["cost"].clone()
                    }
                })
        })
    }

    pub fn permanent_has_effective_keyword(&self, permanent: &CardInstance, keyword: &str) -> bool {
        if self.permanent_loses_all_abilities(permanent) {
            return false;
        }
        if self.keyword_removed_by_resolved_effect(permanent, keyword) {
            return false;
        }
        if self.static_keyword_loss_applies(permanent, keyword) {
            return false;
        }
        let keyword_counter = match keyword {
            "doubleStrike" => Some("double strike"),
            "firstStrike" => Some("first strike"),
            "indestructible" => Some("indestructible"),
            "lifelink" => Some("lifelink"),
            "menace" => Some("menace"),
            "reach" => Some("reach"),
            "trample" => Some("trample"),
            "vigilance" => Some("vigilance"),
            "flying" => Some("flying"),
            "deathtouch" => Some("deathtouch"),
            "hexproof" => Some("hexproof"),
            "haste" => Some("haste"),
            _ => None,
        };
        (keyword == "haste" && permanent.flags.get("blitzed").copied().unwrap_or(false))
            || (keyword == "haste" && permanent.flags.get("dashed").copied().unwrap_or(false))
            || (keyword == "haste"
                && permanent
                    .flags
                    .get("suspendedCastHaste")
                    .copied()
                    .unwrap_or(false))
            || keyword_counter
                .is_some_and(|counter| permanent.counters.get(counter).copied().unwrap_or(0) > 0)
            || permanent
                .definition
                .printed_rules()
                .iter()
                .filter(|rule| keyword_rule_supported(rule))
                .filter(|rule| self.rule_active_for_source(permanent, rule))
                .any(|rule| rule_contains_kind(rule, keyword))
            || self.has_granted_keyword_rule(permanent, keyword)
            || self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("temporaryKeywordUntilTurn")
                    && modifier["cardInstanceId"].as_str() == Some(permanent.instance_id.as_str())
                    && modifier["keyword"].as_str() == Some(keyword)
                    && self.watched_duration_holds(modifier)
                    && modifier["expiresBeforeTurn"]
                        .as_u64()
                        .is_some_and(|turn| turn > u64::from(self.state.turn_number))
            })
            || self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("emblemPermanentModifier")
                    && modifier["playerId"].as_str() == Some(permanent.controller.as_str())
                    && matches_card_filter(
                        object_predicate::DefinitionView::for_permanent(permanent),
                        &modifier["where"],
                    )
                    && modifier["keywords"].as_array().is_some_and(|keywords| {
                        keywords.iter().any(|value| value.as_str() == Some(keyword))
                    })
            })
            || self
                .battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some("grantKeyword")
                        && modifier["keyword"].as_str() == Some(keyword)
                        && if attack_defender_restriction::is_combat_restriction_marker(keyword) {
                            // A combat marker is read at declaration against
                            // effective characteristics (`creatures without
                            // flying`); no selector queries a marker, so this
                            // cannot recurse into itself.
                            self.combat_restriction_selector_matches(
                                source,
                                &modifier["objects"],
                                permanent,
                            )
                        } else {
                            self.static_keyword_selector_matches(
                                source,
                                &modifier["objects"],
                                permanent,
                            )
                        }
                        && modifier.get("condition").is_none_or(|condition| {
                            self.condition_value_with_source(
                                condition,
                                &source.controller,
                                &BTreeMap::new(),
                                Some(source),
                            )
                        })
                })
            || self
                .battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some(keyword)
                        && source.instance_id == permanent.instance_id
                        && value_kind(&modifier["object"]) == Some("self")
                        && modifier.get("condition").is_none_or(|condition| {
                            self.condition_value_with_source(
                                condition,
                                &source.controller,
                                &BTreeMap::new(),
                                Some(source),
                            )
                        })
                })
            || self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("linkedKeyword")
                    && modifier["targetCardInstanceId"].as_str()
                        == Some(permanent.instance_id.as_str())
                    && modifier["keyword"].as_str() == Some(keyword)
                    && modifier["sourceCardInstanceId"]
                        .as_str()
                        .and_then(|source_id| self.permanent_position(source_id))
                        .is_some_and(|(player_index, card_index)| {
                            let source = &self.state.players[player_index].battlefield[card_index];
                            !modifier["requiresSameController"].as_bool().unwrap_or(true)
                                || modifier["sourceController"].as_str()
                                    == Some(source.controller.as_str())
                        })
            })
            || self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("counterLinkedCharacteristics")
                    && modifier["cardInstanceId"].as_str() == Some(permanent.instance_id.as_str())
                    && modifier["keywords"]
                        .as_array()
                        .is_some_and(|keywords| keywords.iter().any(|value| value == keyword))
                    && modifier["counter"].as_str().is_some_and(|counter| {
                        permanent.counters.get(counter).copied().unwrap_or(0) > 0
                    })
            })
            || self.battlefield_static_modifiers().iter().any(
                |(source, modifier)| match value_kind(modifier) {
                    _ => false,
                },
            )
    }

    fn permanent_has_keyword(&self, permanent: &CardInstance, keyword: &str) -> bool {
        self.permanent_has_effective_keyword(permanent, keyword)
    }

    fn permanent_cannot_pay_tap_symbol(&self, permanent: &CardInstance) -> bool {
        permanent.tapped
            || (permanent.summoning_sick
                && self.permanent_is_creature(permanent)
                && !self.permanent_has_effective_keyword(permanent, "haste")
                && !self.activates_as_though_haste(permanent))
    }

    fn ring_bearer_level(&self, permanent: &CardInstance) -> i64 {
        self.state
            .rule_modifiers
            .iter()
            .find(|modifier| {
                value_kind(modifier) == Some("ringEmblem")
                    && modifier["playerId"].as_str() == Some(permanent.controller.as_str())
                    && modifier["bearerId"].as_str() == Some(permanent.instance_id.as_str())
            })
            .and_then(|modifier| modifier["level"].as_i64())
            .unwrap_or(0)
    }

    fn permanent_is_protected_from_card(
        &self,
        permanent: &CardInstance,
        source: &CardDefinition,
    ) -> bool {
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("temporaryProtection")
                && modifier["cardInstanceId"].as_str() == Some(permanent.instance_id.as_str())
                && Self::modifier_incarnation_current(modifier, permanent)
                && modifier["expiresAfterTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
                && modifier["expiresAtTurnStart"]
                    .as_str()
                    .is_none_or(|player_id| {
                        self.state.players[self.state.active_player].id != player_id
                            || self.state.step != GameStep::Untap
                    })
                && modifier["from"].as_array().is_some_and(|qualities| {
                    qualities
                        .iter()
                        .filter_map(Value::as_str)
                        .any(|quality| card_matches_protection_quality(source, quality))
                })
        }) || self.effective_rules(&permanent).iter().any(|rule| {
            let abilities = match value_kind(rule) {
                Some("keywordAbility") => vec![&rule["ability"]],
                Some("keywordAbilityGroup") => {
                    rule["abilities"].as_array().into_iter().flatten().collect()
                }
                _ => Vec::new(),
            };
            abilities.into_iter().any(|ability| {
                value_kind(ability) == Some("protection")
                    && ability["from"].as_array().is_some_and(|qualities| {
                        qualities
                            .iter()
                            .filter_map(Value::as_str)
                            .any(|quality| card_matches_protection_quality(source, quality))
                    })
            })
        }) || self
            .battlefield_static_modifiers()
            .iter()
            .any(|(modifier_source, modifier)| {
                Self::static_selector_matches(modifier_source, &modifier["objects"], permanent)
                    && match value_kind(modifier) {
                        Some("grantProtection") => {
                            modifier["from"].as_array().is_some_and(|qualities| {
                                qualities
                                    .iter()
                                    .filter_map(Value::as_str)
                                    .any(|quality| card_matches_protection_quality(source, quality))
                            })
                        }
                        Some("grantProtectionChosenCardType") => modifier["decisionId"]
                            .as_str()
                            .and_then(|decision_id| {
                                stored_decision_value(&modifier_source.definition, decision_id)
                            })
                            .is_some_and(|card_type| has_card_type(source, card_type)),
                        _ => false,
                    }
            })
    }

    fn permanent_has_self_static_modifier(
        &self,
        permanent: &CardInstance,
        modifier_kind: &str,
    ) -> bool {
        self.battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                source.instance_id == permanent.instance_id
                    && value_kind(modifier) == Some(modifier_kind)
                    && value_kind(&modifier["object"]) == Some("self")
                    && modifier.get("condition").is_none_or(|condition| {
                        self.condition_value_with_source(
                            condition,
                            &source.controller,
                            &BTreeMap::new(),
                            Some(source),
                        )
                    })
            })
    }

    fn permanent_keyword_count(&self, permanent: &CardInstance, keyword: &str, field: &str) -> i32 {
        if self.permanent_loses_all_abilities(permanent) {
            return 0;
        }
        permanent
            .definition
            .printed_rules()
            .iter()
            .filter(|rule| self.rule_active_for_source(permanent, rule))
            .flat_map(|rule| match value_kind(rule) {
                Some("keywordAbility") => vec![&rule["ability"]],
                Some("keywordAbilityGroup") => rule["abilities"]
                    .as_array()
                    .map(|abilities| abilities.iter().collect())
                    .unwrap_or_default(),
                _ => Vec::new(),
            })
            .filter(|ability| value_kind(ability) == Some(keyword))
            .filter_map(|ability| integer_value(&ability[field]))
            .sum::<i32>()
            .saturating_add(self.granted_keyword_parameter_total(permanent, keyword, field))
            .max(0)
    }

    fn remove_counters_from_permanent(
        &mut self,
        instance_id: &str,
        counter: &str,
        count: i32,
        reason: &str,
    ) -> i32 {
        let Some(plan) = self.prepare_counter_removal(instance_id, counter, count, reason) else {
            return 0;
        };
        if !self.commit_prepared_counter_removal(&plan) {
            return 0;
        }
        self.publish_prepared_counter_removal(&plan);
        plan.actual
    }

    fn permanent_has_static_modifier(&self, permanent: &CardInstance, modifier_kind: &str) -> bool {
        self.battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some(modifier_kind)
                    && (source.instance_id == permanent.instance_id
                        && value_kind(&modifier["object"]) == Some("self")
                        || Self::static_selector_matches(source, &modifier["objects"], permanent))
            })
    }

    fn player_has_battlefield_static_modifier(&self, player_id: &str, modifier_kind: &str) -> bool {
        self.player_static_modifier_present(player_id, modifier_kind)
            || self.player_has_granted_keyword(player_id, modifier_kind)
    }

    fn permanent_has_card_type(&self, permanent: &CardInstance, card_type: &str) -> bool {
        if card_type.eq_ignore_ascii_case("Creature")
            && keyword_programs::reconfigured_while_attached(permanent)
        {
            return false;
        }
        if card_type.eq_ignore_ascii_case("Creature")
            && permanent
                .flags
                .get("impendingCostPaid")
                .copied()
                .unwrap_or(false)
            && permanent.counters.get("time").copied().unwrap_or(0) > 0
        {
            return false;
        }
        let temporarily_added = self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("temporaryCardType")
                && modifier["objectId"].as_str() == Some(permanent.instance_id.as_str())
                && modifier["expiresAfterTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn == u64::from(self.state.turn_number))
                && modifier["cardType"]
                    .as_str()
                    .is_some_and(|value| value.eq_ignore_ascii_case(card_type))
        });
        let continuously_added =
            self.battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some("addCardType")
                        && modifier["cardType"]
                            .as_str()
                            .is_some_and(|value| value.eq_ignore_ascii_case(card_type))
                        && Self::static_selector_matches(source, &modifier["objects"], permanent)
                        && modifier.get("condition").is_none_or(|condition| {
                            self.condition_value_with_source(
                                condition,
                                &source.controller,
                                &BTreeMap::new(),
                                Some(source),
                            )
                        })
                });
        // CR 205.1a: the latest card-type set recorded on this object replaces
        // its printed card types; later additive effects still add theirs.
        let base_has_type = self
            .static_card_type_set(permanent)
            .or_else(|| effect_domains::marker_card_types(&permanent.definition))
            .map_or_else(
                || has_card_type(&permanent.definition, card_type),
                |types| {
                    types
                        .iter()
                        .any(|value| value.eq_ignore_ascii_case(card_type))
                },
            );
        if !base_has_type && !temporarily_added && !continuously_added {
            return false;
        }
        !self
            .battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                source.instance_id == permanent.instance_id
                    && value_kind(modifier) == Some("removeCardTypeWhile")
                    && modifier["cardType"].as_str() == Some(card_type)
                    && self.condition_value_with_source(
                        &modifier["condition"],
                        &source.controller,
                        &BTreeMap::new(),
                        Some(source),
                    )
            })
    }

    fn permanent_is_attacking_alone(&self, permanent: &CardInstance) -> bool {
        let mut controlled_attackers = self.state.combat.attackers.iter().filter(|assignment| {
            self.permanent_position(&assignment.attacker_id)
                .is_some_and(|(player_index, card_index)| {
                    self.state.players[player_index].battlefield[card_index].controller
                        == permanent.controller
                })
        });
        controlled_attackers
            .next()
            .is_some_and(|assignment| assignment.attacker_id == permanent.instance_id)
            && controlled_attackers.next().is_none()
    }

    fn attack_defender_matches_predicate(&self, predicate: &Value, defender: &TargetRef) -> bool {
        match value_kind(predicate) {
            Some("player") => matches!(
                defender,
                TargetRef::Player { player_id }
                    if predicate["playerId"].as_str() == Some(player_id.as_str())
            ),
            Some("permanent") => {
                let TargetRef::Permanent { instance_id } = defender else {
                    return false;
                };
                self.permanent_position(instance_id)
                    .map(|(player_index, card_index)| {
                        &self.state.players[player_index].battlefield[card_index]
                    })
                    .is_some_and(|permanent| {
                        predicate["controllerId"].as_str() == Some(permanent.controller.as_str())
                            && self
                                .permanent_matches_effective_filter(permanent, &predicate["where"])
                    })
            }
            Some("union") => predicate["operands"].as_array().is_some_and(|operands| {
                operands
                    .iter()
                    .any(|operand| self.attack_defender_matches_predicate(operand, defender))
            }),
            _ => false,
        }
    }

    fn permanent_matches_effective_filter(&self, permanent: &CardInstance, filter: &Value) -> bool {
        match value_kind(filter) {
            Some(kind) if object_relation_eval::is_relation_kind(kind) => self
                .eval_object_relation(
                    filter,
                    runtime_object_filter::ObjectFilterView::Permanent(permanent),
                ),
            Some("nameEquals") => filter["value"].as_str().is_some_and(|name| {
                let effective_name = self
                    .battlefield_static_modifiers()
                    .into_iter()
                    .find_map(|(source, modifier)| {
                        (value_kind(&modifier) == Some("setName")
                            && Self::static_selector_matches(
                                &source,
                                &modifier["objects"],
                                permanent,
                            ))
                        .then(|| modifier["name"].as_str().map(ToOwned::to_owned))
                        .flatten()
                    })
                    .unwrap_or_else(|| permanent.definition.name.clone());
                effective_name.eq_ignore_ascii_case(name)
            }),
            Some("cardTypeContains") => filter["value"]
                .as_str()
                .is_some_and(|card_type| self.permanent_has_card_type(permanent, card_type)),
            Some("colorContains") => filter["value"].as_str().is_some_and(|color| {
                color_name_to_symbol(color)
                    .is_some_and(|symbol| self.permanent_color_symbols(permanent).contains(symbol))
            }),
            Some("colorDoesNotContain") => filter["value"].as_str().is_some_and(|color| {
                color_name_to_symbol(color)
                    .is_some_and(|symbol| !self.permanent_color_symbols(permanent).contains(symbol))
            }),
            Some("subtypeContains") => filter["value"].as_str().is_some_and(|subtype| {
                if let Some(member) = self.static_subtype_membership(permanent, subtype) {
                    return member;
                }
                let set_subtypes =
                    self.battlefield_static_modifiers()
                        .iter()
                        .find_map(|(source, modifier)| {
                            (matches!(value_kind(modifier), Some("setLandSubtype" | "setSubtypes"))
                                && Self::static_selector_matches(
                                    source,
                                    &modifier["objects"],
                                    permanent,
                                ))
                            .then(|| {
                                if value_kind(modifier) == Some("setLandSubtype") {
                                    modifier["subtype"]
                                        .as_str()
                                        .map(|value| vec![value.to_string()])
                                } else {
                                    modifier["subtypes"].as_array().map(|values| {
                                        values
                                            .iter()
                                            .filter_map(Value::as_str)
                                            .map(ToOwned::to_owned)
                                            .collect::<Vec<_>>()
                                    })
                                }
                            })
                            .flatten()
                        });
                // A classless filter names a creature subtype by its registry
                // membership; the marker's class is that subtype's class.
                let marker_class = filter["subtypeClass"]
                    .as_str()
                    .or_else(|| subtypes::registered_subtype_class(subtype));
                let marker_membership = marker_class.and_then(|subtype_class| {
                    subtypes::marker_subtype_membership(
                        &permanent.definition,
                        subtype_class,
                        subtype,
                    )
                });
                if marker_membership == Some(false) {
                    return false;
                }
                filter["subtypeClass"]
                    .as_str()
                    .is_some_and(|subtype_class| {
                        subtypes::definition_has_all_subtypes(&permanent.definition, subtype_class)
                    })
                    || marker_membership == Some(true)
                    || (object_predicate::is_creature_subtype(subtype)
                        && self.permanent_has_changeling(permanent))
                    || set_subtypes.as_ref().is_some_and(|values| {
                        values
                            .iter()
                            .any(|value| value.eq_ignore_ascii_case(subtype))
                    })
                    || (set_subtypes.is_none() && has_card_subtype(&permanent.definition, subtype))
                    || (matches!(
                        subtype.to_ascii_lowercase().as_str(),
                        "plains" | "island" | "swamp" | "mountain" | "forest"
                    ) && self.battlefield_static_modifiers().iter().any(
                        |(source, modifier)| {
                            value_kind(modifier) == Some("addAllBasicLandTypes")
                                && Self::static_selector_matches(
                                    source,
                                    &modifier["objects"],
                                    permanent,
                                )
                        },
                    ))
                    || self
                        .battlefield_static_modifiers()
                        .iter()
                        .any(|(source, modifier)| {
                            value_kind(modifier) == Some("addSubtype")
                                && modifier["subtype"]
                                    .as_str()
                                    .is_some_and(|value| value.eq_ignore_ascii_case(subtype))
                                && Self::static_selector_matches(
                                    source,
                                    &modifier["objects"],
                                    permanent,
                                )
                                && modifier.get("condition").is_none_or(|condition| {
                                    self.condition_value_with_source(
                                        condition,
                                        &source.controller,
                                        &BTreeMap::new(),
                                        Some(source),
                                    )
                                })
                        })
                    || self.state.rule_modifiers.iter().any(|modifier| {
                        value_kind(modifier) == Some("temporarySubtype")
                            && modifier["cardInstanceId"].as_str()
                                == Some(permanent.instance_id.as_str())
                            && modifier["subtype"]
                                .as_str()
                                .is_some_and(|value| value.eq_ignore_ascii_case(subtype))
                            && modifier["expiresAfterTurn"].as_u64()
                                == Some(u64::from(self.state.turn_number))
                            || value_kind(modifier) == Some("counterLinkedCharacteristics")
                                && modifier["cardInstanceId"].as_str()
                                    == Some(permanent.instance_id.as_str())
                                && modifier["addSubtypes"].as_array().is_some_and(|subtypes| {
                                    subtypes.iter().any(|value| {
                                        value.as_str().is_some_and(|value| {
                                            value.eq_ignore_ascii_case(subtype)
                                        })
                                    })
                                })
                                && modifier["counter"].as_str().is_some_and(|counter| {
                                    permanent.counters.get(counter).copied().unwrap_or(0) > 0
                                })
                    })
            }),
            Some("isTapped") => permanent.tapped,
            // CR 122.1: counters are battlefield state, read from the
            // permanent itself (any kind, or the named kind).
            Some("hasCounter") => counter_presence_matches(&permanent.counters, filter),
            Some("hasDesignation") => permanent_has_designation(permanent, filter),
            Some("isAttacking") => permanent.flags.get("attacking").copied().unwrap_or(false),
            Some("isAttackingAlone") => self.permanent_is_attacking_alone(permanent),
            Some("isLegendary") => {
                permanent.definition.type_line.starts_with("Legendary ")
                    || self.ring_bearer_level(permanent) >= 1
                    || self.permanent_has_added_supertype(permanent, "Legendary")
            }
            // CR 105.2: the number of colors is read from the effective color
            // characteristic, the same one `colorContains` uses.
            Some("compare")
                if value_kind(&filter["left"]) == Some("colorCountOf")
                    && value_kind(&filter["left"]["object"]) == Some("candidate") =>
            {
                integer_value(&filter["right"])
                    .and_then(|value| i32::try_from(value).ok())
                    .is_some_and(|right| {
                        object_predicate::compare_integers(
                            self.permanent_color_symbols(permanent).len() as i32,
                            filter["operator"].as_str(),
                            right,
                        )
                    })
            }
            Some("isBasic") => permanent
                .definition
                .type_line
                .split_whitespace()
                .any(|word| word.eq_ignore_ascii_case("Basic")),
            Some("isEquipped") => self
                .state
                .players
                .iter()
                .flat_map(|player| player.battlefield.iter())
                .any(|attachment| {
                    attachment.attached_to.as_deref() == Some(permanent.instance_id.as_str())
                        && type_line_contains(&attachment.definition.type_line, "Equipment")
                }),
            Some("isModified") => {
                !permanent.counters.is_empty()
                    || self
                        .state
                        .players
                        .iter()
                        .flat_map(|player| player.battlefield.iter())
                        .any(|attachment| {
                            attachment.attached_to.as_deref()
                                == Some(permanent.instance_id.as_str())
                                && (type_line_contains(
                                    &attachment.definition.type_line,
                                    "Equipment",
                                ) || type_line_contains(
                                    &attachment.definition.type_line,
                                    "Aura",
                                ))
                        })
            }
            Some(kind @ ("isBlocked" | "isUnblockedAttacker")) => {
                self.combat_block_status_matches(permanent, kind) == Some(true)
            }
            Some("hasAttachedAura") => self
                .state
                .players
                .iter()
                .flat_map(|player| player.battlefield.iter())
                .any(|attachment| {
                    attachment.attached_to.as_deref() == Some(permanent.instance_id.as_str())
                        && type_line_contains(&attachment.definition.type_line, "Aura")
                }),
            Some("hasKeyword") => filter["value"]
                .as_str()
                .is_some_and(|keyword| self.permanent_has_keyword(permanent, keyword)),
            Some("or") => filter["operands"].as_array().is_some_and(|operands| {
                operands
                    .iter()
                    .any(|operand| self.permanent_matches_effective_filter(permanent, operand))
            }),
            Some("and") => filter["operands"].as_array().is_some_and(|operands| {
                operands
                    .iter()
                    .all(|operand| self.permanent_matches_effective_filter(permanent, operand))
            }),
            Some("not") => !self.permanent_matches_effective_filter(permanent, &filter["operand"]),
            // This-turn object history (CR 608.2c): flags and the event log,
            // read for the same incarnation only.
            Some("enteredThisTurn") => permanent
                .flags
                .get("enteredThisTurn")
                .copied()
                .unwrap_or(false),
            Some(
                kind @ ("attackedThisTurn"
                | "blockedThisTurn"
                | "wasBlockedThisTurn"
                | "dealtDamageThisTurn"
                | "wasDealtDamageThisTurn"),
            ) => self.permanent_history_this_turn(permanent, kind),
            Some(kind) if combat_history::is_combat_history_kind(kind) => {
                self.permanent_history_this_turn(permanent, kind)
            }
            _ => matches_card_filter(
                object_predicate::DefinitionView::for_permanent(permanent),
                filter,
            ),
        }
    }

    /// The permanent-state matcher with the this-turn object history the
    /// card-level matcher cannot read (it has no event log).
    pub(super) fn permanent_state_matches(&self, card: &CardInstance, filter: &Value) -> bool {
        match value_kind(filter) {
            Some("or") => filter["operands"].as_array().is_some_and(|operands| {
                operands
                    .iter()
                    .any(|operand| self.permanent_state_matches(card, operand))
            }),
            Some("and") => filter["operands"].as_array().is_some_and(|operands| {
                operands
                    .iter()
                    .all(|operand| self.permanent_state_matches(card, operand))
            }),
            Some("not") => !self.permanent_state_matches(card, &filter["operand"]),
            Some(
                kind @ ("attackedThisTurn"
                | "blockedThisTurn"
                | "wasBlockedThisTurn"
                | "dealtDamageThisTurn"
                | "wasDealtDamageThisTurn"),
            ) => self.permanent_history_this_turn(card, kind),
            Some(kind) if combat_history::is_combat_history_kind(kind) => {
                self.permanent_history_this_turn(card, kind)
            }
            Some(kind) if object_predicate_eval::combat_block_status_kind(kind) => {
                self.combat_block_status_matches(card, kind) == Some(true)
            }
            _ => matches_permanent_filter(card, filter),
        }
    }

    /// Whether this incarnation of `permanent` has the this-turn fact `kind`.
    fn permanent_history_this_turn(&self, permanent: &CardInstance, kind: &str) -> bool {
        if let Some(combat) = self.permanent_history_this_combat(permanent, kind) {
            return combat;
        }
        let current = self.object_identity_value(&permanent.instance_id);
        let same_object = |detail: &Value| {
            detail
                .get("objectIdentity")
                .is_none_or(|identity| identity.is_null() || *identity == current)
        };
        self.state.events.iter().any(|event| {
            event.turn_number == self.state.turn_number
                && match kind {
                    "attackedThisTurn" => {
                        matches!(event.kind.as_str(), "attackerDeclared" | "declaredAttacker")
                            && event.card_instance_id.as_deref()
                                == Some(permanent.instance_id.as_str())
                            && same_object(&event.detail)
                    }
                    "blockedThisTurn" => {
                        event.kind == "blockerDeclared"
                            && event.card_instance_id.as_deref()
                                == Some(permanent.instance_id.as_str())
                            && same_object(&event.detail)
                    }
                    // CR 509.1h: a creature a blocker was declared for.
                    "wasBlockedThisTurn" => {
                        event.kind == "blockerDeclared"
                            && event.detail["attackerId"].as_str()
                                == Some(permanent.instance_id.as_str())
                            && event
                                .detail
                                .get("attackerIdentity")
                                .is_none_or(|identity| identity.is_null() || *identity == current)
                    }
                    "dealtDamageThisTurn" => {
                        event.kind == "damageDealt"
                            && event.detail["source"].as_str()
                                == Some(permanent.instance_id.as_str())
                            && event.detail["amount"]
                                .as_i64()
                                .is_some_and(|amount| amount > 0)
                    }
                    _ => {
                        event.kind == "damageDealt"
                            && event.detail["targetPermanentId"].as_str()
                                == Some(permanent.instance_id.as_str())
                            && event.detail["amount"]
                                .as_i64()
                                .is_some_and(|amount| amount > 0)
                    }
                }
        })
    }

    /// A continuous `addSupertype` modifier (CR 205.4) applying to this permanent.
    fn permanent_has_added_supertype(&self, permanent: &CardInstance, supertype: &str) -> bool {
        self.battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some("addSupertype")
                    && modifier["supertype"]
                        .as_str()
                        .is_some_and(|value| value.eq_ignore_ascii_case(supertype))
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
            })
    }

    fn permanent_matches_target_filter(
        &self,
        permanent: &CardInstance,
        filter: &Value,
        controller_id: &str,
    ) -> bool {
        match value_kind(filter) {
            Some(kind) if object_relation_eval::is_relation_kind(kind) => self
                .eval_object_relation(
                    filter,
                    runtime_object_filter::ObjectFilterView::Permanent(permanent),
                ),
            Some("dealtDamageThisTurn") => self.state.events.iter().any(|event| {
                event.turn_number == self.state.turn_number
                    && event.kind == "damageDealt"
                    && event.detail["source"].as_str() == Some(permanent.instance_id.as_str())
                    && event.detail["amount"]
                        .as_i64()
                        .is_some_and(|amount| amount > 0)
            }),
            Some("wasDealtDamageThisTurn") => self.state.events.iter().any(|event| {
                event.turn_number == self.state.turn_number
                    && event.kind == "damageDealt"
                    && event.detail["targetPermanentId"].as_str()
                        == Some(permanent.instance_id.as_str())
                    && event.detail["amount"]
                        .as_i64()
                        .is_some_and(|amount| amount > 0)
            }),
            Some("dealtDamageToPlayerThisTurn") => {
                self.permanent_dealt_damage_to_player_this_turn(permanent, filter, controller_id)
            }
            Some("dealtDamageToControllerThisTurn") => self.state.events.iter().any(|event| {
                event.turn_number == self.state.turn_number
                    && event.kind == "damageDealt"
                    && event.player_id.as_deref() == Some(controller_id)
                    && event.detail["source"].as_str() == Some(permanent.instance_id.as_str())
                    && event.detail["amount"]
                        .as_i64()
                        .is_some_and(|amount| amount > 0)
            }),
            Some("or") => filter["operands"].as_array().is_some_and(|operands| {
                operands.iter().any(|operand| {
                    self.permanent_matches_target_filter(permanent, operand, controller_id)
                })
            }),
            Some("and") => filter["operands"].as_array().is_some_and(|operands| {
                operands.iter().all(|operand| {
                    self.permanent_matches_target_filter(permanent, operand, controller_id)
                })
            }),
            Some("not") => {
                !self.permanent_matches_target_filter(permanent, &filter["operand"], controller_id)
            }
            _ => self.permanent_matches_effective_filter(permanent, filter),
        }
    }

    fn card_matches_target_filter(
        &self,
        card: &CardInstance,
        filter: &Value,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        match value_kind(filter) {
            Some(kind) if object_event_history::is_card_history_kind(kind) => self
                .card_history_matches(&card.instance_id, kind)
                .unwrap_or(false),
            Some("enteredGraveyardThisTurn") => self.state.events.iter().any(|event| {
                event.turn_number == self.state.turn_number
                    && ((event.kind == "cardsEnteredGraveyard"
                        && event.detail["cardIds"].as_array().is_some_and(|card_ids| {
                            card_ids.iter().any(|instance_id| {
                                instance_id.as_str() == Some(card.instance_id.as_str())
                            })
                        }))
                        || (matches!(
                            event.kind.as_str(),
                            "cardMilled" | "cardDiscarded" | "permanentToGraveyard"
                        ) && event.card_instance_id.as_deref()
                            == Some(card.instance_id.as_str())))
            }),
            Some("or") => filter["operands"].as_array().is_some_and(|operands| {
                operands
                    .iter()
                    .any(|operand| self.card_matches_target_filter(card, operand, decisions))
            }),
            Some("and") => filter["operands"].as_array().is_some_and(|operands| {
                operands
                    .iter()
                    .all(|operand| self.card_matches_target_filter(card, operand, decisions))
            }),
            Some("not") => !self.card_matches_target_filter(card, &filter["operand"], decisions),
            _ => matches_card_filter_with_decisions(&card.definition, filter, decisions),
        }
    }

    fn permanent_is_creature(&self, permanent: &CardInstance) -> bool {
        self.permanent_has_card_type(permanent, "Creature")
    }

    fn permanent_color_symbols(&self, permanent: &CardInstance) -> BTreeSet<String> {
        if let Some(colors) = effect_domains::marker_colors(&permanent.definition) {
            return colors.into_iter().collect();
        }
        if let Some(colors) = self.state.rule_modifiers.iter().find_map(|modifier| {
            (value_kind(modifier) == Some("temporaryColors")
                && modifier["cardInstanceId"].as_str() == Some(permanent.instance_id.as_str())
                && modifier["expiresAfterTurn"].as_u64() == Some(u64::from(self.state.turn_number)))
            .then(|| modifier["colors"].as_array())
            .flatten()
        }) {
            return colors
                .iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect();
        }
        if self
            .battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some("setAllColors")
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
            })
        {
            return ["W", "U", "B", "R", "G"]
                .into_iter()
                .map(ToOwned::to_owned)
                .collect();
        }
        if let Some((source, modifier)) =
            self.battlefield_static_modifiers()
                .into_iter()
                .find(|(source, modifier)| {
                    matches!(value_kind(modifier), Some("setColor" | "setStoredColor"))
                        && Self::static_selector_matches(source, &modifier["objects"], permanent)
                })
        {
            if value_kind(&modifier) == Some("setStoredColor") {
                let decision_id = modifier["decisionId"].as_str().unwrap_or("chosenColor");
                return stored_decision_value(&source.definition, decision_id)
                    .and_then(|color| {
                        let upper = color.to_ascii_uppercase();
                        matches!(upper.as_str(), "W" | "U" | "B" | "R" | "G")
                            .then_some(upper)
                            .or_else(|| color_name_to_symbol(color).map(ToOwned::to_owned))
                    })
                    .into_iter()
                    .collect();
            }
            return modifier["colors"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter_map(|color| {
                    let upper = color.to_ascii_uppercase();
                    matches!(upper.as_str(), "W" | "U" | "B" | "R" | "G")
                        .then_some(upper)
                        .or_else(|| color_name_to_symbol(color).map(ToOwned::to_owned))
                })
                .collect();
        }
        // Intrinsic characteristic-defining color precedes the explicit
        // layer-five color effects handled above, and layer-six ability loss.
        if permanent_printed_has_keyword(permanent, "devoid") {
            return BTreeSet::new();
        }
        card_color_symbols(&permanent.definition)
    }

    fn static_numeric_expression(&self, source: &CardInstance, expression: &Value) -> i32 {
        if let Some(value) = integer_value(expression) {
            return value;
        }
        match value_kind(expression) {
            Some("eachColorAmongPermanents") => self
                .player_index(&source.controller)
                .ok()
                .map(|player_index| {
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|permanent| {
                            expression.get("where").is_none_or(|where_filter| {
                                self.permanent_state_matches(permanent, where_filter)
                            })
                        })
                        .flat_map(|permanent| self.permanent_color_symbols(permanent))
                        .collect::<BTreeSet<_>>()
                        .len() as i32
                })
                .unwrap_or(0),
            Some("countDistinctColors") => self
                .player_index(&source.controller)
                .ok()
                .map(|player_index| {
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|permanent| {
                            self.permanent_state_matches(permanent, &expression["where"])
                        })
                        .filter(|permanent| {
                            !expression["excludeSource"].as_bool().unwrap_or(false)
                                || permanent.instance_id != source.instance_id
                        })
                        .flat_map(|permanent| self.permanent_color_symbols(permanent))
                        .collect::<BTreeSet<_>>()
                        .len() as i32
                })
                .unwrap_or(0),
            Some("countAttachedPermanents")
                if value_kind(&expression["attachmentSource"]) == Some("self") =>
            {
                let attached_to = source.attached_to.as_deref();
                self.state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|permanent| permanent.attached_to.as_deref() == attached_to)
                    .filter(|permanent| {
                        !expression["excludeSource"].as_bool().unwrap_or(false)
                            || permanent.instance_id != source.instance_id
                    })
                    .filter(|permanent| {
                        self.permanent_state_matches(permanent, &expression["where"])
                    })
                    .count() as i32
            }
            Some("multiply") => self
                .static_numeric_expression(
                    source,
                    expression.get("left").unwrap_or(&expression["value"]),
                )
                .saturating_mul(self.static_numeric_expression(
                    source,
                    expression.get("right").unwrap_or(&expression["factor"]),
                )),
            Some("subtract") => self
                .static_numeric_expression(source, &expression["left"])
                .saturating_sub(self.static_numeric_expression(source, &expression["right"])),
            Some("add") => self
                .static_numeric_expression(source, &expression["left"])
                .saturating_add(self.static_numeric_expression(source, &expression["right"])),
            Some("divide") => divide_integer(
                self.static_numeric_expression(source, &expression["left"]),
                self.static_numeric_expression(source, &expression["right"]),
                &expression["round"],
            )
            .unwrap_or(0),
            Some("countCounters") if value_kind(&expression["object"]) == Some("self") => {
                expression["counter"]
                    .as_str()
                    .and_then(|counter| {
                        self.permanent_position(&source.instance_id).and_then(
                            |(player_index, card_index)| {
                                self.state.players[player_index].battlefield[card_index]
                                    .counters
                                    .get(counter)
                                    .copied()
                            },
                        )
                    })
                    .unwrap_or(0)
            }
            Some("countDefendingPlayerPermanents")
                if value_kind(&expression["attacker"]) == Some("self") =>
            {
                self.state
                    .combat
                    .attackers
                    .iter()
                    .find(|attacker| attacker.attacker_id == source.instance_id)
                    .and_then(|attacker| self.player_index(&attacker.defending_player_id).ok())
                    .map(|player_index| {
                        self.state.players[player_index]
                            .battlefield
                            .iter()
                            .filter(|permanent| {
                                self.permanent_state_matches(permanent, &expression["where"])
                            })
                            .count() as i32
                    })
                    .unwrap_or(0)
            }
            _ => self
                .numeric_expression_with_source(expression, &source.controller, Some(source))
                .unwrap_or(0),
        }
    }

    fn static_power_toughness_bonus(&self, permanent: &CardInstance) -> (i32, i32) {
        let battlefield_bonus = self
            .battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("modifyPowerToughness")
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
                    && modifier.get("condition").is_none_or(|condition| {
                        self.condition_value_with_source(
                            condition,
                            &source.controller,
                            &BTreeMap::new(),
                            Some(source),
                        )
                    })
            })
            .fold((0, 0), |(power, toughness), (source, modifier)| {
                (
                    power + self.static_numeric_expression(source, &modifier["power"]),
                    toughness + self.static_numeric_expression(source, &modifier["toughness"]),
                )
            });
        let creature_type_bonus = self
            .battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("modifyPowerToughnessByCreatureTypeCount")
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
            })
            .map(|(_, modifier)| {
                let maximum = integer_value(&modifier["maximum"]).unwrap_or(10).max(0);
                if permanent_printed_has_keyword(permanent, "changeling") {
                    maximum
                } else {
                    permanent
                        .definition
                        .type_line
                        .split_once(" - ")
                        .map(|(_, subtypes)| subtypes.split_whitespace().count() as i32)
                        .unwrap_or(0)
                        .min(maximum)
                }
            })
            .sum::<i32>();
        let emblem_bonus = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("emblemPermanentModifier")
                    && modifier["playerId"].as_str() == Some(permanent.controller.as_str())
                    && matches_card_filter(
                        object_predicate::DefinitionView::for_permanent(permanent),
                        &modifier["where"],
                    )
            })
            .fold((0, 0), |(power, toughness), modifier| {
                (
                    power + integer_value(&modifier["power"]).unwrap_or(0),
                    toughness + integer_value(&modifier["toughness"]).unwrap_or(0),
                )
            });
        let temporary_bonus = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("temporaryPowerToughnessUntilTurn")
                    && modifier["cardInstanceId"].as_str() == Some(permanent.instance_id.as_str())
                    && self.watched_duration_holds(modifier)
                    && modifier["expiresBeforeTurn"]
                        .as_u64()
                        .is_some_and(|turn| turn > u64::from(self.state.turn_number))
            })
            .fold((0, 0), |(power, toughness), modifier| {
                (
                    power + integer_value(&modifier["power"]).unwrap_or(0),
                    toughness + integer_value(&modifier["toughness"]).unwrap_or(0),
                )
            });
        (
            battlefield_bonus.0 + creature_type_bonus + emblem_bonus.0 + temporary_bonus.0,
            battlefield_bonus.1 + creature_type_bonus + emblem_bonus.1 + temporary_bonus.1,
        )
    }

    fn static_base_power_toughness(&self, permanent: &CardInstance) -> Option<(i32, i32)> {
        if let Some(base) = effect_domains::marker_base_power_toughness(&permanent.definition) {
            return Some(base);
        }
        if let Some(modifier) = self.state.rule_modifiers.iter().find(|modifier| {
            value_kind(modifier) == Some("temporaryBasePowerToughness")
                && modifier["objectId"].as_str() == Some(permanent.instance_id.as_str())
                && modifier["expiresAfterTurn"].as_u64() == Some(u64::from(self.state.turn_number))
        }) {
            return integer_value(&modifier["power"]).zip(integer_value(&modifier["toughness"]));
        }
        if self.permanent_is_creature(permanent)
            && self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("capitolineTriadEmblem")
                    && modifier["playerId"].as_str() == Some(permanent.controller.as_str())
            })
        {
            return Some((9, 9));
        }
        self.battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("setBasePowerToughness")
                    && !Self::is_layer_7a_modifier(modifier)
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
                    && modifier.get("condition").is_none_or(|condition| {
                        self.condition_value_with_source(
                            condition,
                            &source.controller,
                            &BTreeMap::new(),
                            Some(source),
                        )
                    })
            })
            .last()
            .map(|(source, modifier)| {
                (
                    self.static_numeric_expression(source, &modifier["power"]),
                    self.static_numeric_expression(source, &modifier["toughness"]),
                )
            })
            .or_else(|| self.characteristic_defining_power_toughness(permanent))
    }

    fn static_set_power(&self, permanent: &CardInstance) -> Option<i32> {
        if let Some(modifier) = self.state.rule_modifiers.iter().rev().find(|modifier| {
            value_kind(modifier) == Some("temporarySetPower")
                && modifier["objectId"].as_str() == Some(permanent.instance_id.as_str())
                && modifier["expiresAfterTurn"].as_u64() == Some(u64::from(self.state.turn_number))
        }) {
            return integer_value(&modifier["power"]);
        }
        self.battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("setPower")
                    && !Self::is_layer_7a_modifier(modifier)
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
                    && modifier.get("condition").is_none_or(|condition| {
                        self.condition_value_with_source(
                            condition,
                            &source.controller,
                            &BTreeMap::new(),
                            Some(source),
                        )
                    })
            })
            .last()
            .map(|(source, modifier)| self.static_numeric_expression(source, &modifier["power"]))
    }

    fn hone_counter_power_bonus(&self, permanent: &CardInstance) -> i32 {
        self.state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|equipment| {
                equipment.attached_to.as_deref() == Some(permanent.instance_id.as_str())
                    && type_line_contains(&equipment.definition.type_line, "Equipment")
            })
            .map(|equipment| equipment.counters.get("hone").copied().unwrap_or(0))
            .sum()
    }

    fn muckslinger_bonus(&self, permanent: &CardInstance) -> i32 {
        if !self.permanent_is_creature(permanent) {
            return 0;
        }
        self.battlefield_static_modifiers()
            .iter()
            .filter_map(|(source, modifier)| {
                let amount = integer_value(&modifier["amount"])?;
                match value_kind(modifier) {
                    Some("attacking" | "blocking") => Some(amount),
                    _ => None,
                }
            })
            .sum()
    }

    fn layered_power(&self, permanent: &CardInstance) -> i32 {
        let reaver_bonus = self
            .battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("reaverCleaver")
                    && source.attached_to.as_deref() == Some(permanent.instance_id.as_str())
            })
            .count() as i32;
        let intrinsic = self.static_base_power_toughness(permanent).map_or_else(
            || {
                self.static_set_power(permanent).map_or_else(
                    || current_power(permanent),
                    |base_power| {
                        base_power + permanent.counters.get("+1/+1").copied().unwrap_or(0)
                            - permanent.counters.get("-1/-1").copied().unwrap_or(0)
                            + permanent.power_modifier
                    },
                )
            },
            |(base_power, _)| {
                base_power + permanent.counters.get("+1/+1").copied().unwrap_or(0)
                    - permanent.counters.get("-1/-1").copied().unwrap_or(0)
                    + permanent.power_modifier
            },
        );
        intrinsic
            + self.static_power_toughness_bonus(permanent).0
            + reaver_bonus
            + self.hone_counter_power_bonus(permanent)
            + self.muckslinger_bonus(permanent)
    }

    fn layered_toughness(&self, permanent: &CardInstance) -> i32 {
        let reaver_bonus = self
            .battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("reaverCleaver")
                    && source.attached_to.as_deref() == Some(permanent.instance_id.as_str())
            })
            .count() as i32;
        let intrinsic = self.static_base_power_toughness(permanent).map_or_else(
            || current_toughness(permanent),
            |(_, base_toughness)| {
                base_toughness + permanent.counters.get("+1/+1").copied().unwrap_or(0)
                    - permanent.counters.get("-1/-1").copied().unwrap_or(0)
                    + permanent.toughness_modifier
            },
        );
        intrinsic
            + self.static_power_toughness_bonus(permanent).1
            + reaver_bonus
            + self.muckslinger_bonus(permanent)
    }

    fn combat_damage_power(&self, permanent: &CardInstance) -> i32 {
        let power = self.current_power(permanent);
        let toughness = self.current_toughness(permanent);
        if power < 0
            && self.static_modifier_applies_to("assignCombatDamageUsingAbsolutePower", permanent)
        {
            power.saturating_abs()
        } else if toughness > power
            && self.static_modifier_applies_to("assignCombatDamageUsingToughness", permanent)
        {
            toughness
        } else {
            power
        }
    }

    fn static_modifier_applies_to(&self, expected_kind: &str, permanent: &CardInstance) -> bool {
        self.static_modifier_applies_to_where(expected_kind, permanent, |_| true)
    }

    /// Like [`Self::static_modifier_applies_to`], restricted to modifiers whose
    /// own scope (for example a combat-only prevention) admits the event.
    fn static_modifier_applies_to_where(
        &self,
        expected_kind: &str,
        permanent: &CardInstance,
        admits: impl Fn(&Value) -> bool,
    ) -> bool {
        self.battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some(expected_kind)
                    && admits(modifier)
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
                    && modifier.get("condition").is_none_or(|condition| {
                        self.condition_value_with_source(
                            condition,
                            &source.controller,
                            &BTreeMap::new(),
                            Some(source),
                        )
                    })
            })
    }

    fn hexproof_is_ignored_for(&self, permanent: &CardInstance, targeting_player: &str) -> bool {
        self.battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                source.controller == targeting_player
                    && value_kind(modifier) == Some("ignoreHexproof")
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
            })
    }

    fn permanent_has_hexproof_from_own_colors_against(
        &self,
        permanent: &CardInstance,
        source: &CardDefinition,
    ) -> bool {
        self.static_modifier_applies_to("hexproofFromOwnColors", permanent)
            && !self
                .permanent_color_symbols(permanent)
                .is_disjoint(&card_color_symbols(source))
    }

    fn ward_is_suppressed_for(&self, permanent: &CardInstance, targeting_player: &str) -> bool {
        self.battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                source.controller == targeting_player
                    && value_kind(modifier) == Some("suppressWard")
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
            })
    }

    fn ward_costs_for_permanent(
        &self,
        permanent: &CardInstance,
        targeting_player: &str,
    ) -> Vec<Value> {
        if self.ward_is_suppressed_for(permanent, targeting_player) {
            return Vec::new();
        }
        let mut costs = ward_costs(
            permanent
                .definition
                .printed_rules()
                .iter()
                .filter(|rule| self.rule_active_for_source(permanent, rule)),
        );
        costs.extend(
            self.battlefield_static_modifiers()
                .iter()
                .filter(|(source, modifier)| {
                    value_kind(modifier) == Some("grantWard")
                        && Self::static_selector_matches(source, &modifier["objects"], permanent)
                })
                .map(|(_, modifier)| modifier["cost"].clone()),
        );
        costs.extend(
            self.battlefield_static_modifiers()
                .iter()
                .filter(|(source, modifier)| {
                    value_kind(modifier) == Some("grantWardToCounteredPermanents")
                        && source.controller == permanent.controller
                        && !permanent.counters.is_empty()
                })
                .map(|(_, modifier)| modifier["cost"].clone()),
        );
        costs
    }

    fn mill_factor(&self, player_id: &str) -> i32 {
        self.battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                source.controller != player_id && value_kind(modifier) == Some("multiplyMill")
            })
            .filter_map(|(_, modifier)| integer_value(&modifier["factor"]))
            .fold(1_i32, i32::saturating_mul)
            .max(1)
    }

    fn additional_land_play_count(&self, player_id: &str) -> i32 {
        let battlefield = self
            .battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("additionalLandPlay")
                    && self.static_population_includes(source, &modifier["player"], player_id)
            })
            .filter_map(|(_, modifier)| integer_value(&modifier["count"]))
            .fold(0_i32, i32::saturating_add);
        let temporary = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("additionalLandPlay")
                    && modifier["playerId"].as_str() == Some(player_id)
                    && modifier["expiresAfterTurn"].as_u64()
                        == Some(u64::from(self.state.turn_number))
            })
            .filter_map(|modifier| integer_value(&modifier["count"]))
            .fold(0_i32, i32::saturating_add);
        battlefield.saturating_add(temporary).max(0)
    }

    fn can_play_lands_from_graveyard(&self, player_id: &str) -> bool {
        self.battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                source.controller == player_id
                    && (value_kind(modifier) == Some("playLandsFromGraveyard")
                        || value_kind(modifier) == Some("eccStaticAbility")
                            && modifier["ability"].as_str() == Some("muldrothaGraveyardPermission")
                            && self.state.players[self.state.active_player].id == player_id)
            })
    }

    fn has_ecc_static_ability(&self, ability: &str, controller_id: Option<&str>) -> bool {
        self.battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some("eccStaticAbility")
                    && modifier["ability"].as_str() == Some(ability)
                    && controller_id.is_none_or(|player_id| source.controller == player_id)
            })
    }

    fn battlefield_casting_permission(
        &self,
        player_id: &str,
        card: &CardInstance,
        source_zone: &str,
    ) -> Option<(CardInstance, Value)> {
        self.battlefield_casting_permission_for_base_cost(player_id, card, source_zone, false)
    }

    fn battlefield_casting_permission_for_base_cost(
        &self,
        player_id: &str,
        card: &CardInstance,
        source_zone: &str,
        require_without_mana_cost: bool,
    ) -> Option<(CardInstance, Value)> {
        self.battlefield_static_modifiers()
            .into_iter()
            .find(|(source, modifier)| {
                self.static_casting_permission_applies(
                    source,
                    modifier,
                    player_id,
                    card,
                    source_zone,
                    require_without_mana_cost,
                )
            })
            .or_else(|| {
                if require_without_mana_cost {
                    return None;
                }
                let modifier = self.state.rule_modifiers.iter().find(|modifier| {
                    value_kind(modifier) == Some("temporaryCastingPermission")
                        && modifier["playerId"].as_str() == Some(player_id)
                        && modifier["sourceZone"].as_str() == Some(source_zone)
                        && modifier["expiresAfterTurn"].as_u64()
                            == Some(u64::from(self.state.turn_number))
                        && matches_card_filter(&card.definition, &modifier["where"])
                })?;
                let source_id = modifier["sourceCardInstanceId"].as_str()?;
                let (player_index, card_index) = self.permanent_position(source_id)?;
                Some((
                    self.state.players[player_index].battlefield[card_index].clone(),
                    modifier.clone(),
                ))
            })
            .or_else(|| {
                if source_zone != "graveyard"
                    || self.state.players[self.state.active_player].id != player_id
                    || !is_permanent(&card.definition)
                    || is_land(&card.definition)
                {
                    return None;
                }
                let source = self
                    .battlefield_static_modifiers()
                    .into_iter()
                    .find(|(source, modifier)| {
                        source.controller == player_id
                            && value_kind(modifier) == Some("eccStaticAbility")
                            && modifier["ability"].as_str() == Some("muldrothaGraveyardPermission")
                    })?
                    .0;
                let permanent_type = [
                    "Artifact",
                    "Creature",
                    "Enchantment",
                    "Planeswalker",
                    "Battle",
                ]
                .into_iter()
                .filter(|card_type| has_card_type(&card.definition, card_type))
                .find(|card_type| {
                    !self.state.events.iter().any(|event| {
                        event.turn_number == self.state.turn_number
                            && event.kind == "spellCast"
                            && event.player_id.as_deref() == Some(player_id)
                            && event.detail["decisions"]["muldrothaPermanentType"].as_str()
                                == Some(*card_type)
                    })
                })?;
                Some((
                    source,
                    json!({
                        "kind": "eccMuldrothaPermission",
                        "permanentType": permanent_type,
                    }),
                ))
            })
    }

    fn minimum_casting_mana(&self, player_id: &str, card: &CardDefinition) -> i32 {
        self.battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("minimumCastingMana")
                    && (!modifier["whileSourceUntapped"].as_bool().unwrap_or(false)
                        || !source.tapped)
                    && match value_kind(&modifier["players"]) {
                        Some("eachPlayer") => true,
                        Some("opponentsOf") => source.controller != player_id,
                        Some("controllerOf") => source.controller == player_id,
                        _ => false,
                    }
                    && (modifier["where"].is_null()
                        || matches_card_filter(card, &modifier["where"]))
            })
            .filter_map(|(_, modifier)| integer_value(&modifier["amount"]))
            .max()
            .unwrap_or(0)
            .max(0)
    }

    fn targeting_cost_reduction(
        &self,
        player_id: &str,
        modifier_kind: &str,
        targets: &BTreeMap<String, TargetRef>,
        ability_kind: Option<&str>,
    ) -> i32 {
        self.battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                source.controller == player_id && value_kind(modifier) == Some(modifier_kind)
            })
            .filter(|(_, modifier)| {
                modifier
                    .get("abilityKind")
                    .is_none_or(|required| required.as_str() == ability_kind)
            })
            .filter(|(source, modifier)| {
                targets.values().any(|target| {
                    let TargetRef::Permanent { instance_id } = target else {
                        return false;
                    };
                    self.permanent_position(instance_id).is_some_and(
                        |(target_player, target_index)| {
                            Self::static_selector_matches(
                                source,
                                &modifier["object"],
                                &self.state.players[target_player].battlefield[target_index],
                            )
                        },
                    )
                })
            })
            .filter_map(|(_, modifier)| integer_value(&modifier["amount"]))
            .sum::<i32>()
            .max(0)
    }

    fn own_targeting_casting_cost_reduction(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        targets: &BTreeMap<String, TargetRef>,
    ) -> i32 {
        card.printed_rules()
            .iter()
            .filter(|rule| casting_static_rule_supported(rule))
            .flat_map(|rule| rule["modifiers"].as_array().into_iter().flatten())
            .filter(|modifier| {
                value_kind(modifier) == Some("reduceOwnGenericCastingCost")
                    && modifier.get("targetWhere").is_some()
            })
            .filter(|modifier| {
                targets.values().any(|target| {
                    let TargetRef::Permanent { instance_id } = target else {
                        return false;
                    };
                    self.permanent_position(instance_id).is_some_and(
                        |(player_index, card_index)| {
                            self.permanent_matches_target_filter(
                                &self.state.players[player_index].battlefield[card_index],
                                &modifier["targetWhere"],
                                controller_id,
                            )
                        },
                    )
                })
            })
            .filter_map(|modifier| self.numeric_expression(&modifier["amount"], controller_id))
            .sum::<i32>()
            .max(0)
    }

    fn temporary_controlled_spells_cant_be_countered(&self, player_id: &str) -> bool {
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("temporaryCantBeCountered")
                && modifier["playerId"].as_str() == Some(player_id)
                && modifier["expiresAfterTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
        })
    }

    fn temporary_hexproof_from_card_for_player(
        &self,
        player_id: &str,
        source: &CardDefinition,
    ) -> bool {
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("temporaryHexproofFrom")
                && modifier["playerId"].as_str() == Some(player_id)
                && modifier["includePlayer"].as_bool() == Some(true)
                && modifier["expiresAfterTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
                && modifier["from"].as_array().is_some_and(|qualities| {
                    qualities
                        .iter()
                        .filter_map(Value::as_str)
                        .any(|quality| card_matches_protection_quality(source, quality))
                })
        })
    }

    fn temporary_hexproof_from_card_for_permanent(
        &self,
        permanent: &CardInstance,
        source: &CardDefinition,
    ) -> bool {
        keyword_programs::printed_hexproof_from(permanent, source)
            || self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("temporaryHexproofFrom")
                    && modifier["permanentIds"].as_array().is_some_and(|ids| {
                        ids.iter()
                            .any(|id| id.as_str() == Some(permanent.instance_id.as_str()))
                    })
                    && modifier["expiresAfterTurn"]
                        .as_u64()
                        .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
                    && modifier["from"].as_array().is_some_and(|qualities| {
                        qualities
                            .iter()
                            .filter_map(Value::as_str)
                            .any(|quality| card_matches_protection_quality(source, quality))
                    })
            })
    }

    fn spell_casting_prohibited(&self, player_id: &str) -> bool {
        let active_player_id = &self.state.players[self.state.active_player].id;
        (active_player_id != player_id
            && self
                .battlefield_static_modifiers()
                .iter()
                .any(|(_, modifier)| value_kind(modifier) == Some("castOnlyDuringOwnTurn")))
            || self.state.rule_modifiers.iter().any(|modifier| {
                (value_kind(modifier) == Some("prohibitAdditionalSpells")
                    || (value_kind(modifier) == Some("playerActionRestriction")
                        && modifier["castSpells"].as_bool() == Some(true)))
                    && modifier["playerId"].as_str() == Some(player_id)
                    && modifier["expiresAfterTurn"]
                        .as_u64()
                        .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
            })
            || self
                .battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    self.static_cast_prohibition_applies(source, modifier, player_id, None)
                })
            || (matches!(
                self.state.step,
                GameStep::BeginningOfCombat
                    | GameStep::DeclareAttackers
                    | GameStep::DeclareBlockers
                    | GameStep::CombatDamage
            ) && self
                .battlefield_static_modifiers()
                .iter()
                .any(|(_, modifier)| {
                    value_kind(modifier) == Some("combatNonmanaActionsProhibited")
                }))
    }

    fn player_activations_prohibited(&self, player_id: &str) -> bool {
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("playerActionRestriction")
                && modifier["playerId"].as_str() == Some(player_id)
                && modifier["activateAbilities"].as_bool() == Some(true)
                && modifier["expiresAfterTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
        })
    }

    fn card_casting_prohibited(&self, player_id: &str, card: &CardDefinition) -> bool {
        if self.static_card_cast_prohibited(player_id, card) {
            return true;
        }
        if card.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("rulesMarker")
                && rule["cantCastThroughTurn"]
                    .as_u64()
                    .is_some_and(|turn| u64::from(self.state.turn_number) <= turn)
        }) {
            return true;
        }
        if let Some(minimum) = card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("rulesMarker"))
            .filter_map(|rule| integer_value(&rule["minimumGraveyardCardsToCast"]))
            .max()
            && self
                .player_index(player_id)
                .ok()
                .is_none_or(|player_index| {
                    self.state.players[player_index].graveyard.len() < minimum as usize
                })
        {
            return true;
        }
        let legendary_sorcery = card.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("rulesMarker")
                && rule["legendarySorceryRestriction"].as_bool() == Some(true)
        });
        (legendary_sorcery
            && !self.state.players.iter().any(|player| {
                player.battlefield.iter().any(|permanent| {
                    permanent.controller == player_id
                        && permanent.definition.type_line.starts_with("Legendary ")
                        && (self.permanent_is_creature(permanent)
                            || has_card_type(&permanent.definition, "Planeswalker"))
                })
            }))
            || self
                .battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some("castLimitPerTurn")
                        && self.static_population_includes(source, &modifier["players"], player_id)
                        && matches_card_filter(card, &modifier["where"])
                        && integer_value(&modifier["maximum"]).is_some_and(|maximum| {
                            self.state
                                .events
                                .iter()
                                .filter(|event| {
                                    event.turn_number == self.state.turn_number
                                        && event.kind == "spellCast"
                                        && event.player_id.as_deref() == Some(player_id)
                                        && spell_cast_event_matches_filter(
                                            event,
                                            &modifier["where"],
                                        )
                                })
                                .count()
                                >= maximum.max(0) as usize
                        })
                })
    }

    fn spell_cast_from_zone_prohibited(
        &self,
        player_id: &str,
        source_zone: &str,
        card: &CardDefinition,
    ) -> bool {
        source_zone != "hand"
            && (self
                .battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some("prohibitCastFromNonHand")
                        && source.controller != player_id
                })
                || self.state.rule_modifiers.iter().any(|modifier| {
                    value_kind(modifier) == Some("prohibitCastFromNonHand")
                        && modifier["protectedPlayerId"].as_str() != Some(player_id)
                }))
            || self
                .battlefield_static_modifiers()
                .iter()
                .any(|(_, modifier)| {
                    value_kind(modifier) == Some("prohibitCastFromZones")
                        && modifier["zones"].as_array().is_some_and(|zones| {
                            zones.iter().any(|zone| zone.as_str() == Some(source_zone))
                        })
                        && (modifier["where"].is_null()
                            || matches_card_filter(card, &modifier["where"]))
                })
    }

    fn player_casts_with_flash(&self, player_id: &str) -> bool {
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("castWithFlash")
                && modifier["playerId"].as_str() == Some(player_id)
        }) || self
            .battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                source.controller == player_id
                    && value_kind(modifier) == Some("grantFlashCasting")
                    && !modifier["firstEachTurn"].as_bool().unwrap_or(false)
                    && modifier.get("condition").is_none_or(|condition| {
                        self.condition_value_with_source(
                            condition,
                            &source.controller,
                            &BTreeMap::new(),
                            Some(source),
                        )
                    })
            })
    }

    fn card_casts_with_static_flash(
        &self,
        player_id: &str,
        card: &CardDefinition,
        source_zone: &str,
    ) -> bool {
        let controlled_permanent_permission = source_zone == "hand"
            && card.printed_rules().iter().any(|rule| {
                value_kind(rule) == Some("keywordAbility")
                    && conditional_flash_ability_supported(&rule["ability"])
                    && match value_kind(&rule["ability"]) {
                        Some("flashIfControls") => self.state.players.iter().any(|player| {
                            player.battlefield.iter().any(|permanent| {
                                permanent.controller == player_id
                                    && matches_card_filter(
                                        &permanent.definition,
                                        &rule["ability"]["where"],
                                    )
                            })
                        }),
                        Some("flashIfGraveyardThreshold") => self
                            .player_index(player_id)
                            .ok()
                            .is_some_and(|player_index| {
                                let minimum =
                                    integer_value(&rule["ability"]["minimum"]).unwrap_or(i32::MAX);
                                self.state.players[player_index]
                                    .graveyard
                                    .iter()
                                    .filter(|card| {
                                        matches_card_filter(
                                            &card.definition,
                                            &rule["ability"]["where"],
                                        )
                                    })
                                    .count() as i32
                                    >= minimum
                            }),
                        _ => false,
                    }
            });
        let attacking_legendary_permission = card.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("rulesMarker")
                && rule["flashWithAttackingLegendary"].as_bool() == Some(true)
        }) && self.state.players.iter().any(|player| {
            player.battlefield.iter().any(|permanent| {
                permanent.controller == player_id
                    && permanent.definition.type_line.starts_with("Legendary ")
                    && permanent.flags.get("attacking").copied().unwrap_or(false)
            })
        });
        controlled_permanent_permission
            || attacking_legendary_permission
            || self.printed_self_flash_permission(player_id, card, source_zone)
            || self.one_shot_flash_permission(player_id, card)
            || self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("nextCreatureSpellModifier")
                    && modifier["playerId"].as_str() == Some(player_id)
                    && modifier["grantFlash"].as_bool() == Some(true)
                    && is_creature(card)
            })
            || self
                .battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    source.controller == player_id
                        && value_kind(modifier) == Some("grantFlashCasting")
                        && matches_card_filter(card, &modifier["where"])
                        && modifier.get("condition").is_none_or(|condition| {
                            self.condition_value_with_source(
                                condition,
                                &source.controller,
                                &BTreeMap::new(),
                                Some(source),
                            )
                        })
                        && (!modifier["firstEachTurn"].as_bool().unwrap_or(false)
                            || !self.state.events.iter().any(|event| {
                                event.turn_number == self.state.turn_number
                                    && event.kind == "spellCast"
                                    && event.player_id.as_deref() == Some(player_id)
                                    && spell_cast_event_matches_filter(event, &modifier["where"])
                            }))
                })
            || self
                .battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some("castingPermission")
                        && modifier["asThoughFlash"].as_bool() == Some(true)
                        && modifier["sourceZone"].as_str() == Some(source_zone)
                        && match value_kind(&modifier["players"]) {
                            Some("eachPlayer") => true,
                            Some("opponentsOf") => source.controller != player_id,
                            Some("controllerOf") => source.controller == player_id,
                            _ => false,
                        }
                        && matches_card_filter(card, &modifier["where"])
                })
    }

    fn mana_production_factor(&self, player_id: &str) -> usize {
        self.battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                source.controller == player_id
                    && value_kind(modifier) == Some("multiplyManaProduction")
            })
            .filter_map(|(_, modifier)| integer_value(&modifier["factor"]))
            .product::<i32>()
            .max(1) as usize
    }

    fn static_basic_land_mana(&self, permanent: &CardInstance) -> Vec<Vec<String>> {
        let mut symbols = subtypes::effective_basic_land_mana(&permanent.definition)
            .into_iter()
            .flatten()
            .collect::<BTreeSet<_>>();
        if self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("allBasicLandTypesUntilEndOfTurn")
                && modifier["playerId"].as_str() == Some(permanent.controller.as_str())
        }) {
            symbols.extend(["W", "U", "B", "R", "G"].map(ToOwned::to_owned));
        }
        for (source, modifier) in self.battlefield_static_modifiers() {
            if value_kind(&modifier) == Some("nonbasicLandsBecomeMountains")
                && is_land(&permanent.definition)
                && !permanent.definition.type_line.starts_with("Basic ")
                && self.condition_value_with_source(
                    &modifier["condition"],
                    &source.controller,
                    &BTreeMap::new(),
                    Some(&source),
                )
            {
                symbols.clear();
                symbols.insert("R".to_string());
                continue;
            }
            if !Self::static_selector_matches(&source, &modifier["objects"], permanent) {
                continue;
            }
            match value_kind(&modifier) {
                Some("setLandSubtype") => {
                    let symbol = match modifier["subtype"].as_str() {
                        Some("Plains") => Some("W"),
                        Some("Island") => Some("U"),
                        Some("Swamp") => Some("B"),
                        Some("Mountain") => Some("R"),
                        Some("Forest") => Some("G"),
                        _ => None,
                    };
                    symbols.clear();
                    if let Some(symbol) = symbol {
                        symbols.insert(symbol.to_string());
                    }
                }
                Some("addAllBasicLandTypes") => {
                    symbols.extend(["W", "U", "B", "R", "G"].map(ToOwned::to_owned));
                }
                Some("addSubtype") => {
                    let symbol = match modifier["subtype"].as_str() {
                        Some("Plains") => Some("W"),
                        Some("Island") => Some("U"),
                        Some("Swamp") => Some("B"),
                        Some("Mountain") => Some("R"),
                        Some("Forest") => Some("G"),
                        _ => None,
                    };
                    if let Some(symbol) = symbol {
                        symbols.insert(symbol.to_string());
                    }
                }
                _ => {}
            }
        }
        symbols.into_iter().map(|symbol| vec![symbol]).collect()
    }

    fn goad_source_for(&self, permanent: &CardInstance) -> Option<&str> {
        for player in &self.state.players {
            for source in &player.battlefield {
                if source.controller != permanent.controller
                    && self.effective_rules(&source).iter().any(|rule| {
                        rule["modifiers"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|modifier| value_kind(modifier) == Some("baelothGoad"))
                    })
                    && self.current_power(permanent) < self.current_power(source)
                {
                    return Some(source.controller.as_str());
                }
                if source.attached_to.as_deref() == Some(permanent.instance_id.as_str())
                    && self.effective_rules(&source).iter().any(|rule| {
                        rule["modifiers"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|modifier| value_kind(modifier) == Some("goadAttachedPermanent"))
                    })
                {
                    return Some(source.controller.as_str());
                }
            }
        }
        self.state.rule_modifiers.iter().find_map(|modifier| {
            (value_kind(modifier) == Some("goaded")
                && modifier["objectId"].as_str() == Some(permanent.instance_id.as_str()))
            .then(|| modifier["goadingPlayerId"].as_str())
            .flatten()
        })
    }

    /// A stored-name source filter keeps its decision lookup; every other
    /// source filter is a characteristic query over the effective permanent
    /// (an animated land is a creature, CR 613.1d).
    fn activation_source_filter_matches(
        &self,
        source: &CardInstance,
        permanent: &CardInstance,
        filter: &Value,
    ) -> bool {
        if value_kind(filter) == Some("nameEquals")
            && value_kind(&filter["value"]) == Some("storedDecision")
        {
            return Self::static_card_filter_matches(source, &permanent.definition, filter);
        }
        self.permanent_matches_effective_filter(permanent, filter)
    }

    fn activation_prohibited(&self, permanent: &CardInstance, is_mana_ability: bool) -> bool {
        // CR 701.35a: a detained permanent's activated abilities, mana
        // abilities included, can't be activated.
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("temporaryActivationProhibition")
                && modifier["cardInstanceId"].as_str() == Some(permanent.instance_id.as_str())
        }) || (!is_mana_ability
            && matches!(
                self.state.step,
                GameStep::BeginningOfCombat
                    | GameStep::DeclareAttackers
                    | GameStep::DeclareBlockers
                    | GameStep::CombatDamage
            )
            && self
                .battlefield_static_modifiers()
                .iter()
                .any(|(_, modifier)| {
                    value_kind(modifier) == Some("combatNonmanaActionsProhibited")
                }))
            || self
                .state
                .players
                .iter()
                .flat_map(|player| player.battlefield.iter())
                // Static abilities come only from the printed layer (rule
                // grants add triggered and activated rules): a source that
                // prints no prohibition needs no effective-layer query.
                .filter(|source| {
                    source
                        .definition
                        .printed_rules()
                        .iter()
                        .any(|rule| rule_contains_kind(rule, "prohibitActivation"))
                })
                .any(|source| {
                    self.effective_rules(&source).iter().any(|rule| {
                        battlefield_static_rule_supported(rule)
                            && rule["modifiers"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .any(|modifier| {
                                    value_kind(modifier) == Some("prohibitActivation")
                                        && self.static_activation_prohibition_scope_matches(
                                            source, rule, modifier, permanent,
                                        )
                                        && (modifier["abilities"]["where"].is_null()
                                            || value_kind(&modifier["abilities"]["where"])
                                                == Some("not")
                                                && value_kind(
                                                    &modifier["abilities"]["where"]["operand"],
                                                ) == Some("isManaAbility")
                                                && !is_mana_ability)
                                })
                    })
                })
    }

    fn additional_activation_mana_costs(
        &self,
        permanent: &CardInstance,
        player_id: &str,
        is_mana_ability: bool,
    ) -> Vec<String> {
        self.battlefield_static_modifiers()
            .into_iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("additionalActivationCost")
                    && self.event_player_reference_matches(&modifier["players"], source, player_id)
                    && Self::static_card_filter_matches(
                        source,
                        &permanent.definition,
                        &modifier["abilities"]["sourceWhere"],
                    )
                    && !(is_mana_ability
                        && value_kind(&modifier["abilities"]["where"]) == Some("not")
                        && value_kind(&modifier["abilities"]["where"]["operand"])
                            == Some("isManaAbility"))
            })
            .filter_map(|(_, modifier)| {
                (value_kind(&modifier["cost"]) == Some("payMana"))
                    .then(|| modifier["cost"]["manaCost"].as_str().map(ToOwned::to_owned))
                    .flatten()
            })
            .collect()
    }

    fn activation_class_modifier_amount(
        &self,
        kind: &str,
        permanent: &CardInstance,
        rule: &Value,
    ) -> i32 {
        let Some(ability_class) = rule.get("abilityClass").and_then(Value::as_str) else {
            return 0;
        };
        self.battlefield_static_modifiers()
            .into_iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some(kind)
                    && modifier["abilityClass"].as_str() == Some(ability_class)
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
            })
            .filter_map(|(_, modifier)| integer_value(&modifier["amount"]))
            .sum::<i32>()
            .max(0)
    }

    fn ability_class_activation_prohibited(&self, rule: &Value) -> bool {
        let Some(ability_class) = rule.get("abilityClass").and_then(Value::as_str) else {
            return false;
        };
        let active_player_id = &self.state.players[self.state.active_player].id;
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("prohibitAbilityClassActivationDuringTurn")
                && modifier["abilityClass"].as_str() == Some(ability_class)
                && modifier["playerId"].as_str() == Some(active_player_id)
                && modifier["turnNumber"].as_u64() == Some(u64::from(self.state.turn_number))
        })
    }

    fn has_granted_colorless_mana_ability(&self, permanent: &CardInstance) -> bool {
        is_land(&permanent.definition)
            && self
                .state
                .players
                .iter()
                .flat_map(|player| player.battlefield.iter())
                .any(|source| {
                    source.definition.printed_rules().iter().any(|rule| {
                        battlefield_static_rule_supported(rule)
                            && rule["modifiers"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .any(|modifier| {
                                    value_kind(modifier) == Some("grantAbility")
                                        && Self::static_modifier_matches_permanent_name(
                                            source, modifier, permanent,
                                        )
                                })
                    })
                })
    }

    fn mana_choice_is_plain_tap(permanent: &CardInstance, choice: &ManaChoice) -> bool {
        if matches!(choice.origin, Some(ManaProgramOrigin::Granted { .. })) {
            return false;
        }
        let Some(rule) = choice.program(permanent) else {
            return true;
        };
        rule["costs"].as_array().is_some_and(|costs| {
            costs.len() == 1
                && value_kind(&costs[0]) == Some("tap")
                && value_kind(&costs[0]["object"]) == Some("self")
        })
    }

    fn mana_choice_matches_intrinsic_land_ability(
        permanent: &CardInstance,
        choice: &ManaChoice,
        symbols: &[String],
    ) -> bool {
        choice.symbols == symbols
            && choice.life_cost == 0
            && choice.spend_restriction.is_none()
            && choice.activation_requirement.is_empty()
            && Self::mana_choice_is_plain_tap(permanent, choice)
    }

    fn target_candidates(&self, controller_id: &str, candidates: &Value) -> Option<Vec<TargetRef>> {
        self.target_candidates_with_decisions(controller_id, candidates, &BTreeMap::new())
    }

    fn target_candidates_with_decisions(
        &self,
        controller_id: &str,
        candidates: &Value,
        committed_decisions: &BTreeMap<String, Value>,
    ) -> Option<Vec<TargetRef>> {
        self.selection_candidates_with_decisions(
            controller_id,
            candidates,
            committed_decisions,
            true,
        )
    }

    fn selection_candidates_with_decisions(
        &self,
        controller_id: &str,
        candidates: &Value,
        committed_decisions: &BTreeMap<String, Value>,
        respect_targeting_restrictions: bool,
    ) -> Option<Vec<TargetRef>> {
        let stored_decisions = self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|source| source.controller == controller_id)
            .flat_map(|source| source.definition.printed_rules().iter())
            .filter(|rule| value_kind(rule) == Some("storedDecisionValue"))
            .filter_map(|rule| {
                Some((
                    rule["decisionId"].as_str()?.to_string(),
                    rule["value"].clone(),
                ))
            })
            .chain(
                committed_decisions
                    .iter()
                    .map(|(decision_id, value)| (decision_id.clone(), value.clone())),
            )
            .collect::<BTreeMap<_, _>>();
        self.selection_candidates_in_context(
            controller_id,
            candidates,
            &stored_decisions,
            respect_targeting_restrictions,
        )
    }

    fn selection_candidates_in_context(
        &self,
        controller_id: &str,
        candidates: &Value,
        stored_decisions: &BTreeMap<String, Value>,
        respect_targeting_restrictions: bool,
    ) -> Option<Vec<TargetRef>> {
        let candidates: &Value = &self.bind_candidate_amounts(candidates, controller_id);
        let can_select_permanent = |card: &CardInstance| {
            !card.flags.get("phasedOut").copied().unwrap_or(false)
                && (!respect_targeting_restrictions
                    || (!self.permanent_has_keyword(card, "shroud")
                        && (card.controller == controller_id
                            || !self.permanent_has_keyword(card, "hexproof")
                            || self.hexproof_is_ignored_for(card, controller_id))))
        };
        match value_kind(candidates) {
            Some("players") => {
                let opponents_only = value_kind(&candidates["where"]) == Some("isOpponentOf");
                Some(
                    self.state
                        .players
                        .iter()
                        .filter(|player| {
                            !player.has_lost && (!opponents_only || player.id != controller_id)
                        })
                        .filter(|player| {
                            if !respect_targeting_restrictions {
                                return true;
                            }
                            !self.player_has_battlefield_static_modifier(&player.id, "playerShroud")
                                && !(player.id != controller_id
                                    && self.player_has_battlefield_static_modifier(
                                        &player.id,
                                        "playerHexproof",
                                    ))
                                && !self.state.rule_modifiers.iter().any(|modifier| {
                                    value_kind(modifier) == Some("protectionFromEverything")
                                        && modifier["playerId"].as_str() == Some(player.id.as_str())
                                })
                                && !(player.id != controller_id
                                    && self.state.rule_modifiers.iter().any(|modifier| {
                                        value_kind(modifier) == Some("playerHexproof")
                                            && modifier["playerId"].as_str()
                                                == Some(player.id.as_str())
                                    }))
                        })
                        .map(|player| TargetRef::Player {
                            player_id: player.id.clone(),
                        })
                        .collect(),
                )
            }
            Some("permanents") => Some(
                self.state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost)
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|card| {
                        ((respect_targeting_restrictions
                            && candidates["ignoreTargetingRestrictions"].as_bool() == Some(true))
                            || can_select_permanent(card))
                            && !(candidates["excludeSource"].as_bool().unwrap_or(false)
                                && card.instance_id
                                    == candidates["sourceInstanceId"].as_str().unwrap_or_default())
                            && card.instance_id
                                != candidates["excludeInstanceId"].as_str().unwrap_or_default()
                            && target_legality::candidate_controller_matches(
                                candidates,
                                &card.controller,
                                controller_id,
                            )
                            && match candidates["ownership"].as_str() {
                                Some("owned") => card.owner == controller_id,
                                Some("notOwned") => card.owner != controller_id,
                                _ => true,
                            }
                            && self.permanent_matches_target_filter_with_decisions(
                                card,
                                &candidates["where"],
                                controller_id,
                                stored_decisions,
                            )
                            && (!candidates["uniqueNameAmongController"]
                                .as_bool()
                                .unwrap_or(false)
                                || self
                                    .state
                                    .players
                                    .iter()
                                    .flat_map(|player| player.battlefield.iter())
                                    .filter(|permanent| permanent.controller == card.controller)
                                    .filter(|permanent| {
                                        permanent
                                            .definition
                                            .name
                                            .eq_ignore_ascii_case(&card.definition.name)
                                    })
                                    .count()
                                    == 1)
                    })
                    .map(|card| TargetRef::Permanent {
                        instance_id: card.instance_id.clone(),
                    })
                    .collect(),
            ),
            Some("cards") => {
                if value_kind(&candidates["zone"]) == Some("anyGraveyard") {
                    return Some(
                        self.state
                            .players
                            .iter()
                            .flat_map(|player| player.graveyard.iter())
                            .filter(|card| match value_kind(&candidates["owner"]) {
                                Some("controllerOf") => card.owner == controller_id,
                                Some("opponentsOf") => card.owner != controller_id,
                                _ => true,
                            })
                            .filter(|card| {
                                self.card_matches_target_filter(
                                    card,
                                    &candidates["where"],
                                    &stored_decisions,
                                )
                            })
                            .map(|card| TargetRef::Card {
                                instance_id: card.instance_id.clone(),
                            })
                            .collect(),
                    );
                }
                let player_id = candidates["resolvedZonePlayerId"]
                    .as_str()
                    .unwrap_or(controller_id);
                let player_index = self.player_index(player_id).ok()?;
                let zone = match value_kind(&candidates["zone"]) {
                    Some("graveyard") => &self.state.players[player_index].graveyard,
                    Some("exile") => &self.state.players[player_index].exile,
                    Some("hand") => &self.state.players[player_index].hand,
                    _ => return None,
                };
                Some(
                    zone.iter()
                        // `another … card`: the contextualized source is not a candidate.
                        .filter(|card| {
                            !(candidates["excludeSource"].as_bool() == Some(true)
                                && candidates["sourceInstanceId"].as_str()
                                    == Some(card.instance_id.as_str()))
                        })
                        .filter(|card| {
                            self.card_matches_target_filter(
                                card,
                                &candidates["where"],
                                &stored_decisions,
                            )
                        })
                        .filter(|card| {
                            !candidates["sameNameAsControlledLegendary"]
                                .as_bool()
                                .unwrap_or(false)
                                || self.state.players.iter().any(|player| {
                                    player.battlefield.iter().any(|permanent| {
                                        permanent.controller == controller_id
                                            && has_card_type(&permanent.definition, "Legendary")
                                            && permanent
                                                .definition
                                                .name
                                                .eq_ignore_ascii_case(&card.definition.name)
                                    })
                                })
                        })
                        .map(|card| TargetRef::Card {
                            instance_id: card.instance_id.clone(),
                        })
                        .collect(),
                )
            }
            Some("anyTarget") => {
                let mut targets = self
                    .state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost)
                    .map(|player| TargetRef::Player {
                        player_id: player.id.clone(),
                    })
                    .collect::<Vec<_>>();
                targets.extend(
                    self.state
                        .players
                        .iter()
                        .filter(|player| !player.has_lost)
                        .flat_map(|player| player.battlefield.iter())
                        .filter(|card| {
                            can_select_permanent(card)
                                && ["creature", "planeswalker", "battle"]
                                    .iter()
                                    .any(|card_type| has_card_type(&card.definition, card_type))
                        })
                        .map(|card| TargetRef::Permanent {
                            instance_id: card.instance_id.clone(),
                        }),
                );
                Some(targets)
            }
            Some("spells" | "stackObjects") => {
                let include_abilities = candidates["includeAbilities"].as_bool().unwrap_or(false);
                let single_target = candidates["singleTarget"].as_bool().unwrap_or(false);
                Some(
                    self.state
                        .stack
                        .iter()
                        .filter(|object| include_abilities || stack_object_is_spell(object))
                        .filter(|object| {
                            target_legality::candidate_controller_matches(
                                candidates,
                                &object.controller,
                                controller_id,
                            )
                        })
                        .filter(|object| !single_target || object.targets.len() == 1)
                        .filter(|object| {
                            candidates["targetingControllerOrPermanent"].as_bool() != Some(true)
                                || object.targets.values().any(|target| match target {
                                    TargetRef::Player { player_id } => player_id == controller_id,
                                    TargetRef::Permanent { instance_id } => self
                                        .permanent_position(instance_id)
                                        .is_some_and(|(player_index, card_index)| {
                                            self.state.players[player_index].battlefield[card_index]
                                                .controller
                                                == controller_id
                                        }),
                                    _ => false,
                                })
                        })
                        .filter(|object| {
                            candidates
                                .get("targetingControlledPermanentWhere")
                                .is_none_or(|where_filter| {
                                    object.targets.values().any(|target| match target {
                                        TargetRef::Permanent { instance_id } => self
                                            .permanent_position(instance_id)
                                            .is_some_and(|(player_index, card_index)| {
                                                let permanent = &self.state.players[player_index]
                                                    .battlefield[card_index];
                                                permanent.controller == controller_id
                                                    && self.permanent_matches_target_filter(
                                                        permanent,
                                                        where_filter,
                                                        controller_id,
                                                    )
                                            }),
                                        _ => false,
                                    })
                                })
                        })
                        .filter(|object| {
                            candidates.get("where").is_none_or(|filter| {
                                self.spell_candidate_matches_with_decisions(
                                    object,
                                    filter,
                                    controller_id,
                                    stored_decisions,
                                )
                            })
                        })
                        .map(|object| TargetRef::StackObject {
                            stack_id: object.id.clone(),
                        })
                        .collect(),
                )
            }
            Some("stackItems") => Some(
                self.state
                    .stack
                    .iter()
                    .filter(|object| {
                        target_legality::candidate_controller_matches(
                            candidates,
                            &object.controller,
                            controller_id,
                        )
                    })
                    .filter(|object| {
                        self.stack_item_candidate_matches(
                            object,
                            &candidates["where"],
                            controller_id,
                        )
                    })
                    .filter(|object| {
                        candidates["singleTarget"] != true || object.targets.len() == 1
                    })
                    .map(|object| TargetRef::StackObject {
                        stack_id: object.id.clone(),
                    })
                    .collect(),
            ),
            Some("union") => {
                let mut targets = Vec::new();
                for set in candidates["sets"].as_array()? {
                    for target in self.selection_candidates_in_context(
                        controller_id,
                        set,
                        stored_decisions,
                        respect_targeting_restrictions,
                    )? {
                        if !targets.contains(&target) {
                            targets.push(target);
                        }
                    }
                }
                Some(targets)
            }
            _ => None,
        }
    }

    fn declarations_for_keyword_cost(
        &self,
        assignments: Vec<CastingDeclaration>,
        cost: &Value,
        controller_id: &str,
        target_id: &str,
    ) -> Option<Vec<CastingDeclaration>> {
        match value_kind(cost) {
            Some("compositeCost") => {
                let mut expanded = assignments;
                for (index, part) in cost["costs"].as_array()?.iter().enumerate() {
                    expanded = self.declarations_for_keyword_cost(
                        expanded,
                        part,
                        controller_id,
                        &format!("{target_id}{index}"),
                    )?;
                }
                Some(expanded)
            }
            Some("payMana") => Some(assignments),
            Some("behold") => {
                let count =
                    integer_value(&cost["count"]).and_then(|count| usize::try_from(count).ok())?;
                let player_index = self.player_index(controller_id).ok()?;
                let mut expanded = Vec::new();
                for assignment in assignments {
                    let mut candidates = self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|card| {
                            card.controller == controller_id
                                && matches_card_filter_with_decisions(
                                    &card.definition,
                                    &cost["where"],
                                    &assignment.decisions,
                                )
                        })
                        .map(|card| card.instance_id.clone())
                        .collect::<Vec<_>>();
                    candidates.extend(
                        self.state.players[player_index]
                            .hand
                            .iter()
                            .filter(|card| {
                                matches_card_filter_with_decisions(
                                    &card.definition,
                                    &cost["where"],
                                    &assignment.decisions,
                                )
                            })
                            .map(|card| card.instance_id.clone()),
                    );
                    for selection in
                        Self::resolution_selections(&candidates, count, MAX_DECLARATION_OPTIONS)
                    {
                        let mut next = assignment.clone();
                        next.decisions.insert(
                            target_id.to_string(),
                            Value::Array(selection.into_iter().map(Value::String).collect()),
                        );
                        expanded.push(next);
                        if expanded.len() >= MAX_DECLARATION_OPTIONS {
                            break;
                        }
                    }
                }
                Some(expanded)
            }
            Some("payLife") => {
                let amount = self.numeric_expression(&cost["amount"], controller_id)?;
                let life = self
                    .player_index(controller_id)
                    .ok()
                    .map(|player_index| self.state.players[player_index].life)?;
                (amount >= 0 && life > amount).then_some(assignments)
            }
            Some("sacrificePermanent") => {
                let candidates = self
                    .state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|permanent| {
                        permanent.controller == controller_id
                            && self.permanent_matches_effective_filter(permanent, &cost["where"])
                    })
                    .map(|permanent| TargetRef::Permanent {
                        instance_id: permanent.instance_id.clone(),
                    })
                    .collect::<Vec<_>>();
                let mut expanded = Vec::new();
                for assignment in assignments {
                    for candidate in &candidates {
                        let mut next = assignment.clone();
                        next.targets
                            .insert(target_id.to_string(), candidate.clone());
                        next.target_order.push(target_id.to_string());
                        expanded.push(next);
                        if expanded.len() >= MAX_DECLARATION_OPTIONS {
                            break;
                        }
                    }
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                Some(expanded)
            }
            Some("putCounters") => {
                let candidates = self
                    .state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|permanent| {
                        permanent.controller == controller_id
                            && self.permanent_matches_effective_filter(permanent, &cost["where"])
                    })
                    .map(|permanent| TargetRef::Permanent {
                        instance_id: permanent.instance_id.clone(),
                    })
                    .collect::<Vec<_>>();
                let mut expanded = Vec::new();
                for assignment in assignments {
                    for candidate in &candidates {
                        let mut next = assignment.clone();
                        next.targets
                            .insert(target_id.to_string(), candidate.clone());
                        next.target_order.push(target_id.to_string());
                        expanded.push(next);
                        if expanded.len() >= MAX_DECLARATION_OPTIONS {
                            break;
                        }
                    }
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                Some(expanded)
            }
            Some("putCountersOnSource") => Some(assignments),
            Some("tap") if cost.get("where").is_some() => {
                let candidates = self
                    .state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|permanent| {
                        permanent.controller == controller_id
                            && !permanent.tapped
                            && self.permanent_matches_effective_filter(permanent, &cost["where"])
                    })
                    .map(|permanent| TargetRef::Permanent {
                        instance_id: permanent.instance_id.clone(),
                    })
                    .collect::<Vec<_>>();
                let mut expanded = Vec::new();
                for assignment in assignments {
                    for candidate in &candidates {
                        let mut next = assignment.clone();
                        next.targets
                            .insert(target_id.to_string(), candidate.clone());
                        next.target_order.push(target_id.to_string());
                        expanded.push(next);
                        if expanded.len() >= MAX_DECLARATION_OPTIONS {
                            break;
                        }
                    }
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                Some(expanded)
            }
            Some("discardCard") => {
                let player_index = self.player_index(controller_id).ok()?;
                let candidates = self.state.players[player_index]
                    .hand
                    .iter()
                    .filter(|card| matches_card_filter(&card.definition, &cost["where"]))
                    .map(|card| TargetRef::Card {
                        instance_id: card.instance_id.clone(),
                    })
                    .collect::<Vec<_>>();
                let mut expanded = Vec::new();
                for assignment in assignments {
                    for candidate in &candidates {
                        let mut next = assignment.clone();
                        next.targets
                            .insert(target_id.to_string(), candidate.clone());
                        next.target_order.push(target_id.to_string());
                        expanded.push(next);
                        if expanded.len() >= MAX_DECLARATION_OPTIONS {
                            break;
                        }
                    }
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                Some(expanded)
            }
            _ => None,
        }
    }

    fn try_expand_splice_declarations(
        &self,
        assignments: Vec<CastingDeclaration>,
        casting_card: &CardInstance,
        controller_id: &str,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
    ) -> Result<Option<Vec<CastingDeclaration>>, EngineError> {
        declaration_result::finish(self.read_splice_declarations(
            assignments,
            casting_card,
            controller_id,
            session,
        ))
        .map_err(declaration_result::DeclarationDependencyFailure::into_engine_error)
    }
    fn read_splice_declarations(
        &self,
        mut assignments: Vec<CastingDeclaration>,
        casting_card: &CardInstance,
        controller_id: &str,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
    ) -> Result<Vec<CastingDeclaration>, declaration_result::DeclarationReadFailure<EngineError>>
    {
        use declaration_result::DeclarationReadFailure as Failure;

        let player_index = self
            .player_index(controller_id)
            .ok()
            .ok_or(Failure::GrammarRejected)?;
        let splice_cards = self.state.players[player_index]
            .hand
            .iter()
            .filter(|card| card.instance_id != casting_card.instance_id)
            .filter_map(|card| {
                let ability = splice_ability(&card.definition)?;
                matches_card_filter(&casting_card.definition, &ability["onto"])
                    .then_some((card, ability))
            })
            .collect::<Vec<_>>();
        for (splice_card, ability) in splice_cards {
            let splice_rules = scoped_splice_spell_rules(splice_card);
            if splice_rules.is_empty() {
                return Err(Failure::GrammarRejected);
            }
            let mut splice_definition = splice_card.definition.clone();
            splice_definition.mana_cost.clear();
            splice_definition.set_printed_rules(splice_rules);
            let Some(splice_declarations) = session
                .declarations_for_card(&splice_definition, controller_id)
                .map_err(Failure::Dependency)?
            else {
                return Err(Failure::GrammarRejected);
            };
            let splice_cost = &ability["cost"];
            let splice_cost_target_id = format!("spliceCost:{}", splice_card.instance_id);
            let mut expanded = Vec::new();
            for assignment in assignments {
                expanded.push(assignment.clone());
                for splice_declaration in &splice_declarations {
                    let mut spliced = assignment.clone();
                    if splice_declaration
                        .decisions
                        .keys()
                        .any(|id| spliced.decisions.contains_key(id))
                        || splice_declaration
                            .targets
                            .keys()
                            .any(|id| spliced.targets.contains_key(id))
                    {
                        return Err(Failure::GrammarRejected);
                    }
                    spliced
                        .decisions
                        .extend(splice_declaration.decisions.clone());
                    spliced.targets.extend(splice_declaration.targets.clone());
                    spliced
                        .target_order
                        .extend(splice_declaration.target_order.clone());
                    let payment_options = self
                        .declarations_for_keyword_cost(
                            vec![spliced],
                            splice_cost,
                            controller_id,
                            &splice_cost_target_id,
                        )
                        .ok_or(Failure::GrammarRejected)?;
                    for mut spliced in payment_options {
                        let mut selected = spliced
                            .decisions
                            .get("splicedCards")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                        selected.push(Value::String(splice_card.instance_id.clone()));
                        spliced
                            .decisions
                            .insert("splicedCards".to_string(), Value::Array(selected));
                        if let Some(mana_cost) = splice_cost["manaCost"].as_str() {
                            let mut costs = spliced
                                .decisions
                                .get("spliceManaCosts")
                                .and_then(Value::as_array)
                                .cloned()
                                .unwrap_or_default();
                            costs.push(Value::String(mana_cost.to_string()));
                            spliced
                                .decisions
                                .insert("spliceManaCosts".to_string(), Value::Array(costs));
                        }
                        expanded.push(spliced);
                        if expanded.len() >= MAX_DECLARATION_OPTIONS {
                            break;
                        }
                    }
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                if expanded.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            assignments = expanded;
        }
        Ok(assignments)
    }

    fn expand_escape_declarations(
        &self,
        assignments: Vec<CastingDeclaration>,
        casting_card: &CardInstance,
        controller_id: &str,
    ) -> Option<Vec<CastingDeclaration>> {
        let ability = escape_ability(&casting_card.definition)?;
        let exile_cost = ability["costs"].as_array()?.get(1)?;
        let decision_id = exile_cost["decisionId"].as_str()?;
        let player_index = self.player_index(controller_id).ok()?;
        let candidates = self.state.players[player_index]
            .graveyard
            .iter()
            .filter(|card| card.instance_id != casting_card.instance_id)
            .filter(|card| matches_card_filter(&card.definition, &exile_cost["where"]))
            .map(|card| card.instance_id.clone())
            .collect::<Vec<_>>();
        let mut valid_selections = Vec::new();
        for count in keyword_programs::escape_selection_sizes(exile_cost, candidates.len()) {
            for selection in
                Self::resolution_selections(&candidates, count, MAX_DECLARATION_OPTIONS)
            {
                let selected_definitions = selection.iter().filter_map(|instance_id| {
                    self.state.players[player_index]
                        .graveyard
                        .iter()
                        .find(|card| card.instance_id == *instance_id)
                        .map(|card| &card.definition)
                });
                if keyword_programs::escape_selection_satisfies(exile_cost, selected_definitions) {
                    valid_selections.push(selection);
                    if valid_selections.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
            }
            if valid_selections.len() >= MAX_DECLARATION_OPTIONS {
                break;
            }
        }

        let expanded = assignments
            .into_iter()
            .flat_map(|assignment| {
                valid_selections.iter().map(move |selection| {
                    let mut expanded = assignment.clone();
                    expanded
                        .decisions
                        .insert("useEscape".to_string(), Value::Bool(true));
                    expanded.decisions.insert(
                        decision_id.to_string(),
                        Value::Array(selection.iter().cloned().map(Value::String).collect()),
                    );
                    expanded
                })
            })
            .take(MAX_DECLARATION_OPTIONS)
            .collect::<Vec<_>>();
        Some(expanded)
    }

    fn expand_impending_declarations(
        &self,
        assignments: Vec<CastingDeclaration>,
        casting_card: &CardInstance,
    ) -> Vec<CastingDeclaration> {
        if impending_ability(&casting_card.definition).is_none() {
            return assignments;
        }
        assignments
            .into_iter()
            .flat_map(|assignment| {
                let mut normal = assignment.clone();
                normal
                    .decisions
                    .insert("useImpending".to_string(), Value::Bool(false));
                let mut impending = assignment;
                impending
                    .decisions
                    .insert("useImpending".to_string(), Value::Bool(true));
                [normal, impending]
            })
            .take(MAX_DECLARATION_OPTIONS)
            .collect()
    }

    fn declarations_for_card(
        &self,
        card: &CardDefinition,
        controller_id: &str,
    ) -> Option<Vec<CastingDeclaration>> {
        declaration_result::legacy_declarations(self.try_declarations_for_card_with_budget(
            card,
            controller_id,
            &mut |controller, spending| {
                Ok::<_, std::convert::Infallible>(self.maximum_potential_mana(controller, spending))
            },
        ))
    }

    fn try_declarations_for_card_with_budget<E, B>(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        resolve_budget: &mut B,
    ) -> Result<Option<Vec<CastingDeclaration>>, declaration_result::DeclarationDependencyFailure<E>>
    where
        B: FnMut(&str, Option<&CardDefinition>) -> Result<usize, E>,
    {
        self.try_declarations_for_card_source_with_budget(card, controller_id, None, resolve_budget)
    }

    fn try_declarations_for_card_source_with_budget<E, B>(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        casting_source: Option<&CardInstance>,
        resolve_budget: &mut B,
    ) -> Result<Option<Vec<CastingDeclaration>>, declaration_result::DeclarationDependencyFailure<E>>
    where
        B: FnMut(&str, Option<&CardDefinition>) -> Result<usize, E>,
    {
        // A spell's distinct target slots name different objects.
        declaration_result::finish(self.read_card_declarations_with_budget(
            card,
            controller_id,
            casting_source,
            resolve_budget,
        ))
        .map(|declarations| {
            declarations.map(|declarations| {
                declarations
                    .into_iter()
                    .filter(|declaration| {
                        card.printed_rules()
                            .iter()
                            .filter(|rule| value_kind(rule) == Some("spellAbility"))
                            .filter(|rule| {
                                target_legality::rule_declares_targets(rule, &declaration.targets)
                            })
                            .all(|rule| {
                                target_legality::declaration_respects_distinct_targets(
                                    rule,
                                    &declaration.targets,
                                )
                            })
                    })
                    .collect()
            })
        })
    }

    fn read_card_declarations_with_budget<E, B>(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        casting_source: Option<&CardInstance>,
        resolve_budget: &mut B,
    ) -> Result<Vec<CastingDeclaration>, declaration_result::DeclarationReadFailure<E>>
    where
        B: FnMut(&str, Option<&CardDefinition>) -> Result<usize, E>,
    {
        use declaration_result::DeclarationReadFailure as Failure;

        let started = Instant::now();
        fn mode_selections(
            options: &[Value],
            minimum: usize,
            maximum: usize,
            allow_repeated: bool,
        ) -> Vec<Value> {
            fn choose(
                options: &[Value],
                start: usize,
                remaining: usize,
                allow_repeated: bool,
                selected: &mut Vec<Value>,
                selections: &mut Vec<Value>,
            ) {
                if remaining == 0 {
                    selections.push(Value::Array(selected.clone()));
                    return;
                }
                for index in start..options.len() {
                    selected.push(options[index].clone());
                    choose(
                        options,
                        if allow_repeated { index } else { index + 1 },
                        remaining - 1,
                        allow_repeated,
                        selected,
                        selections,
                    );
                    selected.pop();
                    if selections.len() >= MAX_DECLARATION_OPTIONS {
                        return;
                    }
                }
            }

            let mut selections = Vec::new();
            let maximum = if allow_repeated {
                maximum
            } else {
                maximum.min(options.len())
            };
            for count in minimum..=maximum {
                choose(
                    options,
                    0,
                    count,
                    allow_repeated,
                    &mut Vec::new(),
                    &mut selections,
                );
                if selections.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            selections
        }

        let mut assignments = vec![CastingDeclaration {
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
            target_order: Vec::new(),
        }];
        if is_room_definition(card) {
            assignments = room_mana_costs(card)
                .iter()
                .enumerate()
                .map(|(door_index, _)| CastingDeclaration {
                    decisions: BTreeMap::from([("roomDoor".to_string(), Value::from(door_index))]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                })
                .collect();
        }
        let has_explicit_x_declaration = card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
            .any(|rule| {
                rule["declaration"]["decisions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|decision| {
                        decision["id"].as_str() == Some("xValue")
                            && value_kind(decision) == Some("chooseNumber")
                    })
            });
        if card.mana_cost.contains("{X}") && !has_explicit_x_declaration {
            let maximum = resolve_budget(controller_id, Some(card))
                .map_err(Failure::Dependency)?
                .min(MAX_DECLARATION_OPTIONS.saturating_sub(1));
            assignments = (0..=maximum)
                .map(|x_value| CastingDeclaration {
                    decisions: BTreeMap::from([("xValue".to_string(), Value::from(x_value))]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                })
                .collect();
        }
        if card.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("keywordAbility")
                && value_kind(&rule["ability"]) == Some("delve")
        }) {
            let graveyard_cards = self
                .player_index(controller_id)
                .ok()
                .map(|player_index| {
                    self.state.players[player_index]
                        .graveyard
                        .iter()
                        .filter(|card| {
                            casting_source
                                .is_none_or(|source| source.instance_id != card.instance_id)
                        })
                        .map(|card| card.instance_id.clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let mut expanded = Vec::new();
            for assignment in assignments {
                let maximum = self
                    .checked_casting_mana_costs(
                        card,
                        controller_id,
                        &assignment.decisions,
                        casting_source,
                    )
                    .map_err(Failure::Evaluation)?
                    .iter()
                    .map(|cost| mana_cost_generic_amount(cost))
                    .sum::<i32>()
                    .max(0) as usize;
                for count in 0..=maximum.min(graveyard_cards.len()) {
                    let remaining = MAX_DECLARATION_OPTIONS.saturating_sub(expanded.len());
                    if remaining == 0 {
                        break;
                    }
                    for selection in Self::resolution_selections(&graveyard_cards, count, remaining)
                    {
                        let mut paid = assignment.clone();
                        paid.decisions.insert(
                            "delveCards".to_string(),
                            Value::Array(selection.into_iter().map(Value::String).collect()),
                        );
                        expanded.push(paid);
                    }
                }
                if expanded.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            assignments = expanded;
        }
        for ability in card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("keywordAbility"))
            .filter_map(|rule| {
                kicker_ability_supported(&rule["ability"]).then_some(&rule["ability"])
            })
        {
            if ability["repeatable"].as_bool() == Some(true) {
                let budget =
                    resolve_budget(controller_id, Some(card)).map_err(Failure::Dependency)?;
                assignments = casting_cost::multikicker_declarations(assignments, ability, budget);
            } else if ability["costs"].is_array() {
                for cost in kicker_costs(ability) {
                    let Some(decision_id) = kicker_cost_decision_id(cost) else {
                        return Err(Failure::GrammarRejected);
                    };
                    let mut expanded = Vec::new();
                    for assignment in assignments {
                        let mut not_kicked = assignment.clone();
                        not_kicked
                            .decisions
                            .insert(decision_id.clone(), Value::Bool(false));
                        expanded.push(not_kicked);

                        let mut kicked = assignment;
                        kicked
                            .decisions
                            .insert(decision_id.clone(), Value::Bool(true));
                        expanded.push(kicked);
                    }
                    assignments = expanded;
                }
            } else {
                let mut expanded = Vec::new();
                for assignment in assignments {
                    let mut not_kicked = assignment.clone();
                    not_kicked
                        .decisions
                        .insert("kicked".to_string(), Value::Bool(false));
                    expanded.push(not_kicked);

                    let mut kicked = assignment;
                    kicked
                        .decisions
                        .insert("kicked".to_string(), Value::Bool(true));
                    expanded.extend(self.kicker_cost_declarations(kicked, ability, controller_id));
                }
                assignments = expanded;
            }
        }
        for _ability in card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("keywordAbility"))
            .filter_map(|rule| {
                awaken_ability_supported(&rule["ability"]).then_some(&rule["ability"])
            })
        {
            let land_targets = self
                .target_candidates(
                    controller_id,
                    &json!({
                        "kind": "permanents",
                        "controller": {
                            "kind": "controllerOf",
                            "object": { "kind": "self" },
                        },
                        "where": { "kind": "cardTypeContains", "value": "Land" },
                    }),
                )
                .unwrap_or_default();
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut normal = assignment.clone();
                normal
                    .decisions
                    .insert("awakened".to_string(), Value::Bool(false));
                expanded.push(normal);
                for target in &land_targets {
                    let mut awakened = assignment.clone();
                    awakened
                        .decisions
                        .insert("awakened".to_string(), Value::Bool(true));
                    awakened
                        .targets
                        .insert("awakenLand".to_string(), target.clone());
                    awakened.target_order.push("awakenLand".to_string());
                    expanded.push(awakened);
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                if expanded.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            assignments = expanded;
        }
        if self.card_has_improvise(card, controller_id) {
            let available_artifacts = self
                .player_index(controller_id)
                .ok()
                .map(|player_index| {
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|permanent| {
                            permanent.controller == controller_id
                                && !permanent.tapped
                                && has_card_type(&permanent.definition, "Artifact")
                        })
                        .count()
                })
                .unwrap_or(0);
            let max_count = available_artifacts.min(MAX_REPLICATE_PAYMENTS).min(
                MAX_DECLARATION_OPTIONS
                    .checked_div(assignments.len().max(1))
                    .unwrap_or(1)
                    .saturating_sub(1),
            );
            let mut expanded = Vec::new();
            for assignment in assignments {
                let generic_cost = self
                    .checked_casting_mana_costs(
                        card,
                        controller_id,
                        &assignment.decisions,
                        casting_source,
                    )
                    .map_err(Failure::Evaluation)?
                    .iter()
                    .map(|cost| mana_cost_generic_amount(cost).max(0) as usize)
                    .sum::<usize>();
                for count in 0..=max_count.min(generic_cost) {
                    let mut paid = assignment.clone();
                    paid.decisions
                        .insert("improviseCount".to_string(), Value::from(count));
                    expanded.push(paid);
                }
            }
            assignments = expanded;
        }
        if self.card_has_convoke(card, controller_id) {
            let available_creatures = self
                .player_index(controller_id)
                .ok()
                .map(|player_index| {
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|permanent| {
                            permanent.controller == controller_id
                                && !permanent.tapped
                                && self.permanent_is_creature(permanent)
                        })
                        .count()
                })
                .unwrap_or(0);
            let max_count = available_creatures.min(MAX_REPLICATE_PAYMENTS).min(
                MAX_DECLARATION_OPTIONS
                    .checked_div(assignments.len().max(1))
                    .unwrap_or(1)
                    .saturating_sub(1),
            );
            let mut expanded = Vec::new();
            for assignment in assignments {
                for count in 0..=max_count {
                    let mut paid = assignment.clone();
                    paid.decisions
                        .insert("convokeCount".to_string(), Value::from(count));
                    expanded.push(paid);
                }
            }
            assignments = expanded;
        }
        for (rule_index, ability) in card
            .printed_rules()
            .iter()
            .enumerate()
            .filter(|(_, rule)| value_kind(rule) == Some("keywordAbility"))
            .filter_map(|(rule_index, rule)| {
                teamwork_ability_supported(&rule["ability"])
                    .then_some((rule_index, &rule["ability"]))
            })
        {
            let minimum_power = integer_value(&ability["minimumPower"]).unwrap_or(0).max(0);
            let candidates = self
                .state
                .players
                .iter()
                .flat_map(|player| player.battlefield.iter())
                .filter(|permanent| {
                    permanent.controller == controller_id
                        && !permanent.tapped
                        && self.permanent_is_creature(permanent)
                })
                .map(|permanent| permanent.instance_id.clone())
                .collect::<Vec<_>>();
            let mut combinations = Vec::new();
            for count in 1..=candidates.len() {
                combinations.extend(Self::resolution_selections(
                    &candidates,
                    count,
                    MAX_DECLARATION_OPTIONS.saturating_sub(combinations.len()),
                ));
                if combinations.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            combinations.retain(|selection| {
                selection
                    .iter()
                    .filter_map(|instance_id| self.permanent_position(instance_id))
                    .map(|(player_index, card_index)| {
                        self.current_power(
                            &self.state.players[player_index].battlefield[card_index],
                        )
                    })
                    .sum::<i32>()
                    >= minimum_power
            });
            let decision_id = teamwork_decision_id(rule_index);
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut unpaid = assignment.clone();
                unpaid
                    .decisions
                    .insert(decision_id.clone(), Value::Array(Vec::new()));
                unpaid
                    .decisions
                    .entry("teamworkPaid".to_string())
                    .or_insert(Value::Bool(false));
                expanded.push(unpaid);
                for selection in &combinations {
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                    let mut paid = assignment.clone();
                    paid.decisions.insert(decision_id.clone(), json!(selection));
                    paid.decisions
                        .insert("teamworkPaid".to_string(), Value::Bool(true));
                    expanded.push(paid);
                }
                if expanded.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            assignments = expanded;
        }
        for (rule_index, _) in card.printed_rules().iter().enumerate().filter(|(_, rule)| {
            value_kind(rule) == Some("keywordAbility")
                && offspring_ability_supported(&rule["ability"])
        }) {
            let decision_id = offspring_decision_id(rule_index);
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut unpaid = assignment.clone();
                unpaid
                    .decisions
                    .insert(decision_id.clone(), Value::Bool(false));
                expanded.push(unpaid);

                let mut paid = assignment;
                paid.decisions
                    .insert(decision_id.clone(), Value::Bool(true));
                expanded.push(paid);
            }
            assignments = expanded;
        }
        if card.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("keywordAbility") && gift_ability_supported(&rule["ability"])
        }) {
            let opponents = self
                .state
                .players
                .iter()
                .filter(|player| !player.has_lost && player.id != controller_id)
                .map(|player| player.id.clone())
                .collect::<Vec<_>>();
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut without_gift = assignment.clone();
                without_gift
                    .decisions
                    .insert("giftRecipient".to_string(), Value::Null);
                expanded.push(without_gift);
                for opponent_id in &opponents {
                    let mut gifted = assignment.clone();
                    gifted.decisions.insert(
                        "giftRecipient".to_string(),
                        Value::String(opponent_id.clone()),
                    );
                    expanded.push(gifted);
                }
            }
            assignments = expanded;
        }
        if let Some(ability) = card.printed_rules().iter().find_map(|rule| {
            (value_kind(rule) == Some("keywordAbility")
                && sacrifice_creature_alternative_cost_supported(&rule["ability"]))
            .then_some(&rule["ability"])
        }) {
            let candidates = self
                .player_index(controller_id)
                .ok()
                .map(|player_index| {
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|permanent| {
                            permanent.controller == controller_id
                                && self.permanent_matches_effective_filter(
                                    permanent,
                                    &ability["where"],
                                )
                        })
                        .map(|permanent| permanent.instance_id.clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut normal = assignment.clone();
                normal.decisions.insert(
                    "useSacrificeAlternativeCost".to_string(),
                    Value::Bool(false),
                );
                expanded.push(normal);
                for instance_id in &candidates {
                    let mut alternative = assignment.clone();
                    alternative
                        .decisions
                        .insert("useSacrificeAlternativeCost".to_string(), Value::Bool(true));
                    alternative.decisions.insert(
                        "alternativeSacrifice".to_string(),
                        Value::String(instance_id.clone()),
                    );
                    expanded.push(alternative);
                }
            }
            assignments = expanded;
        }
        if let Some(ability) = card.printed_rules().iter().find_map(|rule| {
            (value_kind(rule) == Some("keywordAbility")
                && alternative_cost_supported(&rule["ability"]))
            .then_some(&rule["ability"])
        }) {
            let life_payment = ability["costs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|cost| value_kind(cost) == Some("payLife"))
                .filter_map(|cost| integer_value(&cost["amount"]))
                .sum::<i32>();
            let exile_filter = ability["costs"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|cost| value_kind(cost) == Some("exileCard"))
                .map(|cost| &cost["where"]);
            let return_filter = ability["costs"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|cost| value_kind(cost) == Some("returnPermanentToOwnersHand"))
                .map(|cost| &cost["where"]);
            let exile_candidates = if let Some(filter) = exile_filter {
                self.player_index(controller_id)
                    .ok()
                    .into_iter()
                    .flat_map(|player_index| self.state.players[player_index].hand.iter())
                    .filter(|candidate| matches_card_filter(&candidate.definition, filter))
                    .map(|candidate| Some(candidate.instance_id.clone()))
                    .collect::<Vec<_>>()
            } else {
                vec![None]
            };
            let return_candidates = if let Some(filter) = return_filter {
                self.state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|permanent| {
                        permanent.controller == controller_id
                            && self.permanent_matches_effective_filter(permanent, filter)
                    })
                    .map(|permanent| Some(permanent.instance_id.clone()))
                    .collect::<Vec<_>>()
            } else {
                vec![None]
            };
            let can_pay_life = self
                .player_index(controller_id)
                .is_ok_and(|player_index| self.state.players[player_index].life >= life_payment);
            let condition_met = ability.get("condition").is_none_or(|condition| {
                self.condition_value(condition, controller_id, &BTreeMap::new())
            });
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut normal = assignment.clone();
                normal
                    .decisions
                    .insert("useAlternativeCost".to_string(), Value::Bool(false));
                expanded.push(normal);
                if can_pay_life && condition_met {
                    for exile_id in &exile_candidates {
                        for return_id in &return_candidates {
                            let mut alternative = assignment.clone();
                            alternative
                                .decisions
                                .insert("useAlternativeCost".to_string(), Value::Bool(true));
                            alternative
                                .decisions
                                .insert("effectiveAlternativeCost".to_string(), ability.clone());
                            if let Some(mode) = ability.get("mode").and_then(Value::as_str) {
                                alternative.decisions.insert(
                                    "alternativeCostMode".to_string(),
                                    Value::String(mode.to_string()),
                                );
                            }
                            if ability["mode"].as_str() == Some("grantedWebSlinging")
                                && let Some(mana_cost) = ability["costs"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .find(|cost| value_kind(cost) == Some("payMana"))
                                    .and_then(|cost| cost["manaCost"].as_str())
                            {
                                alternative.decisions.insert(
                                    "alternativeManaCost".to_string(),
                                    Value::String(mana_cost.to_string()),
                                );
                            }
                            if let Some(instance_id) = exile_id {
                                alternative.decisions.insert(
                                    "alternativeExileCard".to_string(),
                                    Value::String(instance_id.clone()),
                                );
                            }
                            if let Some(instance_id) = return_id {
                                alternative.decisions.insert(
                                    "alternativeReturnPermanent".to_string(),
                                    Value::String(instance_id.clone()),
                                );
                                if let Some((permanent_player, permanent_index)) =
                                    self.permanent_position(instance_id)
                                {
                                    alternative.decisions.insert(
                                        "alternativeReturnedManaValue".to_string(),
                                        Value::from(mana_value(
                                            &self.state.players[permanent_player].battlefield
                                                [permanent_index]
                                                .definition,
                                        )),
                                    );
                                }
                            }
                            expanded.push(alternative);
                        }
                    }
                }
            }
            assignments = expanded;
        }
        assignments =
            self.expand_alternative_object_declarations(controller_id, casting_source, assignments);
        for (instance_index, _) in self.replicate_costs(card, controller_id).iter().enumerate() {
            let decision_id = replicate_decision_id(instance_index);
            let max_count = MAX_REPLICATE_PAYMENTS.min(
                MAX_DECLARATION_OPTIONS
                    .checked_div(assignments.len().max(1))
                    .unwrap_or(1)
                    .saturating_sub(1),
            );
            let mut expanded = Vec::new();
            for assignment in assignments {
                for count in 0..=max_count {
                    let mut paid = assignment.clone();
                    paid.decisions
                        .insert(decision_id.clone(), Value::from(count));
                    expanded.push(paid);
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                if expanded.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            assignments = expanded;
        }
        for (rule_index, rule) in card.printed_rules().iter().enumerate().filter(|(_, rule)| {
            value_kind(rule) == Some("keywordAbility")
                && waterbend_ability_supported(&rule["ability"])
        }) {
            let decision_id = waterbend_decision_id(rule_index);
            let optional = rule["ability"]["optional"].as_bool().unwrap_or(false);
            let variable = rule["ability"]["cost"]["manaCost"]
                .as_str()
                .is_some_and(|cost| cost.contains("{X}"));
            let mut expanded = Vec::new();
            for assignment in assignments {
                if optional {
                    let mut unpaid = assignment.clone();
                    unpaid
                        .decisions
                        .insert(decision_id.clone(), Value::Bool(false));
                    expanded.push(unpaid);
                }
                if variable {
                    for amount in 1..=10 {
                        let mut paid = assignment.clone();
                        paid.decisions
                            .insert(decision_id.clone(), Value::Bool(true));
                        paid.decisions
                            .insert(format!("waterbendX:{rule_index}"), Value::from(amount));
                        expanded.push(paid);
                    }
                } else {
                    let mut paid = assignment;
                    paid.decisions
                        .insert(decision_id.clone(), Value::Bool(true));
                    expanded.push(paid);
                }
            }
            assignments = expanded;
        }
        if card.printed_rules().iter().any(|rule| {
            value_kind(&rule["castingInstruction"]) == Some("sacrificeHalfControlledLands")
        }) {
            let candidates = self
                .player_index(controller_id)
                .ok()
                .map(|player_index| {
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|permanent| {
                            permanent.controller == controller_id && is_land(&permanent.definition)
                        })
                        .map(|permanent| permanent.instance_id.clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let required = candidates.len().div_ceil(2);
            let mut expanded = Vec::new();
            for assignment in assignments {
                for selection in Self::resolution_selections(
                    &candidates,
                    required,
                    MAX_DECLARATION_OPTIONS.saturating_sub(expanded.len()),
                ) {
                    let mut next = assignment.clone();
                    next.decisions.insert(
                        "castingLandSacrifices".to_string(),
                        Value::Array(selection.into_iter().map(Value::String).collect()),
                    );
                    expanded.push(next);
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                if expanded.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            assignments = expanded;
        }
        let conspire_instances = self.conspire_instance_count(card, controller_id);
        let spell_colors = card_color_symbols(card);
        for conspire_index in 0..conspire_instances {
            let decision_id = format!("conspireCreatures:{conspire_index}");
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut declined = assignment.clone();
                declined
                    .decisions
                    .insert(decision_id.clone(), Value::Array(Vec::new()));
                expanded.push(declined);

                let reserved = Self::casting_reserved_permanents(&assignment.decisions);
                let candidates = self
                    .state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|permanent| {
                        permanent.controller == controller_id
                            && self.permanent_is_creature(permanent)
                            && !permanent.tapped
                            && !reserved.contains(&permanent.instance_id)
                            && !card_color_symbols(&permanent.definition).is_disjoint(&spell_colors)
                    })
                    .map(|permanent| permanent.instance_id.clone())
                    .collect::<Vec<_>>();
                for selection in Self::resolution_selections(
                    &candidates,
                    2,
                    MAX_DECLARATION_OPTIONS.saturating_sub(expanded.len()),
                ) {
                    let mut paid = assignment.clone();
                    paid.decisions.insert(
                        decision_id.clone(),
                        Value::Array(selection.into_iter().map(Value::String).collect()),
                    );
                    expanded.push(paid);
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                if expanded.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            assignments = expanded;
        }
        assignments = self.expand_casualty_declarations(card, controller_id, assignments);
        if let Some(enchant_ability) = card.printed_rules().iter().find_map(|rule| {
            (value_kind(rule) == Some("keywordAbility")
                && value_kind(&rule["ability"]) == Some("enchant"))
            .then_some(&rule["ability"])
        }) {
            let candidates_shape = enchant_candidates_shape(enchant_ability);
            let candidates = self
                .target_candidates(controller_id, &candidates_shape)
                .ok_or(Failure::GrammarRejected)?;
            let mut expanded = Vec::new();
            for assignment in assignments {
                for target in &candidates {
                    let mut next = assignment.clone();
                    next.targets
                        .insert("enchantTarget".to_string(), target.clone());
                    next.target_order.push("enchantTarget".to_string());
                    expanded.push(next);
                }
            }
            assignments = expanded;
        }
        if let Some(bestow_cost) = card.printed_rules().iter().find_map(|rule| {
            (value_kind(rule) == Some("keywordAbility")
                && value_kind(&rule["ability"]) == Some("bestow"))
            .then(|| rule["ability"]["manaCost"].as_str())
            .flatten()
        }) {
            let candidates = self
                .target_candidates(
                    controller_id,
                    &json!({
                        "kind": "permanents",
                        "where": { "kind": "cardTypeContains", "value": "Creature" },
                    }),
                )
                .ok_or(Failure::GrammarRejected)?;
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut creature_cast = assignment.clone();
                creature_cast
                    .decisions
                    .insert("useBestow".to_string(), Value::Bool(false));
                expanded.push(creature_cast);
                for target in &candidates {
                    let mut bestowed = assignment.clone();
                    bestowed
                        .decisions
                        .insert("useBestow".to_string(), Value::Bool(true));
                    bestowed.decisions.insert(
                        "bestowManaCost".to_string(),
                        Value::String(bestow_cost.to_string()),
                    );
                    bestowed
                        .targets
                        .insert("enchantTarget".to_string(), target.clone());
                    bestowed.target_order.push("enchantTarget".to_string());
                    expanded.push(bestowed);
                }
            }
            assignments = expanded;
        }
        for rule in card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
        {
            if !declaration_shape_supported(rule) {
                return Err(Failure::GrammarRejected);
            }
            for decision in rule["declaration"]["decisions"]
                .as_array()
                .into_iter()
                .flatten()
            {
                let id = decision["id"]
                    .as_str()
                    .ok_or(Failure::GrammarRejected)?
                    .to_string();
                match value_kind(decision) {
                    Some("chooseNumber") => {
                        let minimum = integer_value(&decision["minimum"])
                            .or_else(|| {
                                self.numeric_expression(&decision["minimum"], controller_id)
                            })
                            .ok_or(Failure::GrammarRejected)?;
                        let explicit_maximum = decision.get("maximum").and_then(|maximum| {
                            integer_value(maximum)
                                .or_else(|| self.numeric_expression(maximum, controller_id))
                        });
                        let maximum = match explicit_maximum {
                            Some(maximum) => maximum,
                            None if id == "xValue"
                                || id == casting_cost::ADDITIONAL_COST_REPETITIONS_DECISION =>
                            {
                                resolve_budget(controller_id, Some(card))
                                    .map_err(Failure::Dependency)?
                                    as i32
                            }
                            None => (MAX_DECLARATION_OPTIONS - 1) as i32,
                        };
                        let mut next = Vec::new();
                        for assignment in &assignments {
                            for value in minimum..=maximum {
                                let mut expanded = assignment.clone();
                                expanded.decisions.insert(id.clone(), Value::from(value));
                                next.push(expanded);
                                if next.len() >= MAX_DECLARATION_OPTIONS {
                                    break;
                                }
                            }
                            if next.len() >= MAX_DECLARATION_OPTIONS {
                                break;
                            }
                        }
                        assignments = next;
                    }
                    Some("chooseModes") => {
                        let mut next = Vec::new();
                        for assignment in &assignments {
                            let minimum = usize::try_from(
                                self.numeric_expression_with_source_and_decisions(
                                    &decision["minimum"],
                                    controller_id,
                                    None,
                                    &assignment.decisions,
                                )
                                .ok_or(Failure::GrammarRejected)?,
                            )
                            .ok()
                            .ok_or(Failure::GrammarRejected)?;
                            let maximum = usize::try_from(
                                self.numeric_expression_with_source_and_decisions(
                                    &decision["maximum"],
                                    controller_id,
                                    None,
                                    &assignment.decisions,
                                )
                                .ok_or(Failure::GrammarRejected)?,
                            )
                            .ok()
                            .ok_or(Failure::GrammarRejected)?;
                            if maximum < minimum {
                                return Err(Failure::GrammarRejected);
                            }
                            let selections = mode_selections(
                                decision["options"]
                                    .as_array()
                                    .ok_or(Failure::GrammarRejected)?,
                                minimum,
                                maximum,
                                decision["allowRepeated"].as_bool().unwrap_or(false),
                            );
                            for selection in &selections {
                                let mut expanded = assignment.clone();
                                expanded.decisions.insert(id.clone(), selection.clone());
                                next.push(expanded);
                                if next.len() >= MAX_DECLARATION_OPTIONS {
                                    break;
                                }
                            }
                            next.extend(keyword_programs::entwined_mode_declarations(
                                card,
                                decision,
                                &id,
                                assignment,
                                &selections,
                            ));
                            if next.len() >= MAX_DECLARATION_OPTIONS {
                                break;
                            }
                        }
                        assignments = next;
                    }
                    Some("chooseOption") => {
                        let mut next = Vec::new();
                        for assignment in &assignments {
                            for option in decision["options"]
                                .as_array()
                                .ok_or(Failure::GrammarRejected)?
                            {
                                let mut expanded = assignment.clone();
                                expanded.decisions.insert(id.clone(), option.clone());
                                next.push(expanded);
                                if next.len() >= MAX_DECLARATION_OPTIONS {
                                    break;
                                }
                            }
                            if next.len() >= MAX_DECLARATION_OPTIONS {
                                break;
                            }
                        }
                        assignments = next;
                    }
                    Some("chooseTargets" | "chooseObjects") => {
                        let is_target_choice = value_kind(decision) == Some("chooseTargets");
                        let mut next = Vec::new();
                        for assignment in assignments {
                            let candidates = self
                                .selection_candidates_with_decisions(
                                    controller_id,
                                    &decision["candidates"],
                                    &assignment.decisions,
                                    is_target_choice,
                                )
                                .ok_or(Failure::GrammarRejected)?;
                            let (minimum_value, maximum_value) = if is_target_choice {
                                (
                                    self.numeric_expression_with_source_and_decisions(
                                        &decision["minimum"],
                                        controller_id,
                                        None,
                                        &assignment.decisions,
                                    )
                                    .ok_or(Failure::GrammarRejected)?,
                                    self.numeric_expression_with_source_and_decisions(
                                        &decision["maximum"],
                                        controller_id,
                                        None,
                                        &assignment.decisions,
                                    )
                                    .ok_or(Failure::GrammarRejected)?,
                                )
                            } else {
                                let quantity = chosen_object_costs::declared_chosen_quantity(
                                    &decision["quantity"],
                                    &assignment.decisions,
                                )
                                .ok_or(Failure::GrammarRejected)?;
                                (quantity, quantity)
                            };
                            let minimum = usize::try_from(minimum_value)
                                .ok()
                                .ok_or(Failure::GrammarRejected)?;
                            let maximum = usize::try_from(maximum_value)
                                .ok()
                                .ok_or(Failure::GrammarRejected)?
                                .min(MAX_DECLARATION_OPTIONS);
                            let is_active = decision.get("condition").is_none_or(|condition| {
                                self.condition_value(
                                    condition,
                                    controller_id,
                                    &assignment.decisions,
                                )
                            });
                            if !is_active {
                                next.push(assignment);
                                continue;
                            }
                            if maximum < minimum {
                                continue;
                            }
                            for count in minimum..=maximum.min(candidates.len()) {
                                for selection in Self::target_selections(
                                    &candidates,
                                    count,
                                    MAX_DECLARATION_OPTIONS.saturating_sub(next.len()),
                                )
                                .into_iter()
                                .filter(|selection| {
                                    decision
                                        .get("selectionConstraint")
                                        .is_none_or(|constraint| {
                                            self.target_selection_satisfies_constraint(
                                                selection,
                                                constraint,
                                                &assignment,
                                            )
                                        })
                                }) {
                                    let mut expanded = assignment.clone();
                                    expanded.decisions.insert(
                                        id.clone(),
                                        Value::Array(
                                            selection
                                                .iter()
                                                .map(|target| {
                                                    serde_json::to_value(target)
                                                        .unwrap_or(Value::Null)
                                                })
                                                .collect(),
                                        ),
                                    );
                                    for (target_index, target) in selection.into_iter().enumerate()
                                    {
                                        let target_id = if count == 1 {
                                            id.clone()
                                        } else {
                                            format!("{id}:{target_index}")
                                        };
                                        expanded.targets.insert(target_id.clone(), target);
                                        if is_target_choice {
                                            expanded.target_order.push(target_id);
                                        }
                                    }
                                    next.push(expanded);
                                    if next.len() >= MAX_DECLARATION_OPTIONS {
                                        break;
                                    }
                                }
                                if next.len() >= MAX_DECLARATION_OPTIONS {
                                    break;
                                }
                            }
                            if next.len() >= MAX_DECLARATION_OPTIONS {
                                break;
                            }
                        }
                        assignments = next;
                    }
                    Some("divideQuantityAmongTargets") => {
                        let target_decision_id = decision["targetsDecisionId"]
                            .as_str()
                            .ok_or(Failure::GrammarRejected)?;
                        let minimum = integer_value(&decision["minimumPerTarget"])
                            .ok_or(Failure::GrammarRejected)?;
                        let mut next = Vec::new();
                        for assignment in assignments {
                            let target_count = assignment
                                .decisions
                                .get(target_decision_id)
                                .ok_or(Failure::GrammarRejected)?
                                .as_array()
                                .ok_or(Failure::GrammarRejected)?
                                .len();
                            let quantity = self
                                .numeric_expression_with_source_and_decisions(
                                    &decision["quantity"],
                                    controller_id,
                                    None,
                                    &assignment.decisions,
                                )
                                .ok_or(Failure::GrammarRejected)?;
                            for division in positive_integer_compositions(
                                quantity,
                                target_count,
                                minimum,
                                MAX_DECLARATION_OPTIONS.saturating_sub(next.len()),
                            ) {
                                let mut expanded = assignment.clone();
                                expanded.decisions.insert(
                                    id.clone(),
                                    Value::Array(division.into_iter().map(Value::from).collect()),
                                );
                                next.push(expanded);
                            }
                            if next.len() >= MAX_DECLARATION_OPTIONS {
                                break;
                            }
                        }
                        assignments = next;
                    }
                    _ => return Err(Failure::GrammarRejected),
                }
            }
        }
        for (rule_index, cost) in
            card.printed_rules()
                .iter()
                .enumerate()
                .filter_map(|(index, rule)| {
                    (value_kind(rule) == Some("keywordAbility")
                        && escalate_ability_supported(&rule["ability"]))
                    .then_some((index, &rule["ability"]["cost"]))
                })
        {
            let mut expanded = Vec::new();
            for assignment in assignments {
                let payment_count = escalate_payment_count(&assignment.decisions);
                let mut payment_options = vec![assignment];
                for payment_index in 0..payment_count {
                    payment_options = self
                        .declarations_for_keyword_cost(
                            payment_options,
                            cost,
                            controller_id,
                            &format!("escalateCost:{rule_index}:{payment_index}"),
                        )
                        .ok_or(Failure::GrammarRejected)?;
                }
                payment_options.retain(|candidate| {
                    let selected = (0..payment_count)
                        .filter_map(|payment_index| {
                            candidate
                                .targets
                                .get(&format!("escalateCost:{rule_index}:{payment_index}"))
                        })
                        .collect::<Vec<_>>();
                    selected
                        .iter()
                        .enumerate()
                        .all(|(index, target)| !selected[..index].contains(target))
                });
                let remaining = MAX_DECLARATION_OPTIONS.saturating_sub(expanded.len());
                expanded.extend(payment_options.into_iter().take(remaining));
                if expanded.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            assignments = expanded;
        }
        assignments.retain(|assignment| {
            self.declared_x_is_legal_for_selected_casting_cost(
                card,
                controller_id,
                &assignment.decisions,
            ) && assignment.target_order.iter().all(|target_id| {
                let Some(target) = assignment.targets.get(target_id) else {
                    return false;
                };
                match target {
                    TargetRef::Permanent { instance_id } => self
                        .permanent_position(instance_id)
                        .map(|(player_index, card_index)| {
                            let permanent =
                                &self.state.players[player_index].battlefield[card_index];
                            !self.permanent_is_protected_from_card(permanent, card)
                                && !self.static_targeting_prohibited(
                                    permanent,
                                    controller_id,
                                    card,
                                    true,
                                )
                                && !(permanent.controller != controller_id
                                    && self.permanent_has_hexproof_from_own_colors_against(
                                        permanent, card,
                                    ))
                                && !(permanent.controller != controller_id
                                    && self.permanent_has_keyword(
                                        permanent,
                                        "protectionFromOpponents",
                                    ))
                                && (permanent.controller == controller_id
                                    || !self.temporary_hexproof_from_card_for_permanent(
                                        permanent, card,
                                    ))
                        })
                        .unwrap_or(true),
                    TargetRef::Player { player_id } => {
                        player_id == controller_id
                            || !self.temporary_hexproof_from_card_for_player(player_id, card)
                    }
                    TargetRef::Card { .. } | TargetRef::StackObject { .. } => true,
                }
            })
        });
        for assignment in &mut assignments {
            self.capture_declared_target_incarnations(assignment)
                .map_err(Failure::Capture)?;
        }
        let elapsed = started.elapsed();
        if elapsed >= Duration::from_millis(250) {
            eprintln!(
                "[engine-slow] declarations elapsedMs={} card={:?} controller={} count={}",
                elapsed.as_millis(),
                card.name,
                controller_id,
                assignments.len(),
            );
        }
        Ok(assignments)
    }

    fn declarations_for_activated_rule(
        &self,
        rule: &Value,
        controller_id: &str,
        source_instance_id: &str,
    ) -> Option<Vec<CastingDeclaration>> {
        declaration_result::legacy_declarations(
            self.try_declarations_for_activated_rule_with_budget(
                rule,
                controller_id,
                source_instance_id,
                &mut |controller, spending| {
                    Ok::<_, std::convert::Infallible>(
                        self.maximum_potential_mana(controller, spending),
                    )
                },
            ),
        )
    }

    fn try_declarations_for_activated_rule_with_budget<E, B>(
        &self,
        rule: &Value,
        controller_id: &str,
        source_instance_id: &str,
        resolve_budget: &mut B,
    ) -> Result<Option<Vec<CastingDeclaration>>, declaration_result::DeclarationDependencyFailure<E>>
    where
        B: FnMut(&str, Option<&CardDefinition>) -> Result<usize, E>,
    {
        declaration_result::finish(self.read_activated_declarations_with_budget(
            rule,
            controller_id,
            source_instance_id,
            resolve_budget,
        ))
    }

    fn read_activated_declarations_with_budget<E, B>(
        &self,
        rule: &Value,
        controller_id: &str,
        source_instance_id: &str,
        resolve_budget: &mut B,
    ) -> Result<Vec<CastingDeclaration>, declaration_result::DeclarationReadFailure<E>>
    where
        B: FnMut(&str, Option<&CardDefinition>) -> Result<usize, E>,
    {
        use declaration_result::DeclarationReadFailure as Failure;

        fn bind_source_counts(value: &mut Value, source: &CardInstance) {
            if value_kind(value) == Some("countCounters")
                && matches!(value_kind(&value["object"]), Some("self" | "abilitySource"))
            {
                let count = value["counter"]
                    .as_str()
                    .and_then(|counter| source.counters.get(counter))
                    .copied()
                    .unwrap_or(0);
                *value = Value::from(count);
                return;
            }
            match value {
                Value::Array(values) => {
                    for value in values {
                        bind_source_counts(value, source);
                    }
                }
                Value::Object(values) => {
                    for value in values.values_mut() {
                        bind_source_counts(value, source);
                    }
                }
                _ => {}
            }
        }

        let mut declaration_rule = json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "effects": rule["effects"].clone(),
        });
        if let Some(declaration) = rule.get("declaration") {
            declaration_rule["declaration"] = declaration.clone();
        }
        // `another`: a declared choice that excludes the source names the
        // source object before enumeration, so no legal option is crowded
        // out by the declaration budget (CR 109.4 source identity).
        for decision in declaration_rule
            .get_mut("declaration")
            .and_then(|declaration| declaration.get_mut("decisions"))
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if decision["candidates"]["excludeSource"].as_bool() == Some(true) {
                decision["candidates"]["sourceInstanceId"] = json!(source_instance_id);
            }
        }
        let source = self
            .permanent_position(source_instance_id)
            .map(|(player_index, card_index)| {
                self.state.players[player_index].battlefield[card_index].clone()
            })
            .or_else(|| self.card_outside_battlefield(source_instance_id).cloned());
        if let Some(source) = source.as_ref()
            && let Some(declaration) = declaration_rule.get_mut("declaration")
        {
            bind_source_counts(declaration, source);
            for decision in declaration
                .get_mut("decisions")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                if let Some(candidates) = decision.get_mut("candidates") {
                    let _ = self.bind_source_candidates(candidates, source);
                }
            }
        }
        let mut definition = source
            .as_ref()
            .map(|card| card.definition.clone())
            .unwrap_or(CardDefinition {
                id: "activated-declaration".to_string(),
                name: "Activated declaration".to_string(),
                type_line: "Instant".to_string(),
                is_commander: false,
                is_token: false,
                is_game_piece: false,
                is_sideboard: false,
                mana_cost: String::new(),
                power: None,
                toughness: None,
                rules: Vec::new(),
            });
        definition.mana_cost.clear();
        definition.set_printed_rules(vec![declaration_rule]);
        // A `{T}` cost taps the source, so another tap cost of the same
        // activation (`Tap an untapped Ally you control`) cannot name it.
        let taps_source = rule["costs"].as_array().into_iter().flatten().any(|cost| {
            value_kind(cost) == Some("tap")
                && matches!(value_kind(&cost["object"]), Some("self" | "abilitySource"))
        });
        let tap_cost_target_ids = rule["costs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|cost| {
                taps_source
                    && value_kind(cost) == Some("tap")
                    && value_kind(&cost["object"]) == Some("chosenTarget")
            })
            .filter_map(|cost| cost["object"]["id"].as_str());
        let excluded_target_ids = rule["declaration"]["decisions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|decision| decision["candidates"]["excludeSource"].as_bool() == Some(true))
            .filter_map(|decision| decision["id"].as_str())
            .chain(tap_cost_target_ids)
            .collect::<Vec<_>>();
        let mut declarations = self.read_card_declarations_with_budget(
            &definition,
            controller_id,
            None,
            resolve_budget,
        )?;
        let has_explicit_x_declaration = rule["declaration"]["decisions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|decision| {
                decision["id"].as_str() == Some("xValue")
                    && value_kind(decision) == Some("chooseNumber")
            });
        if let Some(fixed_x_value) = rule
            .get("activationXValue")
            .and_then(|expression| {
                self.numeric_expression_with_source(expression, controller_id, source.as_ref())
            })
            .filter(|value| *value >= 0)
        {
            for declaration in &mut declarations {
                declaration
                    .decisions
                    .insert("xValue".to_string(), Value::from(fixed_x_value));
            }
        } else if !has_explicit_x_declaration
            && (rule["costs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|cost| value_kind(cost) == Some("payMana"))
                .filter_map(|cost| cost["manaCost"].as_str())
                .any(|mana_cost| mana_cost.contains("{X}"))
                || rule["costs"].as_array().into_iter().flatten().any(|cost| {
                    value_kind(cost) == Some("payWaterbend")
                        && value_kind(&cost["amount"]) == Some("decisionResult")
                }))
        {
            let maximum = resolve_budget(controller_id, None).map_err(Failure::Dependency)?;
            declarations = declarations
                .into_iter()
                .flat_map(|declaration| {
                    (1..=maximum).map(move |x_value| {
                        let mut expanded = declaration.clone();
                        expanded
                            .decisions
                            .insert("xValue".to_string(), Value::from(x_value));
                        expanded
                    })
                })
                .collect();
        }
        if let Some(source) = source.as_ref() {
            for cost in rule["costs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|cost| {
                    value_kind(cost) == Some("removeCounters")
                        && value_kind(&cost["counter"]) == Some("decisionResult")
                })
            {
                let decision_id = cost["counter"]["decisionId"]
                    .as_str()
                    .ok_or(Failure::GrammarRejected)?;
                let count = integer_value(&cost["count"]).ok_or(Failure::GrammarRejected)?;
                let counter_names = source
                    .counters
                    .iter()
                    .filter(|(_, available)| **available >= count)
                    .map(|(counter, _)| counter.clone())
                    .collect::<Vec<_>>();
                declarations = declarations
                    .into_iter()
                    .flat_map(|declaration| {
                        counter_names.iter().map(move |counter| {
                            let mut expanded = declaration.clone();
                            expanded
                                .decisions
                                .insert(decision_id.to_string(), Value::String(counter.clone()));
                            expanded
                        })
                    })
                    .take(MAX_DECLARATION_OPTIONS)
                    .collect();
            }
        }
        declarations = self.expand_total_power_tap_declarations(
            rule,
            controller_id,
            source_instance_id,
            declarations,
        );
        declarations.retain(|declaration| {
            // A multi-object choice keys each object as `id:index`.
            let excludes_source = excluded_target_ids.iter().all(|target_id| {
                !declaration.targets.iter().any(|(id, target)| {
                    (id == target_id || id.starts_with(&format!("{target_id}:")))
                        && matches!(
                            target,
                            TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id }
                                if instance_id == source_instance_id
                        )
                })
            });
            excludes_source
                && target_legality::declaration_respects_distinct_targets(
                    rule,
                    &declaration.targets,
                )
        });
        let declarations =
            self.retain_unchosen_activated_modes(rule, source_instance_id, declarations);
        Ok(declarations)
    }

    fn declarations_for_triggered_rule(
        &self,
        rule: &Value,
        controller_id: &str,
        source: &CardInstance,
        trigger_decisions: &BTreeMap<String, Value>,
    ) -> Result<Option<Vec<CastingDeclaration>>, EngineError> {
        let mut declaration_rule = json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "effects": rule["effects"].clone(),
        });
        if let Some(declaration) = rule.get("declaration") {
            declaration_rule["declaration"] = declaration.clone();
        }
        if let Some(distinct) = rule.get("distinctTargets") {
            declaration_rule["distinctTargets"] = distinct.clone();
        }
        if let Some(decisions) = declaration_rule["declaration"]["decisions"].as_array_mut() {
            for decision in decisions {
                let excludes_attached_permanent = value_kind(&decision["candidates"]["exclude"])
                    == Some("attachedPermanent")
                    && value_kind(&decision["candidates"]["exclude"]["attachment"]) == Some("self");
                if excludes_attached_permanent {
                    let Some(attached_id) = source.attached_to.as_ref() else {
                        return Ok(None);
                    };
                    decision["candidates"]["excludeInstanceId"] =
                        Value::String(attached_id.clone());
                    let Some(candidates) = decision["candidates"].as_object_mut() else {
                        return Ok(None);
                    };
                    candidates.remove("exclude");
                }
                if self
                    .bind_source_candidates(&mut decision["candidates"], source)
                    .is_none()
                {
                    return Ok(None);
                }
                // `another`/`other`: the triggered ability's source is not a
                // candidate (CR 109.4), as for an activated ability.
                if decision["candidates"]["excludeSource"].as_bool() == Some(true) {
                    decision["candidates"]["sourceInstanceId"] = json!(source.instance_id);
                }
                // `that player controls` / `defending player controls`: the
                // player the trigger's event recorded (CR 603.2).
                if value_kind(&decision["candidates"]["controller"]) == Some("triggeringPlayer") {
                    let Some(player) = trigger_decisions
                        .get("triggeringPlayerId")
                        .and_then(Value::as_str)
                    else {
                        return Ok(None);
                    };
                    decision["candidates"]["resolvedControllerIds"] = json!([player]);
                }
                if card_selection::resolve_triggering_zone_owner(
                    &mut decision["candidates"],
                    trigger_decisions,
                )
                .is_none()
                {
                    return Ok(None);
                }
            }
        }
        let mut definition = source.definition.clone();
        definition.mana_cost.clear();
        definition.set_printed_rules(vec![declaration_rule]);
        mana_discovery_session::ManaDiscoverySession::new(self)
            .declarations_for_card(&definition, controller_id)
    }

    fn cast_without_paying_actions(
        &self,
        player_index: usize,
        cards: &[CardInstance],
        context: &str,
    ) -> Result<Vec<LegalAction>, EngineError> {
        self.cast_without_paying_actions_from_zone(player_index, cards, context, "exile")
    }

    fn cast_without_paying_actions_from_zone(
        &self,
        player_index: usize,
        cards: &[CardInstance],
        context: &str,
        source_zone: &str,
    ) -> Result<Vec<LegalAction>, EngineError> {
        self.cast_actions_from_zone(player_index, cards, context, source_zone, false)
    }

    fn cast_actions_from_zone(
        &self,
        player_index: usize,
        cards: &[CardInstance],
        context: &str,
        source_zone: &str,
        normal_costs_apply: bool,
    ) -> Result<Vec<LegalAction>, EngineError> {
        let player_id = self.state.players[player_index].id.clone();
        let session = mana_discovery_session::ManaDiscoverySession::new(self);
        let mut actions = Vec::new();
        for card in cards.iter().filter(|card| !is_land(&card.definition)) {
            if (is_instant(&card.definition) || is_sorcery(&card.definition))
                && !self.card_is_executable_spell(&card.definition)
            {
                continue;
            }
            if !self.spell_cast_legality_allows(&player_id, card, source_zone) {
                continue;
            }
            let Some(declarations) =
                session.declarations_for_card_source(&card.definition, &player_id, Some(card))?
            else {
                continue;
            };
            for (declaration_index, mut declaration) in declarations.into_iter().enumerate() {
                if !normal_costs_apply {
                    if declaration
                        .decisions
                        .get("xValue")
                        .and_then(Value::as_i64)
                        .is_some_and(|value| value != 0)
                    {
                        continue;
                    }
                    declaration
                        .decisions
                        .insert("xValue".to_string(), Value::from(0));
                }
                if !self.prepare_resolution_cast_declaration(
                    card,
                    &player_id,
                    source_zone,
                    &mut declaration.decisions,
                ) {
                    continue;
                }
                if source_zone == "hand"
                    && declaration.targets.values().any(|target| {
                        matches!(
                            target,
                            TargetRef::Card { instance_id }
                                if instance_id == &card.instance_id
                        )
                    })
                {
                    continue;
                }
                declaration.decisions.insert(
                    "castSourceZone".to_string(),
                    Value::String(source_zone.to_string()),
                );
                let life_cost = self.casting_additional_life_cost(
                    &card.definition,
                    &player_id,
                    &declaration.decisions,
                );
                if self.state.players[player_index].life < life_cost {
                    continue;
                }
                let mut mana_costs = if normal_costs_apply {
                    self.checked_casting_mana_costs(
                        &card.definition,
                        &player_id,
                        &declaration.decisions,
                        Some(card),
                    )?
                } else {
                    self.checked_casting_mana_costs_for_base_components(
                        &card.definition,
                        &player_id,
                        &declaration.decisions,
                        Some(card),
                        Vec::new(),
                        self.resolution_cast_command_tax(card, source_zone),
                        0,
                    )?
                };
                let mut reserved = Self::casting_reserved_permanents(&declaration.decisions);
                let waterbend_amount = self
                    .casting_waterbend_amount(&card.definition, &declaration.decisions)
                    .max(0) as usize;
                let waterbend_sources = self.state.players[player_index]
                    .battlefield
                    .iter()
                    .filter(|permanent| {
                        !permanent.tapped
                            && !reserved.contains(&permanent.instance_id)
                            && (has_card_type(&permanent.definition, "Artifact")
                                || has_card_type(&permanent.definition, "Creature"))
                    })
                    .take(waterbend_amount)
                    .map(|permanent| permanent.instance_id.clone())
                    .collect::<Vec<_>>();
                reserved.extend(waterbend_sources.iter().cloned());
                let remaining_waterbend = waterbend_amount.saturating_sub(waterbend_sources.len());
                if remaining_waterbend > 0 {
                    mana_costs.push(format!("{{{remaining_waterbend}}}"));
                }
                let improvise_count = declaration
                    .decisions
                    .get("improviseCount")
                    .and_then(Value::as_u64)
                    .and_then(|count| usize::try_from(count).ok())
                    .unwrap_or(0);
                let Some((mana_costs, improvise_sources)) = session
                    .improvise_reduction_for_mana_costs(
                        player_index,
                        &mana_costs,
                        &reserved,
                        Some(&card.definition),
                        improvise_count,
                    )?
                else {
                    continue;
                };
                reserved.extend(improvise_sources.iter().cloned());
                let convoke_count = declaration
                    .decisions
                    .get("convokeCount")
                    .and_then(Value::as_u64)
                    .and_then(|count| usize::try_from(count).ok())
                    .unwrap_or(0);
                let Some((payment, convoke_sources)) = session.convoke_payment_for_mana_costs(
                    player_index,
                    &mana_costs,
                    &reserved,
                    Some(&card.definition),
                    Some(source_zone),
                    convoke_count,
                )?
                else {
                    continue;
                };
                let mut decisions = declaration.decisions;
                decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                if !convoke_sources.is_empty() {
                    decisions.insert("convokeSources".to_string(), json!(convoke_sources));
                }
                if !improvise_sources.is_empty() {
                    decisions.insert("improviseSources".to_string(), json!(improvise_sources));
                }
                if !payment.pool_indices.is_empty() {
                    decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                }
                if life_cost > 0 {
                    decisions.insert("castingLifePayment".to_string(), Value::from(life_cost));
                }
                if !normal_costs_apply {
                    decisions.insert("withoutPayingManaCost".to_string(), Value::Bool(true));
                    decisions.insert("xValue".to_string(), Value::from(0));
                }
                if context == "paradigm" {
                    decisions.insert("paradigmCopy".to_string(), Value::Bool(true));
                } else {
                    decisions.insert("castDuringResolution".to_string(), Value::Bool(true));
                }
                let mut payment_sources = payment
                    .activations
                    .iter()
                    .map(|activation| activation.source_id.clone())
                    .collect::<Vec<_>>();
                payment_sources.extend(waterbend_sources);
                payment_sources.extend(improvise_sources);
                payment_sources.extend(convoke_sources);
                actions.push(LegalAction {
                    id: format!("cast:{context}:{}:{declaration_index}", card.instance_id),
                    kind: ActionKind::CastSpell,
                    player_id: player_id.clone(),
                    label: if normal_costs_apply {
                        format!("Cast {}", card.definition.name)
                    } else {
                        format!("Cast {} without paying its mana cost", card.definition.name)
                    },
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources,
                    decisions,
                    targets: declaration.targets,
                    target_order: declaration.target_order,
                    attacker_id: None,
                    blocker_id: None,
                });
            }
        }
        Ok(actions)
    }

    fn card_is_executable_spell(&self, card: &CardDefinition) -> bool {
        let spell_rules = card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
            .collect::<Vec<_>>();
        !spell_rules.is_empty() && spell_rules.into_iter().all(spell_rule_supported)
    }

    fn arcade_gannon_source_for_card(
        &self,
        player_id: &str,
        card: &CardInstance,
    ) -> Option<String> {
        let active_player_id = &self.state.players[self.state.active_player].id;
        if active_player_id != player_id
            || !(has_card_type(&card.definition, "Artifact")
                || type_line_contains(&card.definition.type_line, "Human"))
        {
            return None;
        }
        self.state.players.iter().find_map(|player| {
            player
                .battlefield
                .iter()
                .filter(|source| source.controller == player_id)
                .filter(|source| {
                    self.effective_rules(&source).iter().any(|rule| {
                        battlefield_static_rule_supported(rule)
                            && rule["modifiers"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .any(|modifier| {
                                    value_kind(modifier) == Some("arcadeGraveyardCasting")
                                })
                    })
                })
                .filter(|source| {
                    source.counters.get("quest").copied().unwrap_or(0)
                        >= mana_value(&card.definition)
                })
                .find(|source| {
                    !self.state.events.iter().any(|event| {
                        event.turn_number == self.state.turn_number
                            && event.kind == "spellCast"
                            && event.player_id.as_deref() == Some(player_id)
                            && event.detail["decisions"]["arcadeGannonSource"].as_str()
                                == Some(source.instance_id.as_str())
                    })
                })
                .map(|source| source.instance_id.clone())
        })
    }

    fn try_legal_priority_actions(
        &self,
        player_index: usize,
    ) -> Result<Vec<LegalAction>, EngineError> {
        self.state
            .players
            .get(player_index)
            .ok_or_else(|| EngineError::new("invalid legal-action player index"))?;
        let session = mana_discovery_session::ManaDiscoverySession::new(self);
        let started = Instant::now();
        let player = &self.state.players[player_index];
        let mut actions = Vec::new();
        let mut card_sources = player
            .hand
            .iter()
            .map(|card| (card, "hand"))
            .collect::<Vec<_>>();
        let mut seen_sources = player
            .hand
            .iter()
            .map(|card| card.instance_id.clone())
            .collect::<BTreeSet<_>>();
        let was_discarded_this_turn = |card: &CardInstance| {
            self.state.events.iter().any(|event| {
                event.turn_number == self.state.turn_number
                    && event.kind == "cardDiscarded"
                    && event.player_id.as_deref() == Some(player.id.as_str())
                    && event.card_instance_id.as_deref() == Some(card.instance_id.as_str())
            })
        };
        let has_mayhem = |card: &CardInstance| mayhem_ability(&card.definition).is_some();
        // One enumeration of casting sources (casting_permission_modes.rs):
        // each candidate is admitted by its route, from the zone it is in.
        let permission_named = self
            .state
            .permissions
            .iter()
            .filter_map(|permission| permission["cardInstanceId"].as_str())
            .filter_map(|instance_id| {
                let zone = self.card_outside_battlefield_zone(instance_id)?;
                Some((self.card_outside_battlefield(instance_id)?, zone))
            });
        let candidates = player
            .command_zone
            .iter()
            .map(|card| (card, "commandZone"))
            .chain(player.graveyard.iter().map(|card| (card, "graveyard")))
            .chain(player.exile.iter().map(|card| (card, "exile")))
            .chain(player.library.last().map(|card| (card, "library")))
            .chain(permission_named)
            .collect::<Vec<_>>();
        for (card, zone) in candidates {
            if !seen_sources.contains(&card.instance_id)
                && self.casting_route(player, card, zone, false).is_some()
            {
                seen_sources.insert(card.instance_id.clone());
                card_sources.push((card, zone));
            }
        }
        let active_main = player_index == self.state.active_player
            && matches!(
                self.state.step,
                GameStep::PrecombatMain | GameStep::PostcombatMain
            );
        if active_main
            && self.state.stack.is_empty()
            && !self.state.events.iter().any(|event| {
                event.kind == "companionMovedToHand"
                    && event.player_id.as_deref() == Some(player.id.as_str())
            })
        {
            for card in player.sideboard.iter().filter(|card| {
                card.flags
                    .get("companionEligible")
                    .copied()
                    .unwrap_or(false)
            }) {
                let Some(ability) = companion_ability(&card.definition) else {
                    continue;
                };
                let Some(mana_cost) = ability["acquisitionCost"]["manaCost"].as_str() else {
                    continue;
                };
                let Some(payment) = session.payment_for_mana_costs(
                    player_index,
                    &[mana_cost.to_string()],
                    &BTreeSet::new(),
                    None,
                )?
                else {
                    continue;
                };
                let mut decisions = BTreeMap::from([
                    ("companionToHand".to_string(), Value::Bool(true)),
                    ("manaPayment".to_string(), mana_payment_decision(&payment)),
                ]);
                if !payment.pool_indices.is_empty() {
                    decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                }
                actions.push(LegalAction {
                    id: format!("companionToHand:{}", card.instance_id),
                    kind: ActionKind::ActivateAbility,
                    player_id: player.id.clone(),
                    label: format!("Put {} into your hand", card.definition.name),
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources: payment
                        .activations
                        .iter()
                        .map(|activation| activation.source_id.clone())
                        .collect(),
                    decisions,
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                });
            }
        }
        let land_plays_used = i32::try_from(
            self.state
                .events
                .iter()
                .filter(|event| {
                    event.turn_number == self.state.turn_number
                        && event.kind == "landPlayed"
                        && event.player_id.as_deref() == Some(player.id.as_str())
                })
                .count(),
        )
        .unwrap_or(i32::MAX);
        let land_play_limit = 1_i32.saturating_add(self.additional_land_play_count(&player.id));
        if active_main
            && self.state.stack.is_empty()
            && land_plays_used < land_play_limit
            && !self.player_action_prohibited(&player.id, "playLand")
        {
            let land_sources = card_sources.iter().flat_map(|(card, source_zone)| {
                let faces = split_face_definitions(&card.definition);
                if faces.is_empty() {
                    return is_land(&card.definition)
                        .then(|| vec![((*card).clone(), *source_zone, None)])
                        .unwrap_or_default();
                }
                faces
                    .into_iter()
                    .enumerate()
                    .filter(|(_, definition)| is_land(definition))
                    .map(|(face_index, definition)| {
                        let mut land_card = (*card).clone();
                        land_card.definition = definition;
                        (land_card, *source_zone, Some(face_index))
                    })
                    .collect::<Vec<_>>()
            });
            for (card, source_zone, face_index) in land_sources {
                // A land play is not a cast, but its entry can still be
                // prohibited for a creature card in its original source zone.
                if self
                    .battlefield_entry_admission_for_id(&card.instance_id, source_zone)
                    .is_prohibited()
                {
                    continue;
                }
                let mut decisions = BTreeMap::new();
                decisions.insert(
                    "castSourceZone".to_string(),
                    Value::String(source_zone.to_string()),
                );
                if source_zone == "graveyard" && has_mayhem(&card) && was_discarded_this_turn(&card)
                {
                    decisions.insert("useMayhem".to_string(), Value::Bool(true));
                }
                if let Some(face_index) = face_index {
                    decisions.insert("splitFaceIndex".to_string(), Value::from(face_index));
                }
                let action_id = face_index.map_or_else(
                    || format!("play:{source_zone}:{}", card.instance_id),
                    |index| format!("play:{source_zone}:{}:{index}", card.instance_id),
                );
                actions.push(LegalAction {
                    id: action_id,
                    kind: ActionKind::PlayLand,
                    player_id: player.id.clone(),
                    label: format!("Play {} as land", card.definition.name),
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources: Vec::new(),
                    decisions,
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                });
            }
        }

        let casting_sources = card_sources
            .iter()
            .flat_map(|(card, source_zone)| {
                let split_faces = split_face_definitions(&card.definition);
                if split_faces.is_empty() {
                    let casting_card = (*card).clone();
                    return vec![(casting_card, *source_zone, None, false)];
                }
                let mut sources = split_faces
                    .into_iter()
                    .enumerate()
                    .map(|(face_index, definition)| {
                        let mut casting_card = (*card).clone();
                        casting_card.definition = definition;
                        (casting_card, *source_zone, Some(face_index), false)
                    })
                    .collect::<Vec<_>>();
                if *source_zone == "hand"
                    && let Some(definition) = fused_split_definition(&card.definition)
                {
                    let mut casting_card = (*card).clone();
                    casting_card.definition = definition;
                    sources.push((casting_card, *source_zone, None, true));
                }
                sources
            })
            // CR 716.3a, 601.3e: an Adventure is admitted on its own characteristics.
            .chain(
                self.adventure_casting_sources(player)
                    .into_iter()
                    .map(|(card, source_zone)| (card, source_zone, None, false)),
            )
            // CR 702.146a, 712.8c: a disturb card on its back face.
            .chain(
                self.disturb_casting_sources(player)
                    .into_iter()
                    .map(|(card, source_zone)| (card, source_zone, None, false)),
            )
            .collect::<Vec<_>>();

        for (card, source_zone, split_face_index, fused) in casting_sources
            .iter()
            .filter(|(card, _, _, _)| !is_land(&card.definition))
        {
            if !self.spell_cast_legality_allows(&player.id, card, source_zone) {
                continue;
            }
            // The permission behind this cast, evaluated on the characteristics
            // being cast. An Adventure never uses its own exile permission
            // (CR 716.3d), which admits only the creature.
            let permission = self.state.permissions.iter().find(|permission| {
                permission["cardInstanceId"].as_str() == Some(card.instance_id.as_str())
                    && !(adventure::casting_as_adventure(card)
                        && value_kind(permission) == Some("adventureCastPermission"))
                    && self.card_permission_in_scope(permission, &player.id, Some(&card.definition))
            });
            let plotted_permission = permission
                .filter(|permission| value_kind(permission) == Some("plottedCardPermission"));
            let foretold_permission = permission
                .filter(|permission| value_kind(permission) == Some("foretoldCardPermission"));
            let miracle_permission =
                permission.filter(|permission| value_kind(permission) == Some("miraclePermission"));
            if plotted_permission
                .or(foretold_permission)
                .is_some_and(|permission| {
                    permission["exiledTurn"]
                        .as_u64()
                        .or_else(|| permission["plottedTurn"].as_u64())
                        .is_some_and(|turn| turn >= u64::from(self.state.turn_number))
                })
            {
                continue;
            }
            let unconditional_instant_timing = plotted_permission.is_none()
                && (is_instant(&card.definition)
                    || has_keyword(&card.definition, "flash")
                    || self.player_casts_with_flash(&player.id)
                    || self.card_casts_with_static_flash(
                        &player.id,
                        &card.definition,
                        source_zone,
                    ));
            let commander_conditional_flash = plotted_permission.is_none()
                && has_keyword(&card.definition, "flashIfTargetsCommander");
            let timing_cost = (plotted_permission.is_none() && !unconditional_instant_timing)
                .then(|| self.printed_self_flash_cost(&player.id, &card.definition, source_zone))
                .flatten();
            let instant_timing = unconditional_instant_timing
                || commander_conditional_flash
                || timing_cost.is_some();
            let sorcery_timing = active_main && self.state.stack.is_empty();
            if !instant_timing && !sorcery_timing && miracle_permission.is_none() {
                continue;
            }
            if (is_instant(&card.definition) || is_sorcery(&card.definition))
                && !self.card_is_executable_spell(&card.definition)
            {
                continue;
            }
            let Some(mut declarations) =
                session.declarations_for_card_source(&card.definition, &player.id, Some(card))?
            else {
                continue;
            };
            if *source_zone == "graveyard"
                && let Some(cost) = self.effective_flashback_cost(card)
            {
                let Some(expanded) = self.declarations_for_keyword_cost(
                    declarations,
                    &cost,
                    &player.id,
                    "flashbackCost",
                ) else {
                    continue;
                };
                declarations = expanded;
            }
            if *source_zone == "graveyard" && escape_ability(&card.definition).is_some() {
                let Some(expanded) =
                    self.expand_escape_declarations(declarations, card, &player.id)
                else {
                    continue;
                };
                declarations = expanded;
            }
            if *source_zone == "graveyard" && graveyard_discard_cast_ability(&card.definition) {
                let discard_candidates = player
                    .hand
                    .iter()
                    .filter(|candidate| {
                        keyword_programs::graveyard_discard_candidate(
                            &card.definition,
                            &candidate.definition,
                        )
                    })
                    .map(|candidate| candidate.instance_id.clone())
                    .collect::<Vec<_>>();
                declarations = declarations
                    .into_iter()
                    .flat_map(|declaration| {
                        discard_candidates.iter().map(move |instance_id| {
                            let mut expanded = declaration.clone();
                            expanded.decisions.insert(
                                "graveyardCastDiscard".to_string(),
                                Value::String(instance_id.clone()),
                            );
                            expanded
                        })
                    })
                    .take(MAX_DECLARATION_OPTIONS)
                    .collect();
                keyword_programs::mark_graveyard_discard_cast_exile(
                    &card.definition,
                    &mut declarations,
                );
                if declarations.is_empty() {
                    continue;
                }
            }
            let routes = self.prepare_casting_routes(
                card,
                &player.id,
                source_zone,
                declarations,
                permission,
                sorcery_timing
                    || unconditional_instant_timing
                    || commander_conditional_flash
                    || timing_cost.is_some(),
            )?;
            let mut prepared_declarations = Vec::new();
            for route in routes {
                let Some(expanded) =
                    session.expand_splice_declarations(route.declarations, card, &player.id)?
                else {
                    continue;
                };
                prepared_declarations.extend(
                    expanded.into_iter().map(|declaration| {
                        (declaration, route.permission.clone(), route.is_miracle)
                    }),
                );
            }
            for (declaration_index, (mut declaration, route_permission, is_miracle)) in
                prepared_declarations.into_iter().enumerate()
            {
                let permission = route_permission.as_ref();
                let unconditional_instant_timing = unconditional_instant_timing || is_miracle;
                if *source_zone == "hand"
                    && (declaration.targets.values().any(|target| {
                        matches!(
                            target,
                            TargetRef::Card { instance_id }
                                if instance_id == &card.instance_id
                        )
                    }) || declaration
                        .decisions
                        .get("alternativeExileCard")
                        .and_then(Value::as_str)
                        == Some(card.instance_id.as_str()))
                {
                    continue;
                }
                if !sorcery_timing
                    && !unconditional_instant_timing
                    && commander_conditional_flash
                    && !declaration.targets.values().any(|target| {
                        let TargetRef::Permanent { instance_id } = target else {
                            return false;
                        };
                        self.permanent_position(instance_id).is_some_and(
                            |(player_index, card_index)| {
                                is_commander_definition(
                                    &self.state.players[player_index].battlefield[card_index]
                                        .definition,
                                )
                            },
                        )
                    })
                {
                    continue;
                }
                if !sorcery_timing
                    && !unconditional_instant_timing
                    && let Some(cost) = &timing_cost
                {
                    declaration.decisions.insert(
                        static_player_permissions::FLASH_TIMING_MANA_COST.to_string(),
                        Value::String(cost.clone()),
                    );
                }
                declaration.decisions.insert(
                    "castSourceZone".to_string(),
                    Value::String((*source_zone).to_string()),
                );
                if *source_zone == "graveyard" && has_mayhem(card) && was_discarded_this_turn(card)
                {
                    declaration
                        .decisions
                        .insert("useMayhem".to_string(), Value::Bool(true));
                } else if *source_zone == "graveyard"
                    && let Some(cost) = self.effective_flashback_cost(card)
                {
                    declaration
                        .decisions
                        .insert("useFlashback".to_string(), Value::Bool(true));
                    declaration
                        .decisions
                        .insert("effectiveFlashbackCost".to_string(), cost);
                    declaration
                        .decisions
                        .insert("exileOnLeaveStack".to_string(), Value::Bool(true));
                }
                if !self.prepare_priority_cast_declaration(
                    card,
                    source_zone,
                    &mut declaration.decisions,
                ) {
                    continue;
                }
                if *source_zone == "graveyard"
                    && let Some(source_id) = self.arcade_gannon_source_for_card(&player.id, card)
                {
                    declaration
                        .decisions
                        .insert("arcadeGannonSource".to_string(), Value::String(source_id));
                }
                if plotted_permission.is_some() {
                    declaration
                        .decisions
                        .insert("withoutPayingManaCost".to_string(), Value::Bool(true));
                    declaration
                        .decisions
                        .insert("castPlottedCard".to_string(), Value::Bool(true));
                }
                if let Some(permission) = foretold_permission {
                    declaration
                        .decisions
                        .insert("useForetell".to_string(), Value::Bool(true));
                    declaration.decisions.insert(
                        "foretellManaCost".to_string(),
                        permission["foretellManaCost"].clone(),
                    );
                    declaration
                        .decisions
                        .insert("castForetoldCard".to_string(), Value::Bool(true));
                }
                if permission.is_some_and(|permission| {
                    permission["normalCostsApply"].as_bool() == Some(false)
                }) {
                    declaration
                        .decisions
                        .insert("withoutPayingManaCost".to_string(), Value::Bool(true));
                    declaration
                        .decisions
                        .insert("xValue".to_string(), Value::from(0));
                }
                if let Some(permission) = permission
                    && value_kind(permission) == Some("maralenPermission")
                    && let Some(source_id) = permission["sourceCardInstanceId"].as_str()
                {
                    declaration.decisions.insert(
                        "maralenPermissionSource".to_string(),
                        Value::String(source_id.to_string()),
                    );
                }
                let dragon_smile_zero = *source_zone == "exile"
                    && self.state.players[self.state.active_player].id == player.id
                    && self.player_has_battlefield_static_modifier(
                        &player.id,
                        "dragonSmileZeroFromExile",
                    )
                    && !self.state.events.iter().any(|event| {
                        event.turn_number == self.state.turn_number
                            && event.kind == "dragonSmileZeroCast"
                            && event.player_id.as_deref() == Some(player.id.as_str())
                    });
                if dragon_smile_zero {
                    declaration
                        .decisions
                        .insert("withoutPayingManaCost".to_string(), Value::Bool(true));
                    declaration
                        .decisions
                        .insert("xValue".to_string(), Value::from(0));
                    declaration
                        .decisions
                        .insert("dragonSmileZeroCost".to_string(), Value::Bool(true));
                }
                let spend_mana_as_any_type = permission.is_some_and(|permission| {
                    permission["spendManaAsAnyType"].as_bool() == Some(true)
                });
                let top_library_window = (*source_zone == "library")
                    .then(|| self.top_library_casting_window(&player.id))
                    .flatten();
                let top_library_cast = top_library_window.is_some();
                let top_library_life_cost = top_library_window
                    .map(|window| {
                        casting_permission_modes::casting_permission_life_cost(
                            window,
                            &card.definition,
                        )
                    })
                    .unwrap_or(0);
                let life_cost = self
                    .casting_additional_life_cost(
                        &card.definition,
                        &player.id,
                        &declaration.decisions,
                    )
                    .saturating_add(
                        permission
                            .map(|permission| {
                                casting_permission_modes::casting_permission_life_cost(
                                    permission,
                                    &card.definition,
                                )
                            })
                            .unwrap_or(0),
                    )
                    .saturating_add(top_library_life_cost);
                if player.life < life_cost {
                    continue;
                }
                let own_targeting_reduction = self.own_targeting_casting_cost_reduction(
                    &card.definition,
                    &player.id,
                    &declaration.targets,
                );
                let aura_targeting_reduction =
                    type_line_contains(&card.definition.type_line, "Aura")
                        .then(|| {
                            self.targeting_cost_reduction(
                                &player.id,
                                "reduceAuraTargetingCasting",
                                &declaration.targets,
                                None,
                            )
                        })
                        .unwrap_or(0);
                let (static_targeting_reduction, static_targeting_increases) = self
                    .spell_targeting_cost_adjustment(
                        &player.id,
                        &card.definition,
                        &declaration.targets,
                    );
                let targeting_reduction = own_targeting_reduction
                    .saturating_add(aura_targeting_reduction)
                    .saturating_add(static_targeting_reduction)
                    .max(0);
                let commander_tax = if *source_zone == "commandZone" {
                    self.state
                        .commanders
                        .iter()
                        .find(|commander| commander.card_instance_id == card.instance_id)
                        .map(|commander| commander.casts_from_command_zone.saturating_mul(2))
                        .unwrap_or(0)
                } else {
                    0
                };
                let mut commander_increases = (commander_tax > 0)
                    .then(|| format!("{{{commander_tax}}}"))
                    .into_iter()
                    .collect::<Vec<_>>();
                commander_increases.extend(static_targeting_increases);
                commander_increases.extend(casting_cost::own_target_count_increases(
                    &card.definition,
                    &declaration.targets,
                ));
                let mut mana_costs = self.checked_casting_mana_costs_with_adjustments(
                    &card.definition,
                    &player.id,
                    &declaration.decisions,
                    Some(card),
                    commander_increases.clone(),
                    targeting_reduction,
                )?;
                if top_library_cast {
                    declaration
                        .decisions
                        .insert("withoutPayingManaCost".to_string(), Value::Bool(true));
                    declaration.decisions.insert(
                        "topLibraryLifeCost".to_string(),
                        Value::from(top_library_life_cost),
                    );
                    mana_costs = self.checked_casting_mana_costs_for_base_components(
                        &card.definition,
                        &player.id,
                        &declaration.decisions,
                        Some(card),
                        Vec::new(),
                        commander_increases.clone(),
                        targeting_reduction,
                    )?;
                }
                if permission
                    .is_some_and(|permission| value_kind(permission) == Some("hamaPermission"))
                {
                    declaration.decisions.insert(
                        "hamaWaterbendAmount".to_string(),
                        Value::from(mana_value(&card.definition)),
                    );
                    declaration
                        .decisions
                        .insert("withoutPayingManaCost".to_string(), Value::Bool(true));
                    mana_costs = self.checked_casting_mana_costs_for_base_components(
                        &card.definition,
                        &player.id,
                        &declaration.decisions,
                        Some(card),
                        Vec::new(),
                        commander_increases.clone(),
                        targeting_reduction,
                    )?;
                }
                if let Some(alternative_cost) = permission
                    .filter(|permission| value_kind(permission) != Some("miraclePermission"))
                    .and_then(|permission| permission["alternativeManaCost"].as_str())
                {
                    declaration.decisions.insert(
                        "alternativeManaCost".to_string(),
                        Value::String(alternative_cost.to_string()),
                    );
                    mana_costs = self.checked_casting_mana_costs_for_base_components(
                        &card.definition,
                        &player.id,
                        &declaration.decisions,
                        Some(card),
                        vec![alternative_cost.to_string()],
                        commander_increases.clone(),
                        targeting_reduction,
                    )?;
                }
                let conditional_alternative_cost =
                    card.definition.printed_rules().iter().find_map(|rule| {
                        let alternative = &rule["conditionalAlternativeCost"];
                        (value_kind(rule) == Some("rulesMarker")
                            && alternative["manaCost"].is_string()
                            && alternative["opponentCastColor"].is_string())
                        .then_some(alternative)
                    });
                if let Some(alternative) = conditional_alternative_cost
                    && casting_cost::CastingMode::of(&declaration.decisions).uses_ordinary_base()
                    && alternative["opponentCastColor"]
                        .as_str()
                        .and_then(color_name_to_symbol)
                        .is_some_and(|required_symbol| {
                            self.state.events.iter().any(|event| {
                                event.turn_number == self.state.turn_number
                                    && event.kind == "spellCast"
                                    && event.player_id.as_deref() != Some(player.id.as_str())
                                    && event.detail["manaCost"].as_str().is_some_and(|cost| {
                                        parse_mana_symbols(cost)
                                            .iter()
                                            .any(|symbol| symbol == required_symbol)
                                    })
                            })
                        })
                    && let Some(alternative_mana_cost) = alternative["manaCost"].as_str()
                {
                    declaration.decisions.insert(
                        "alternativeManaCost".to_string(),
                        Value::String(alternative_mana_cost.to_string()),
                    );
                    mana_costs = self.checked_casting_mana_costs_for_base_components(
                        &card.definition,
                        &player.id,
                        &declaration.decisions,
                        Some(card),
                        vec![alternative_mana_cost.to_string()],
                        commander_increases,
                        targeting_reduction,
                    )?;
                }
                if spend_mana_as_any_type {
                    mana_costs = mana_costs
                        .iter()
                        .map(|cost| mana_cost_as_generic(cost))
                        .collect();
                }
                let mut reserved = Self::casting_reserved_permanents(&declaration.decisions);
                let splice_cost_permanents = declaration
                    .decisions
                    .get("splicedCards")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter_map(|instance_id| {
                        declaration
                            .targets
                            .get(&format!("spliceCost:{instance_id}"))
                    })
                    .filter_map(|target| match target {
                        TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                if splice_cost_permanents.iter().collect::<BTreeSet<_>>().len()
                    != splice_cost_permanents.len()
                {
                    continue;
                }
                reserved.extend(splice_cost_permanents);
                let waterbend_amount = self
                    .casting_waterbend_amount(&card.definition, &declaration.decisions)
                    .max(0) as usize;
                let waterbend_sources = player
                    .battlefield
                    .iter()
                    .filter(|permanent| {
                        !permanent.tapped
                            && !reserved.contains(&permanent.instance_id)
                            && (has_card_type(&permanent.definition, "Artifact")
                                || has_card_type(&permanent.definition, "Creature"))
                    })
                    .take(waterbend_amount)
                    .map(|permanent| permanent.instance_id.clone())
                    .collect::<Vec<_>>();
                reserved.extend(waterbend_sources.iter().cloned());
                let remaining_waterbend = waterbend_amount.saturating_sub(waterbend_sources.len());
                if remaining_waterbend > 0 {
                    mana_costs.push(format!("{{{remaining_waterbend}}}"));
                }
                let improvise_count = declaration
                    .decisions
                    .get("improviseCount")
                    .and_then(Value::as_u64)
                    .and_then(|count| usize::try_from(count).ok())
                    .unwrap_or(0);
                let Some((mana_costs, improvise_sources)) = session
                    .improvise_reduction_for_mana_costs(
                        player_index,
                        &mana_costs,
                        &reserved,
                        Some(&card.definition),
                        improvise_count,
                    )?
                else {
                    continue;
                };
                reserved.extend(improvise_sources.iter().cloned());
                let convoke_count = declaration
                    .decisions
                    .get("convokeCount")
                    .and_then(Value::as_u64)
                    .and_then(|count| usize::try_from(count).ok())
                    .unwrap_or(0);
                let Some((payment, convoke_sources)) = session.convoke_payment_for_mana_costs(
                    player_index,
                    &mana_costs,
                    &reserved,
                    Some(&card.definition),
                    Some(source_zone),
                    convoke_count,
                )?
                else {
                    continue;
                };
                let selected_modes = declaration
                    .decisions
                    .values()
                    .filter_map(Value::as_array)
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>();
                let kicked = declaration
                    .decisions
                    .get("kicked")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                    || declaration.decisions.iter().any(|(id, value)| {
                        id.starts_with("kickerPaid:") && value.as_bool() == Some(true)
                    });
                let kicker_costs_paid = card
                    .definition
                    .printed_rules()
                    .iter()
                    .filter(|rule| {
                        value_kind(rule) == Some("keywordAbility")
                            && kicker_ability_supported(&rule["ability"])
                    })
                    .flat_map(|rule| kicker_costs(&rule["ability"]))
                    .filter(|cost| {
                        if card
                            .definition
                            .printed_rules()
                            .iter()
                            .any(|rule| rule["ability"]["costs"].is_array())
                        {
                            kicker_cost_decision_id(cost).is_some_and(|decision_id| {
                                declaration
                                    .decisions
                                    .get(&decision_id)
                                    .and_then(Value::as_bool)
                                    == Some(true)
                            })
                        } else {
                            kicked
                        }
                    })
                    .filter_map(|cost| cost["manaCost"].as_str())
                    .collect::<Vec<_>>();
                let offspring_costs = card
                    .definition
                    .printed_rules()
                    .iter()
                    .enumerate()
                    .filter(|(rule_index, rule)| {
                        value_kind(rule) == Some("keywordAbility")
                            && offspring_ability_supported(&rule["ability"])
                            && declaration
                                .decisions
                                .get(&offspring_decision_id(*rule_index))
                                .and_then(Value::as_bool)
                                .unwrap_or(false)
                    })
                    .filter_map(|(_, rule)| rule["ability"]["cost"]["manaCost"].as_str())
                    .collect::<Vec<_>>();
                let replicate_count = declaration
                    .decisions
                    .iter()
                    .filter(|(decision_id, _)| decision_id.starts_with("replicateCount:"))
                    .filter_map(|(_, count)| count.as_u64())
                    .sum::<u64>();
                let label = if kicked
                    || !offspring_costs.is_empty()
                    || replicate_count > 0
                    || convoke_count > 0
                    || improvise_count > 0
                {
                    let mut additional_costs = Vec::new();
                    if kicked {
                        additional_costs.push(format!("kicker {}", kicker_costs_paid.join(" + ")));
                    }
                    additional_costs.extend(
                        offspring_costs
                            .iter()
                            .map(|cost| format!("offspring {cost}")),
                    );
                    if replicate_count > 0 {
                        additional_costs.push(format!("replicate {replicate_count} time(s)"));
                    }
                    if convoke_count > 0 {
                        additional_costs.push(format!("convoke {convoke_count} creature(s)"));
                    }
                    if improvise_count > 0 {
                        additional_costs.push(format!("improvise {improvise_count} artifact(s)"));
                    }
                    format!(
                        "Cast {} with {} from {source_zone}",
                        card.definition.name,
                        additional_costs.join(" and ")
                    )
                } else if selected_modes.is_empty() {
                    if commander_tax > 0 {
                        format!(
                            "Cast {} from {source_zone} (commander tax {{{commander_tax}}})",
                            card.definition.name
                        )
                    } else {
                        format!("Cast {} from {source_zone}", card.definition.name)
                    }
                } else {
                    format!(
                        "Cast {}: {}",
                        card.definition.name,
                        selected_modes.join(", ")
                    )
                };
                let label = declaration
                    .decisions
                    .get("xValue")
                    .and_then(Value::as_i64)
                    .map_or(label.clone(), |x_value| format!("{label} (X = {x_value})"));
                let label = self
                    .casting_cost_choice_detail(
                        &card.definition,
                        &declaration.decisions,
                        &mana_costs,
                    )
                    .map_or(label.clone(), |detail| format!("{label} — {detail}"));
                let mut decisions = declaration.decisions;
                decisions.insert(
                    "castSourceZone".to_string(),
                    Value::String((*source_zone).to_string()),
                );
                if let Some(face_index) = split_face_index {
                    decisions.insert("splitFaceIndex".to_string(), Value::from(*face_index));
                }
                if *fused {
                    decisions.insert("fused".to_string(), Value::Bool(true));
                }
                if adventure::has_adventure(&card.definition)
                    || adventure::casting_as_adventure(card)
                {
                    decisions.insert(
                        adventure::CAST_AS_ADVENTURE.to_string(),
                        Value::Bool(adventure::casting_as_adventure(card)),
                    );
                }
                decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                if !convoke_sources.is_empty() {
                    decisions.insert("convokeSources".to_string(), json!(convoke_sources));
                }
                if !improvise_sources.is_empty() {
                    decisions.insert("improviseSources".to_string(), json!(improvise_sources));
                }
                if !payment.pool_indices.is_empty() {
                    decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                }
                if life_cost > 0 {
                    decisions.insert("castingLifePayment".to_string(), Value::from(life_cost));
                }
                if spend_mana_as_any_type {
                    decisions.insert("spendManaAsAnyType".to_string(), Value::Bool(true));
                }
                if let Some(permission) = permission {
                    Self::carry_permission_graveyard_exile(permission, &mut decisions);
                    decisions.insert(
                        "exileOnLeaveStack".to_string(),
                        Value::Bool(permission["exileOnLeaveStack"].as_bool().unwrap_or(false)),
                    );
                    if value_kind(permission) == Some("preparedSpellPermission")
                        && let Some(source_id) = permission["sourceCardInstanceId"].as_str()
                    {
                        decisions.insert(
                            "preparedSourceInstanceId".to_string(),
                            Value::String(source_id.to_string()),
                        );
                    }
                }
                let mut payment_sources = payment
                    .activations
                    .iter()
                    .map(|activation| activation.source_id.clone())
                    .collect::<Vec<_>>();
                payment_sources.extend(waterbend_sources);
                payment_sources.extend(improvise_sources);
                payment_sources.extend(convoke_sources);
                actions.push(LegalAction {
                    id: format!(
                        "cast:{source_zone}:{}:{}:{declaration_index}",
                        card.instance_id,
                        if *fused {
                            "fused".to_string()
                        } else if adventure::casting_as_adventure(card) {
                            "adventure".to_string()
                        } else {
                            split_face_index.unwrap_or(0).to_string()
                        },
                    ),
                    kind: ActionKind::CastSpell,
                    player_id: player.id.clone(),
                    label,
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources,
                    decisions,
                    targets: declaration.targets,
                    target_order: declaration.target_order,
                    attacker_id: None,
                    blocker_id: None,
                });
            }
        }
        if !self.spell_casting_prohibited(&player.id) {
            for card in &player.hand {
                let Some(prototype) = prototype_ability(&card.definition) else {
                    continue;
                };
                let instant_timing = has_keyword(&card.definition, "flash")
                    || self.player_casts_with_flash(&player.id)
                    || self.card_casts_with_static_flash(&player.id, &card.definition, "hand");
                if !instant_timing && !(active_main && self.state.stack.is_empty()) {
                    continue;
                }
                let prototype_cost = prototype["cost"]["manaCost"].as_str().unwrap_or_default();
                let prototype_power = integer_value(&prototype["power"]).unwrap_or(0);
                let prototype_toughness = integer_value(&prototype["toughness"]).unwrap_or(0);
                let mut prototype_definition = card.definition.clone();
                prototype_definition.mana_cost = prototype_cost.to_string();
                prototype_definition.power = Some(prototype_power.to_string());
                prototype_definition.toughness = Some(prototype_toughness.to_string());
                let mut prototype_card = card.clone();
                prototype_card.definition = prototype_definition.clone();
                if !self.spell_cast_legality_allows(&player.id, &prototype_card, "hand") {
                    continue;
                }
                let Some(declarations) = session.declarations_for_card_source(
                    &prototype_definition,
                    &player.id,
                    Some(card),
                )?
                else {
                    continue;
                };
                for (declaration_index, declaration) in declarations.into_iter().enumerate() {
                    let mut decisions = declaration.decisions;
                    decisions.insert("usePrototype".to_string(), Value::Bool(true));
                    decisions.insert(
                        "prototypeManaCost".to_string(),
                        Value::String(prototype_cost.to_string()),
                    );
                    decisions.insert("prototypePower".to_string(), Value::from(prototype_power));
                    decisions.insert(
                        "prototypeToughness".to_string(),
                        Value::from(prototype_toughness),
                    );
                    decisions.insert(
                        "castSourceZone".to_string(),
                        Value::String("hand".to_string()),
                    );
                    let costs = self.checked_casting_mana_costs_for_base_components(
                        &prototype_definition,
                        &player.id,
                        &decisions,
                        Some(card),
                        vec![prototype_cost.to_string()],
                        Vec::new(),
                        0,
                    )?;
                    let reserved = Self::casting_reserved_permanents(&decisions);
                    let Some(payment) = session.payment_for_mana_costs(
                        player_index,
                        &costs,
                        &reserved,
                        Some(&prototype_definition),
                    )?
                    else {
                        continue;
                    };
                    decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                    if !payment.pool_indices.is_empty() {
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                    }
                    actions.push(LegalAction {
                        id: format!("cast:prototype:{}:{declaration_index}", card.instance_id),
                        kind: ActionKind::CastSpell,
                        player_id: player.id.clone(),
                        label: format!(
                            "Prototype {} ({prototype_cost}, {prototype_power}/{prototype_toughness})",
                            card.definition.name
                        ),
                        card_instance_id: Some(card.instance_id.clone()),
                        payment_sources: payment
                            .activations
                            .iter()
                            .map(|activation| activation.source_id.clone())
                            .collect(),
                        decisions,
                        targets: declaration.targets,
                        target_order: declaration.target_order,
                        attacker_id: None,
                        blocker_id: None,
                    });
                }
            }
            if active_main && self.state.stack.is_empty() {
                for card in &player.hand {
                    if morph_ability(&card.definition).is_none() {
                        continue;
                    }
                    let face_down_definition = face_down_creature_definition(&card.definition);
                    if self.card_casting_prohibited(&player.id, &face_down_definition) {
                        continue;
                    }
                    let mut decisions = BTreeMap::from([
                        ("castFaceDown".to_string(), Value::Bool(true)),
                        (
                            "castSourceZone".to_string(),
                            Value::String("hand".to_string()),
                        ),
                    ]);
                    let costs = self.checked_casting_mana_costs_for_base_components(
                        &face_down_definition,
                        &player.id,
                        &decisions,
                        Some(card),
                        vec!["{3}".to_string()],
                        Vec::new(),
                        0,
                    )?;
                    let Some(payment) = session.payment_for_mana_costs(
                        player_index,
                        &costs,
                        &BTreeSet::new(),
                        Some(&face_down_definition),
                    )?
                    else {
                        continue;
                    };
                    decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                    if !payment.pool_indices.is_empty() {
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                    }
                    actions.push(LegalAction {
                        id: format!("cast:morph:{}", card.instance_id),
                        kind: ActionKind::CastSpell,
                        player_id: player.id.clone(),
                        label: "Cast a creature face down ({3})".to_string(),
                        card_instance_id: Some(card.instance_id.clone()),
                        payment_sources: payment
                            .activations
                            .iter()
                            .map(|activation| activation.source_id.clone())
                            .collect(),
                        decisions,
                        targets: BTreeMap::new(),
                        target_order: Vec::new(),
                        attacker_id: None,
                        blocker_id: None,
                    });
                }
            }
            for card in &player.hand {
                let Some(blitz_cost) = blitz_cost(&card.definition) else {
                    continue;
                };
                if !(active_main && self.state.stack.is_empty()) {
                    continue;
                }
                let Some(declarations) = session.declarations_for_card_source(
                    &card.definition,
                    &player.id,
                    Some(card),
                )?
                else {
                    continue;
                };
                for (declaration_index, declaration) in declarations.into_iter().enumerate() {
                    let life_cost = self.casting_additional_life_cost(
                        &card.definition,
                        &player.id,
                        &declaration.decisions,
                    );
                    if player.life < life_cost {
                        continue;
                    }
                    let mut decisions = declaration.decisions;
                    decisions.insert("useBlitz".to_string(), Value::Bool(true));
                    decisions.insert(
                        "castSourceZone".to_string(),
                        Value::String("hand".to_string()),
                    );
                    let costs = self.checked_casting_mana_costs_for_base_components(
                        &card.definition,
                        &player.id,
                        &decisions,
                        Some(card),
                        vec![blitz_cost.to_string()],
                        Vec::new(),
                        0,
                    )?;
                    let reserved = Self::casting_reserved_permanents(&decisions);
                    let Some(payment) = session.payment_for_mana_costs(
                        player_index,
                        &costs,
                        &reserved,
                        Some(&card.definition),
                    )?
                    else {
                        continue;
                    };
                    decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                    if !payment.pool_indices.is_empty() {
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                    }
                    if life_cost > 0 {
                        decisions.insert("castingLifePayment".to_string(), Value::from(life_cost));
                    }
                    actions.push(LegalAction {
                        id: format!("cast:blitz:{}:{declaration_index}", card.instance_id),
                        kind: ActionKind::CastSpell,
                        player_id: player.id.clone(),
                        label: format!("Blitz {} ({blitz_cost})", card.definition.name),
                        card_instance_id: Some(card.instance_id.clone()),
                        payment_sources: payment
                            .activations
                            .iter()
                            .map(|activation| activation.source_id.clone())
                            .collect(),
                        decisions,
                        targets: declaration.targets,
                        target_order: declaration.target_order,
                        attacker_id: None,
                        blocker_id: None,
                    });
                }
            }
            for card in &player.hand {
                let Some(dash_cost) = dash_cost(&card.definition) else {
                    continue;
                };
                if !(active_main && self.state.stack.is_empty()) {
                    continue;
                }
                let Some(declarations) = session.declarations_for_card_source(
                    &card.definition,
                    &player.id,
                    Some(card),
                )?
                else {
                    continue;
                };
                for (declaration_index, declaration) in declarations.into_iter().enumerate() {
                    let life_cost = self.casting_additional_life_cost(
                        &card.definition,
                        &player.id,
                        &declaration.decisions,
                    );
                    if player.life < life_cost {
                        continue;
                    }
                    let mut decisions = declaration.decisions;
                    decisions.insert("useDash".to_string(), Value::Bool(true));
                    decisions.insert(
                        "castSourceZone".to_string(),
                        Value::String("hand".to_string()),
                    );
                    let costs = self.checked_casting_mana_costs_for_base_components(
                        &card.definition,
                        &player.id,
                        &decisions,
                        Some(card),
                        vec![dash_cost.to_string()],
                        Vec::new(),
                        0,
                    )?;
                    let reserved = Self::casting_reserved_permanents(&decisions);
                    let Some(payment) = session.payment_for_mana_costs(
                        player_index,
                        &costs,
                        &reserved,
                        Some(&card.definition),
                    )?
                    else {
                        continue;
                    };
                    decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                    if !payment.pool_indices.is_empty() {
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                    }
                    if life_cost > 0 {
                        decisions.insert("castingLifePayment".to_string(), Value::from(life_cost));
                    }
                    actions.push(LegalAction {
                        id: format!("cast:dash:{}:{declaration_index}", card.instance_id),
                        kind: ActionKind::CastSpell,
                        player_id: player.id.clone(),
                        label: format!("Dash {} ({dash_cost})", card.definition.name),
                        card_instance_id: Some(card.instance_id.clone()),
                        payment_sources: payment
                            .activations
                            .iter()
                            .map(|activation| activation.source_id.clone())
                            .collect(),
                        decisions,
                        targets: declaration.targets,
                        target_order: declaration.target_order,
                        attacker_id: None,
                        blocker_id: None,
                    });
                }
            }
            for card in &player.hand {
                let warp_cost = card.definition.printed_rules().iter().find_map(|rule| {
                    (value_kind(rule) == Some("keywordAbility")
                        && paid_hand_keyword_supported(&rule["ability"], "warp"))
                    .then(|| rule["ability"]["cost"]["manaCost"].as_str())
                    .flatten()
                });
                let Some(warp_cost) = warp_cost else {
                    continue;
                };
                let instant_timing = is_instant(&card.definition)
                    || has_keyword(&card.definition, "flash")
                    || self.player_casts_with_flash(&player.id)
                    || self.card_casts_with_static_flash(&player.id, &card.definition, "hand");
                if !instant_timing && !(active_main && self.state.stack.is_empty()) {
                    continue;
                }
                let Some(declarations) = session.declarations_for_card_source(
                    &card.definition,
                    &player.id,
                    Some(card),
                )?
                else {
                    continue;
                };
                for (declaration_index, declaration) in declarations.into_iter().enumerate() {
                    let life_cost = self.casting_additional_life_cost(
                        &card.definition,
                        &player.id,
                        &declaration.decisions,
                    );
                    if player.life < life_cost {
                        continue;
                    }
                    let x_value = declaration
                        .decisions
                        .get("xValue")
                        .and_then(Value::as_i64)
                        .unwrap_or(0)
                        .max(0);
                    let resolved_warp_cost = warp_cost.replace("{X}", &format!("{{{x_value}}}"));
                    let mut decisions = declaration.decisions;
                    decisions.insert("useWarp".to_string(), Value::Bool(true));
                    decisions.insert(
                        "castSourceZone".to_string(),
                        Value::String("hand".to_string()),
                    );
                    let costs = self.checked_casting_mana_costs_for_base_components(
                        &card.definition,
                        &player.id,
                        &decisions,
                        Some(card),
                        vec![resolved_warp_cost.clone()],
                        Vec::new(),
                        0,
                    )?;
                    let reserved = Self::casting_reserved_permanents(&decisions);
                    let Some(payment) = session.payment_for_mana_costs(
                        player_index,
                        &costs,
                        &reserved,
                        Some(&card.definition),
                    )?
                    else {
                        continue;
                    };
                    decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                    if !payment.pool_indices.is_empty() {
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                    }
                    if life_cost > 0 {
                        decisions.insert("castingLifePayment".to_string(), Value::from(life_cost));
                    }
                    actions.push(LegalAction {
                        id: format!("cast:warp:{}:{declaration_index}", card.instance_id),
                        kind: ActionKind::CastSpell,
                        player_id: player.id.clone(),
                        label: format!("Warp {} ({resolved_warp_cost})", card.definition.name),
                        card_instance_id: Some(card.instance_id.clone()),
                        payment_sources: payment
                            .activations
                            .iter()
                            .map(|activation| activation.source_id.clone())
                            .collect(),
                        decisions,
                        targets: declaration.targets,
                        target_order: declaration.target_order,
                        attacker_id: None,
                        blocker_id: None,
                    });
                }
            }
        }
        for card in &player.hand {
            if self.player_activations_prohibited(&player.id) {
                continue;
            }
            if player_index == self.state.active_player {
                for (rule_index, rule) in card.definition.printed_rules().iter().enumerate() {
                    if value_kind(rule) != Some("keywordAbility")
                        || !foretell_ability_supported(&rule["ability"])
                    {
                        continue;
                    }
                    let Some(payment) = session.payment_for_mana_costs(
                        player_index,
                        &["{2}".to_string()],
                        &BTreeSet::new(),
                        None,
                    )?
                    else {
                        continue;
                    };
                    let mut decisions = BTreeMap::from([
                        ("foretell".to_string(), Value::Bool(true)),
                        (
                            "abilityRuleIndex".to_string(),
                            Value::from(rule_index as u64),
                        ),
                        ("manaPayment".to_string(), mana_payment_decision(&payment)),
                    ]);
                    if !payment.pool_indices.is_empty() {
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                    }
                    actions.push(LegalAction {
                        id: format!("foretell:{}:{rule_index}", card.instance_id),
                        kind: ActionKind::ActivateAbility,
                        player_id: player.id.clone(),
                        label: format!("Foretell {} ({{2}})", card.definition.name),
                        card_instance_id: Some(card.instance_id.clone()),
                        payment_sources: payment
                            .activations
                            .iter()
                            .map(|activation| activation.source_id.clone())
                            .collect(),
                        decisions,
                        targets: BTreeMap::new(),
                        target_order: Vec::new(),
                        attacker_id: None,
                        blocker_id: None,
                    });
                }
            }
            for (rule_index, rule) in card.definition.printed_rules().iter().enumerate() {
                if value_kind(rule) != Some("keywordAbility")
                    || !suspend_ability_supported(&rule["ability"])
                {
                    continue;
                }
                let instant_timing = is_instant(&card.definition)
                    || has_keyword(&card.definition, "flash")
                    || self.player_casts_with_flash(&player.id)
                    || self.card_casts_with_static_flash(&player.id, &card.definition, "hand");
                if !instant_timing && !(active_main && self.state.stack.is_empty()) {
                    continue;
                }
                let mana_cost = rule["ability"]["cost"]["manaCost"]
                    .as_str()
                    .expect("supported suspend has a mana cost");
                let Some(payment) = session.payment_for_mana_costs(
                    player_index,
                    &[mana_cost.to_string()],
                    &BTreeSet::new(),
                    None,
                )?
                else {
                    continue;
                };
                let mut decisions = BTreeMap::from([
                    ("suspend".to_string(), Value::Bool(true)),
                    (
                        "abilityRuleIndex".to_string(),
                        Value::from(rule_index as u64),
                    ),
                    ("manaPayment".to_string(), mana_payment_decision(&payment)),
                ]);
                if !payment.pool_indices.is_empty() {
                    decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                }
                actions.push(LegalAction {
                    id: format!("suspend:{}:{rule_index}", card.instance_id),
                    kind: ActionKind::ActivateAbility,
                    player_id: player.id.clone(),
                    label: format!("Suspend {} ({mana_cost})", card.definition.name),
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources: payment
                        .activations
                        .iter()
                        .map(|activation| activation.source_id.clone())
                        .collect(),
                    decisions,
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                });
            }
            if active_main && self.state.stack.is_empty() {
                for (rule_index, rule) in card.definition.printed_rules().iter().enumerate() {
                    if value_kind(rule) != Some("keywordAbility")
                        || !plot_ability_supported(&rule["ability"])
                    {
                        continue;
                    }
                    let mana_cost = rule["ability"]["cost"]["manaCost"]
                        .as_str()
                        .expect("supported plot has a mana cost");
                    let Some(payment) = session.payment_for_mana_costs(
                        player_index,
                        &[mana_cost.to_string()],
                        &BTreeSet::new(),
                        None,
                    )?
                    else {
                        continue;
                    };
                    let mut decisions = BTreeMap::from([
                        ("plot".to_string(), Value::Bool(true)),
                        (
                            "abilityRuleIndex".to_string(),
                            Value::from(rule_index as u64),
                        ),
                        ("manaPayment".to_string(), mana_payment_decision(&payment)),
                    ]);
                    if !payment.pool_indices.is_empty() {
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                    }
                    actions.push(LegalAction {
                        id: format!("plot:{}:{rule_index}", card.instance_id),
                        kind: ActionKind::ActivateAbility,
                        player_id: player.id.clone(),
                        label: format!("Plot {} ({mana_cost})", card.definition.name),
                        card_instance_id: Some(card.instance_id.clone()),
                        payment_sources: payment
                            .activations
                            .iter()
                            .map(|activation| activation.source_id.clone())
                            .collect(),
                        decisions,
                        targets: BTreeMap::new(),
                        target_order: Vec::new(),
                        attacker_id: None,
                        blocker_id: None,
                    });
                }
            }
            for (rule_index, rule) in card.definition.printed_rules().iter().enumerate() {
                if value_kind(rule) != Some("keywordAbility")
                    || !cycling_ability_supported(&rule["ability"])
                {
                    continue;
                }
                let mana_cost = rule["ability"]["cost"]["manaCost"]
                    .as_str()
                    .expect("supported cycling has a mana cost");
                let Some(payment) = session.payment_for_mana_costs(
                    player_index,
                    &self.cycling_activation_mana_costs(&player.id, card, mana_cost),
                    &BTreeSet::new(),
                    None,
                )?
                else {
                    continue;
                };
                let mut decisions = BTreeMap::new();
                decisions.insert("cycling".to_string(), Value::Bool(true));
                decisions.insert(
                    "abilityRuleIndex".to_string(),
                    Value::from(rule_index as u64),
                );
                decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                if !payment.pool_indices.is_empty() {
                    decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                }
                actions.push(LegalAction {
                    id: format!("cycle:{}:{rule_index}", card.instance_id),
                    kind: ActionKind::ActivateAbility,
                    player_id: player.id.clone(),
                    label: format!("Cycle {} ({mana_cost})", card.definition.name),
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources: payment
                        .activations
                        .iter()
                        .map(|activation| activation.source_id.clone())
                        .collect(),
                    decisions,
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                });
            }
            for (rule_index, rule) in card.definition.printed_rules().iter().enumerate() {
                if value_kind(rule) != Some("keywordAbility") {
                    continue;
                }
                let cycling_kind =
                    if paid_hand_keyword_supported(&rule["ability"], "basicLandcycling") {
                        "basicLandcycling"
                    } else if typecycling_ability_supported(&rule["ability"]) {
                        "typecycling"
                    } else {
                        continue;
                    };
                let mana_cost = rule["ability"]["cost"]["manaCost"]
                    .as_str()
                    .expect("supported typed cycling has a mana cost");
                let Some(payment) = session.payment_for_mana_costs(
                    player_index,
                    &self.cycling_activation_mana_costs(&player.id, card, mana_cost),
                    &BTreeSet::new(),
                    None,
                )?
                else {
                    continue;
                };
                let mut decisions = BTreeMap::from([
                    (cycling_kind.to_string(), Value::Bool(true)),
                    (
                        "abilityRuleIndex".to_string(),
                        Value::from(rule_index as u64),
                    ),
                    ("manaPayment".to_string(), mana_payment_decision(&payment)),
                ]);
                if !payment.pool_indices.is_empty() {
                    decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                }
                actions.push(LegalAction {
                    id: format!("{cycling_kind}:{}:{rule_index}", card.instance_id),
                    kind: ActionKind::ActivateAbility,
                    player_id: player.id.clone(),
                    label: format!("Cycle {} by type ({mana_cost})", card.definition.name),
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources: payment
                        .activations
                        .iter()
                        .map(|activation| activation.source_id.clone())
                        .collect(),
                    decisions,
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                });
            }
        }
        for (zone_name, cards) in [("hand", &player.hand), ("graveyard", &player.graveyard)] {
            if self.player_activations_prohibited(&player.id) {
                continue;
            }
            for card in cards {
                for (rule_index, rule) in card.definition.printed_rules().iter().enumerate() {
                    let is_mana_ability = mana_rule_supported(rule);
                    if !(activated_rule_supported(rule) || is_mana_ability)
                        || !activated_rule_usable_from_zone(rule, zone_name)
                        || self.activation_limit_reached(card, rule, rule_index)
                        || rule.get("activationCondition").is_some_and(|condition| {
                            !self.condition_value_with_source(
                                condition,
                                &player.id,
                                &BTreeMap::new(),
                                Some(card),
                            )
                        })
                    {
                        continue;
                    }
                    if is_mana_ability
                        && rule["effects"]
                            .as_array()
                            .is_none_or(|effects| effects.len() != 1)
                    {
                        return Err(EngineError::new(
                            "unsupported checked mana discovery: state=mana.discovery.off-battlefield-followup off-battlefield executor requires one direct production instruction",
                        ));
                    }
                    let Some(declarations) = session.declarations_for_activated_rule(
                        rule,
                        &player.id,
                        &card.instance_id,
                    )?
                    else {
                        continue;
                    };
                    let mut mana_costs = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|cost| value_kind(cost) == Some("payMana"))
                        .filter_map(|cost| cost["manaCost"].as_str().map(ToOwned::to_owned))
                        .collect::<Vec<_>>();
                    mana_costs.extend(self.additional_activation_mana_costs(
                        card,
                        &player.id,
                        is_mana_ability,
                    ));
                    let Some(life_cost) = self.activated_life_cost_total(rule, &player.id, card)
                    else {
                        continue;
                    };
                    if !self.player_can_pay_life_cost(&player.id, life_cost) {
                        continue;
                    }
                    let mana_outputs = if is_mana_ability {
                        session
                            .mana_choices_for_permanent(card, None, true, true)?
                            .into_iter()
                            .filter(|choice| choice.native_rule_index() == Some(rule_index))
                            .map(|choice| (Some(choice.symbols), choice.spend_restriction))
                            .collect::<Vec<_>>()
                    } else {
                        vec![(None, None)]
                    };
                    if mana_outputs.is_empty() {
                        continue;
                    }
                    for (declaration_index, declaration) in declarations.into_iter().enumerate() {
                        if !self.activated_nonmana_costs_are_payable(
                            rule,
                            &player.id,
                            &card.instance_id,
                            &declaration.targets,
                        ) {
                            continue;
                        }
                        let x_value = declaration.decisions.get("xValue").and_then(Value::as_i64);
                        let Some(mut payable_mana_costs) = mana_costs
                            .iter()
                            .map(|mana_cost| mana::bind_mana_cost_x(mana_cost, x_value))
                            .collect::<Option<Vec<_>>>()
                        else {
                            continue;
                        };
                        if let Some(reduction) = rule
                            .get("manaCostReduction")
                            .and_then(|expression| self.numeric_expression(expression, &player.id))
                            .filter(|reduction| *reduction > 0)
                            && let Some(first_cost) = payable_mana_costs.first_mut()
                        {
                            *first_cost = reduce_generic_mana_cost(first_cost, reduction);
                        }
                        if !is_mana_ability {
                            self.adjust_activation_mana_costs(
                                &mut payable_mana_costs,
                                &casting_cost::ActivationCostSubject {
                                    activator: &player.id,
                                    source: card,
                                    on_battlefield: false,
                                    class: casting_cost::activation_rule_class(rule, false),
                                    targets: &declaration.targets,
                                },
                            );
                        }
                        let excluded_sources = Self::activated_cost_target_ids(rule)
                            .iter()
                            .filter_map(|id| declaration.targets.get(id))
                            .filter_map(|object| match object {
                                TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                                _ => None,
                            })
                            .collect::<BTreeSet<_>>();
                        for (mana_output_index, (mana_symbols, spend_restriction)) in
                            mana_outputs.iter().enumerate()
                        {
                            let Some(payment) = session.payment_for_activation_mana_costs(
                                player_index,
                                &payable_mana_costs,
                                &excluded_sources,
                                &card.definition,
                            )?
                            else {
                                continue;
                            };
                            let mut decisions = declaration.decisions.clone();
                            decisions
                                .insert("activatedLifePayment".to_string(), Value::from(life_cost));
                            decisions
                                .insert("offBattlefieldActivation".to_string(), Value::Bool(true));
                            decisions.insert(
                                "activationSourceZone".to_string(),
                                Value::String(zone_name.to_string()),
                            );
                            decisions.insert(
                                "abilityRuleIndex".to_string(),
                                Value::from(rule_index as u64),
                            );
                            decisions
                                .insert("manaPayment".to_string(), mana_payment_decision(&payment));
                            if !payment.pool_indices.is_empty() {
                                decisions.insert(
                                    "manaPoolPayment".to_string(),
                                    json!(payment.pool_indices),
                                );
                            }
                            if let Some(mana_symbols) = mana_symbols {
                                decisions.insert(
                                    "offBattlefieldManaProduced".to_string(),
                                    json!(mana_symbols),
                                );
                            }
                            if let Some(spend_restriction) = spend_restriction {
                                decisions.insert(
                                    "offBattlefieldManaSpendRestriction".to_string(),
                                    spend_restriction.clone(),
                                );
                            }
                            actions.push(LegalAction {
                                id: format!(
                                    "activate:{zone_name}:{}:{rule_index}:{declaration_index}:{mana_output_index}",
                                    card.instance_id
                                ),
                                kind: ActionKind::ActivateAbility,
                                player_id: player.id.clone(),
                                label: format!(
                                    "Activate {} from {zone_name}",
                                    card.definition.name
                                ),
                                card_instance_id: Some(card.instance_id.clone()),
                                payment_sources: payment
                                    .activations
                                    .iter()
                                    .map(|activation| activation.source_id.clone())
                                    .collect(),
                                decisions,
                                targets: declaration.targets.clone(),
                                target_order: declaration.target_order.clone(),
                                attacker_id: None,
                                blocker_id: None,
                            });
                        }
                    }
                }
            }
        }
        if active_main && self.state.stack.is_empty() {
            for permanent in &player.battlefield {
                if self.player_activations_prohibited(&player.id)
                    || self.activation_prohibited(permanent, false)
                {
                    continue;
                }
                for (rule_index, rule) in self.effective_rules(permanent).printed() {
                    if value_kind(rule) != Some("keywordAbility")
                        || !equip_ability_supported(&rule["ability"])
                    {
                        continue;
                    }
                    let ability = &rule["ability"];
                    let equip_targets = player
                        .battlefield
                        .iter()
                        .filter(|candidate| self.permanent_is_creature(candidate))
                        .filter(|candidate| {
                            self.permanent_is_legal_target_for_source(
                                candidate,
                                &player.id,
                                &permanent.definition,
                            ) && !self.static_targeting_prohibited(
                                candidate,
                                &player.id,
                                &permanent.definition,
                                false,
                            )
                        })
                        .filter(|candidate| {
                            ability.get("where").is_none_or(|filter| {
                                self.permanent_state_matches(candidate, filter)
                            })
                        })
                        .map(|candidate| candidate.instance_id.clone())
                        .collect::<Vec<_>>();
                    let cost = &ability["costs"][0];
                    for target_id in &equip_targets {
                        let sacrifice_options = if value_kind(cost) == Some("sacrificePermanent") {
                            player
                                .battlefield
                                .iter()
                                .filter(|candidate| candidate.instance_id != *target_id)
                                .filter(|candidate| {
                                    self.permanent_state_matches(candidate, &cost["where"])
                                })
                                .map(|candidate| Some(candidate.instance_id.clone()))
                                .collect::<Vec<_>>()
                        } else {
                            vec![None]
                        };
                        let base_mana_costs = cost["manaCost"]
                            .as_str()
                            .map(|mana_cost| {
                                let targets = BTreeMap::from([(
                                    "equipTarget".to_string(),
                                    TargetRef::Permanent {
                                        instance_id: target_id.clone(),
                                    },
                                )]);
                                let reduction = self.targeting_cost_reduction(
                                    &player.id,
                                    "reduceEquipmentTargetingActivation",
                                    &targets,
                                    Some("equip"),
                                );
                                let counter_reduction = ability
                                    .get("targetCounterCostReduction")
                                    .and_then(|reduction| {
                                        let counter = reduction["counter"].as_str()?;
                                        let amount = integer_value(&reduction["amountPerCounter"])?;
                                        let (target_player, target_card) =
                                            self.permanent_position(target_id)?;
                                        Some(
                                            self.state.players[target_player].battlefield
                                                [target_card]
                                                .counters
                                                .get(counter)
                                                .copied()
                                                .unwrap_or(0)
                                                .saturating_mul(amount),
                                        )
                                    })
                                    .unwrap_or(0);
                                let mut costs = vec![reduce_generic_mana_cost(
                                    mana_cost,
                                    reduction.saturating_add(counter_reduction),
                                )];
                                self.adjust_activation_mana_costs(
                                    &mut costs,
                                    &casting_cost::ActivationCostSubject {
                                        activator: &player.id,
                                        source: permanent,
                                        on_battlefield: true,
                                        class: Some("equip"),
                                        targets: &targets,
                                    },
                                );
                                costs
                            })
                            .unwrap_or_default();
                        let cost_options = sacrifice_options
                            .into_iter()
                            .map(|sacrifice_id| (sacrifice_id, base_mana_costs.clone()))
                            .collect::<Vec<_>>();
                        for (sacrifice_id, mana_costs) in cost_options {
                            let excluded = sacrifice_id.iter().cloned().collect::<BTreeSet<_>>();
                            let Some(payment) = session.payment_for_mana_costs(
                                player_index,
                                &mana_costs,
                                &excluded,
                                None,
                            )?
                            else {
                                continue;
                            };
                            let mut decisions = BTreeMap::from([
                                ("equip".to_string(), Value::Bool(true)),
                                (
                                    "abilityRuleIndex".to_string(),
                                    Value::from(rule_index as u64),
                                ),
                                ("manaPayment".to_string(), mana_payment_decision(&payment)),
                            ]);
                            if !payment.pool_indices.is_empty() {
                                decisions.insert(
                                    "manaPoolPayment".to_string(),
                                    json!(payment.pool_indices),
                                );
                            }
                            if let Some(sacrifice_id) = sacrifice_id {
                                decisions.insert(
                                    "equipSacrifice".to_string(),
                                    Value::String(sacrifice_id),
                                );
                            }
                            // The legal action commits a target designation before
                            // any payment. Equip's public stack producer preserves
                            // these decisions; resolution must never mint identity.
                            self.capture_target_incarnation(
                                &mut decisions,
                                "equipTarget",
                                &TargetRef::Permanent {
                                    instance_id: target_id.clone(),
                                },
                            )?;
                            actions.push(LegalAction {
                                id: format!(
                                    "equip:{}:{rule_index}:{target_id}",
                                    permanent.instance_id,
                                ),
                                kind: ActionKind::ActivateAbility,
                                player_id: player.id.clone(),
                                label: format!(
                                    "Equip {} to {}",
                                    permanent.definition.name,
                                    self.card_name_for_instance(target_id),
                                ),
                                card_instance_id: Some(permanent.instance_id.clone()),
                                payment_sources: payment
                                    .activations
                                    .iter()
                                    .map(|activation| activation.source_id.clone())
                                    .collect(),
                                decisions,
                                targets: BTreeMap::from([(
                                    "equipTarget".to_string(),
                                    TargetRef::Permanent {
                                        instance_id: target_id.clone(),
                                    },
                                )]),
                                target_order: vec!["equipTarget".to_string()],
                                attacker_id: None,
                                blocker_id: None,
                            });
                        }
                    }
                }
            }
        }
        if active_main && self.state.stack.is_empty() {
            for permanent in player
                .battlefield
                .iter()
                .filter(|permanent| is_room_definition(&permanent.definition))
            {
                for (door_index, mana_cost) in room_mana_costs(&permanent.definition)
                    .into_iter()
                    .enumerate()
                {
                    if permanent
                        .flags
                        .get(&format!("roomDoor{door_index}Unlocked"))
                        .copied()
                        .unwrap_or(false)
                    {
                        continue;
                    }
                    let Some(payment) = session.payment_for_mana_costs(
                        player_index,
                        std::slice::from_ref(&mana_cost),
                        &BTreeSet::new(),
                        None,
                    )?
                    else {
                        continue;
                    };
                    let mut decisions = BTreeMap::from([
                        ("roomUnlockDoor".to_string(), Value::from(door_index)),
                        ("manaPayment".to_string(), mana_payment_decision(&payment)),
                    ]);
                    if !payment.pool_indices.is_empty() {
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                    }
                    actions.push(LegalAction {
                        id: format!("unlockRoom:{}:{door_index}", permanent.instance_id),
                        kind: ActionKind::ActivateAbility,
                        player_id: player.id.clone(),
                        label: format!(
                            "Unlock door {} of {} ({mana_cost})",
                            door_index + 1,
                            permanent.definition.name
                        ),
                        card_instance_id: Some(permanent.instance_id.clone()),
                        payment_sources: payment
                            .activations
                            .iter()
                            .map(|activation| activation.source_id.clone())
                            .collect(),
                        decisions,
                        targets: BTreeMap::new(),
                        target_order: Vec::new(),
                        attacker_id: None,
                        blocker_id: None,
                    });
                }
            }
        }
        for (aura, modifier) in self
            .battlefield_static_modifiers()
            .into_iter()
            .filter(|(_, modifier)| value_kind(modifier) == Some("grantSplinterTwinAbility"))
        {
            let Some(creature_id) = aura.attached_to.as_deref() else {
                continue;
            };
            let Some((creature_player, creature_index)) = self.permanent_position(creature_id)
            else {
                continue;
            };
            let creature = &self.state.players[creature_player].battlefield[creature_index];
            if creature.controller != player.id
                || creature.tapped
                || creature.summoning_sick
                || !self.permanent_is_creature(creature)
            {
                continue;
            }
            let _ = modifier;
            actions.push(LegalAction {
                id: format!("splinterTwin:{creature_id}"),
                kind: ActionKind::ActivateAbility,
                player_id: player.id.clone(),
                label: format!("Create a token copy of {}", creature.definition.name),
                card_instance_id: Some(creature_id.to_string()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([("splinterTwin".to_string(), Value::Bool(true))]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            });
        }
        for (equipment, _) in self
            .battlefield_static_modifiers()
            .into_iter()
            .filter(|(_, modifier)| value_kind(modifier) == Some("grantDragonThroneAbility"))
        {
            let Some(creature_id) = equipment.attached_to.as_deref() else {
                continue;
            };
            let Some((creature_player, creature_index)) = self.permanent_position(creature_id)
            else {
                continue;
            };
            let creature = &self.state.players[creature_player].battlefield[creature_index];
            if creature.controller != player.id
                || creature.tapped
                || creature.summoning_sick
                || !self.permanent_is_creature(creature)
            {
                continue;
            }
            let excluded = BTreeSet::from([creature_id.to_string()]);
            let Some(payment) = session.payment_for_mana_costs(
                player_index,
                &["{2}".to_string()],
                &excluded,
                None,
            )?
            else {
                continue;
            };
            let mut decisions = BTreeMap::from([
                ("dragonThroneAbility".to_string(), Value::Bool(true)),
                (
                    "dragonThroneEquipment".to_string(),
                    Value::String(equipment.instance_id.clone()),
                ),
                ("manaPayment".to_string(), mana_payment_decision(&payment)),
            ]);
            if !payment.pool_indices.is_empty() {
                decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
            }
            actions.push(LegalAction {
                id: format!("dragonThrone:{creature_id}"),
                kind: ActionKind::ActivateAbility,
                player_id: player.id.clone(),
                label: format!("Activate Dragon Throne with {}", creature.definition.name),
                card_instance_id: Some(creature_id.to_string()),
                payment_sources: payment
                    .activations
                    .iter()
                    .map(|activation| activation.source_id.clone())
                    .collect(),
                decisions,
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            });
        }
        for permanent in player.battlefield.iter().filter(|permanent| {
            permanent.flags.get("faceDown") == Some(&true)
                && permanent
                    .printed_definition
                    .as_ref()
                    .is_some_and(is_creature)
                // An instruction's face-down permanent turns up only by morph
                // or disguise (CR 702.37e, 702.168d; `face_status.rs`).
                && (permanent.flags.get(effect_domains::TURNED_FACE_DOWN_BY_EFFECT) != Some(&true)
                    || permanent
                        .printed_definition
                        .as_ref()
                        .is_some_and(|printed| morph_ability(printed).is_some()))
        }) {
            let printed = permanent
                .printed_definition
                .as_ref()
                .expect("face-down creature has printed characteristics");
            let mana_cost = morph_ability(printed)
                .and_then(|ability| ability["cost"]["manaCost"].as_str())
                .unwrap_or(&printed.mana_cost)
                .to_string();
            let Some(payment) = session.payment_for_mana_costs(
                player_index,
                std::slice::from_ref(&mana_cost),
                &BTreeSet::new(),
                None,
            )?
            else {
                continue;
            };
            let mut decisions = BTreeMap::from([
                ("turnFaceUp".to_string(), Value::Bool(true)),
                ("manaPayment".to_string(), mana_payment_decision(&payment)),
            ]);
            if !payment.pool_indices.is_empty() {
                decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
            }
            actions.push(LegalAction {
                id: format!("turnFaceUp:{}", permanent.instance_id),
                kind: ActionKind::ActivateAbility,
                player_id: player.id.clone(),
                label: format!("Turn face up ({mana_cost})"),
                card_instance_id: Some(permanent.instance_id.clone()),
                payment_sources: payment
                    .activations
                    .iter()
                    .map(|activation| activation.source_id.clone())
                    .collect(),
                decisions,
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            });
        }
        actions.extend(session.mana_activation_actions(player_index)?);
        let activatable_permanents = self
            .state
            .players
            .iter()
            .flat_map(|candidate_player| candidate_player.battlefield.iter())
            .filter(|permanent| !permanent.flags.get("phasedOut").copied().unwrap_or(false))
            .filter(|permanent| {
                permanent.controller == player.id
                    || self.effective_rules(permanent).iter().any(|rule| {
                        value_kind(rule) == Some("activatedAbility")
                            && rule["anyPlayerMayActivate"].as_bool() == Some(true)
                    })
            })
            .cloned()
            .collect::<Vec<_>>();
        for permanent in &activatable_permanents {
            if self.player_activations_prohibited(&player.id) {
                continue;
            }
            if self.activation_prohibited(permanent, false) {
                continue;
            }
            let printed_rule_count = permanent.definition.printed_rules().len();
            // Printed indices address the printed layer; granted abilities
            // follow it in grant order (see `granted_activated_abilities`).
            let ability_rules = self
                .effective_rules(permanent)
                .printed()
                .map(|(index, rule)| (index, rule.clone(), false))
                .chain(
                    self.granted_activated_abilities(permanent)
                        .into_iter()
                        .enumerate()
                        .map(|(index, rule)| (printed_rule_count + index, rule, true)),
                )
                .collect::<Vec<_>>();
            for (rule_index, rule, granted) in ability_rules {
                if !activated_rule_supported(&rule)
                    || !activated_rule_usable_from_zone(&rule, "battlefield")
                    || !self.rule_active_for_source(permanent, &rule)
                    || self.activation_limit_reached(permanent, &rule, rule_index)
                    || self.ability_class_activation_prohibited(&rule)
                    || rule.get("activationCondition").is_some_and(|condition| {
                        value_kind(condition) != Some("targetsShareCreatureType")
                            && !self.condition_value_with_source(
                                condition,
                                &player.id,
                                &BTreeMap::new(),
                                Some(permanent),
                            )
                    })
                {
                    continue;
                }
                let Some(mut declarations) = session.declarations_for_activated_rule(
                    &rule,
                    &player.id,
                    &permanent.instance_id,
                )?
                else {
                    continue;
                };
                if let Some(cost) =
                    rule["costs"].as_array().into_iter().flatten().find(|cost| {
                        value_kind(cost) == Some("removeCountersFromControlledPermanents")
                    })
                {
                    let required = integer_value(&cost["count"])
                        .and_then(|count| usize::try_from(count).ok())
                        .unwrap_or(0);
                    // One unit per removable counter: holder, kind, ordinal.
                    let only_source = value_kind(&cost["permanent"]) == Some("self");
                    let mut counter_units = Vec::new();
                    for candidate in player.battlefield.iter().filter(|candidate| {
                        candidate.controller == player.id
                            && if only_source {
                                candidate.instance_id == permanent.instance_id
                            } else {
                                self.permanent_matches_effective_filter(candidate, &cost["where"])
                            }
                    }) {
                        for (kind, available) in &candidate.counters {
                            if cost["counter"]
                                .as_str()
                                .is_some_and(|counter| counter != kind)
                            {
                                continue;
                            }
                            for ordinal in 0..*available {
                                counter_units.push(format!(
                                    "{}\u{1f}{kind}\u{1f}{ordinal}",
                                    candidate.instance_id
                                ));
                            }
                        }
                    }
                    // Units of one holder and kind are interchangeable: keep
                    // each distinct distribution once.
                    let mut distributions = BTreeSet::new();
                    for selection in Self::resolution_selections(
                        &counter_units,
                        required,
                        MAX_DECLARATION_OPTIONS,
                    ) {
                        let mut counts = BTreeMap::<(String, String), i32>::new();
                        for unit in selection {
                            let mut parts = unit.split('\u{1f}');
                            let instance_id = parts.next().unwrap_or_default().to_string();
                            let kind = parts.next().unwrap_or_default().to_string();
                            *counts.entry((instance_id, kind)).or_default() += 1;
                        }
                        distributions.insert(counts);
                    }
                    declarations = declarations
                        .into_iter()
                        .flat_map(|declaration| {
                            distributions.iter().map(move |counts| {
                                let mut expanded = declaration.clone();
                                expanded.decisions.insert(
                                    "activatedCounterRemoval".to_string(),
                                    Value::Array(
                                        counts
                                            .iter()
                                            .map(|((card_instance_id, counter), count)| {
                                                json!({
                                                    "cardInstanceId": card_instance_id,
                                                    "count": count,
                                                    "counter": counter,
                                                })
                                            })
                                            .collect(),
                                    ),
                                );
                                expanded
                            })
                        })
                        .take(MAX_DECLARATION_OPTIONS)
                        .collect();
                    if declarations.is_empty() {
                        continue;
                    }
                }
                if rule["costs"].as_array().into_iter().flatten().any(|cost| {
                    value_kind(cost) == Some("payLoyalty")
                        && value_kind(&cost["amount"]) == Some("negate")
                        && value_kind(&cost["amount"]["operand"]) == Some("decisionResult")
                        && cost["amount"]["operand"]["decisionId"].as_str() == Some("xValue")
                }) {
                    let maximum = permanent
                        .counters
                        .get("loyalty")
                        .copied()
                        .unwrap_or(0)
                        .max(0);
                    declarations = declarations
                        .into_iter()
                        .flat_map(|declaration| {
                            (0..=maximum).map(move |x_value| {
                                let mut expanded = declaration.clone();
                                expanded
                                    .decisions
                                    .insert("xValue".to_string(), Value::from(x_value));
                                expanded
                            })
                        })
                        .take(MAX_DECLARATION_OPTIONS)
                        .collect();
                }
                if let Some(minimum) = rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|cost| value_kind(cost) == Some("exileHistoricManaValue"))
                    .and_then(|cost| integer_value(&cost["minimum"]))
                {
                    let historic_ids = player
                        .graveyard
                        .iter()
                        .filter(|card| {
                            matches_card_filter(&card.definition, &json!({ "kind": "historic" }))
                        })
                        .map(|card| card.instance_id.clone())
                        .collect::<Vec<_>>();
                    let mut selections = Vec::new();
                    for count in 1..=historic_ids.len() {
                        for selection in Self::resolution_selections(&historic_ids, count, 4096) {
                            let total = selection
                                .iter()
                                .filter_map(|instance_id| {
                                    player
                                        .graveyard
                                        .iter()
                                        .find(|card| card.instance_id == *instance_id)
                                })
                                .map(|card| mana_value(&card.definition))
                                .sum::<i32>();
                            if total >= minimum {
                                selections.push(selection);
                                if selections.len() >= MAX_DECLARATION_OPTIONS {
                                    break;
                                }
                            }
                        }
                        if selections.len() >= MAX_DECLARATION_OPTIONS {
                            break;
                        }
                    }
                    declarations = declarations
                        .into_iter()
                        .flat_map(|declaration| {
                            selections.iter().map(move |selection| {
                                let mut expanded = declaration.clone();
                                expanded.decisions.insert(
                                    "historicExileCost".to_string(),
                                    Value::Array(
                                        selection.iter().cloned().map(Value::String).collect(),
                                    ),
                                );
                                expanded
                            })
                        })
                        .collect();
                    if declarations.is_empty() {
                        continue;
                    }
                }
                if let Some(cost) = rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|cost| value_kind(cost) == Some("exileTopMatchingGraveyardCard"))
                    && !player
                        .graveyard
                        .iter()
                        .rev()
                        .any(|card| matches_card_filter(&card.definition, &cost["where"]))
                {
                    continue;
                }
                let has_tap_cost = rule["costs"].as_array().into_iter().flatten().any(|cost| {
                    value_kind(cost) == Some("tap")
                        && matches!(value_kind(&cost["object"]), Some("self" | "abilitySource"))
                });
                if has_tap_cost && self.permanent_cannot_pay_tap_symbol(permanent) {
                    continue;
                }
                let life_cost = rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| value_kind(cost) == Some("payLife"))
                    .filter_map(|cost| {
                        self.numeric_expression_with_source(
                            &cost["amount"],
                            &player.id,
                            Some(permanent),
                        )
                    })
                    .sum::<i32>();
                if player.life < life_cost {
                    continue;
                }
                let loyalty_change = rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| value_kind(cost) == Some("payLoyalty"))
                    .filter_map(|cost| integer_value(&cost["amount"]))
                    .sum::<i32>();
                if loyalty_change < 0
                    && permanent.counters.get("loyalty").copied().unwrap_or(0) < -loyalty_change
                {
                    continue;
                }
                let can_remove_counters = rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| value_kind(cost) == Some("removeCounters"))
                    .all(|cost| Self::remove_counter_cost_has_option(permanent, cost));
                if !can_remove_counters {
                    continue;
                }
                for (declaration_index, declaration) in declarations.into_iter().enumerate() {
                    if !self.activated_nonmana_costs_are_payable(
                        &rule,
                        &player.id,
                        &permanent.instance_id,
                        &declaration.targets,
                    ) {
                        continue;
                    }
                    let loyalty_change = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|cost| value_kind(cost) == Some("payLoyalty"))
                        .filter_map(|cost| {
                            integer_value(&cost["amount"]).or_else(|| {
                                (value_kind(&cost["amount"]) == Some("negate"))
                                    .then(|| {
                                        let operand = &cost["amount"]["operand"];
                                        (value_kind(operand) == Some("decisionResult"))
                                            .then(|| {
                                                operand["decisionId"]
                                                    .as_str()
                                                    .and_then(|id| declaration.decisions.get(id))
                                                    .and_then(Value::as_i64)
                                                    .and_then(|value| i32::try_from(value).ok())
                                                    .map(|value| -value)
                                            })
                                            .flatten()
                                    })
                                    .flatten()
                            })
                        })
                        .sum::<i32>();
                    if loyalty_change < 0
                        && permanent.counters.get("loyalty").copied().unwrap_or(0) < -loyalty_change
                    {
                        continue;
                    }
                    let selected_remove_counter_costs_are_payable = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|cost| value_kind(cost) == Some("removeCounters"))
                        .all(|cost| {
                            Self::remove_counter_cost_is_payable(
                                permanent,
                                cost,
                                &declaration.decisions,
                            )
                        });
                    if !selected_remove_counter_costs_are_payable {
                        continue;
                    }
                    let selected_tap_costs_are_payable = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|cost| {
                            value_kind(cost) == Some("tap")
                                && value_kind(&cost["object"]) == Some("chosenTarget")
                        })
                        .all(|cost| {
                            cost["object"]["id"]
                                .as_str()
                                .and_then(|target_id| declaration.targets.get(target_id))
                                .and_then(|target| match target {
                                    TargetRef::Permanent { instance_id } => {
                                        self.permanent_position(instance_id)
                                    }
                                    _ => None,
                                })
                                .is_some_and(|(target_player, target_index)| {
                                    let candidate = &self.state.players[target_player].battlefield
                                        [target_index];
                                    candidate.controller == player.id && !candidate.tapped
                                })
                        });
                    if !selected_tap_costs_are_payable {
                        continue;
                    }
                    if rule.get("activationCondition").is_some_and(|condition| {
                        !self.condition_value_with_source(
                            condition,
                            &player.id,
                            &declaration.decisions,
                            Some(permanent),
                        )
                    }) {
                        continue;
                    }
                    let mut mana_costs = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|cost| value_kind(cost) == Some("payMana"))
                        .filter_map(|cost| {
                            let x_value = declaration
                                .decisions
                                .get("xValue")
                                .and_then(Value::as_i64)
                                .unwrap_or(0)
                                .max(0);
                            cost["manaCost"].as_str().map(|mana_cost| {
                                mana_cost.replace("{X}", &format!("{{{x_value}}}"))
                            })
                        })
                        .collect::<Vec<_>>();
                    mana_costs.extend(
                        self.additional_activation_mana_costs(permanent, &player.id, false),
                    );
                    if let Some(reduction) = rule
                        .get("manaCostReduction")
                        .and_then(|expression| self.numeric_expression(expression, &player.id))
                        .filter(|reduction| *reduction > 0)
                        && let Some(first_cost) = mana_costs.first_mut()
                    {
                        *first_cost = reduce_generic_mana_cost(first_cost, reduction);
                    }
                    for modifier in rule["activationCostModifiers"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|modifier| {
                            modifier.get("condition").is_none_or(|condition| {
                                self.condition_value_with_source(
                                    condition,
                                    &player.id,
                                    &declaration.decisions,
                                    Some(permanent),
                                )
                            }) && modifier.get("targetCondition").is_none_or(|condition| {
                                let Some(decision_id) = condition["decisionId"].as_str() else {
                                    return false;
                                };
                                declaration.targets.iter().any(|(target_id, target)| {
                                    (target_id == decision_id
                                        || target_id.starts_with(&format!("{decision_id}:")))
                                        && match target {
                                            TargetRef::Permanent { instance_id } => self
                                                .permanent_position(instance_id)
                                                .is_some_and(|(player_index, card_index)| {
                                                    self.permanent_matches_effective_filter(
                                                        &self.state.players[player_index]
                                                            .battlefield[card_index],
                                                        &condition["where"],
                                                    )
                                                }),
                                            TargetRef::Card { instance_id } => self
                                                .card_outside_battlefield(instance_id)
                                                .is_some_and(|card| {
                                                    matches_card_filter(
                                                        &card.definition,
                                                        &condition["where"],
                                                    )
                                                }),
                                            TargetRef::Player { .. }
                                            | TargetRef::StackObject { .. } => false,
                                        }
                                })
                            })
                        })
                    {
                        let Some(first_cost) = mana_costs.first_mut() else {
                            continue;
                        };
                        if value_kind(&modifier["amount"]) == Some("manaCostOf") {
                            *first_cost = reduce_mana_cost_by_mana_cost(
                                first_cost,
                                &permanent.definition.mana_cost,
                            );
                        } else if let Some(reduction) =
                            self.numeric_expression(&modifier["amount"], &player.id)
                        {
                            *first_cost = reduce_generic_mana_cost(first_cost, reduction);
                        }
                    }
                    let activation_reduction = self.activation_class_modifier_amount(
                        "reduceActivationCost",
                        permanent,
                        &rule,
                    );
                    if activation_reduction > 0
                        && let Some(first_cost) = mana_costs.first_mut()
                    {
                        *first_cost = reduce_generic_mana_cost(first_cost, activation_reduction);
                    }
                    self.adjust_activation_mana_costs(
                        &mut mana_costs,
                        &casting_cost::ActivationCostSubject {
                            activator: &player.id,
                            source: permanent,
                            on_battlefield: true,
                            class: casting_cost::activation_rule_class(&rule, loyalty_change != 0),
                            targets: &declaration.targets,
                        },
                    );
                    if loyalty_change != 0 && has_card_type(&permanent.definition, "Planeswalker") {
                        let loyalty_tax = self
                            .battlefield_static_modifiers()
                            .iter()
                            .filter(|(source, modifier)| {
                                source.controller != player.id
                                    && value_kind(modifier)
                                        == Some("increaseOpponentPlaneswalkerLoyaltyActivationCost")
                            })
                            .filter_map(|(_, modifier)| integer_value(&modifier["amount"]))
                            .sum::<i32>();
                        if loyalty_tax > 0 {
                            mana_costs.push(format!("{{{loyalty_tax}}}"));
                        }
                    }
                    if type_line_contains(&permanent.definition.type_line, "Equipment") {
                        let reduction = self.targeting_cost_reduction(
                            &player.id,
                            "reduceEquipmentTargetingActivation",
                            &declaration.targets,
                            Some("activated"),
                        );
                        if reduction > 0
                            && let Some(first_cost) = mana_costs.first_mut()
                        {
                            *first_cost = reduce_generic_mana_cost(first_cost, reduction);
                        }
                    }
                    let waterbend_amount = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|cost| value_kind(cost) == Some("payWaterbend"))
                        .filter_map(|cost| {
                            integer_value(&cost["amount"]).or_else(|| {
                                (value_kind(&cost["amount"]) == Some("decisionResult"))
                                    .then(|| {
                                        declaration
                                            .decisions
                                            .get("xValue")
                                            .and_then(Value::as_i64)
                                            .and_then(|value| i32::try_from(value).ok())
                                    })
                                    .flatten()
                            })
                        })
                        .sum::<i32>()
                        .max(0) as usize;
                    let sacrifice_target_ids = Self::activated_cost_target_ids(&rule);
                    let mut excluded_sources = sacrifice_target_ids
                        .iter()
                        .filter_map(|target_id| declaration.targets.get(target_id))
                        .filter_map(|target| match target {
                            TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                            _ => None,
                        })
                        .collect::<BTreeSet<_>>();
                    if has_tap_cost {
                        excluded_sources.insert(permanent.instance_id.clone());
                    }
                    let waterbend_sources = player
                        .battlefield
                        .iter()
                        .filter(|candidate| {
                            candidate.controller == player.id
                                && !candidate.tapped
                                && !excluded_sources.contains(&candidate.instance_id)
                                && (has_card_type(&candidate.definition, "Artifact")
                                    || self.permanent_is_creature(candidate))
                        })
                        .take(waterbend_amount)
                        .map(|candidate| candidate.instance_id.clone())
                        .collect::<Vec<_>>();
                    excluded_sources.extend(waterbend_sources.iter().cloned());
                    let mut payable_mana_costs = mana_costs.clone();
                    let remaining_waterbend =
                        waterbend_amount.saturating_sub(waterbend_sources.len());
                    if remaining_waterbend > 0 {
                        payable_mana_costs.push(format!("{{{remaining_waterbend}}}"));
                    }
                    if self.activation_mana_can_be_spent_as_any_color(&player.id, permanent) {
                        payable_mana_costs = payable_mana_costs
                            .iter()
                            .map(|cost| mana_cost_as_generic(cost))
                            .collect();
                    }
                    let Some(payment) = session.payment_for_activation_mana_costs(
                        player_index,
                        &payable_mana_costs,
                        &excluded_sources,
                        &permanent.definition,
                    )?
                    else {
                        continue;
                    };
                    let mut decisions = declaration.decisions;
                    decisions.insert(
                        "abilityRuleIndex".to_string(),
                        Value::from(rule_index as u64),
                    );
                    if granted {
                        decisions.insert("grantedAbilityRule".to_string(), rule.clone());
                    }
                    decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                    if !payment.pool_indices.is_empty() {
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                    }
                    decisions.insert("tapSource".to_string(), Value::Bool(has_tap_cost));
                    decisions.insert("activatedLifePayment".to_string(), Value::from(life_cost));
                    decisions.insert("loyaltyChange".to_string(), Value::from(loyalty_change));
                    let label = if payable_mana_costs.is_empty() && waterbend_sources.is_empty() {
                        format!("Activate {}", permanent.definition.name)
                    } else {
                        format!(
                            "Activate {} ({})",
                            permanent.definition.name,
                            if waterbend_amount > 0 {
                                format!("waterbend {waterbend_amount}")
                            } else {
                                payable_mana_costs.join(" + ")
                            }
                        )
                    };
                    let mut payment_sources = waterbend_sources;
                    payment_sources.extend(
                        payment
                            .activations
                            .iter()
                            .map(|activation| activation.source_id.clone()),
                    );
                    actions.push(LegalAction {
                        id: format!(
                            "activate:{}:{rule_index}:{declaration_index}",
                            permanent.instance_id
                        ),
                        kind: ActionKind::ActivateAbility,
                        player_id: player.id.clone(),
                        label,
                        card_instance_id: Some(permanent.instance_id.clone()),
                        payment_sources,
                        decisions,
                        targets: declaration.targets,
                        target_order: declaration.target_order,
                        attacker_id: None,
                        blocker_id: None,
                    });
                }
            }
        }
        for (permission_index, permission) in
            self.state
                .rule_modifiers
                .iter()
                .enumerate()
                .filter(|(_, modifier)| {
                    value_kind(modifier) == Some("lifeForManaPermission")
                        && modifier["playerId"].as_str() == Some(player.id.as_str())
                        && modifier["expiresAfterTurn"].as_u64()
                            == Some(u64::from(self.state.turn_number))
                })
        {
            let life = integer_value(&permission["life"]).unwrap_or(1).max(1);
            let symbol = permission["symbol"].as_str().unwrap_or("C");
            if player.life >= life {
                actions.push(LegalAction {
                    id: format!(
                        "lifeMana:{}:{permission_index}:{}",
                        player.id,
                        self.state.events.len()
                    ),
                    kind: ActionKind::ActivateAbility,
                    player_id: player.id.clone(),
                    label: format!("Pay {life} life: Add {{{symbol}}}"),
                    card_instance_id: None,
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::from([
                        ("manaAbility".to_string(), Value::Bool(true)),
                        ("lifeForMana".to_string(), Value::Bool(true)),
                        ("lifePaid".to_string(), Value::from(life)),
                        ("manaProduced".to_string(), json!([symbol])),
                    ]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                });
            }
        }
        actions.push(LegalAction {
            id: format!("pass:{}:{}", player.id, self.state.events.len()),
            kind: ActionKind::PassPriority,
            player_id: player.id.clone(),
            label: "Pass priority".to_string(),
            card_instance_id: None,
            payment_sources: Vec::new(),
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
            target_order: Vec::new(),
            attacker_id: None,
            blocker_id: None,
        });
        if self.state.stack.iter().any(|object| {
            stack_object_is_spell(object)
                && (has_keyword(&object.card.definition, "splitSecond")
                    || self
                        .battlefield_static_modifiers()
                        .iter()
                        .any(|(source, modifier)| {
                            value_kind(modifier) == Some("grantKeywordToSpells")
                                && modifier["keyword"].as_str() == Some("splitSecond")
                                && self.event_player_reference_matches(
                                    &modifier["player"],
                                    source,
                                    &object.controller,
                                )
                                && Self::static_card_filter_matches(
                                    source,
                                    &object.card.definition,
                                    &modifier["where"],
                                )
                        }))
        }) {
            actions.retain(|action| {
                action.kind == ActionKind::PassPriority
                    || (action.kind == ActionKind::ActivateAbility
                        && action.decisions.get("manaAbility") == Some(&Value::Bool(true)))
            });
        }
        // CR 702.26b: phasing keeps the object in its battlefield vector, but
        // it cannot be an action source. Cover all specialized generators too
        // (equip, mana, room, morph, etc.), not only ordinary activated rules.
        let phased_out_sources = self
            .state
            .players
            .iter()
            .flat_map(|candidate| candidate.battlefield.iter())
            .filter(|card| card.flags.get("phasedOut").copied().unwrap_or(false))
            .map(|card| card.instance_id.as_str())
            .collect::<BTreeSet<_>>();
        actions.retain(|action| {
            action
                .card_instance_id
                .as_deref()
                .is_none_or(|source| !phased_out_sources.contains(source))
        });
        let elapsed = started.elapsed();
        if elapsed >= Duration::from_millis(500) {
            eprintln!(
                "[engine-slow] legal-priority elapsedMs={} turn={} step={:?} player={} hand={} battlefield={} stack={} options={}",
                elapsed.as_millis(),
                self.state.turn_number,
                self.state.step,
                player.id,
                player.hand.len(),
                player.battlefield.len(),
                self.state.stack.len(),
                actions.len(),
            );
        }
        Ok(actions)
    }

    fn choose_action(
        &self,
        provider: &mut dyn DecisionProvider,
        request: EngineDecisionRequest,
    ) -> Result<LegalAction, EngineError> {
        self.check_quantity_failure()?;
        if request.options.len() > 1 {
            self.branching_decision_sequence
                .set(self.branching_decision_sequence.get().saturating_add(1));
        }
        self.check_quantity_failure()?;
        let option_index = provider.choose(&self.state, &request)?;
        request.options.get(option_index).cloned().ok_or_else(|| {
            EngineError::new(format!(
                "decision provider selected invalid option {option_index} for {}",
                request.id
            ))
        })
    }

    fn choose_number(
        &self,
        provider: &mut dyn DecisionProvider,
        request_id: String,
        player_id: String,
        decision_id: String,
        minimum: i32,
        maximum: i32,
        prompt: String,
        source_card_instance_id: Option<String>,
    ) -> Result<i32, EngineError> {
        self.check_quantity_failure()?;
        if maximum < minimum {
            return Err(EngineError::new(
                "number selection maximum is below its minimum",
            ));
        }
        let request = EngineDecisionRequest {
            id: request_id,
            kind: DecisionKind::ResolutionChoice,
            player_id: player_id.clone(),
            source_card: None,
            source_card_instance_id: source_card_instance_id.clone(),
            choice: Some(DecisionChoice::NumberSelection {
                decision_id: decision_id.clone(),
                minimum,
                maximum,
                prompt: prompt.clone(),
            }),
            options: vec![LegalAction {
                id: format!("choose-number:{decision_id}"),
                kind: ActionKind::ChooseResolution,
                player_id,
                label: prompt,
                card_instance_id: source_card_instance_id,
                payment_sources: Vec::new(),
                decisions: BTreeMap::new(),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            }],
        };
        if maximum > minimum {
            self.branching_decision_sequence
                .set(self.branching_decision_sequence.get().saturating_add(1));
        }
        self.check_quantity_failure()?;
        let selected = provider.choose_number(&self.state, &request)?;
        if !(minimum..=maximum).contains(&selected) {
            return Err(EngineError::new(format!(
                "decision provider selected number {selected} outside {minimum}..={maximum} for {}",
                request.id
            )));
        }
        Ok(selected)
    }

    fn hand_position(&self, player_index: usize, instance_id: &str) -> Result<usize, EngineError> {
        self.state.players[player_index]
            .hand
            .iter()
            .position(|card| card.instance_id == instance_id)
            .ok_or_else(|| EngineError::new(format!("card is not in hand: {instance_id}")))
    }

    fn take_action_source_card(
        &mut self,
        player_index: usize,
        action: &LegalAction,
    ) -> Result<(CardInstance, card_zone_transition::CardMovementSource), EngineError> {
        let instance_id = action
            .card_instance_id
            .as_deref()
            .ok_or_else(|| EngineError::new("card action has no source card"))?;
        let source_zone = action
            .decisions
            .get("castSourceZone")
            .and_then(Value::as_str)
            .unwrap_or("hand");
        let movement_source = self
            .prepare_card_movement_source(instance_id, None)?
            .filter(|source| source.zone.name() == source_zone)
            .ok_or_else(|| EngineError::new("card action source identity/zone is unavailable"))?;
        let card = match source_zone {
            "hand" => {
                let mut found = None;
                for candidate in &mut self.state.players {
                    if let Some(card_index) = candidate
                        .hand
                        .iter()
                        .position(|card| card.instance_id == instance_id)
                    {
                        found = Some(candidate.hand.remove(card_index));
                        break;
                    }
                }
                found.ok_or_else(|| {
                    EngineError::new(format!(
                        "card is not in declared source zone {source_zone}: {instance_id}"
                    ))
                })?
            }
            "exile" | "graveyard" => {
                let mut found = None;
                for candidate in &mut self.state.players {
                    let zone = if source_zone == "exile" {
                        &mut candidate.exile
                    } else {
                        &mut candidate.graveyard
                    };
                    if let Some(card_index) =
                        zone.iter().position(|card| card.instance_id == instance_id)
                    {
                        found = Some(zone.remove(card_index));
                        break;
                    }
                }
                found.ok_or_else(|| {
                    EngineError::new(format!(
                        "card is not in declared source zone {source_zone}: {instance_id}"
                    ))
                })?
            }
            "commandZone" => {
                let zone = &mut self.state.players[player_index].command_zone;
                let card_index = zone
                    .iter()
                    .position(|card| card.instance_id == instance_id)
                    .ok_or_else(|| {
                        EngineError::new(format!(
                            "card is not in declared source zone {source_zone}: {instance_id}"
                        ))
                    })?;
                zone.remove(card_index)
            }
            "library" => {
                let zone = &mut self.state.players[player_index].library;
                let card_index = zone
                    .iter()
                    .position(|card| card.instance_id == instance_id)
                    .ok_or_else(|| {
                        EngineError::new(format!(
                            "card is not in declared source zone {source_zone}: {instance_id}"
                        ))
                    })?;
                if card_index + 1 != zone.len()
                    && !resolution_casting::observed_library_position_admitted(&action.decisions)
                {
                    return Err(EngineError::new("only the top library card can be played"));
                }
                zone.remove(card_index)
            }
            _ => {
                return Err(EngineError::new(format!(
                    "unsupported card action source zone: {source_zone}"
                )));
            }
        };
        self.state
            .permissions
            .retain(|permission| permission["cardInstanceId"].as_str() != Some(instance_id));
        Ok((card, movement_source))
    }

    fn validate_splice_selection(
        &self,
        action: &LegalAction,
        receiving_spell: &CardDefinition,
    ) -> Result<Vec<Value>, EngineError> {
        let selected_values = match action.decisions.get("splicedCards") {
            Some(value) => value
                .as_array()
                .ok_or_else(|| EngineError::new("splicedCards must be an array"))?,
            None => {
                if action.decisions.contains_key("spliceManaCosts") {
                    return Err(EngineError::new(
                        "splice mana costs were declared without a spliced card",
                    ));
                }
                return Ok(Vec::new());
            }
        };
        let selected_ids = selected_values
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .ok_or_else(|| EngineError::new("a spliced card id is invalid"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if selected_ids.iter().collect::<BTreeSet<_>>().len() != selected_ids.len() {
            return Err(EngineError::new(
                "the same card cannot be spliced onto a spell more than once",
            ));
        }
        if action
            .card_instance_id
            .as_deref()
            .is_some_and(|casting_id| {
                selected_ids
                    .iter()
                    .any(|selected_id| *selected_id == casting_id)
            })
        {
            return Err(EngineError::new(
                "the spell being cast cannot also provide a splice ability",
            ));
        }

        let player_index = self.player_index(&action.player_id)?;
        let mut expected_mana_costs = Vec::new();
        let mut spliced_rules = Vec::new();
        for instance_id in selected_ids {
            let splice_card = self.state.players[player_index]
                .hand
                .iter()
                .find(|card| card.instance_id == instance_id)
                .ok_or_else(|| EngineError::new("a spliced card is no longer in hand"))?;
            let ability = splice_ability(&splice_card.definition)
                .ok_or_else(|| EngineError::new("the selected card does not have splice"))?;
            if !matches_card_filter(receiving_spell, &ability["onto"]) {
                return Err(EngineError::new(
                    "the selected splice ability does not match the receiving spell",
                ));
            }
            let rules = scoped_splice_spell_rules(splice_card);
            if rules.is_empty() || !rules.iter().all(spell_rule_supported) {
                return Err(EngineError::new(
                    "the selected splice effects are not executable",
                ));
            }
            spliced_rules.extend(rules);
            if let Some(mana_cost) = ability["cost"]["manaCost"].as_str() {
                expected_mana_costs.push(mana_cost.to_string());
            }
        }
        let declared_mana_costs = action
            .decisions
            .get("spliceManaCosts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|value| {
                value
                    .as_str()
                    .map(ToOwned::to_owned)
                    .ok_or_else(|| EngineError::new("a splice mana cost is invalid"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if declared_mana_costs != expected_mana_costs {
            return Err(EngineError::new(
                "the declared splice mana costs do not match the selected cards",
            ));
        }
        Ok(spliced_rules)
    }

    fn validate_escape_selection(
        &self,
        action: &LegalAction,
        escaping_card: &CardDefinition,
    ) -> Result<(), EngineError> {
        let uses_escape = action
            .decisions
            .get("useEscape")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let Some(ability) = escape_ability(escaping_card) else {
            if uses_escape || action.decisions.contains_key("escapeExileCards") {
                return Err(EngineError::new(
                    "escape was declared for a card without a supported escape ability",
                ));
            }
            return Ok(());
        };
        let exile_cost = &ability["costs"][1];
        let decision_id = exile_cost["decisionId"]
            .as_str()
            .ok_or_else(|| EngineError::new("escape exile decision id is missing"))?;
        if !uses_escape {
            if action.decisions.contains_key(decision_id) {
                return Err(EngineError::new(
                    "escape cards were selected without using escape",
                ));
            }
            return Ok(());
        }
        if action
            .decisions
            .get("castSourceZone")
            .and_then(Value::as_str)
            != Some("graveyard")
        {
            return Err(EngineError::new(
                "escape can cast its card only from its controller's graveyard",
            ));
        }
        let selected = action
            .decisions
            .get(decision_id)
            .and_then(Value::as_array)
            .ok_or_else(|| EngineError::new("escape graveyard selection is missing"))?;
        let selected_ids = selected
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .ok_or_else(|| EngineError::new("an escape card id is invalid"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if selected_ids.iter().collect::<BTreeSet<_>>().len() != selected_ids.len() {
            return Err(EngineError::new(
                "the same graveyard card cannot pay an escape cost twice",
            ));
        }
        if action.card_instance_id.as_deref().is_some_and(|source_id| {
            selected_ids
                .iter()
                .any(|selected_id| *selected_id == source_id)
        }) {
            return Err(EngineError::new(
                "the escaping card cannot exile itself to pay its escape cost",
            ));
        }
        let player_index = self.player_index(&action.player_id)?;
        let selected_cards = selected_ids
            .iter()
            .map(|instance_id| {
                self.state.players[player_index]
                    .graveyard
                    .iter()
                    .find(|card| {
                        card.instance_id == *instance_id
                            && matches_card_filter(&card.definition, &exile_cost["where"])
                    })
                    .ok_or_else(|| {
                        EngineError::new(
                            "every escape payment card must remain in the caster's graveyard",
                        )
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        if !keyword_programs::escape_selection_satisfies(
            exile_cost,
            selected_cards.iter().map(|card| &card.definition),
        ) {
            return Err(EngineError::new(
                "the selected escape cards do not pay the escape exile cost",
            ));
        }
        Ok(())
    }

    fn validate_impending_cast(
        &self,
        action: &LegalAction,
        card: &CardDefinition,
    ) -> Result<(), EngineError> {
        if action
            .decisions
            .get("useImpending")
            .and_then(Value::as_bool)
            != Some(true)
        {
            return Ok(());
        }
        if impending_ability(card).is_none() {
            return Err(EngineError::new(
                "impending was declared for a card without impending",
            ));
        }
        if action
            .decisions
            .get("castSourceZone")
            .and_then(Value::as_str)
            != Some("hand")
        {
            return Err(EngineError::new(
                "impending can be chosen only while casting its card from hand",
            ));
        }
        Ok(())
    }

    fn splice_cost_target_ids(&self, action: &LegalAction) -> Vec<String> {
        let Ok(player_index) = self.player_index(&action.player_id) else {
            return Vec::new();
        };
        action
            .decisions
            .get("splicedCards")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|instance_id| {
                let card = self.state.players[player_index]
                    .hand
                    .iter()
                    .find(|card| card.instance_id == instance_id)?;
                let cost = &splice_ability(&card.definition)?["cost"];
                matches!(
                    value_kind(cost),
                    Some("sacrificePermanent" | "discardCard" | "tap")
                )
                .then(|| format!("spliceCost:{instance_id}"))
            })
            .collect()
    }

    fn apply_splice_costs(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let player_index = self.player_index(&action.player_id)?;
        let selected_ids = action
            .decisions
            .get("splicedCards")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect::<Vec<_>>();
        let costs = selected_ids
            .iter()
            .map(|instance_id| {
                let card = self.state.players[player_index]
                    .hand
                    .iter()
                    .find(|card| card.instance_id == *instance_id)
                    .ok_or_else(|| EngineError::new("a spliced card is no longer in hand"))?;
                let ability = splice_ability(&card.definition)
                    .ok_or_else(|| EngineError::new("the selected card no longer has splice"))?;
                Ok((instance_id.clone(), ability["cost"].clone()))
            })
            .collect::<Result<Vec<_>, EngineError>>()?;
        for (instance_id, cost) in costs {
            self.apply_keyword_cost(
                action,
                &cost,
                &format!("spliceCost:{instance_id}"),
                provider,
            )?;
        }
        Ok(())
    }

    fn apply_escape_costs(
        &mut self,
        action: &LegalAction,
        escaping_card: &CardDefinition,
    ) -> Result<(), EngineError> {
        if action.decisions.get("useEscape").and_then(Value::as_bool) != Some(true) {
            return Ok(());
        }
        let ability = escape_ability(escaping_card)
            .ok_or_else(|| EngineError::new("escape cost is missing"))?;
        let decision_id = ability["costs"][1]["decisionId"]
            .as_str()
            .ok_or_else(|| EngineError::new("escape exile decision id is missing"))?;
        let selected_ids = action.decisions[decision_id]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect::<Vec<_>>();
        let player_index = self.player_index(&action.player_id)?;
        let mut exiled_ids = Vec::with_capacity(selected_ids.len());
        for instance_id in selected_ids {
            let card_index = self.state.players[player_index]
                .graveyard
                .iter()
                .position(|card| card.instance_id == instance_id)
                .ok_or_else(|| EngineError::new("escape payment card left the graveyard"))?;
            let exiled = self.take_zone_card_for_movement(player_index, "graveyard", card_index)?;
            exiled_ids.push(exiled.instance_id.clone());
            self.put_owned_card_into_exile(player_index, exiled)?;
        }
        self.record_event(
            "cardsExiledForEscape",
            Some(action.player_id.clone()),
            action.card_instance_id.clone(),
            json!({ "cardIds": exiled_ids }),
        );
        self.enqueue_cards_left_graveyard_triggers(&action.player_id, &exiled_ids);
        Ok(())
    }

    fn apply_payment(
        &mut self,
        player_index: usize,
        action: &LegalAction,
    ) -> Result<Vec<CardInstance>, EngineError> {
        if mana_postcost_ordered::is_ordered_payment(&action.decisions) {
            return self.apply_ordered_mana_payment(player_index, action);
        }

        let mut pool_indices = action
            .decisions
            .get("manaPoolPayment")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|value| {
                value
                    .as_u64()
                    .and_then(|index| usize::try_from(index).ok())
                    .ok_or_else(|| EngineError::new("mana-pool payment has an invalid index"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        pool_indices.sort_unstable();
        if pool_indices
            .windows(2)
            .any(|indices| indices[0] == indices[1])
            || pool_indices
                .last()
                .is_some_and(|index| *index >= self.state.players[player_index].mana_pool.len())
        {
            return Err(EngineError::new(
                "mana-pool payment does not reference distinct available mana",
            ));
        }
        for pool_index in pool_indices.into_iter().rev() {
            self.state.players[player_index]
                .mana_pool
                .remove(pool_index);
        }
        let mut tapped_sources = Vec::new();
        let assist_player_id = action
            .decisions
            .get("assistPlayerId")
            .and_then(Value::as_str);
        // Convoke and improvise tap permanents as a cost of the spell, not as
        // a {T} cost of the permanent's own ability, so summoning sickness
        // does not apply (CR 302.6, 702.51a, 702.126a).
        let spell_tap_sources = ["convokeSources", "improviseSources"]
            .into_iter()
            .filter_map(|key| action.decisions.get(key).and_then(Value::as_array))
            .flatten()
            .filter_map(Value::as_str)
            .collect::<BTreeSet<_>>();
        for source_id in &action.payment_sources {
            let Some((source_player, source_index)) = self.permanent_position(source_id) else {
                return Err(EngineError::new(format!(
                    "mana source is not on the battlefield: {source_id}"
                )));
            };
            let source = &self.state.players[source_player].battlefield[source_index];
            if source.controller != action.player_id
                && assist_player_id != Some(source.controller.as_str())
            {
                return Err(EngineError::new(format!(
                    "mana source is not controlled by the caster or assisting player: {source_id}"
                )));
            }
            let cannot_tap = if spell_tap_sources.contains(source_id.as_str()) {
                source.tapped
            } else {
                self.permanent_cannot_pay_tap_symbol(source)
            };
            if cannot_tap {
                return Err(EngineError::new(format!(
                    "mana source cannot pay its tap symbol: {source_id}"
                )));
            }
            if let Some(source) = self.tap_permanent(source_id)? {
                tapped_sources.push(source);
            }
        }
        let activations = action
            .decisions
            .get("manaPayment")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for activation in activations {
            let life_paid = integer_value(&activation["lifePaid"]).unwrap_or(0);
            if value_kind(&activation) == Some("manaPaymentMetadata") {
                continue;
            }
            if value_kind(&activation) == Some("phyrexianManaPayment") {
                if self.state.players[player_index].life < life_paid {
                    return Err(EngineError::new(format!(
                        "{} cannot pay {life_paid} life for Phyrexian mana",
                        self.state.players[player_index].id
                    )));
                }
                self.state.players[player_index].life -= life_paid;
                self.record_event(
                    "lifePaid",
                    Some(self.state.players[player_index].id.clone()),
                    action.card_instance_id.clone(),
                    json!({ "amount": life_paid, "reason": "phyrexianMana" }),
                );
                continue;
            }
            if self.state.players[player_index].life < life_paid {
                return Err(EngineError::new(format!(
                    "{} cannot pay {life_paid} life for a mana ability",
                    self.state.players[player_index].id
                )));
            }
            self.state.players[player_index].life -= life_paid;
            let source_id = activation["sourceId"].as_str().map(ToOwned::to_owned);
            let source = source_id
                .as_ref()
                .and_then(|source_id| self.permanent_position(source_id))
                .map(|(source_player, source_index)| {
                    self.state.players[source_player].battlefield[source_index].clone()
                });
            let mana_player_id = source
                .as_ref()
                .map(|source| source.controller.clone())
                .unwrap_or_else(|| self.state.players[player_index].id.clone());
            self.record_event(
                "manaAbilityActivated",
                Some(mana_player_id),
                source_id.clone(),
                activation.clone(),
            );
            if activation["sacrificesSource"].as_bool() == Some(true)
                && let Some(source_id) = &source_id
                && self.permanent_position(source_id).is_some()
            {
                self.move_permanent_to_graveyard(source_id, "sacrificed")?;
            }
            if let Some(source) = source {
                let mana = activation["mana"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>();
                self.enqueue_mana_ability_activated_triggers(&source, &mana);
            }
        }
        Ok(tapped_sources)
    }

    fn validate_convoke_payment(
        &self,
        action: &LegalAction,
        card: &CardDefinition,
    ) -> Result<(), EngineError> {
        let requested_count = action
            .decisions
            .get("convokeCount")
            .and_then(Value::as_u64)
            .and_then(|count| usize::try_from(count).ok())
            .unwrap_or(0);
        let sources = action
            .decisions
            .get("convokeSources")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>();
        if requested_count == 0 && sources.is_empty() {
            return Ok(());
        }
        if !self.card_has_convoke(card, &action.player_id) {
            return Err(EngineError::new("the spell does not have convoke"));
        }
        if sources.len() != requested_count
            || sources.iter().collect::<BTreeSet<_>>().len() != sources.len()
        {
            return Err(EngineError::new(
                "convoke must use the declared number of distinct creatures",
            ));
        }
        for source_id in sources {
            let Some((player_index, card_index)) = self.permanent_position(source_id) else {
                return Err(EngineError::new(
                    "a convoke creature is no longer on the battlefield",
                ));
            };
            let permanent = &self.state.players[player_index].battlefield[card_index];
            if permanent.controller != action.player_id
                || permanent.tapped
                || !self.permanent_is_creature(permanent)
                || !action
                    .payment_sources
                    .iter()
                    .any(|source| source == source_id)
            {
                return Err(EngineError::new(
                    "a selected creature can no longer pay the convoke cost",
                ));
            }
        }
        Ok(())
    }

    fn validate_improvise_payment(
        &self,
        action: &LegalAction,
        card: &CardDefinition,
    ) -> Result<(), EngineError> {
        let requested_count = action
            .decisions
            .get("improviseCount")
            .and_then(Value::as_u64)
            .and_then(|count| usize::try_from(count).ok())
            .unwrap_or(0);
        let sources = action
            .decisions
            .get("improviseSources")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>();
        if requested_count == 0 && sources.is_empty() {
            return Ok(());
        }
        if !self.card_has_improvise(card, &action.player_id) {
            return Err(EngineError::new("the spell does not have improvise"));
        }
        if sources.len() != requested_count
            || sources.iter().collect::<BTreeSet<_>>().len() != sources.len()
        {
            return Err(EngineError::new(
                "improvise must use the declared number of distinct artifacts",
            ));
        }
        let generic_cost = self
            .checked_casting_mana_costs(
                card,
                &action.player_id,
                &action.decisions,
                action
                    .card_instance_id
                    .as_deref()
                    .and_then(|id| self.card_outside_battlefield(id)),
            )?
            .iter()
            .map(|cost| mana_cost_generic_amount(cost).max(0) as usize)
            .sum::<usize>();
        if requested_count > generic_cost {
            return Err(EngineError::new(
                "improvise cannot pay more than the spell's generic mana cost",
            ));
        }
        for source_id in sources {
            let Some((player_index, card_index)) = self.permanent_position(source_id) else {
                return Err(EngineError::new(
                    "an improvise artifact is no longer on the battlefield",
                ));
            };
            let permanent = &self.state.players[player_index].battlefield[card_index];
            if permanent.controller != action.player_id
                || permanent.tapped
                || !has_card_type(&permanent.definition, "Artifact")
                || !action
                    .payment_sources
                    .iter()
                    .any(|source| source == source_id)
            {
                return Err(EngineError::new(
                    "a selected artifact can no longer pay the improvise cost",
                ));
            }
        }
        Ok(())
    }

    fn validate_teamwork_payment(
        &self,
        action: &LegalAction,
        card: &CardDefinition,
    ) -> Result<(), EngineError> {
        let mut all_sources = BTreeSet::new();
        for (rule_index, ability) in card
            .printed_rules()
            .iter()
            .enumerate()
            .filter(|(_, rule)| value_kind(rule) == Some("keywordAbility"))
            .filter_map(|(rule_index, rule)| {
                teamwork_ability_supported(&rule["ability"])
                    .then_some((rule_index, &rule["ability"]))
            })
        {
            let sources = action
                .decisions
                .get(&teamwork_decision_id(rule_index))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>();
            if sources.is_empty() {
                continue;
            }
            let mut total_power = 0;
            for source_id in sources {
                if !all_sources.insert(source_id) {
                    return Err(EngineError::new(
                        "a creature cannot pay more than one teamwork cost",
                    ));
                }
                let Some((player_index, card_index)) = self.permanent_position(source_id) else {
                    return Err(EngineError::new(
                        "a teamwork creature is no longer on the battlefield",
                    ));
                };
                let permanent = &self.state.players[player_index].battlefield[card_index];
                if permanent.controller != action.player_id
                    || permanent.tapped
                    || !self.permanent_is_creature(permanent)
                    || action
                        .payment_sources
                        .iter()
                        .any(|payment_source| payment_source == source_id)
                {
                    return Err(EngineError::new(
                        "a selected creature can no longer pay the teamwork cost",
                    ));
                }
                total_power += self.current_power(permanent);
            }
            let minimum_power = integer_value(&ability["minimumPower"]).unwrap_or(0).max(0);
            if total_power < minimum_power {
                return Err(EngineError::new(format!(
                    "teamwork requires total power {minimum_power} or greater"
                )));
            }
        }
        Ok(())
    }

    fn apply_teamwork_costs(
        &mut self,
        action: &LegalAction,
        card: &CardDefinition,
    ) -> Result<Vec<CardInstance>, EngineError> {
        let source_ids = card
            .printed_rules()
            .iter()
            .enumerate()
            .filter(|(_, rule)| {
                value_kind(rule) == Some("keywordAbility")
                    && teamwork_ability_supported(&rule["ability"])
            })
            .flat_map(|(rule_index, _)| {
                action
                    .decisions
                    .get(&teamwork_decision_id(rule_index))
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
            })
            .collect::<Vec<_>>();
        let mut tapped_sources = Vec::new();
        for source_id in source_ids {
            if let Some(mut source) = self.tap_permanent(&source_id)? {
                source.flags.insert("paidTeamworkCost".to_string(), true);
                tapped_sources.push(source);
            }
        }
        Ok(tapped_sources)
    }

    fn tap_permanent(&mut self, instance_id: &str) -> Result<Option<CardInstance>, EngineError> {
        let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
            return Err(EngineError::new(format!(
                "permanent is not on the battlefield: {instance_id}"
            )));
        };
        if self.state.players[player_index].battlefield[card_index].tapped {
            return Ok(None);
        }
        self.state.players[player_index].battlefield[card_index].tapped = true;
        let source = self.state.players[player_index].battlefield[card_index].clone();
        self.record_event(
            "permanentTapped",
            Some(source.controller.clone()),
            Some(source.instance_id.clone()),
            json!({}),
        );
        Ok(Some(source))
    }

    fn refresh_control_effects(&mut self) {
        self.expire_watched_durations();
        let expired = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                matches!(
                    value_kind(modifier),
                    Some(
                        "controlWhileSourceTapped"
                            | "controlWhileSourceAttached"
                            | "controlWhileSourceControlled"
                            | "controlWhileSourceState"
                    )
                )
            })
            .filter(|modifier| {
                if let Some(lapsed) = self.source_state_control_lapsed(modifier) {
                    return lapsed;
                }
                let Some(source_id) = modifier["sourceCardInstanceId"].as_str() else {
                    return true;
                };
                let Some((player_index, card_index)) = self.permanent_position(source_id) else {
                    return true;
                };
                let source = &self.state.players[player_index].battlefield[card_index];
                let source_changed =
                    modifier["sourceController"].as_str() != Some(source.controller.as_str());
                if value_kind(modifier) == Some("controlWhileSourceTapped") {
                    !source.tapped || source_changed
                } else if value_kind(modifier) == Some("controlWhileSourceControlled") {
                    // CR 611.2b, 400.7: a new incarnation is a new object.
                    source_changed
                        || modifier["sourceIdentity"].as_str()
                            != Self::tracked_zone_identity(source)
                } else {
                    source_changed
                        || source.attached_to.as_deref()
                            != modifier["targetCardInstanceId"].as_str()
                }
            })
            .cloned()
            .collect::<Vec<_>>();
        for modifier in &expired {
            let Some(target_id) = modifier["targetCardInstanceId"].as_str() else {
                continue;
            };
            let Some(original_controller) = modifier["originalController"].as_str() else {
                continue;
            };
            if self
                .change_permanent_controller(target_id, original_controller)
                .ok()
                .flatten()
                .is_some()
            {
                self.record_event(
                    "controlChanged",
                    Some(original_controller.to_string()),
                    Some(target_id.to_string()),
                    json!({
                        "restored": true,
                        "sourceCardInstanceId": modifier["sourceCardInstanceId"],
                    }),
                );
            }
        }
        self.state.rule_modifiers.retain(|modifier| {
            !matches!(
                value_kind(modifier),
                Some(
                    "controlWhileSourceTapped"
                        | "controlWhileSourceAttached"
                        | "controlWhileSourceControlled"
                        | "controlWhileSourceState"
                )
            ) || !expired.contains(modifier)
        });

        let attached_control_effects = self
            .battlefield_static_modifiers()
            .into_iter()
            .filter(|(_, modifier)| value_kind(modifier) == Some("controlAttachedPermanent"))
            .filter_map(|(source, _)| {
                source
                    .attached_to
                    .clone()
                    .map(|target_id| (source, target_id))
            })
            .collect::<Vec<_>>();
        for (source, target_id) in attached_control_effects {
            if self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("controlWhileSourceAttached")
                    && modifier["sourceCardInstanceId"].as_str()
                        == Some(source.instance_id.as_str())
                    && modifier["targetCardInstanceId"].as_str() == Some(target_id.as_str())
                    && modifier["sourceController"].as_str() == Some(source.controller.as_str())
            }) {
                continue;
            }
            let Some((target_player, target_index)) = self.permanent_position(&target_id) else {
                continue;
            };
            let original_controller = self.state.players[target_player].battlefield[target_index]
                .controller
                .clone();
            if original_controller == source.controller {
                continue;
            }
            if self
                .change_permanent_controller(&target_id, &source.controller)
                .ok()
                .flatten()
                .is_none()
            {
                continue;
            }
            self.state.rule_modifiers.push(json!({
                "kind": "controlWhileSourceAttached",
                "sourceCardInstanceId": source.instance_id,
                "sourceController": source.controller,
                "targetCardInstanceId": target_id,
                "originalController": original_controller,
            }));
            self.record_event(
                "controlChanged",
                Some(source.controller),
                Some(target_id),
                json!({ "sourceCardInstanceId": source.instance_id }),
            );
        }
    }

    fn copy_stack_object(&mut self, original_stack_id: &str) -> Option<String> {
        if self.check_quantity_failure().is_err() {
            return None;
        }
        let original = self
            .state
            .stack
            .iter()
            .find(|object| object.id == original_stack_id)
            .cloned()?;
        Some(self.copy_stack_object_value(&original, original_stack_id))
    }

    fn copy_stack_object_value(
        &mut self,
        original: &StackObject,
        original_stack_id: &str,
    ) -> String {
        let copy_cant_be_countered =
            counter_protection::copiable_stack_counter_protection(original);
        let original = original.clone();
        self.copy_sequence += 1;
        self.stack_sequence += 1;
        let stack_id = format!("stack:{}", self.stack_sequence);
        let mut card = original.card;
        card.instance_id = format!("copy:spell:{}:{}", card.instance_id, self.copy_sequence);
        cast_events::mark_spell_copy(&mut card.flags);
        let card_id = card.instance_id.clone();
        let copied_definition = card.definition.clone();
        self.state.stack.push(StackObject {
            id: stack_id.clone(),
            controller: original.controller.clone(),
            card,
            cant_be_countered: copy_cant_be_countered,
            exile_on_leave_stack: false,
            ability_kind: original.ability_kind,
            ability_rule: original.ability_rule,
            decisions: original.decisions,
            targets: original.targets,
        });
        self.record_event(
            "stackObjectCopied",
            Some(original.controller.clone()),
            Some(card_id),
            json!({
                "cardName": copied_definition.name.clone(),
                "objectKind": "stackCopy",
                "originalStackId": original_stack_id,
                "stackId": stack_id,
            }),
        );
        let triggers = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter())
            .flat_map(|source| {
                source
                    .definition
                    .printed_rules()
                    .iter()
                    .filter(|rule| {
                        triggered_rule_supported(rule)
                            && triggered_event_variants(&rule["event"])
                                .iter()
                                .any(|event| {
                                    value_kind(event) == Some("spellCopied")
                                        && self.event_player_reference_matches(
                                            &event["player"],
                                            source,
                                            &original.controller,
                                        )
                                        && matches_card_filter(&copied_definition, &event["where"])
                                })
                    })
                    .cloned()
                    .map(|rule| (source.clone(), rule))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        for (source, rule) in triggers {
            self.put_triggered_ability_on_stack_with_decisions(
                &source,
                rule,
                BTreeMap::from([(
                    "triggeringStackId".to_string(),
                    Value::String(stack_id.clone()),
                )]),
            );
            if self.check_quantity_failure().is_err() {
                return stack_id;
            }
        }
        stack_id
    }

    fn suspend_stack_object(
        &mut self,
        stack_id: &str,
        time_counters: i32,
    ) -> Result<(), EngineError> {
        let Some(index) = self
            .state
            .stack
            .iter()
            .position(|object| object.id == stack_id)
        else {
            return Ok(());
        };
        let movement_source = if is_spell_copy(&self.state.stack[index].card) {
            None
        } else {
            Some(self.prepare_stack_card_movement_source(index)?)
        };
        let stack_object = self.take_stack_object_with_lki(index);
        let controller = stack_object.controller;
        let mut card = stack_object.card;
        let card_id = card.instance_id.clone();
        if is_spell_copy(&card) {
            self.record_event(
                "spellCopyCeasedToExist",
                Some(controller),
                Some(card_id),
                json!({ "reason": "suspend", "stackId": stack_id, "zone": "stack" }),
            );
            return Ok(());
        }
        let owner_index = self.player_index(&card.owner)?;
        let movement_source = movement_source.as_ref().ok_or_else(|| {
            EngineError::new("suspended physical spell source identity is missing")
        })?;
        card_zone_transition::reset_movement_card(&mut card, movement_source)?;
        card.flags.insert("suspended".to_string(), true);
        card.counters
            .insert("time".to_string(), time_counters.max(1));
        self.commit_card_zone_transition(
            &mut card,
            movement_source,
            &card_zone_transition::ObjectZone::Exile,
            card_zone_transition::ObjectTransitionReason::Move,
        )?;
        self.state.players[owner_index].exile.push(card);
        self.record_event(
            "cardSuspended",
            Some(controller),
            Some(card_id),
            json!({ "stackId": stack_id, "timeCounters": time_counters.max(1) }),
        );
        Ok(())
    }

    fn apply_priority_action_inner(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let player_index = self.player_index(&action.player_id)?;
        match action.kind {
            ActionKind::PlayLand => {
                let instance_id = action
                    .card_instance_id
                    .as_deref()
                    .ok_or_else(|| EngineError::new("land action has no source card"))?;
                let source_zone = action
                    .decisions
                    .get("castSourceZone")
                    .and_then(Value::as_str)
                    .unwrap_or("hand");
                if self
                    .battlefield_entry_admission_for_id(instance_id, source_zone)
                    .is_prohibited()
                {
                    return Err(EngineError::new(
                        "the land card cannot enter the battlefield from its source zone",
                    ));
                }
                let land_graveyard_destination =
                    self.prepare_card_graveyard_destination(instance_id)?;
                let (mut card, movement_source) =
                    self.take_action_source_card(player_index, action)?;
                card_zone_transition::reset_movement_card(&mut card, &movement_source)?;
                if let Some(face_index) = action
                    .decisions
                    .get("splitFaceIndex")
                    .and_then(Value::as_u64)
                    .and_then(|value| usize::try_from(value).ok())
                    && !apply_split_face(&mut card, face_index)
                {
                    return Err(EngineError::new("modal land face is no longer available"));
                }
                card.controller = action.player_id.clone();
                let used_after_play = i32::try_from(
                    self.state
                        .events
                        .iter()
                        .filter(|event| {
                            event.turn_number == self.state.turn_number
                                && event.kind == "landPlayed"
                                && event.player_id.as_deref() == Some(action.player_id.as_str())
                        })
                        .count(),
                )
                .unwrap_or(i32::MAX)
                .saturating_add(1);
                self.state.players[player_index].land_plays_remaining = 1_i32
                    .saturating_add(self.additional_land_play_count(&action.player_id))
                    .saturating_sub(used_after_play)
                    .max(0);
                self.apply_enter_replacements(&mut card, provider)?;
                if card.flags.remove("enterGraveyardInstead").unwrap_or(false) {
                    let card_id = card.instance_id.clone();
                    let destination = if self.put_owned_card_into_prepared_graveyard(
                        player_index,
                        card_zone_transition::OwnedMovementCard {
                            source: movement_source.clone(),
                            card,
                        },
                        land_graveyard_destination,
                    )? {
                        "graveyard"
                    } else {
                        "exile"
                    };
                    self.record_event(
                        "landPlayed",
                        Some(action.player_id.clone()),
                        Some(card_id.clone()),
                        json!({ "enteredBattlefield": false }),
                    );
                    self.record_event(
                        "permanentEntryReplaced",
                        Some(action.player_id.clone()),
                        Some(card_id),
                        json!({ "destination": destination }),
                    );
                    return Ok(());
                }
                card.summoning_sick = true;
                let card_id = card.instance_id.clone();
                self.commit_card_zone_transition(
                    &mut card,
                    &movement_source,
                    &card_zone_transition::ObjectZone::Battlefield,
                    card_zone_transition::ObjectTransitionReason::Move,
                )?;
                let trigger_source = card.clone();
                self.state.players[player_index].battlefield.push(card);
                if matches!(
                    movement_source.zone,
                    card_zone_transition::ObjectZone::Graveyard(_)
                ) {
                    self.enqueue_cards_left_graveyard_triggers(
                        &movement_source.storage_player_id,
                        &[card_id.clone()],
                    );
                }
                self.record_event(
                    "landPlayed",
                    Some(action.player_id.clone()),
                    Some(card_id.clone()),
                    json!({
                        "fromZone": action.decisions["castSourceZone"]
                            .as_str()
                            .unwrap_or("hand"),
                    }),
                );
                self.enqueue_player_event_triggers("landPlayed", &action.player_id, Some(&card_id));
                if action.decisions["castSourceZone"].as_str() == Some("exile") {
                    self.enqueue_player_event_triggers(
                        "landPlayedFromExile",
                        &action.player_id,
                        Some(&card_id),
                    );
                }
                self.ensure_prepared_spell_copy(&card_id)?;
                self.enqueue_enter_battlefield_triggers(&trigger_source);
                self.check_life_totals();
            }
            ActionKind::CastSpell => {
                let consumes_single_cast_permission = action
                    .card_instance_id
                    .as_deref()
                    .is_some_and(|instance_id| {
                        self.state.permissions.iter().any(|permission| {
                            value_kind(permission) == Some("singleCastThenProhibitPermission")
                                && permission["playerId"].as_str()
                                    == Some(action.player_id.as_str())
                                && permission["cardInstanceId"].as_str() == Some(instance_id)
                                && permission["expiresAfterTurn"]
                                    .as_u64()
                                    .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
                        })
                    });
                let cast_from_command_zone = action
                    .decisions
                    .get("castSourceZone")
                    .and_then(Value::as_str)
                    == Some("commandZone");
                let prepared_source_id = action
                    .decisions
                    .get("preparedSourceInstanceId")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                if let Some(source_id) = prepared_source_id.as_deref() {
                    let Some((controller_index, card_index)) = self.permanent_position(source_id)
                    else {
                        return Err(EngineError::new(
                            "prepared spell source is no longer on the battlefield",
                        ));
                    };
                    let source = &self.state.players[controller_index].battlefield[card_index];
                    if source.controller != action.player_id
                        || !source.flags.get("prepared").copied().unwrap_or(false)
                    {
                        return Err(EngineError::new(
                            "prepared spell source is not prepared for this player",
                        ));
                    }
                }
                let source_definition = action
                    .card_instance_id
                    .as_deref()
                    .and_then(|instance_id| self.card_outside_battlefield(instance_id))
                    .map(|card| card.definition.clone())
                    .ok_or_else(|| EngineError::new("spell source is no longer available"))?;
                let source_definition =
                    adventure::casting_definition(&action.decisions, source_definition)?;
                let source_definition = self.transformed_casting_definition(
                    &action.decisions,
                    action.card_instance_id.as_deref(),
                    source_definition,
                );
                let cast_source_zone = action
                    .decisions
                    .get("castSourceZone")
                    .and_then(Value::as_str)
                    .unwrap_or("hand");
                if self.spell_cast_from_zone_prohibited(
                    &action.player_id,
                    cast_source_zone,
                    &source_definition,
                ) {
                    return Err(EngineError::new(
                        "spell casting from its declared source zone is prohibited",
                    ));
                }
                let delve_maximum = self.checked_delve_payment_maximum(
                    action,
                    &source_definition,
                    action
                        .card_instance_id
                        .as_deref()
                        .and_then(|id| self.card_outside_battlefield(id)),
                )?;
                if action
                    .decisions
                    .get("useAlternativePlayerCounterCost")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    let card_instance_id = action
                        .card_instance_id
                        .as_deref()
                        .ok_or_else(|| EngineError::new("counter-paid cast has no source card"))?;
                    let counter = action
                        .decisions
                        .get("alternativePlayerCounter")
                        .and_then(Value::as_str)
                        .ok_or_else(|| EngineError::new("counter-paid cast has no counter type"))?;
                    let permission = self.state.permissions.iter().find(|permission| {
                        value_kind(permission)
                            == Some("resolutionPlayerCounterAlternativePermission")
                            && permission["cardInstanceId"].as_str() == Some(card_instance_id)
                            && permission["playerId"].as_str() == Some(action.player_id.as_str())
                            && permission["counter"].as_str() == Some(counter)
                    });
                    if permission.is_none() {
                        return Err(EngineError::new(
                            "the player-counter alternative cast is no longer permitted",
                        ));
                    }
                    let required = mana_value(&source_definition).max(0);
                    let available = self.state.players[player_index]
                        .counters
                        .get(counter)
                        .copied()
                        .unwrap_or(0);
                    if available < required {
                        return Err(EngineError::new(
                            "the player no longer has enough counters for the alternative cost",
                        ));
                    }
                    *self.state.players[player_index]
                        .counters
                        .entry(counter.to_string())
                        .or_default() -= required;
                    self.record_event(
                        "playerCountersPaid",
                        Some(action.player_id.clone()),
                        action.card_instance_id.clone(),
                        json!({ "counter": counter, "count": required, "reason": "castingCost" }),
                    );
                }
                let splice_receiving_definition = if action
                    .decisions
                    .get("fused")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    fused_split_definition(&source_definition).ok_or_else(|| {
                        EngineError::new("split card can no longer receive fused splice effects")
                    })?
                } else if let Some(face_index) = action
                    .decisions
                    .get("splitFaceIndex")
                    .and_then(Value::as_u64)
                    .and_then(|value| usize::try_from(value).ok())
                {
                    split_face_definitions(&source_definition)
                        .get(face_index)
                        .cloned()
                        .ok_or_else(|| {
                            EngineError::new("split card face can no longer receive splice effects")
                        })?
                } else {
                    source_definition.clone()
                };
                let spliced_spell_rules =
                    self.validate_splice_selection(action, &splice_receiving_definition)?;
                self.validate_escape_selection(action, &source_definition)?;
                self.validate_impending_cast(action, &source_definition)?;
                self.validate_improvise_payment(action, &source_definition)?;
                self.validate_convoke_payment(action, &source_definition)?;
                self.validate_teamwork_payment(action, &source_definition)?;
                let mut tapped_sources = self.apply_payment(player_index, action)?;
                tapped_sources.extend(self.apply_teamwork_costs(action, &source_definition)?);
                let life_payment = action
                    .decisions
                    .get("castingLifePayment")
                    .and_then(integer_value)
                    .unwrap_or(0)
                    .max(0);
                if self.state.players[player_index].life < life_payment {
                    return Err(EngineError::new(
                        "the player can no longer pay the spell's additional life cost",
                    ));
                }
                if life_payment > 0 {
                    self.state.players[player_index].life -= life_payment;
                    self.record_event(
                        "lifePaid",
                        Some(action.player_id.clone()),
                        action.card_instance_id.clone(),
                        json!({ "amount": life_payment, "reason": "castingCost" }),
                    );
                }
                if let Some(discard_id) = action
                    .decisions
                    .get("graveyardCastDiscard")
                    .and_then(Value::as_str)
                {
                    if action
                        .decisions
                        .get("castSourceZone")
                        .and_then(Value::as_str)
                        != Some("graveyard")
                        || !graveyard_discard_cast_ability(&source_definition)
                    {
                        return Err(EngineError::new(
                            "graveyard discard casting permission is no longer valid",
                        ));
                    }
                    let discard_index = self.state.players[player_index]
                        .hand
                        .iter()
                        .position(|card| {
                            card.instance_id == discard_id
                                && keyword_programs::graveyard_discard_candidate(
                                    &source_definition,
                                    &card.definition,
                                )
                        })
                        .ok_or_else(|| EngineError::new("additional discard card left the hand"))?;
                    let (discarded, graveyard_destination) =
                        self.take_zone_card_for_graveyard(player_index, "hand", discard_index)?;
                    let discarded_id = discarded.instance_id.clone();
                    self.put_owned_card_into_prepared_graveyard(
                        player_index,
                        discarded,
                        graveyard_destination,
                    )?;
                    self.record_event(
                        "cardDiscarded",
                        Some(action.player_id.clone()),
                        Some(discarded_id),
                        json!({ "reason": "castingCost" }),
                    );
                }
                let (mut card, movement_source) =
                    self.take_action_source_card(player_index, action)?;
                let card_was_conjured = card.flags.get("conjured").copied().unwrap_or(false);
                if action
                    .decisions
                    .get("usePrototype")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    card.definition.mana_cost = action.decisions["prototypeManaCost"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string();
                    card.definition.power = action.decisions["prototypePower"]
                        .as_i64()
                        .map(|value| value.to_string());
                    card.definition.toughness = action.decisions["prototypeToughness"]
                        .as_i64()
                        .map(|value| value.to_string());
                    card.flags.insert("prototyped".to_string(), true);
                }
                if action
                    .decisions
                    .get("castFaceDown")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    card.definition = face_down_creature_definition(
                        card.printed_definition.as_ref().unwrap_or(&card.definition),
                    );
                    card.flags.insert("faceDown".to_string(), true);
                }
                if action
                    .decisions
                    .get("useForetell")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    card.flags.remove("foretoldFaceDown");
                }
                if action
                    .decisions
                    .get("castFromSuspend")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    card.flags.remove("suspended");
                    if is_creature(&card.definition) {
                        card.flags.insert("suspendedCastHaste".to_string(), true);
                    }
                }
                if action
                    .decisions
                    .get("castSourceZone")
                    .and_then(Value::as_str)
                    .unwrap_or("hand")
                    == "hand"
                    && has_keyword(&card.definition, "rebound")
                {
                    card.flags.insert("reboundEligible".to_string(), true);
                }
                if let Some(face_index) = action
                    .decisions
                    .get("splitFaceIndex")
                    .and_then(Value::as_u64)
                    .and_then(|value| usize::try_from(value).ok())
                    && !apply_split_face(&mut card, face_index)
                {
                    return Err(EngineError::new("split card face is no longer available"));
                }
                // CR 716.3b: on the stack, only the Adventure's characteristics.
                card.definition =
                    adventure::casting_definition(&action.decisions, card.definition.clone())?;
                keyword_programs::apply_transformed_cast(&action.decisions, &mut card)?;
                if action
                    .decisions
                    .get("fused")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    card.definition = fused_split_definition(
                        card.printed_definition.as_ref().unwrap_or(&card.definition),
                    )
                    .ok_or_else(|| EngineError::new("split card can no longer be fused"))?;
                }
                card.definition
                    .printed_rules_mut()
                    .extend(spliced_spell_rules);
                if let Some(source_id) = prepared_source_id.as_deref() {
                    self.set_permanent_prepared(source_id, false)?;
                }
                card.flags.insert("wasCast".to_string(), true);
                card.flags.insert(
                    "wasCastFromHand".to_string(),
                    casting_cost::CastingMode::of(&action.decisions).from_zone == "hand",
                );
                let main_phase = self.casting_during_own_main_phase(&action.player_id);
                card.flags.insert(
                    cast_events::CAST_DURING_MAIN_PHASE_FLAG.to_string(),
                    main_phase,
                );
                let next_creature_modifier = is_creature(&card.definition)
                    .then(|| {
                        self.state
                            .rule_modifiers
                            .iter()
                            .position(|modifier| {
                                value_kind(modifier) == Some("nextCreatureSpellModifier")
                                    && modifier["playerId"].as_str()
                                        == Some(action.player_id.as_str())
                            })
                            .map(|index| self.state.rule_modifiers.remove(index))
                    })
                    .flatten();
                if next_creature_modifier.as_ref().is_some_and(|modifier| {
                    modifier["enteringCounter"].as_str() == Some("+1/+1")
                        && integer_value(&modifier["enteringCounterCount"]) == Some(1)
                }) {
                    card.flags
                        .insert("additionalEnteringPlusOneCounter".to_string(), true);
                }
                // The first matching one-shot modifier is consumed by this
                // cast even when the spell already can't be countered.
                let one_shot_operations =
                    self.consume_one_shot_spell_cast_modifier(&action.player_id, &card.definition);
                let one_shot_cant_be_countered =
                    next_creature_modifier.as_ref().is_some_and(|modifier| {
                        modifier["cantBeCountered"].as_bool() == Some(true)
                    }) || one_shot_modifier::operations_set_stack_modifier(
                        &one_shot_operations,
                        "cantBeCountered",
                    ) || action
                        .decisions
                        .get("manaPayment")
                        .and_then(Value::as_array)
                        .is_some_and(|payments| {
                            payments.iter().any(|payment| {
                                value_kind(payment) == Some("manaPaymentMetadata")
                                    && payment["cantBeCountered"].as_bool() == Some(true)
                            })
                        });
                self.stack_sequence += 1;
                let stack_id = format!("stack:{}", self.stack_sequence);
                let card_id = card.instance_id.clone();
                let spell_definition = card.definition.clone();
                let storm_copy_count = if has_keyword(&spell_definition, "storm") {
                    self.state
                        .events
                        .iter()
                        .filter(|event| {
                            event.turn_number == self.state.turn_number
                                && event.kind == "spellCast"
                                && event.player_id.as_deref() == Some(action.player_id.as_str())
                        })
                        .count()
                } else {
                    0
                };
                let has_gravestorm = has_keyword(&spell_definition, "gravestorm");
                let spell_mana_value =
                    mana_value_with_decisions(&spell_definition, &action.decisions);
                let granted_cascade_count = self
                    .battlefield_static_modifiers()
                    .iter()
                    .filter(|(source, modifier)| {
                        source.controller == action.player_id
                            && value_kind(modifier) == Some("grantCascadeToSpells")
                            && integer_value(&modifier["minimumManaValue"])
                                .is_some_and(|minimum| spell_mana_value >= minimum)
                            && matches_stack_filter(&spell_definition, &modifier["where"])
                            && self.spell_grant_ordinal_open(
                                modifier,
                                &action.player_id,
                                &modifier["where"],
                            )
                    })
                    .count();
                let cascade_count = keyword_count(&spell_definition, "cascade")
                    .saturating_add(granted_cascade_count);
                let replicate_counts = self
                    .replicate_costs(&spell_definition, &action.player_id)
                    .into_iter()
                    .enumerate()
                    .filter_map(|(instance_index, _)| {
                        action
                            .decisions
                            .get(&replicate_decision_id(instance_index))
                            .and_then(Value::as_u64)
                            .filter(|count| *count > 0)
                            .map(|count| (instance_index, count))
                    })
                    .collect::<Vec<_>>();
                let mut cost_target_ids = self.casting_sacrifice_cost_targets(
                    &spell_definition,
                    &action.player_id,
                    &action.decisions,
                );
                cost_target_ids.extend(self.casting_discard_cost_targets(
                    &spell_definition,
                    &action.player_id,
                    &action.decisions,
                ));
                cost_target_ids.extend(self.casting_chosen_object_cost_target_ids(
                    &spell_definition,
                    &action.player_id,
                    &action.decisions,
                ));
                cost_target_ids.extend(
                    self.casting_put_counter_costs(
                        &spell_definition,
                        &action.player_id,
                        &action.decisions,
                    )
                    .into_iter()
                    .map(|(target_id, _)| target_id),
                );
                cost_target_ids.extend(Self::escalate_cost_target_ids(
                    &spell_definition,
                    &action.decisions,
                ));
                cost_target_ids.extend(Self::kicker_cost_target_ids(
                    &spell_definition,
                    &action.decisions,
                ));
                cost_target_ids.extend(self.splice_cost_target_ids(action));
                if action
                    .decisions
                    .get("useFlashback")
                    .and_then(Value::as_bool)
                    == Some(true)
                {
                    if let Some(cost) = action
                        .decisions
                        .get("effectiveFlashbackCost")
                        .or_else(|| flashback_cost(&spell_definition))
                    {
                        if value_kind(cost) == Some("compositeCost") {
                            for (index, part) in
                                cost["costs"].as_array().into_iter().flatten().enumerate()
                            {
                                if matches!(
                                    value_kind(part),
                                    Some("sacrificePermanent" | "discardCard" | "putCounters")
                                ) {
                                    cost_target_ids.push(format!("flashbackCost{index}"));
                                }
                            }
                        } else if matches!(
                            value_kind(cost),
                            Some("sacrificePermanent" | "discardCard")
                        ) {
                            cost_target_ids.push("flashbackCost".to_string());
                        }
                    }
                }
                let sacrificed_mana_values = cost_target_ids
                    .iter()
                    .filter_map(|target_id| action.targets.get(target_id))
                    .filter_map(|target| match target {
                        TargetRef::Permanent { instance_id } => self
                            .permanent_position(instance_id)
                            .map(|(player_index, card_index)| {
                                mana_value(
                                    &self.state.players[player_index].battlefield[card_index]
                                        .definition,
                                )
                            }),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                let mut stack_decisions = action.decisions.clone();
                if let Some(value) = sacrificed_mana_values.first() {
                    stack_decisions.insert(
                        "sacrificedPermanentManaValue".to_string(),
                        Value::from(*value),
                    );
                }
                // CR 608.2h: a spell reading the permanent sacrificed for its
                // additional cost uses that permanent's last known values.
                for (binding, value) in self.casting_sacrifice_cost_bindings(
                    &spell_definition,
                    &action.player_id,
                    &action.decisions,
                    &action.targets,
                ) {
                    stack_decisions.insert(binding, Value::from(value));
                }
                self.record_casting_cost_paid_objects(
                    &spell_definition,
                    &action.targets,
                    &mut stack_decisions,
                );
                let stack_targets: BTreeMap<String, TargetRef> = action
                    .targets
                    .iter()
                    .filter(|(target_id, _)| !cost_target_ids.contains(target_id))
                    .map(|(target_id, target)| (target_id.clone(), target.clone()))
                    .collect();
                self.commit_card_zone_transition(
                    &mut card,
                    &movement_source,
                    &card_zone_transition::ObjectZone::Stack,
                    card_zone_transition::ObjectTransitionReason::Move,
                )?;
                self.state.stack.push(StackObject {
                    id: stack_id.clone(),
                    controller: action.player_id.clone(),
                    cant_be_countered: spell_cant_be_countered(&card.definition)
                        || one_shot_cant_be_countered
                        || self.temporary_controlled_spells_cant_be_countered(&action.player_id),
                    exile_on_leave_stack: action
                        .decisions
                        .get("exileOnLeaveStack")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    ability_kind: None,
                    ability_rule: None,
                    card,
                    decisions: stack_decisions,
                    targets: stack_targets.clone(),
                });
                self.install_permitted_cast_graveyard_exile(&action.decisions, &card_id);
                if matches!(
                    movement_source.zone,
                    card_zone_transition::ObjectZone::Graveyard(_)
                ) {
                    self.enqueue_cards_left_graveyard_triggers(
                        &movement_source.storage_player_id,
                        &[card_id.clone()],
                    );
                }
                if cast_from_command_zone {
                    if let Some(commander) = self
                        .state
                        .commanders
                        .iter_mut()
                        .find(|commander| commander.card_instance_id == card_id)
                    {
                        commander.casts_from_command_zone =
                            commander.casts_from_command_zone.saturating_add(1);
                    }
                    self.commander_last_zones
                        .insert(card_id.clone(), "stack".to_string());
                }
                self.apply_casting_sacrifice_costs(action, &spell_definition)?;
                self.apply_casting_discard_costs(action, &spell_definition)?;
                self.apply_casting_exile_costs(action, &spell_definition)?;
                self.apply_casting_chosen_object_costs(action, &spell_definition)?;
                self.apply_casting_put_counter_costs(action, &spell_definition, provider)?;
                self.apply_escalate_costs_with_provider(action, &spell_definition, provider)?;
                self.apply_kicker_keyword_cost(action, &spell_definition, provider)?;
                self.apply_delve_cost(action, &spell_definition, delve_maximum)?;
                self.apply_flashback_cost(action, &spell_definition, provider)?;
                self.apply_escape_costs(action, &spell_definition)?;
                self.apply_splice_costs(action, provider)?;
                self.apply_alternative_sacrifice_cost(action, &spell_definition)?;
                self.apply_nonmana_alternative_cost(action, &spell_definition)?;
                let optional_sacrifice_count = self.apply_optional_casting_sacrifices(action)?;
                self.apply_casting_land_sacrifices(action)?;
                let conspire_count = self.apply_conspire_costs(action, &spell_definition)?;
                let casualty_count = self.apply_casualty_costs(action, &spell_definition)?;
                let gravestorm_copy_count = if has_gravestorm {
                    self.state
                        .events
                        .iter()
                        .filter(|event| {
                            event.turn_number == self.state.turn_number
                                && event.kind == "permanentDied"
                        })
                        .count()
                } else {
                    0
                };
                for source in tapped_sources {
                    self.enqueue_permanent_tapped_triggers(&source);
                }
                self.drain_linked_exile_returns(provider)?;
                self.record_event(
                    "spellCast",
                    Some(action.player_id.clone()),
                    Some(card_id),
                    json!({
                        "manaValue": mana_value_with_decisions(&spell_definition, &action.decisions),
                        "manaCost": spell_definition.mana_cost.clone(),
                        "colors": card_color_symbols(&spell_definition),
                        "objectKind": "spell",
                        "stackId": stack_id,
                        "decisions": action.decisions,
                        "targets": action.targets,
                        "typeLine": spell_definition.type_line,
                        "cardName": spell_definition.name,
                        "fromZone": action.decisions
                            .get("castSourceZone")
                            .and_then(Value::as_str)
                            .unwrap_or("hand"),
                    }),
                );
                if consumes_single_cast_permission {
                    self.state.rule_modifiers.push(json!({
                        "kind": "prohibitAdditionalSpells",
                        "playerId": action.player_id,
                        "expiresAfterTurn": self.state.turn_number,
                    }));
                }
                if self.casting_waterbend_amount(&spell_definition, &action.decisions) > 0 {
                    self.mark_bending_performed(
                        &action.player_id,
                        "waterbend",
                        Some(stack_id.clone()),
                    );
                }
                if optional_sacrifice_count > 0
                    && let Some(source) = self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| object.card.clone())
                {
                    self.put_spell_copy_trigger_on_stack(
                        &source,
                        &stack_id,
                        optional_sacrifice_count,
                        false,
                        BTreeMap::from([
                            (
                                "originalStackId".to_string(),
                                Value::String(stack_id.clone()),
                            ),
                            (
                                "sacrificeCount".to_string(),
                                Value::from(optional_sacrifice_count),
                            ),
                        ]),
                        trigger_multiplicity::TriggerOrigin::Unproven,
                    );
                }
                if conspire_count > 0
                    && let Some(source) = self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| object.card.clone())
                {
                    for conspire_index in 0..conspire_count {
                        self.put_spell_copy_trigger_on_stack(
                            &source,
                            &stack_id,
                            1,
                            true,
                            BTreeMap::from([(
                                "originalStackId".to_string(),
                                Value::String(stack_id.clone()),
                            )]),
                            trigger_multiplicity::TriggerOrigin::ObjectAbility,
                        );
                        self.record_event(
                            "conspireTriggered",
                            Some(action.player_id.clone()),
                            Some(source.instance_id.clone()),
                            json!({ "instance": conspire_index + 1, "stackId": stack_id }),
                        );
                    }
                }
                self.enqueue_casualty_copies(casualty_count, &stack_id, &action.player_id);
                if !replicate_counts.is_empty()
                    && let Some(source) = self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| object.card.clone())
                {
                    for (instance_index, copy_count) in replicate_counts {
                        self.put_spell_copy_trigger_on_stack(
                            &source,
                            &stack_id,
                            usize::try_from(copy_count).map_err(|_| {
                                EngineError::new("copy count exceeds platform capacity")
                            })?,
                            true,
                            BTreeMap::from([
                                (
                                    "originalStackId".to_string(),
                                    Value::String(stack_id.clone()),
                                ),
                                ("copyCount".to_string(), Value::from(copy_count)),
                            ]),
                            trigger_multiplicity::TriggerOrigin::ObjectAbility,
                        );
                        self.record_event(
                            "replicateTriggered",
                            Some(action.player_id.clone()),
                            Some(source.instance_id.clone()),
                            json!({
                                "copyCount": copy_count,
                                "instance": instance_index + 1,
                                "stackId": stack_id,
                            }),
                        );
                    }
                }
                if storm_copy_count > 0
                    && let Some(source) = self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| object.card.clone())
                {
                    self.put_spell_copy_trigger_on_stack(
                        &source,
                        &stack_id,
                        storm_copy_count,
                        true,
                        BTreeMap::from([
                            (
                                "originalStackId".to_string(),
                                Value::String(stack_id.clone()),
                            ),
                            ("copyCount".to_string(), Value::from(storm_copy_count)),
                        ]),
                        trigger_multiplicity::TriggerOrigin::ObjectAbility,
                    );
                    self.record_event(
                        "stormTriggered",
                        Some(action.player_id.clone()),
                        Some(source.instance_id.clone()),
                        json!({
                            "copyCount": storm_copy_count,
                            "stackId": stack_id,
                        }),
                    );
                }
                if gravestorm_copy_count > 0
                    && let Some(source) = self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| object.card.clone())
                {
                    self.put_spell_copy_trigger_on_stack(
                        &source,
                        &stack_id,
                        gravestorm_copy_count,
                        true,
                        BTreeMap::from([
                            (
                                "originalStackId".to_string(),
                                Value::String(stack_id.clone()),
                            ),
                            ("copyCount".to_string(), Value::from(gravestorm_copy_count)),
                        ]),
                        trigger_multiplicity::TriggerOrigin::ObjectAbility,
                    );
                    self.record_event(
                        "gravestormTriggered",
                        Some(action.player_id.clone()),
                        Some(source.instance_id.clone()),
                        json!({
                            "copyCount": gravestorm_copy_count,
                            "stackId": stack_id,
                        }),
                    );
                }
                if cascade_count > 0
                    && let Some(source) = self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| object.card.clone())
                {
                    for instance_index in 0..cascade_count {
                        self.put_triggered_ability_on_stack(
                            &source,
                            keyword_programs::cascade_trigger_rule(spell_mana_value),
                        );
                        self.check_quantity_failure()?;
                        self.record_event(
                            "cascadeTriggered",
                            Some(action.player_id.clone()),
                            Some(source.instance_id.clone()),
                            json!({ "stackId": stack_id, "instanceIndex": instance_index }),
                        );
                    }
                }
                if type_line_contains(&spell_definition.type_line, "Lesson")
                    && let Some(modifier_index) =
                        self.state.rule_modifiers.iter().position(|modifier| {
                            value_kind(modifier) == Some("copyNextLessonThisTurn")
                                && modifier["playerId"].as_str() == Some(action.player_id.as_str())
                        })
                {
                    let modifier = self.state.rule_modifiers.remove(modifier_index);
                    let source = modifier["sourceCardInstanceId"]
                        .as_str()
                        .and_then(|source_id| self.permanent_position(source_id))
                        .map(|(player_index, card_index)| {
                            self.state.players[player_index].battlefield[card_index].clone()
                        })
                        .or_else(|| {
                            self.state
                                .stack
                                .iter()
                                .find(|object| object.id == stack_id)
                                .map(|object| object.card.clone())
                        });
                    if let Some(source) = source {
                        self.put_spell_copy_trigger_on_stack(
                            &source,
                            &stack_id,
                            1,
                            true,
                            BTreeMap::from([(
                                "originalStackId".to_string(),
                                Value::String(stack_id.clone()),
                            )]),
                            trigger_multiplicity::TriggerOrigin::Unproven,
                        );
                    }
                }
                if action
                    .decisions
                    .get("dragonSmileZeroCost")
                    .and_then(Value::as_bool)
                    == Some(true)
                {
                    self.record_event(
                        "dragonSmileZeroCast",
                        Some(action.player_id.clone()),
                        action.card_instance_id.clone(),
                        json!({ "sourceZone": "exile" }),
                    );
                }
                self.enqueue_spell_cast_triggers(&action.player_id, &spell_definition, &{
                    let mut decisions = action.decisions.clone();
                    decisions.insert("conjured".to_string(), Value::Bool(card_was_conjured));
                    decisions
                });
                self.enqueue_mana_expended_triggers(&action.player_id, &action.decisions);
                self.publish_committed_crime(&stack_id, &stack_targets);
                self.enqueue_targeting_triggers(&stack_id, &stack_targets)?;
                self.check_state_based_actions_with_provider(Some(provider))?;
            }
            ActionKind::ActivateAbility => {
                if action
                    .decisions
                    .get("companionToHand")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    if player_index != self.state.active_player
                        || !matches!(
                            self.state.step,
                            GameStep::PrecombatMain | GameStep::PostcombatMain
                        )
                        || !self.state.stack.is_empty()
                        || self.state.events.iter().any(|event| {
                            event.kind == "companionMovedToHand"
                                && event.player_id.as_deref() == Some(action.player_id.as_str())
                        })
                    {
                        return Err(EngineError::new(
                            "a companion can only be put into hand once at sorcery timing",
                        ));
                    }
                    let instance_id = action
                        .card_instance_id
                        .as_deref()
                        .ok_or_else(|| EngineError::new("companion action has no source card"))?;
                    let card_index = self.state.players[player_index]
                        .sideboard
                        .iter()
                        .position(|card| {
                            card.instance_id == instance_id
                                && card
                                    .flags
                                    .get("companionEligible")
                                    .copied()
                                    .unwrap_or(false)
                                && companion_ability(&card.definition).is_some()
                        })
                        .ok_or_else(|| {
                            EngineError::new("companion is not eligible or available")
                        })?;
                    let companion_cost = companion_ability(
                        &self.state.players[player_index].sideboard[card_index].definition,
                    )
                    .and_then(|ability| ability["acquisitionCost"]["manaCost"].as_str())
                    .unwrap_or_default()
                    .to_string();
                    let tapped_sources = self.apply_payment(player_index, action)?;
                    let mut card = self.state.players[player_index]
                        .sideboard
                        .remove(card_index);
                    card.flags.remove("companionEligible");
                    self.admit_new_card_carrier(&mut card)?;
                    self.state.players[player_index].hand.push(card);
                    for source in tapped_sources {
                        self.enqueue_permanent_tapped_triggers(&source);
                    }
                    self.record_event(
                        "companionMovedToHand",
                        Some(action.player_id.clone()),
                        Some(instance_id.to_string()),
                        json!({ "cost": companion_cost, "timing": "sorcery" }),
                    );
                    return Ok(());
                }
                if action
                    .decisions
                    .get("lifeForMana")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    let life = action.decisions["lifePaid"]
                        .as_i64()
                        .and_then(|value| i32::try_from(value).ok())
                        .unwrap_or(1)
                        .max(1);
                    if self.state.players[player_index].life < life {
                        return Err(EngineError::new("player cannot pay life for mana"));
                    }
                    let symbol = action.decisions["manaProduced"]
                        .as_array()
                        .and_then(|values| values.first())
                        .and_then(Value::as_str)
                        .unwrap_or("C")
                        .to_string();
                    self.lose_life(&action.player_id, life, "lifeForManaPermission")?;
                    self.drain_linked_exile_returns(provider)?;
                    self.state.players[player_index]
                        .mana_pool
                        .push(FloatingMana {
                            symbol: symbol.clone(),
                            spend_restriction: None,
                        });
                    self.drain_linked_exile_returns(provider)?;
                    self.record_event(
                        "manaAbilityActivated",
                        Some(action.player_id.clone()),
                        None,
                        json!({ "lifePaid": life, "mana": [symbol] }),
                    );
                    return Ok(());
                }
                if action
                    .decisions
                    .get("foretell")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    let instance_id = action
                        .card_instance_id
                        .as_deref()
                        .ok_or_else(|| EngineError::new("foretell has no source card"))?;
                    let card_index = self.hand_position(player_index, instance_id)?;
                    let source = self.state.players[player_index].hand[card_index].clone();
                    let rule_index = action
                        .decisions
                        .get("abilityRuleIndex")
                        .and_then(Value::as_u64)
                        .and_then(|value| usize::try_from(value).ok())
                        .ok_or_else(|| EngineError::new("foretell has no rule index"))?;
                    let foretell_cost = source
                        .definition
                        .printed_rules()
                        .get(rule_index)
                        .filter(|rule| {
                            value_kind(rule) == Some("keywordAbility")
                                && foretell_ability_supported(&rule["ability"])
                        })
                        .and_then(|rule| rule["ability"]["cost"]["manaCost"].as_str())
                        .map(ToOwned::to_owned)
                        .ok_or_else(|| EngineError::new("foretell rule is not executable"))?;
                    if player_index != self.state.active_player {
                        return Err(EngineError::new(
                            "foretell can only be taken during your turn",
                        ));
                    }
                    let tapped_sources = self.apply_payment(player_index, action)?;
                    let mut card =
                        self.take_zone_card_for_movement(player_index, "hand", card_index)?;
                    card.flags.insert("foretoldFaceDown".to_string(), true);
                    self.put_owned_card_into_exile(player_index, card)?;
                    self.state.permissions.push(json!({
                        "kind": "foretoldCardPermission",
                        "playerId": action.player_id,
                        "cardInstanceId": instance_id,
                        "foretellManaCost": foretell_cost,
                        "exiledTurn": self.state.turn_number,
                    }));
                    for source in tapped_sources {
                        self.enqueue_permanent_tapped_triggers(&source);
                    }
                    self.record_event(
                        "cardForetold",
                        Some(action.player_id.clone()),
                        Some(instance_id.to_string()),
                        json!({ "faceDown": true }),
                    );
                    self.check_state_based_actions_with_provider(Some(provider))?;
                    return Ok(());
                }
                if action
                    .decisions
                    .get("suspend")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    let instance_id = action
                        .card_instance_id
                        .as_deref()
                        .ok_or_else(|| EngineError::new("suspend has no source card"))?;
                    let card_index = self.hand_position(player_index, instance_id)?;
                    let source = self.state.players[player_index].hand[card_index].clone();
                    let rule_index = action
                        .decisions
                        .get("abilityRuleIndex")
                        .and_then(Value::as_u64)
                        .and_then(|value| usize::try_from(value).ok())
                        .ok_or_else(|| EngineError::new("suspend has no rule index"))?;
                    let time_counters = source
                        .definition
                        .printed_rules()
                        .get(rule_index)
                        .filter(|rule| {
                            value_kind(rule) == Some("keywordAbility")
                                && suspend_ability_supported(&rule["ability"])
                        })
                        .and_then(|rule| integer_value(&rule["ability"]["timeCounters"]))
                        .ok_or_else(|| EngineError::new("suspend rule is not executable"))?;
                    let tapped_sources = self.apply_payment(player_index, action)?;
                    let mut card =
                        self.take_zone_card_for_movement(player_index, "hand", card_index)?;
                    card.flags.insert("suspended".to_string(), true);
                    card.counters.insert("time".to_string(), time_counters);
                    self.put_owned_card_into_exile(player_index, card)?;
                    for source in tapped_sources {
                        self.enqueue_permanent_tapped_triggers(&source);
                    }
                    self.record_event(
                        "cardSuspended",
                        Some(action.player_id.clone()),
                        Some(instance_id.to_string()),
                        json!({ "timeCounters": time_counters }),
                    );
                    self.check_state_based_actions_with_provider(Some(provider))?;
                    return Ok(());
                }
                if action
                    .decisions
                    .get("plot")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    let instance_id = action
                        .card_instance_id
                        .as_deref()
                        .ok_or_else(|| EngineError::new("plot has no source card"))?;
                    let card_index = self.hand_position(player_index, instance_id)?;
                    let source = self.state.players[player_index].hand[card_index].clone();
                    let rule_index = action
                        .decisions
                        .get("abilityRuleIndex")
                        .and_then(Value::as_u64)
                        .and_then(|value| usize::try_from(value).ok())
                        .ok_or_else(|| EngineError::new("plot has no rule index"))?;
                    if !source
                        .definition
                        .printed_rules()
                        .get(rule_index)
                        .is_some_and(|rule| {
                            value_kind(rule) == Some("keywordAbility")
                                && plot_ability_supported(&rule["ability"])
                        })
                    {
                        return Err(EngineError::new("plot rule is not executable"));
                    }
                    if player_index != self.state.active_player
                        || !matches!(
                            self.state.step,
                            GameStep::PrecombatMain | GameStep::PostcombatMain
                        )
                        || !self.state.stack.is_empty()
                    {
                        return Err(EngineError::new("plot can only be taken as a sorcery"));
                    }
                    let tapped_sources = self.apply_payment(player_index, action)?;
                    let card =
                        self.take_zone_card_for_movement(player_index, "hand", card_index)?;
                    self.put_owned_card_into_exile(player_index, card)?;
                    let permission = json!({
                        "kind": "plottedCardPermission",
                        "playerId": action.player_id,
                        "cardInstanceId": instance_id,
                        "plottedTurn": self.state.turn_number,
                    });
                    self.state.permissions.push(permission);
                    for source in tapped_sources {
                        self.enqueue_permanent_tapped_triggers(&source);
                    }
                    self.record_event(
                        "cardPlotted",
                        Some(action.player_id.clone()),
                        Some(instance_id.to_string()),
                        json!({ "from": "hand", "to": "exile" }),
                    );
                    self.enqueue_card_plotted_triggers(&source);
                    self.check_state_based_actions_with_provider(Some(provider))?;
                    return Ok(());
                }
                if let Some(door_index) = action
                    .decisions
                    .get("roomUnlockDoor")
                    .and_then(Value::as_u64)
                    .and_then(|index| usize::try_from(index).ok())
                {
                    let instance_id = action
                        .card_instance_id
                        .as_deref()
                        .ok_or_else(|| EngineError::new("room unlock has no source"))?;
                    let Some((source_player, source_index)) = self.permanent_position(instance_id)
                    else {
                        return Err(EngineError::new("room is no longer on the battlefield"));
                    };
                    let source = &self.state.players[source_player].battlefield[source_index];
                    if source.controller != action.player_id
                        || !is_room_definition(&source.definition)
                        || source
                            .flags
                            .get(&format!("roomDoor{door_index}Unlocked"))
                            .copied()
                            .unwrap_or(false)
                    {
                        return Err(EngineError::new(
                            "the selected room door cannot be unlocked",
                        ));
                    }
                    let tapped_sources = self.apply_payment(player_index, action)?;
                    let Some((source_player, source_index)) = self.permanent_position(instance_id)
                    else {
                        return Err(EngineError::new(
                            "room left the battlefield while paying to unlock it",
                        ));
                    };
                    self.state.players[source_player].battlefield[source_index]
                        .flags
                        .insert(format!("roomDoor{door_index}Unlocked"), true);
                    let source =
                        self.state.players[source_player].battlefield[source_index].clone();
                    for tapped_source in tapped_sources {
                        self.enqueue_permanent_tapped_triggers(&tapped_source);
                    }
                    self.record_event(
                        "doorUnlocked",
                        Some(action.player_id.clone()),
                        Some(instance_id.to_string()),
                        json!({ "doorIndex": door_index }),
                    );
                    self.enqueue_door_unlocked_triggers(&source, door_index);
                    self.check_state_based_actions_with_provider(Some(provider))?;
                    return Ok(());
                }
                if action
                    .decisions
                    .get("offBattlefieldActivation")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    let instance_id = action
                        .card_instance_id
                        .as_deref()
                        .ok_or_else(|| EngineError::new("activation has no source"))?;
                    let zone_name = action
                        .decisions
                        .get("activationSourceZone")
                        .and_then(Value::as_str)
                        .ok_or_else(|| EngineError::new("activation has no source zone"))?;
                    let source = match zone_name {
                        "hand" => self.state.players[player_index]
                            .hand
                            .iter()
                            .find(|card| card.instance_id == instance_id),
                        "graveyard" => self.state.players[player_index]
                            .graveyard
                            .iter()
                            .find(|card| card.instance_id == instance_id),
                        _ => None,
                    }
                    .cloned()
                    .ok_or_else(|| {
                        EngineError::new("activation source is no longer in its declared zone")
                    })?;
                    let rule_index = action
                        .decisions
                        .get("abilityRuleIndex")
                        .and_then(Value::as_u64)
                        .and_then(|value| usize::try_from(value).ok())
                        .ok_or_else(|| EngineError::new("activation has no rule index"))?;
                    let rule = source
                        .definition
                        .printed_rules()
                        .get(rule_index)
                        .filter(|rule| {
                            (activated_rule_supported(rule) || mana_rule_supported(rule))
                                && activated_rule_usable_from_zone(rule, zone_name)
                        })
                        .cloned()
                        .ok_or_else(|| {
                            EngineError::new("off-battlefield activation is not executable")
                        })?;
                    let prepared_cost_payment =
                        self.prepare_activated_cost_payment(action, &rule)?;
                    return self.with_activated_cost_rollback(&prepared_cost_payment, |engine| {
                        let cost_stack_start = engine.state.stack.len();
                        if mana_rule_supported(&rule) {
                            engine.apply_activated_discard_costs(action, &rule)?;
                            engine.apply_activated_exile_source_costs(action, &rule)?;
                            engine.apply_activated_chosen_object_costs(action, &rule)?;
                            let tapped_sources = engine.apply_payment(player_index, action)?;
                            engine.pay_activated_counter_costs(action, &rule, provider)?;
                            let pending_cost_triggers =
                                engine.state.stack.split_off(cost_stack_start);
                            let committed_cost_payment =
                                engine.commit_activated_cost_payment(&prepared_cost_payment)?;
                            let mana_symbols = action
                                .decisions
                                .get("offBattlefieldManaProduced")
                                .and_then(Value::as_array)
                                .into_iter()
                                .flatten()
                                .filter_map(Value::as_str)
                                .map(ToOwned::to_owned)
                                .collect::<Vec<_>>();
                            let spend_restriction = action
                                .decisions
                                .get("offBattlefieldManaSpendRestriction")
                                .cloned();
                            for symbol in &mana_symbols {
                                engine.drain_linked_exile_returns(provider)?;
                                engine.state.players[player_index]
                                    .mana_pool
                                    .push(FloatingMana {
                                        symbol: symbol.clone(),
                                        spend_restriction: spend_restriction.clone(),
                                    });
                            }
                            engine.state.stack.extend(pending_cost_triggers);
                            engine.publish_activated_cost_payment(committed_cost_payment);
                            engine.drain_linked_exile_returns(provider)?;
                            engine.record_event(
                                "manaAbilityActivated",
                                Some(action.player_id.clone()),
                                Some(source.instance_id.clone()),
                                json!({
                                    "mana": mana_symbols,
                                    "sourceZone": zone_name,
                                    "spendRestriction": spend_restriction,
                                }),
                            );
                            engine.enqueue_mana_ability_activated_triggers(&source, &mana_symbols);
                            for tapped_source in tapped_sources {
                                engine.enqueue_permanent_tapped_triggers(&tapped_source);
                            }
                            engine.check_state_based_actions_with_provider(Some(provider))?;
                            return Ok(());
                        }
                        // Activation costs may be paid in any order. Move an
                        // off-battlefield source out of its declared zone before
                        // activating mana sources so a nested mana activation or
                        // trigger cannot invalidate the source halfway through
                        // paying Channel-style costs.
                        engine.apply_activated_discard_costs(action, &rule)?;
                        engine.apply_activated_exile_source_costs(action, &rule)?;
                        engine.apply_activated_return_costs(action, &rule)?;
                        engine.apply_activated_move_costs(action, &rule)?;
                        engine.apply_activated_chosen_object_costs(action, &rule)?;
                        let tapped_sources = engine.apply_payment(player_index, action)?;
                        engine.pay_activated_counter_costs(action, &rule, provider)?;
                        engine.record_hand_activation_use(
                            player_index,
                            zone_name,
                            instance_id,
                            &rule,
                            rule_index,
                        );
                        let pending_cost_triggers = engine.state.stack.split_off(cost_stack_start);
                        let committed_cost_payment =
                            engine.commit_activated_cost_payment(&prepared_cost_payment)?;
                        engine.stack_sequence += 1;
                        let stack_id = format!("stack:{}", engine.stack_sequence);
                        let stack_targets = Self::activated_effect_targets(&rule, &action.targets);
                        engine.state.stack.push(StackObject {
                            id: stack_id.clone(),
                            controller: action.player_id.clone(),
                            card: source.clone(),
                            cant_be_countered: false,
                            exile_on_leave_stack: false,
                            ability_kind: Some("activatedAbility".to_string()),
                            ability_rule: Some(rule.clone()),
                            decisions: attacking_entry::with_cost_attack_references(
                                action.decisions.clone(),
                                &rule,
                                &action.targets,
                            ),
                            targets: stack_targets.clone(),
                        });
                        engine.state.stack.extend(pending_cost_triggers);
                        engine.publish_activated_cost_payment(committed_cost_payment);
                        for source in tapped_sources {
                            engine.enqueue_permanent_tapped_triggers(&source);
                        }
                        engine.drain_linked_exile_returns(provider)?;
                        engine.record_event(
                            "activatedAbilityPutOnStack",
                            Some(action.player_id.clone()),
                            Some(source.instance_id.clone()),
                            json!({
                                "cardName": source.definition.name,
                                "objectKind": "activatedAbility",
                                "sourceZone": zone_name,
                                "stackId": stack_id,
                                "abilityDigest": resolution_records::ability_digest(&rule),
                            }),
                        );
                        engine.enqueue_nonmana_ability_activated_triggers(
                            &action.player_id,
                            &stack_id,
                        );
                        engine.publish_committed_crime(&stack_id, &stack_targets);
                        engine.enqueue_targeting_triggers(&stack_id, &stack_targets)?;
                        return Ok(());
                    });
                }
                if action
                    .decisions
                    .get("splinterTwin")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    let instance_id = action
                        .card_instance_id
                        .as_deref()
                        .ok_or_else(|| EngineError::new("Splinter Twin action has no source"))?;
                    let Some((controller_index, card_index)) = self.permanent_position(instance_id)
                    else {
                        return Err(EngineError::new(
                            "Splinter Twin source is not on the battlefield",
                        ));
                    };
                    let source =
                        self.state.players[controller_index].battlefield[card_index].clone();
                    if source.controller != action.player_id
                        || source.tapped
                        || source.summoning_sick
                    {
                        return Err(EngineError::new("illegal Splinter Twin activation"));
                    }
                    let Some(tapped_source) = self.tap_permanent(instance_id)? else {
                        return Err(EngineError::new("Splinter Twin source could not be tapped"));
                    };
                    self.stack_sequence += 1;
                    let stack_id = format!("stack:{}", self.stack_sequence);
                    self.state.stack.push(StackObject {
                        id: stack_id.clone(),
                        controller: action.player_id.clone(),
                        card: source.clone(),
                        cant_be_countered: false,
                        exile_on_leave_stack: false,
                        ability_kind: Some("activatedAbility".to_string()),
                        ability_rule: Some(json!({
                            "kind": "activatedAbility",
                            "source": { "kind": "self" },
                            "costs": [{ "kind": "tap", "object": { "kind": "self" } }],
                            "effects": [{
                                "kind": "createTokens",
                                "quantity": { "kind": "integer", "value": 1 },
                                "token": {
                                    "kind": "copyOf",
                                    "object": { "kind": "abilitySource" },
                                    "except": [{ "kind": "grantKeyword", "keyword": "haste" }],
                                },
                                "exileAtNextEndStep": true,
                            }],
                        })),
                        decisions: action.decisions.clone(),
                        targets: BTreeMap::new(),
                    });
                    self.enqueue_permanent_tapped_triggers(&tapped_source);
                    self.drain_linked_exile_returns(provider)?;
                    self.record_event(
                        "activatedAbilityPutOnStack",
                        Some(action.player_id.clone()),
                        Some(source.instance_id.clone()),
                        json!({
                            "cardName": source.definition.name,
                            "objectKind": "activatedAbility",
                            "stackId": stack_id,
                        }),
                    );
                    self.enqueue_nonmana_ability_activated_triggers(&action.player_id, &stack_id);
                    return Ok(());
                }
                if action
                    .decisions
                    .get("turnFaceUp")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    let instance_id = action
                        .card_instance_id
                        .as_deref()
                        .ok_or_else(|| EngineError::new("turn-face-up action has no source"))?;
                    let Some((controller_index, card_index)) = self.permanent_position(instance_id)
                    else {
                        return Err(EngineError::new(
                            "face-down creature is not on the battlefield",
                        ));
                    };
                    if self.state.players[controller_index].battlefield[card_index].controller
                        != action.player_id
                        || self.state.players[controller_index].battlefield[card_index]
                            .flags
                            .get("faceDown")
                            != Some(&true)
                    {
                        return Err(EngineError::new("illegal turn-face-up action"));
                    }
                    let tapped_sources = self.apply_payment(player_index, action)?;
                    let turned_face_up = {
                        let permanent =
                            &mut self.state.players[controller_index].battlefield[card_index];
                        let printed = permanent.printed_definition.clone().ok_or_else(|| {
                            EngineError::new("face-down creature has no front face")
                        })?;
                        let megamorph = morph_ability(&printed).is_some_and(|ability| {
                            ability["putCounterWhenTurnedFaceUp"].as_bool() == Some(true)
                        });
                        permanent.definition = printed;
                        permanent.flags.remove("faceDown");
                        if megamorph {
                            *permanent.counters.entry("+1/+1".to_string()).or_default() += 1;
                        }
                        permanent.clone()
                    };
                    for source in tapped_sources {
                        self.enqueue_permanent_tapped_triggers(&source);
                    }
                    self.record_event(
                        "permanentTurnedFaceUp",
                        Some(action.player_id.clone()),
                        Some(instance_id.to_string()),
                        json!({}),
                    );
                    self.enqueue_turned_face_up_triggers(&turned_face_up);
                    self.check_state_based_actions_with_provider(Some(provider))?;
                    return Ok(());
                }
                if action
                    .decisions
                    .get("cycling")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    let instance_id = action
                        .card_instance_id
                        .as_deref()
                        .ok_or_else(|| EngineError::new("cycling has no source card"))?;
                    let card_index = self.hand_position(player_index, instance_id)?;
                    let source = self.state.players[player_index].hand[card_index].clone();
                    let rule_index = action
                        .decisions
                        .get("abilityRuleIndex")
                        .and_then(Value::as_u64)
                        .and_then(|value| usize::try_from(value).ok())
                        .ok_or_else(|| EngineError::new("cycling has no rule index"))?;
                    let ability = source
                        .definition
                        .printed_rules()
                        .get(rule_index)
                        .filter(|rule| {
                            value_kind(rule) == Some("keywordAbility")
                                && cycling_ability_supported(&rule["ability"])
                        })
                        .map(|rule| rule["ability"].clone())
                        .ok_or_else(|| EngineError::new("cycling rule is not executable"))?;
                    let tapped_sources = self.apply_payment(player_index, action)?;
                    let (card, graveyard_destination) = self.take_hand_card_for_discard_with(
                        player_index,
                        card_index,
                        Some(&mut *provider as &mut dyn DecisionProvider),
                    )?;
                    self.put_owned_card_into_prepared_graveyard(
                        player_index,
                        card,
                        graveyard_destination,
                    )?;
                    self.stack_sequence += 1;
                    let stack_id = format!("stack:{}", self.stack_sequence);
                    self.state.stack.push(StackObject {
                        id: stack_id.clone(),
                        controller: action.player_id.clone(),
                        card: source.clone(),
                        cant_be_countered: false,
                        exile_on_leave_stack: false,
                        ability_kind: Some("activatedAbility".to_string()),
                        ability_rule: Some(json!({
                            "kind": "activatedAbility",
                            "source": { "kind": "self" },
                            "effects": ability["effects"].clone(),
                        })),
                        decisions: action.decisions.clone(),
                        targets: BTreeMap::new(),
                    });
                    for source in tapped_sources {
                        self.enqueue_permanent_tapped_triggers(&source);
                    }
                    self.record_event(
                        "cardCycled",
                        Some(action.player_id.clone()),
                        Some(source.instance_id.clone()),
                        json!({
                            "cardName": source.definition.name,
                            "objectKind": "activatedAbility",
                            "stackId": stack_id,
                        }),
                    );
                    for rule in source
                        .definition
                        .printed_rules()
                        .iter()
                        .filter(|rule| {
                            triggered_rule_supported(rule)
                                && value_kind(&rule["event"]) == Some("sourceCycled")
                        })
                        .cloned()
                        .collect::<Vec<_>>()
                    {
                        self.put_triggered_ability_on_stack_with_decisions(
                            &source,
                            rule,
                            action.decisions.clone(),
                        );
                        self.check_quantity_failure()?;
                    }
                    self.publish_cycling_card_actions(&action.player_id, &source);
                    self.check_quantity_failure()?;
                    self.check_state_based_actions_with_provider(Some(provider))?;
                    return Ok(());
                }
                let typed_cycling_kind =
                    ["basicLandcycling", "typecycling"]
                        .into_iter()
                        .find(|kind| {
                            action
                                .decisions
                                .get(*kind)
                                .and_then(Value::as_bool)
                                .unwrap_or(false)
                        });
                if let Some(typed_cycling_kind) = typed_cycling_kind {
                    let instance_id = action
                        .card_instance_id
                        .as_deref()
                        .ok_or_else(|| EngineError::new("typed cycling has no source"))?;
                    let card_index = self.hand_position(player_index, instance_id)?;
                    let source = self.state.players[player_index].hand[card_index].clone();
                    let rule_index = action
                        .decisions
                        .get("abilityRuleIndex")
                        .and_then(Value::as_u64)
                        .and_then(|value| usize::try_from(value).ok())
                        .ok_or_else(|| EngineError::new("typed cycling has no rule index"))?;
                    let ability = source
                        .definition
                        .printed_rules()
                        .get(rule_index)
                        .filter(|rule| {
                            value_kind(rule) == Some("keywordAbility")
                                && if typed_cycling_kind == "basicLandcycling" {
                                    paid_hand_keyword_supported(
                                        &rule["ability"],
                                        "basicLandcycling",
                                    )
                                } else {
                                    typecycling_ability_supported(&rule["ability"])
                                }
                        })
                        .map(|rule| rule["ability"].clone())
                        .ok_or_else(|| EngineError::new("typed cycling rule is not executable"))?;
                    let tapped_sources = self.apply_payment(player_index, action)?;
                    let (card, graveyard_destination) = self.take_hand_card_for_discard_with(
                        player_index,
                        card_index,
                        Some(&mut *provider as &mut dyn DecisionProvider),
                    )?;
                    self.put_owned_card_into_prepared_graveyard(
                        player_index,
                        card,
                        graveyard_destination,
                    )?;
                    self.stack_sequence += 1;
                    let stack_id = format!("stack:{}", self.stack_sequence);
                    self.state.stack.push(StackObject {
                        id: stack_id.clone(),
                        controller: action.player_id.clone(),
                        card: source.clone(),
                        cant_be_countered: false,
                        exile_on_leave_stack: false,
                        ability_kind: Some("activatedAbility".to_string()),
                        ability_rule: Some(json!({
                            "kind": "activatedAbility",
                            "source": { "kind": "self" },
                            "costs": [{ "kind": "payMana", "manaCost": "{0}" }],
                            "effects": ability["effects"].clone(),
                        })),
                        decisions: action.decisions.clone(),
                        targets: BTreeMap::new(),
                    });
                    for source in tapped_sources {
                        self.enqueue_permanent_tapped_triggers(&source);
                    }
                    self.record_event(
                        "cardTypecycled",
                        Some(action.player_id.clone()),
                        Some(source.instance_id.clone()),
                        json!({
                            "cardName": source.definition.name,
                            "objectKind": "activatedAbility",
                            "stackId": stack_id,
                        }),
                    );
                    self.publish_cycling_card_actions(&action.player_id, &source);
                    self.check_quantity_failure()?;
                    self.check_state_based_actions_with_provider(Some(provider))?;
                    return Ok(());
                }
                if action
                    .decisions
                    .get("equip")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    let instance_id = action
                        .card_instance_id
                        .as_deref()
                        .ok_or_else(|| EngineError::new("equip has no source"))?;
                    let rule_index = action
                        .decisions
                        .get("abilityRuleIndex")
                        .and_then(Value::as_u64)
                        .and_then(|value| usize::try_from(value).ok())
                        .ok_or_else(|| EngineError::new("equip has no rule index"))?;
                    let Some((controller_index, card_index)) = self.permanent_position(instance_id)
                    else {
                        return Err(EngineError::new("equipment is not on the battlefield"));
                    };
                    if self.state.players[controller_index].battlefield[card_index].controller
                        != action.player_id
                    {
                        return Err(EngineError::new("player does not control equipment"));
                    }
                    let source =
                        self.state.players[controller_index].battlefield[card_index].clone();
                    let ability = source
                        .definition
                        .printed_rules()
                        .get(rule_index)
                        .filter(|rule| {
                            value_kind(rule) == Some("keywordAbility")
                                && equip_ability_supported(&rule["ability"])
                        })
                        .map(|rule| rule["ability"].clone())
                        .ok_or_else(|| EngineError::new("equip rule is not executable"))?;
                    let tapped_sources = self.apply_payment(player_index, action)?;
                    if let Some(sacrifice_id) = action
                        .decisions
                        .get("equipSacrifice")
                        .and_then(Value::as_str)
                    {
                        let cost = &ability["costs"][0];
                        let Some((sacrifice_player, sacrifice_index)) =
                            self.permanent_position(sacrifice_id)
                        else {
                            return Err(EngineError::new(
                                "equip sacrifice is no longer on the battlefield",
                            ));
                        };
                        let sacrifice =
                            &self.state.players[sacrifice_player].battlefield[sacrifice_index];
                        if sacrifice.controller != action.player_id
                            || !self.permanent_state_matches(sacrifice, &cost["where"])
                        {
                            return Err(EngineError::new("illegal equip sacrifice"));
                        }
                        self.move_permanent_to_graveyard(sacrifice_id, "sacrificed")?;
                    }
                    self.stack_sequence += 1;
                    let stack_id = format!("stack:{}", self.stack_sequence);
                    let equip_rule = json!({
                        "kind": "activatedAbility",
                        "source": { "kind": "self" },
                        "costs": [{ "kind": "payMana", "manaCost": "{0}" }],
                        "effects": [{
                            "kind": "attachPermanent",
                            "attachment": { "kind": "abilitySource" },
                            "to": { "kind": "chosenTarget", "id": "equipTarget" },
                        }],
                    });
                    self.state.stack.push(StackObject {
                        id: stack_id.clone(),
                        controller: action.player_id.clone(),
                        card: source.clone(),
                        cant_be_countered: false,
                        exile_on_leave_stack: false,
                        ability_kind: Some("activatedAbility".to_string()),
                        ability_rule: Some(equip_rule),
                        decisions: action.decisions.clone(),
                        targets: action.targets.clone(),
                    });
                    for source in tapped_sources {
                        self.enqueue_permanent_tapped_triggers(&source);
                    }
                    self.record_event(
                        "equipAbilityPutOnStack",
                        Some(action.player_id.clone()),
                        Some(source.instance_id.clone()),
                        json!({
                            "cardName": source.definition.name,
                            "objectKind": "activatedAbility",
                            "stackId": stack_id,
                        }),
                    );
                    self.check_state_based_actions_with_provider(Some(provider))?;
                    return Ok(());
                }
                if action
                    .decisions
                    .get("manaAbility")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    self.apply_mana_ability_action(player_index, action, provider)?;
                    self.check_state_based_actions_with_provider(Some(provider))?;
                    return Ok(());
                }
                let instance_id = action
                    .card_instance_id
                    .as_deref()
                    .ok_or_else(|| EngineError::new("activated ability has no source"))?;
                let rule_index = action
                    .decisions
                    .get("abilityRuleIndex")
                    .and_then(Value::as_u64)
                    .and_then(|value| usize::try_from(value).ok())
                    .ok_or_else(|| EngineError::new("activated ability has no rule index"))?;
                let Some((controller_index, card_index)) = self.permanent_position(instance_id)
                else {
                    return Err(EngineError::new(
                        "activated ability source is not on the battlefield",
                    ));
                };
                if self.state.players[controller_index].battlefield[card_index].controller
                    != action.player_id
                    && !activated_rule_execution::any_player_may_activate(
                        &self.state.players[controller_index].battlefield[card_index],
                        action,
                        rule_index,
                    )
                {
                    return Err(EngineError::new(
                        "player does not control activated ability source",
                    ));
                }
                let source = self.state.players[controller_index].battlefield[card_index].clone();
                let rule = if let Some(granted_rule) = action.decisions.get("grantedAbilityRule") {
                    if !activated_rule_supported(granted_rule)
                        || !self
                            .granted_activated_abilities(&source)
                            .iter()
                            .any(|current| current == granted_rule)
                    {
                        return Err(EngineError::new(
                            "granted activated ability is no longer available",
                        ));
                    }
                    granted_rule.clone()
                } else {
                    source
                        .definition
                        .printed_rules()
                        .get(rule_index)
                        .filter(|rule| activated_rule_supported(rule))
                        .cloned()
                        .ok_or_else(|| {
                            EngineError::new("activated ability rule is not executable")
                        })?
                };
                if !activated_rule_usable_from_zone(&rule, "battlefield") {
                    return Err(EngineError::new(
                        "activated ability cannot be activated from the battlefield",
                    ));
                }
                let cost_trigger_start = self.state.stack.len();
                let prepared_cost_payment = self.prepare_activated_cost_payment(action, &rule)?;
                self.validate_total_power_tap_costs(action, &rule, instance_id)?;
                let mut tapped_sources = self.apply_payment(player_index, action)?;
                let activation_limit = &rule["activationLimit"];
                if let Some(prefix) = activation_limit_use_prefix(
                    activation_limit,
                    self.state.turn_number,
                    rule_index,
                ) {
                    let use_count = activation_limit_use_count(
                        &self.state.players[controller_index].battlefield[card_index],
                        activation_limit,
                        self.state.turn_number,
                        rule_index,
                    );
                    self.state.players[controller_index].battlefield[card_index]
                        .flags
                        .insert(format!("{prefix}{}", use_count + 1), true);
                } else if let Some(flag) =
                    activation_limit_flag(activation_limit, self.state.turn_number, rule_index)
                {
                    self.state.players[controller_index].battlefield[card_index]
                        .flags
                        .insert(flag, true);
                }
                if action
                    .decisions
                    .get("tapSource")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    if let Some(source) = self.tap_permanent(instance_id)? {
                        tapped_sources.push(source);
                    }
                }
                let loyalty_change = action
                    .decisions
                    .get("loyaltyChange")
                    .and_then(Value::as_i64)
                    .and_then(|value| i32::try_from(value).ok())
                    .unwrap_or(0);
                if loyalty_change > 0 {
                    self.pay_counter_placement_cost(
                        instance_id,
                        "loyalty",
                        loyalty_change,
                        &action.player_id,
                        provider,
                    )?;
                } else if loyalty_change < 0 {
                    let current = self.state.players[controller_index].battlefield[card_index]
                        .counters
                        .get("loyalty")
                        .copied()
                        .unwrap_or(0);
                    if current.saturating_add(loyalty_change) < 0 {
                        return Err(EngineError::new(
                            "player cannot pay activated ability loyalty cost",
                        ));
                    }
                    self.remove_counters_from_permanent(
                        instance_id,
                        "loyalty",
                        loyalty_change.saturating_neg(),
                        "cost",
                    );
                }
                self.pay_activated_counter_costs(action, &rule, provider)?;

                for cost in rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| value_kind(cost) == Some("removeCounters"))
                {
                    let counter = Self::remove_counter_cost_name(cost, &action.decisions)
                        .ok_or_else(|| {
                            EngineError::new("activated ability counter cost has no choice")
                        })?;
                    let count =
                        cost_payment::activated_cost_count(&cost["count"], &action.decisions)
                            .ok_or_else(|| {
                                EngineError::new("activated ability counter cost has no count")
                            })?;
                    let available = self.state.players[controller_index].battlefield[card_index]
                        .counters
                        .get(&counter)
                        .copied()
                        .unwrap_or(0);
                    if available < count {
                        return Err(EngineError::new(
                            "activated ability counter cost cannot be paid",
                        ));
                    }
                    self.state.players[controller_index].battlefield[card_index]
                        .counters
                        .insert(counter, available - count);
                }
                if rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|cost| value_kind(cost) == Some("removeCountersFromControlledPermanents"))
                {
                    let payments = action.decisions["activatedCounterRemoval"]
                        .as_array()
                        .ok_or_else(|| {
                            EngineError::new("activated counter-removal cost is missing")
                        })?
                        .clone();
                    let distribution_cost = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|cost| {
                            value_kind(cost) == Some("removeCountersFromControlledPermanents")
                        })
                        .cloned()
                        .unwrap_or(Value::Null);
                    let required = integer_value(&distribution_cost["count"]).unwrap_or(0);
                    let total = payments
                        .iter()
                        .filter_map(|payment| integer_value(&payment["count"]))
                        .sum::<i32>();
                    if total != required {
                        return Err(EngineError::new(
                            "activated counter-removal count is invalid",
                        ));
                    }
                    for payment in &payments {
                        let instance_id = payment["cardInstanceId"].as_str().ok_or_else(|| {
                            EngineError::new("counter-removal permanent is missing")
                        })?;
                        let counter = payment["counter"].as_str().unwrap_or_default();
                        let count = integer_value(&payment["count"]).unwrap_or(0);
                        let Some((payment_player, payment_index)) =
                            self.permanent_position(instance_id)
                        else {
                            return Err(EngineError::new("counter-removal permanent left play"));
                        };
                        let candidate =
                            &mut self.state.players[payment_player].battlefield[payment_index];
                        if candidate.controller != action.player_id
                            || candidate.counters.get(counter).copied().unwrap_or(0) < count
                            || distribution_cost["counter"]
                                .as_str()
                                .is_some_and(|named| named != counter)
                            || (value_kind(&distribution_cost["permanent"]) == Some("self")
                                && action.card_instance_id.as_deref() != Some(instance_id))
                        {
                            return Err(EngineError::new(
                                "activated counter-removal cost cannot be paid",
                            ));
                        }
                        *candidate.counters.entry(counter.to_string()).or_default() -= count;
                    }
                }
                if let Some(minimum) = rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|cost| value_kind(cost) == Some("exileHistoricManaValue"))
                    .and_then(|cost| integer_value(&cost["minimum"]))
                {
                    let selected = action.decisions["historicExileCost"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(ToOwned::to_owned)
                        .collect::<Vec<_>>();
                    let total = selected
                        .iter()
                        .filter_map(|instance_id| {
                            self.state.players[player_index]
                                .graveyard
                                .iter()
                                .find(|card| card.instance_id == *instance_id)
                        })
                        .filter(|card| {
                            matches_card_filter(&card.definition, &json!({ "kind": "historic" }))
                        })
                        .map(|card| mana_value(&card.definition))
                        .sum::<i32>();
                    if total < minimum || selected.is_empty() {
                        return Err(EngineError::new(
                            "historic exile activation cost is no longer payable",
                        ));
                    }
                    for instance_id in selected {
                        let Some(card_index) = self.state.players[player_index]
                            .graveyard
                            .iter()
                            .position(|card| card.instance_id == instance_id)
                        else {
                            return Err(EngineError::new(
                                "historic exile cost card left the graveyard",
                            ));
                        };
                        let card = self.take_zone_card_for_movement(
                            player_index,
                            "graveyard",
                            card_index,
                        )?;
                        self.put_owned_card_into_exile(player_index, card)?;
                    }
                }
                self.apply_activated_move_costs(action, &rule)?;
                for cost in rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| value_kind(cost) == Some("exileGraveyardCard"))
                {
                    let target_id = cost["card"]["id"]
                        .as_str()
                        .ok_or_else(|| EngineError::new("graveyard exile cost has no target"))?;
                    let instance_id = action
                        .targets
                        .get(target_id)
                        .and_then(|target| match target {
                            TargetRef::Card { instance_id } => Some(instance_id.clone()),
                            _ => None,
                        })
                        .ok_or_else(|| {
                            EngineError::new("graveyard exile cost target is missing")
                        })?;
                    let card_index = self.state.players[player_index]
                        .graveyard
                        .iter()
                        .position(|card| card.instance_id == instance_id)
                        .ok_or_else(|| {
                            EngineError::new("graveyard exile cost card left the graveyard")
                        })?;
                    let card =
                        self.take_zone_card_for_movement(player_index, "graveyard", card_index)?;
                    self.put_owned_card_into_exile(player_index, card)?;
                    self.enqueue_cards_left_graveyard_triggers(
                        &action.player_id,
                        std::slice::from_ref(&instance_id),
                    );
                }
                for cost in rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| value_kind(cost) == Some("exileTopMatchingGraveyardCard"))
                {
                    let card_index = self.state.players[player_index]
                        .graveyard
                        .iter()
                        .rposition(|card| matches_card_filter(&card.definition, &cost["where"]))
                        .ok_or_else(|| {
                            EngineError::new(
                                "top matching graveyard-card cost is no longer payable",
                            )
                        })?;
                    let card =
                        self.take_zone_card_for_movement(player_index, "graveyard", card_index)?;
                    let instance_id = card.instance_id.clone();
                    self.put_owned_card_into_exile(player_index, card)?;
                    self.enqueue_cards_left_graveyard_triggers(
                        &action.player_id,
                        std::slice::from_ref(&instance_id),
                    );
                }
                self.stack_sequence += 1;
                let stack_id = format!("stack:{}", self.stack_sequence);
                let mut stack_decisions = action.decisions.clone();
                self.record_cost_paid_objects(
                    &rule["costs"],
                    &action.targets,
                    &mut stack_decisions,
                );
                for stored in source
                    .definition
                    .printed_rules()
                    .iter()
                    .filter(|rule| value_kind(rule) == Some("storedDecisionValue"))
                {
                    if let (Some(decision_id), Some(value)) =
                        (stored["decisionId"].as_str(), stored.get("value"))
                    {
                        stack_decisions
                            .entry(decision_id.to_string())
                            .or_insert_with(|| value.clone());
                    }
                }
                for cost in rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| {
                        value_kind(cost) == Some("tap")
                            && value_kind(&cost["object"]) == Some("chosenTarget")
                    })
                {
                    let target_id = cost["object"]["id"]
                        .as_str()
                        .ok_or_else(|| EngineError::new("tap cost has no target id"))?;
                    let instance_id = action
                        .targets
                        .get(target_id)
                        .and_then(|target| match target {
                            TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                            _ => None,
                        })
                        .ok_or_else(|| EngineError::new("tap cost permanent is missing"))?;
                    let Some((target_player, target_index)) = self.permanent_position(&instance_id)
                    else {
                        return Err(EngineError::new(
                            "tap cost permanent is no longer on the battlefield",
                        ));
                    };
                    let target = &self.state.players[target_player].battlefield[target_index];
                    if target.controller != action.player_id || target.tapped {
                        return Err(EngineError::new(
                            "activated ability tap cost cannot be paid",
                        ));
                    }
                    if let Some(binding) = cost["bindPowerAs"].as_str() {
                        stack_decisions
                            .insert(binding.to_string(), Value::from(self.current_power(target)));
                    }
                    stack_decisions.insert(
                        format!("{target_id}InstanceId"),
                        Value::String(instance_id.clone()),
                    );
                    if let Some(tapped_source) = self.tap_permanent(&instance_id)? {
                        tapped_sources.push(tapped_source);
                    }
                }
                tapped_sources.extend(self.pay_total_power_tap_costs(action, &rule)?);
                for cost in rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| value_kind(cost) == Some("sacrificePermanent"))
                {
                    let power_binding = cost["bindPowerAs"].as_str();
                    let toughness_binding = cost["bindToughnessAs"].as_str();
                    if power_binding.is_none()
                        && toughness_binding.is_none()
                        && cost.get("bindManaValueAs").is_none()
                    {
                        continue;
                    }
                    let Some(target_id) = cost["permanent"]["id"].as_str() else {
                        continue;
                    };
                    let Some(TargetRef::Permanent { instance_id }) = action.targets.get(target_id)
                    else {
                        continue;
                    };
                    if let Some((target_player, target_index)) =
                        self.permanent_position(instance_id)
                    {
                        let permanent =
                            &self.state.players[target_player].battlefield[target_index];
                        if let Some(binding) = power_binding {
                            stack_decisions.insert(
                                binding.to_string(),
                                Value::from(self.current_power(permanent)),
                            );
                        }
                        if let Some(binding) = toughness_binding {
                            stack_decisions.insert(
                                binding.to_string(),
                                Value::from(self.current_toughness(permanent)),
                            );
                        }
                        stack_decisions.extend(
                            numeric_quantities::cost_mana_value_binding(cost, permanent)
                                .map(|(binding, value)| (binding, Value::from(value))),
                        );
                    }
                }
                stack_decisions.extend(attacking_entry::cost_attack_references(
                    &rule,
                    &action.targets,
                ));
                let stack_targets = Self::activated_effect_targets(&rule, &action.targets);
                let pending_activation = StackObject {
                    id: stack_id.clone(),
                    controller: action.player_id.clone(),
                    card: source.clone(),
                    cant_be_countered: false,
                    exile_on_leave_stack: false,
                    ability_kind: Some("activatedAbility".to_string()),
                    ability_rule: Some(rule.clone()),
                    decisions: stack_decisions,
                    targets: stack_targets.clone(),
                };
                let (committed_cost_payment, pending_activation) = self
                    .with_pending_activation_source(pending_activation, |engine| {
                        engine.commit_activated_cost_payment(&prepared_cost_payment)
                    })?;
                let pending_counter_cost_triggers = self.state.stack.split_off(cost_trigger_start);
                self.state.stack.push(pending_activation);
                self.record_mode_choice(&rule, &source, &action.player_id, &action.decisions);
                self.record_random_discard_cost_object(&rule);
                self.apply_activated_exile_source_costs(action, &rule)?;
                self.apply_activated_exile_object_costs(action, &rule)?;
                self.apply_activated_discard_costs(action, &rule)?;
                self.apply_activated_return_costs(action, &rule)?;
                self.apply_activated_chosen_object_costs(action, &rule)?;
                self.state.stack.extend(pending_counter_cost_triggers);
                self.publish_activated_cost_payment(committed_cost_payment);
                for source in tapped_sources {
                    self.enqueue_permanent_tapped_triggers(&source);
                }
                self.drain_linked_exile_returns(provider)?;
                self.record_event(
                    "activatedAbilityPutOnStack",
                    Some(action.player_id.clone()),
                    Some(source.instance_id.clone()),
                    json!({
                        "cardName": source.definition.name,
                        "objectKind": "activatedAbility",
                        "stackId": stack_id,
                        "abilityDigest": resolution_records::ability_digest(&rule),
                        "loyalty": rule["costs"].as_array().is_some_and(|costs| {
                            costs.iter().any(|cost| value_kind(cost) == Some("payLoyalty"))
                        }),
                    }),
                );
                self.enqueue_nonmana_ability_activated_triggers(&action.player_id, &stack_id);
                if rule["costs"].as_array().is_some_and(|costs| {
                    costs
                        .iter()
                        .any(|cost| value_kind(cost) == Some("payWaterbend"))
                }) {
                    self.mark_bending_performed(
                        &action.player_id,
                        "waterbend",
                        Some(source.instance_id.clone()),
                    );
                }
                self.publish_committed_crime(&stack_id, &stack_targets);
                self.enqueue_targeting_triggers(&stack_id, &stack_targets)?;
                self.check_state_based_actions_with_provider(Some(provider))?;
            }
            _ => {
                return Err(EngineError::new(
                    "non-priority action passed to priority action executor",
                ));
            }
        }
        Ok(())
    }

    fn run_priority_window(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let mut shortcut_provider = LoopShortcutDecisionProvider::new(provider);
        self.run_priority_window_with_shortcuts(&mut shortcut_provider)
    }

    fn run_priority_window_with_shortcuts(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        self.check_quantity_failure()?;
        let started = Instant::now();
        let mut priority_player = self.first_live_player_from(self.state.active_player);
        let mut consecutive_passes = 0;
        let mut nonpass_action_taken = false;
        let mut action_occurrences = BTreeMap::<String, usize>::new();
        let mut repeated_states = BTreeMap::<u64, usize>::new();
        let mut actions_chosen_by_state = BTreeMap::<(u64, String), BTreeSet<String>>::new();
        let mut loop_resource_history =
            BTreeMap::<(String, String), Vec<LoopResourceSnapshot>>::new();
        let mut loop_iteration_allowances = BTreeMap::<(String, String), usize>::new();
        let mut automatic_resolution_states = BTreeSet::<u64>::new();
        for action_number in 0..MAX_PRIORITY_ACTIONS {
            self.check_quantity_failure()?;
            if provider.is_cancelled() {
                return Err(EngineError::new("game session cancelled"));
            }
            if action_number > 0
                && action_number % 64 == 0
                && started.elapsed() >= Duration::from_secs(2)
            {
                eprintln!(
                    "[engine-loop] priority elapsedMs={} turn={} step={:?} action={} player={} passes={} stack={} events={}",
                    started.elapsed().as_millis(),
                    self.state.turn_number,
                    self.state.step,
                    action_number,
                    self.state.players[priority_player].id,
                    consecutive_passes,
                    self.state.stack.len(),
                    self.state.events.len(),
                );
            }
            if self.state.outcome.is_some() {
                return Ok(());
            }
            self.resolve_commander_zone_choices(provider)?;
            self.commit_pending_triggered_targets(provider)?;
            self.state.priority_player = Some(priority_player);
            let options = self.try_legal_priority_actions(priority_player)?;
            let player_id = self.state.players[priority_player].id.clone();
            let requires_explicit_pass = provider.requests_explicit_priority_pass(&player_id);
            let has_non_mana_action = options.iter().any(|action| {
                action.kind != ActionKind::PassPriority
                    && !action
                        .decisions
                        .get("manaAbility")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
            });
            let has_mana_action = options.iter().any(|action| {
                action
                    .decisions
                    .get("manaAbility")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            });
            let should_prompt = has_non_mana_action
                || (requires_explicit_pass && (has_mana_action || nonpass_action_taken));
            let action = if !should_prompt {
                options
                    .iter()
                    .find(|action| action.kind == ActionKind::PassPriority)
                    .cloned()
                    .ok_or_else(|| EngineError::new("priority window has no pass action"))?
            } else {
                let request = EngineDecisionRequest {
                    id: format!(
                        "priority:{}:{}:{action_number}",
                        self.state.turn_number, priority_player
                    ),
                    kind: DecisionKind::Priority,
                    player_id: player_id.clone(),
                    source_card: None,
                    source_card_instance_id: None,
                    choice: None,
                    options,
                };
                if request.options.len() > 1 {
                    self.branching_decision_sequence
                        .set(self.branching_decision_sequence.get().saturating_add(1));
                }
                self.check_quantity_failure()?;
                let option_index = provider.choose(&self.state, &request)?;
                let selected = request.options.get(option_index).cloned().ok_or_else(|| {
                    EngineError::new(format!(
                        "decision provider selected invalid option {option_index} for {}",
                        request.id
                    ))
                })?;
                let fingerprint = self.priority_state_fingerprint();
                let loop_key = (fingerprint, player_id.clone());
                let seen = actions_chosen_by_state
                    .get(&loop_key)
                    .cloned()
                    .unwrap_or_default();
                let repetition_key = (player_id.clone(), selected.id.clone());
                let resource_snapshot = self.loop_resource_snapshot();
                let prior_action_occurrence = loop_resource_history.get(&repetition_key);
                let state_is_equal_or_greater = prior_action_occurrence.is_some_and(|history| {
                    history
                        .iter()
                        .any(|earlier| resource_snapshot.dominates(earlier))
                });
                let bounded_progress_loop = !state_is_equal_or_greater
                    && prior_action_occurrence.is_some()
                    && self.priority_action_has_renewable_cost(&selected);
                loop_resource_history
                    .entry(repetition_key.clone())
                    .or_default()
                    .push(resource_snapshot);
                // CR 732 applies when the sequence can return to a functionally
                // equivalent state, or to one that retains every previously
                // available resource. We also allow a bounded shortcut when the
                // repeated action itself has a renewable cost: its useful effects
                // may still change life totals, hands, or libraries. Every chosen
                // iteration is executed normally, so those finite effects can end
                // the sequence without being incorrectly treated as unbounded.
                let repeated_action = seen.contains(&selected.id)
                    || state_is_equal_or_greater
                    || bounded_progress_loop;
                let loop_kind = if bounded_progress_loop {
                    "boundedProgressLoop"
                } else {
                    "optionalStateLoop"
                };
                let repetition_allowed = if !repeated_action {
                    true
                } else if let Some(remaining) = loop_iteration_allowances.get_mut(&repetition_key) {
                    if *remaining == 0 {
                        false
                    } else {
                        *remaining -= 1;
                        true
                    }
                } else {
                    let repeat_count = self.choose_number(
                        provider,
                        format!(
                            "loop-iterations:{}:{}:{action_number}",
                            self.state.turn_number, priority_player
                        ),
                        player_id.clone(),
                        "loopIterations".to_string(),
                        0,
                        MAX_OPTIONAL_LOOP_ITERATIONS,
                        if bounded_progress_loop {
                            "Choose how many additional times to repeat this action".to_string()
                        } else {
                            "Choose how many additional times to repeat this non-depleting action"
                                .to_string()
                        },
                        selected.card_instance_id.clone(),
                    )?;
                    loop_iteration_allowances.insert(
                        repetition_key.clone(),
                        usize::try_from(repeat_count.saturating_sub(1)).unwrap_or(0),
                    );
                    self.record_event(
                        "loopIterationCountChosen",
                        Some(player_id.clone()),
                        selected.card_instance_id.clone(),
                        json!({
                            "actionId": selected.id,
                            "iterations": repeat_count,
                            "loopKind": loop_kind,
                            "stateNonDepleting": !bounded_progress_loop,
                            "iterationsAreExecuted": true,
                        }),
                    );
                    if repeat_count > 0 {
                        provider.begin_loop_shortcut(
                            &player_id,
                            &selected.id,
                            usize::try_from(repeat_count).unwrap_or(0),
                        );
                    }
                    repeat_count > 0
                };
                if repetition_allowed {
                    provider.begin_loop_iteration(&player_id, &selected.id);
                }
                let selected = if !repetition_allowed {
                    let mut alternatives = request
                        .options
                        .iter()
                        .filter(|candidate| {
                            candidate.kind != ActionKind::PassPriority
                                && candidate.id != selected.id
                                && !seen.contains(&candidate.id)
                        })
                        .cloned()
                        .collect::<Vec<_>>();
                    alternatives.shuffle(&mut self.rng);
                    let replacement = alternatives.into_iter().next().or_else(|| {
                        request
                            .options
                            .iter()
                            .find(|candidate| candidate.kind == ActionKind::PassPriority)
                            .cloned()
                    });
                    if let Some(replacement) = replacement {
                        self.record_event(
                            "decisionLoopAvoided",
                            Some(player_id.clone()),
                            selected.card_instance_id.clone(),
                            json!({
                                "decisionKind": "priority",
                                "repeatedActionId": selected.id,
                                "replacementActionId": replacement.id,
                                "loopKind": loop_kind,
                            }),
                        );
                        replacement
                    } else {
                        selected
                    }
                } else {
                    selected
                };
                actions_chosen_by_state
                    .entry(loop_key)
                    .or_default()
                    .insert(selected.id.clone());
                selected
            };

            if action.kind == ActionKind::PassPriority {
                consecutive_passes += 1;
                self.record_event("priorityPassed", Some(action.player_id), None, json!({}));
                if consecutive_passes == self.live_player_count() {
                    if self.state.stack.is_empty() {
                        self.state.priority_player = None;
                        return Ok(());
                    }
                    let branching_before = self.branching_decision_sequence.get();
                    automatic_resolution_states.insert(self.loop_state_fingerprint());
                    self.resolve_top_stack(provider)?;
                    if self.branching_decision_sequence.get() != branching_before {
                        automatic_resolution_states.clear();
                    } else if !automatic_resolution_states.insert(self.loop_state_fingerprint()) {
                        self.end_game_as_draw(GameEndReason::MandatoryLoop);
                        return Ok(());
                    }
                    consecutive_passes = 0;
                    priority_player = self.first_live_player_from(self.state.active_player);
                } else {
                    priority_player = self.next_live_player_index(priority_player);
                }
                continue;
            }

            self.apply_checked_priority_action(&action, provider)?;
            automatic_resolution_states.clear();
            let action_count = action_occurrences.entry(action.id.clone()).or_default();
            *action_count += 1;
            if *action_count >= 2 {
                let fingerprint = self.priority_state_fingerprint();
                let occurrences = repeated_states.entry(fingerprint).or_default();
                *occurrences += 1;
                if *occurrences >= MAX_REPEATED_PRIORITY_STATES {
                    self.record_event(
                        "priorityLoopTerminated",
                        Some(action.player_id.clone()),
                        action.card_instance_id.clone(),
                        json!({
                            "actionId": action.id,
                            "reason": "repeatedState",
                        }),
                    );
                    consecutive_passes = 1;
                    priority_player = self.next_live_player_index(priority_player);
                    continue;
                }
            }
            consecutive_passes = 0;
            nonpass_action_taken = true;
            priority_player = self.first_live_player_from(priority_player);
        }
        self.force_end_turn = true;
        self.state.priority_player = None;
        self.record_event(
            "decisionLoopTurnEndRequested",
            self.state
                .players
                .get(priority_player)
                .map(|player| player.id.clone()),
            None,
            json!({
                "elapsedMs": started.elapsed().as_millis(),
                "reason": "priorityActionSafetyLimit",
            }),
        );
        Ok(())
    }

    fn priority_state_fingerprint(&self) -> u64 {
        self.state_fingerprint(true)
    }

    fn loop_state_fingerprint(&self) -> u64 {
        self.state_fingerprint(false)
    }

    fn priority_action_has_renewable_cost(&self, action: &LegalAction) -> bool {
        if action.kind != ActionKind::CastSpell
            || action
                .decisions
                .get("castSourceZone")
                .and_then(Value::as_str)
                != Some("hand")
            || !action.payment_sources.is_empty()
            || action
                .decisions
                .get("manaPayment")
                .and_then(Value::as_array)
                .is_some_and(|payments| !payments.is_empty())
            || action
                .decisions
                .get("manaPoolPayment")
                .and_then(Value::as_array)
                .is_some_and(|payments| !payments.is_empty())
            || action
                .decisions
                .get("castingLifePayment")
                .and_then(Value::as_i64)
                .is_some_and(|amount| amount > 0)
            || action
                .decisions
                .get("useAlternativePlayerCounterCost")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            || action.decisions.contains_key("staticCastingSacrifice")
            || action.decisions.contains_key("staticCastingCounterRemoval")
            || action
                .decisions
                .get("delveCards")
                .and_then(Value::as_array)
                .is_some_and(|cards| !cards.is_empty())
            || action
                .decisions
                .get("historicExileCost")
                .and_then(Value::as_array)
                .is_some_and(|cards| !cards.is_empty())
        {
            return false;
        }

        let Some(card) = action
            .card_instance_id
            .as_deref()
            .and_then(|instance_id| self.card_outside_battlefield(instance_id))
            .map(|card| &card.definition)
        else {
            return false;
        };

        self.casting_sacrifice_cost_targets(card, &action.player_id, &action.decisions)
            .is_empty()
            && self
                .casting_discard_cost_targets(card, &action.player_id, &action.decisions)
                .is_empty()
            && self
                .casting_put_counter_costs(card, &action.player_id, &action.decisions)
                .is_empty()
            && Self::escalate_cost_target_ids(card, &action.decisions).is_empty()
            && self.splice_cost_target_ids(action).is_empty()
    }

    fn loop_resource_snapshot(&self) -> LoopResourceSnapshot {
        fn add_resource(resources: &mut BTreeMap<String, i64>, key: String, amount: i64) {
            *resources.entry(key).or_default() += amount;
        }

        fn card_group_key(zone: &str, card: &CardInstance) -> String {
            // Equivalent objects are grouped by characteristics and status. A
            // per-object incarnation marker is identity, not a resource, so
            // it must not make otherwise identical loop states distinct.
            let flags = card
                .flags
                .iter()
                .filter(|(flag, _)| !flag.starts_with(zone_change_triggers::TRACKED_ZONE_PREFIX))
                .collect::<BTreeMap<_, _>>();
            format!(
                "{zone}|{}|{}|{}|{}|{}|{}",
                card.definition.id,
                card.definition.name,
                card.definition.type_line,
                card.owner,
                card.controller,
                serde_json::to_string(&flags).unwrap_or_default(),
            )
        }

        let mut context = DefaultHasher::new();
        self.state.turn_number.hash(&mut context);
        self.state.active_player.hash(&mut context);
        format!("{:?}", self.state.status).hash(&mut context);
        format!("{:?}", self.state.step).hash(&mut context);
        serde_json::to_string(&self.state.combat)
            .unwrap_or_default()
            .hash(&mut context);
        serde_json::to_string(&self.state.permissions)
            .unwrap_or_default()
            .hash(&mut context);
        serde_json::to_string(&self.state.rule_modifiers)
            .unwrap_or_default()
            .hash(&mut context);
        serde_json::to_string(&self.state.outcome)
            .unwrap_or_default()
            .hash(&mut context);

        let mut resources = BTreeMap::new();
        for player in &self.state.players {
            player.id.hash(&mut context);
            player.has_lost.hash(&mut context);
            player.max_hand_size.hash(&mut context);
            player
                .library
                .iter()
                .map(|card| card.definition.id.as_str())
                .collect::<Vec<_>>()
                .hash(&mut context);

            resources.insert(format!("player|{}|life", player.id), i64::from(player.life));
            resources.insert(
                format!("player|{}|landPlays", player.id),
                i64::from(player.land_plays_remaining),
            );
            for (counter, count) in &player.counters {
                resources.insert(
                    format!("player|{}|counter|{counter}", player.id),
                    i64::from(*count),
                );
            }
            for mana in &player.mana_pool {
                add_resource(
                    &mut resources,
                    format!(
                        "player|{}|mana|{}|{}",
                        player.id,
                        mana.symbol,
                        mana.spend_restriction
                            .as_ref()
                            .map(Value::to_string)
                            .unwrap_or_default(),
                    ),
                    1,
                );
            }
            for damage in &player.commander_damage {
                resources.insert(
                    format!(
                        "player|{}|commanderDamage|{}|{}",
                        player.id, damage.commander_id, damage.owner_id
                    ),
                    -i64::from(damage.amount),
                );
            }
            for (zone_name, zone) in [
                ("library", &player.library),
                ("hand", &player.hand),
                ("graveyard", &player.graveyard),
                ("exile", &player.exile),
                ("sideboard", &player.sideboard),
                ("command", &player.command_zone),
            ] {
                for card in zone {
                    add_resource(
                        &mut resources,
                        card_group_key(&format!("player|{}|{zone_name}", player.id), card),
                        1,
                    );
                }
            }
            for card in &player.battlefield {
                let base = format!(
                    "{}|tapped:{}|sick:{}|attached:{}|protected:{}",
                    card_group_key(&format!("player|{}|battlefield", player.id), card),
                    card.tapped,
                    card.summoning_sick,
                    card.attached_to.is_some(),
                    card.battle_protector.is_some(),
                );
                add_resource(&mut resources, format!("{base}|count"), 1);
                add_resource(
                    &mut resources,
                    format!("{base}|damageCapacity"),
                    -i64::from(card.damage_marked),
                );
                add_resource(
                    &mut resources,
                    format!("{base}|powerModifier"),
                    i64::from(card.power_modifier),
                );
                add_resource(
                    &mut resources,
                    format!("{base}|toughnessModifier"),
                    i64::from(card.toughness_modifier),
                );
                for (counter, count) in &card.counters {
                    add_resource(
                        &mut resources,
                        format!("{base}|counter|{counter}"),
                        i64::from(*count),
                    );
                }
            }
        }
        for commander in &self.state.commanders {
            commander.card_instance_id.hash(&mut context);
            commander.owner_id.hash(&mut context);
            resources.insert(
                format!("commander|{}|castCapacity", commander.card_instance_id),
                -i64::from(commander.casts_from_command_zone),
            );
        }
        for object in &self.state.stack {
            add_resource(
                &mut resources,
                format!(
                    "stack|{}|{}|{}|{}|{}",
                    object.controller,
                    object.card.definition.id,
                    object.ability_kind.as_deref().unwrap_or_default(),
                    object
                        .ability_rule
                        .as_ref()
                        .map(Value::to_string)
                        .unwrap_or_default(),
                    serde_json::to_string(&object.decisions).unwrap_or_default(),
                ),
                1,
            );
        }

        LoopResourceSnapshot {
            context_fingerprint: context.finish(),
            resources,
        }
    }

    fn state_fingerprint(&self, include_stack_ids: bool) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.state.turn_number.hash(&mut hasher);
        self.state.active_player.hash(&mut hasher);
        format!("{:?}", self.state.status).hash(&mut hasher);
        format!("{:?}", self.state.step).hash(&mut hasher);
        for player in &self.state.players {
            player.id.hash(&mut hasher);
            player.life.hash(&mut hasher);
            player.has_lost.hash(&mut hasher);
            player.land_plays_remaining.hash(&mut hasher);
            player.max_hand_size.hash(&mut hasher);
            for zone in [
                &player.library,
                &player.hand,
                &player.graveyard,
                &player.exile,
                &player.sideboard,
                &player.command_zone,
            ] {
                zone.len().hash(&mut hasher);
                for card in zone {
                    card.instance_id.hash(&mut hasher);
                    card.flags.iter().for_each(|entry| entry.hash(&mut hasher));
                }
            }
            for card in &player.battlefield {
                card.instance_id.hash(&mut hasher);
                card.controller.hash(&mut hasher);
                card.tapped.hash(&mut hasher);
                card.summoning_sick.hash(&mut hasher);
                card.damage_marked.hash(&mut hasher);
                card.power_modifier.hash(&mut hasher);
                card.toughness_modifier.hash(&mut hasher);
                card.counters
                    .iter()
                    .for_each(|entry| entry.hash(&mut hasher));
                card.flags.iter().for_each(|entry| entry.hash(&mut hasher));
                card.battle_protector.hash(&mut hasher);
                card.attached_to.hash(&mut hasher);
                card.definition.name.hash(&mut hasher);
                card.definition.type_line.hash(&mut hasher);
                card.definition.power.hash(&mut hasher);
                card.definition.toughness.hash(&mut hasher);
            }
            for damage in &player.commander_damage {
                damage.commander_id.hash(&mut hasher);
                damage.owner_id.hash(&mut hasher);
                damage.controller_id.hash(&mut hasher);
                damage.amount.hash(&mut hasher);
            }
            for mana in &player.mana_pool {
                mana.symbol.hash(&mut hasher);
                mana.spend_restriction
                    .as_ref()
                    .map(Value::to_string)
                    .hash(&mut hasher);
            }
            player
                .counters
                .iter()
                .for_each(|entry| entry.hash(&mut hasher));
        }
        for commander in &self.state.commanders {
            commander.card_instance_id.hash(&mut hasher);
            commander.owner_id.hash(&mut hasher);
            commander.casts_from_command_zone.hash(&mut hasher);
        }
        for object in &self.state.stack {
            if include_stack_ids {
                object.id.hash(&mut hasher);
            }
            object.controller.hash(&mut hasher);
            object.card.instance_id.hash(&mut hasher);
            object.cant_be_countered.hash(&mut hasher);
            object.exile_on_leave_stack.hash(&mut hasher);
            object.ability_kind.hash(&mut hasher);
            object
                .ability_rule
                .as_ref()
                .map(Value::to_string)
                .hash(&mut hasher);
            object
                .decisions
                .iter()
                .for_each(|(key, value)| (key, value.to_string()).hash(&mut hasher));
            format!("{:?}", object.targets).hash(&mut hasher);
        }
        format!("{:?}", self.state.combat).hash(&mut hasher);
        serde_json::to_string(&self.state.permissions)
            .unwrap_or_default()
            .hash(&mut hasher);
        serde_json::to_string(&self.state.rule_modifiers)
            .unwrap_or_default()
            .hash(&mut hasher);
        serde_json::to_string(&self.state.outcome)
            .unwrap_or_default()
            .hash(&mut hasher);
        hasher.finish()
    }

    fn end_game_as_draw(&mut self, reason: GameEndReason) {
        if self.state.outcome.is_some() {
            return;
        }
        self.record_event("gameDraw", None, None, json!({ "reason": reason }));
        self.state.status = GameStatus::Completed;
        self.state.priority_player = None;
        self.state.outcome = Some(GameOutcome {
            winner: None,
            losers: Vec::new(),
            reason,
            turn_number: self.state.turn_number,
        });
    }

    fn ensure_prepared_spell_copy(&mut self, source_id: &str) -> Result<(), EngineError> {
        let Some((controller_index, card_index)) = self.permanent_position(source_id) else {
            return Ok(());
        };
        let source = self.state.players[controller_index].battlefield[card_index].clone();
        if !source.flags.get("prepared").copied().unwrap_or(false)
            || source.flags.get("phasedOut").copied().unwrap_or(false)
            || self.state.permissions.iter().any(|permission| {
                value_kind(permission) == Some("preparedSpellPermission")
                    && permission["sourceCardInstanceId"].as_str() == Some(source_id)
            })
        {
            return Ok(());
        }
        let Some(spell_definition) = prepared_spell_definition(&source.definition) else {
            return Ok(());
        };
        self.copy_sequence += 1;
        let copy_id = format!(
            "copy:prepared:{}:{}",
            source.instance_id, self.copy_sequence
        );
        let mut flags = BTreeMap::new();
        flags.insert("isSpellCopy".to_string(), true);
        let mut copy = CardInstance {
            instance_id: copy_id.clone(),
            definition: spell_definition,
            printed_definition: None,
            owner: source.controller.clone(),
            controller: source.controller.clone(),
            tapped: false,
            summoning_sick: false,
            damage_marked: 0,
            power_modifier: 0,
            toughness_modifier: 0,
            counters: BTreeMap::new(),
            flags,
            battle_protector: None,
            attached_to: None,
        };
        self.admit_new_card_carrier(&mut copy)?;
        self.state.players[controller_index].exile.push(copy);
        let permission = json!({
            "kind": "preparedSpellPermission",
            "action": "cast",
            "cardInstanceId": copy_id,
            "normalCostsApply": true,
            "normalTimingApplies": true,
            "playerId": source.controller,
            "sourceCardInstanceId": source.instance_id,
        });
        self.state.permissions.push(permission.clone());
        self.record_event(
            "preparedSpellCopyCreated",
            Some(source.controller),
            Some(copy_id),
            permission,
        );
        Ok(())
    }

    fn phase_out_permanent(&mut self, instance_id: &str) {
        let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
            return;
        };
        if self.state.players[player_index].battlefield[card_index]
            .flags
            .get("phasedOut")
            .copied()
            .unwrap_or(false)
        {
            return;
        }
        self.remove_prepared_spell_copy(instance_id);
        let controller = self.state.players[player_index].battlefield[card_index]
            .controller
            .clone();
        self.state.players[player_index].battlefield[card_index]
            .flags
            .insert("phasedOut".to_string(), true);
        self.record_event(
            "permanentPhasedOut",
            Some(controller),
            Some(instance_id.to_string()),
            json!({}),
        );
    }

    fn remove_prepared_spell_copy(&mut self, source_id: &str) {
        let copy_ids = self
            .state
            .permissions
            .iter()
            .filter(|permission| {
                value_kind(permission) == Some("preparedSpellPermission")
                    && permission["sourceCardInstanceId"].as_str() == Some(source_id)
            })
            .filter_map(|permission| permission["cardInstanceId"].as_str().map(ToOwned::to_owned))
            .collect::<BTreeSet<_>>();
        self.state.permissions.retain(|permission| {
            value_kind(permission) != Some("preparedSpellPermission")
                || permission["sourceCardInstanceId"].as_str() != Some(source_id)
        });
        let mut removed = Vec::new();
        for player in &mut self.state.players {
            let mut card_index = 0;
            while card_index < player.exile.len() {
                if copy_ids.contains(&player.exile[card_index].instance_id) {
                    let copy = player.exile.remove(card_index);
                    removed.push((player.id.clone(), copy.controller, copy.instance_id));
                } else {
                    card_index += 1;
                }
            }
        }
        for (owner, controller, copy_id) in removed {
            self.record_event(
                "spellCopyCeasedToExist",
                Some(owner),
                Some(copy_id),
                json!({
                    "lastKnownController": controller,
                    "sourceCardInstanceId": source_id,
                    "zone": "exile",
                }),
            );
        }
    }

    fn set_permanent_prepared(
        &mut self,
        source_id: &str,
        prepared: bool,
    ) -> Result<(), EngineError> {
        let Some((controller_index, card_index)) = self.permanent_position(source_id) else {
            return Ok(());
        };
        let was_prepared = self.state.players[controller_index].battlefield[card_index]
            .flags
            .get("prepared")
            .copied()
            .unwrap_or(false);
        if was_prepared == prepared {
            return Ok(());
        }
        let controller = self.state.players[controller_index].battlefield[card_index]
            .controller
            .clone();
        self.state.players[controller_index].battlefield[card_index]
            .flags
            .insert("prepared".to_string(), prepared);
        if prepared {
            self.ensure_prepared_spell_copy(source_id)?;
        } else {
            self.remove_prepared_spell_copy(source_id);
        }
        self.record_event(
            if prepared {
                "permanentPrepared"
            } else {
                "permanentUnprepared"
            },
            Some(controller),
            Some(source_id.to_string()),
            json!({}),
        );
        Ok(())
    }

    fn apply_replacement_operations(
        &mut self,
        card: &mut CardInstance,
        operations: &Value,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        for operation in operations.as_array().into_iter().flatten() {
            match value_kind(operation) {
                Some("setEnteringState") => {
                    card.tapped = operation["tapped"].as_bool().unwrap_or(false);
                }
                Some("setEnteringFlag") => {
                    if let Some(flag) = operation["flag"].as_str() {
                        card.flags.insert(flag.to_string(), true);
                    }
                }
                Some("setBasicLandType") => {
                    let decision_id = operation["decisionId"].as_str().unwrap_or("basicLandType");
                    let chosen_type = decisions
                        .get(decision_id)
                        .and_then(Value::as_str)
                        .ok_or_else(|| EngineError::new("basic land type choice is missing"))?;
                    let card_types = card
                        .definition
                        .type_line
                        .split(" - ")
                        .next()
                        .unwrap_or("Land");
                    card.definition.type_line = format!("{card_types} - {chosen_type}");
                }
                Some("setPrepared") => {
                    card.flags.insert(
                        "prepared".to_string(),
                        operation["value"].as_bool().unwrap_or(true),
                    );
                }
                Some("putEnteringCounters") => {
                    let counter = operation["counter"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string();
                    let count = integer_value(&operation["count"])
                        .or_else(|| {
                            (value_kind(&operation["count"]) == Some("decisionResult"))
                                .then(|| {
                                    operation["count"]["decisionId"]
                                        .as_str()
                                        .and_then(|decision_id| decisions.get(decision_id))
                                        .and_then(Value::as_i64)
                                        .and_then(|value| i32::try_from(value).ok())
                                })
                                .flatten()
                        })
                        .or_else(|| {
                            self.numeric_expression_with_source_and_decisions(
                                &operation["count"],
                                &card.controller,
                                Some(card),
                                decisions,
                            )
                        })
                        .unwrap_or(0)
                        .max(0);
                    let count = count;
                    if !counter.is_empty() && count > 0 {
                        *card.counters.entry(counter).or_default() += count;
                    }
                }
                Some("storeDecision") => {
                    let decision_id = operation["decisionId"]
                        .as_str()
                        .unwrap_or("chosenCreatureType");
                    let chosen_value = decisions
                        .get(decision_id)
                        .and_then(|value| {
                            value.as_str().or_else(|| {
                                value
                                    .as_array()
                                    .and_then(|values| values.first())
                                    .and_then(Value::as_str)
                            })
                        })
                        .ok_or_else(|| EngineError::new("stored replacement choice is missing"))?
                        .to_string();
                    card.definition.printed_rules_mut().retain(|rule| {
                        value_kind(rule) != Some("storedDecisionValue")
                            || rule["decisionId"].as_str() != Some(decision_id)
                    });
                    card.definition.printed_rules_mut().push(json!({
                        "kind": "storedDecisionValue",
                        "decisionId": decision_id,
                        "value": chosen_value,
                    }));
                    stored_choice_binding::bind_stored_choice(
                        &mut card.definition,
                        decision_id,
                        &chosen_value,
                    );
                    let gains_chosen_subtype =
                        card.definition.printed_rules().iter().any(|rule| {
                            value_kind(rule) == Some("staticAbility")
                                && rule["modifiers"].as_array().into_iter().flatten().any(
                                    |modifier| value_kind(modifier) == Some("addChosenSubtype"),
                                )
                        });
                    if gains_chosen_subtype
                        && !type_line_contains(&card.definition.type_line, &chosen_value)
                    {
                        if card.definition.type_line.contains(" - ") {
                            card.definition.type_line =
                                format!("{} {chosen_value}", card.definition.type_line);
                        } else {
                            card.definition.type_line =
                                format!("{} - {chosen_value}", card.definition.type_line);
                        }
                    }
                }
                Some("discardChosenCardOrReplaceEntry") => {
                    let decision_id = operation["decisionId"].as_str().unwrap_or("entryDiscard");
                    let selected = decisions
                        .get(decision_id)
                        .and_then(Value::as_array)
                        .and_then(|cards| cards.first())
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned);
                    if let Some(instance_id) = selected {
                        let player_index = self.player_index(&card.controller)?;
                        if let Some(card_index) = self.state.players[player_index]
                            .hand
                            .iter()
                            .position(|candidate| candidate.instance_id == instance_id)
                        {
                            let (discarded, graveyard_destination) =
                                self.take_hand_card_for_discard(player_index, card_index)?;
                            self.put_owned_card_into_prepared_graveyard(
                                player_index,
                                discarded,
                                graveyard_destination,
                            )?;
                            self.record_event(
                                "cardDiscarded",
                                Some(card.controller.clone()),
                                Some(instance_id),
                                json!({ "reason": "entryReplacement" }),
                            );
                            self.enqueue_card_discarded_triggers(&card.controller);
                        } else {
                            card.flags.insert("enterGraveyardInstead".to_string(), true);
                        }
                    } else {
                        card.flags.insert("enterGraveyardInstead".to_string(), true);
                    }
                }
                Some("putEnteringCountersForChosenType") => {
                    let decision_id = operation["decisionId"]
                        .as_str()
                        .unwrap_or("chosenCreatureType");
                    let chosen_type = decisions
                        .get(decision_id)
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let count = self
                        .state
                        .players
                        .iter()
                        .flat_map(|player| player.battlefield.iter())
                        .filter(|permanent| {
                            permanent.controller == card.controller
                                && self.permanent_is_creature(permanent)
                                && (self.permanent_has_changeling(permanent)
                                    || type_line_contains(
                                        &permanent.definition.type_line,
                                        chosen_type,
                                    ))
                        })
                        .count() as i32;
                    let counter = operation["counter"].as_str().unwrap_or("fellowship");
                    let count = count;
                    if count > 0 {
                        *card.counters.entry(counter.to_string()).or_default() += count;
                    }
                }
                Some("grantEnteringKeywords") => {
                    entering_keywords::grant_entering_keywords(card, operation);
                }
                Some("grantEnteringAbilities") => {
                    entering_keywords::grant_entering_abilities(card, operation);
                }
                Some("applyRiotChoice") => {
                    let decision_id = operation["decisionId"].as_str().unwrap_or("riotChoice");
                    self.apply_riot_entry_choice(card, decisions.get(decision_id))?;
                }
                Some("copyEnteringGraveyardCard") => {
                    let decision_id = operation["decisionId"]
                        .as_str()
                        .unwrap_or("graveyardEntryCopy");
                    let Some(instance_id) = decisions
                        .get(decision_id)
                        .and_then(Value::as_array)
                        .and_then(|values| values.first())
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                    else {
                        continue;
                    };
                    let Some((graveyard_index, card_index)) = self
                        .state
                        .players
                        .iter()
                        .enumerate()
                        .find_map(|(player_index, player)| {
                            player
                                .graveyard
                                .iter()
                                .position(|candidate| candidate.instance_id == instance_id)
                                .map(|card_index| (player_index, card_index))
                        })
                    else {
                        continue;
                    };
                    let copied_card =
                        self.state.players[graveyard_index].graveyard[card_index].clone();
                    card.printed_definition = Some(card.definition.clone());
                    card.definition = Self::copiable_values(&copied_card);
                    card.definition.name = operation["name"]
                        .as_str()
                        .unwrap_or(&card.definition.name)
                        .to_string();
                    if operation.get("basePower").is_some()
                        || operation.get("baseToughness").is_some()
                    {
                        Self::remove_copied_power_toughness_definitions(&mut card.definition);
                    }
                    card.definition.power =
                        integer_value(&operation["basePower"]).map(|value| value.to_string());
                    card.definition.toughness =
                        integer_value(&operation["baseToughness"]).map(|value| value.to_string());
                    let added_types = operation["addTypes"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .filter(|card_type| {
                            !type_line_contains(&card.definition.type_line, card_type)
                        })
                        .collect::<Vec<_>>();
                    if !added_types.is_empty() {
                        let separator = if card.definition.type_line.contains(" - ") {
                            " "
                        } else {
                            " - "
                        };
                        card.definition.type_line = format!(
                            "{}{separator}{}",
                            card.definition.type_line,
                            added_types.join(" ")
                        );
                    }
                    if operation["exileChosenCard"].as_bool() == Some(true) {
                        let graveyard_owner_id = self.state.players[graveyard_index].id.clone();
                        let mut exiled = self.take_zone_card_for_movement(
                            graveyard_index,
                            "graveyard",
                            card_index,
                        )?;
                        exiled.flags.remove("faceDown");
                        let owner_id = exiled.owner.clone();
                        let owner_index = self.player_index(&owner_id)?;
                        self.put_owned_card_into_exile(owner_index, exiled)?;
                        self.enqueue_cards_left_graveyard_triggers(
                            &graveyard_owner_id,
                            std::slice::from_ref(&instance_id),
                        );
                        self.record_event(
                            "cardExiled",
                            Some(card.controller.clone()),
                            Some(instance_id),
                            json!({ "reason": "entryCopyReflexiveTrigger" }),
                        );
                    }
                }
                Some("copyEnteringPermanent") => {
                    let decision_id = operation["decisionId"].as_str().unwrap_or("entryCopy");
                    let Some(instance_id) = decisions
                        .get(decision_id)
                        .and_then(Value::as_array)
                        .and_then(|values| values.first())
                        .and_then(Value::as_str)
                    else {
                        continue;
                    };
                    let Some((player_index, card_index)) = self.permanent_position(instance_id)
                    else {
                        continue;
                    };
                    let copied = self.state.players[player_index].battlefield[card_index].clone();
                    card.printed_definition = Some(card.definition.clone());
                    card.definition = Self::copiable_values(&copied);
                    if operation["removeLegendary"].as_bool() == Some(true) {
                        card.definition.type_line = card
                            .definition
                            .type_line
                            .strip_prefix("Legendary ")
                            .unwrap_or(&card.definition.type_line)
                            .to_string();
                    }
                    if operation["copyCounters"].as_bool() == Some(true) {
                        for (counter, amount) in copied.counters {
                            *card.counters.entry(counter).or_default() += amount;
                        }
                    }
                    for keyword in operation["grantKeywords"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                    {
                        card.definition.printed_rules_mut().push(json!({
                            "kind": "keywordAbility",
                            "source": { "kind": "self" },
                            "ability": { "kind": keyword },
                        }));
                    }
                    card.tapped = operation["tapped"].as_bool().unwrap_or(false);
                }
                Some("copyEnteringEquipment") => {
                    if let Some(definition) = self
                        .state
                        .players
                        .iter()
                        .flat_map(|player| player.battlefield.iter())
                        .find(|permanent| {
                            permanent.instance_id != card.instance_id
                                && type_line_contains(&permanent.definition.type_line, "Equipment")
                        })
                        .map(Self::copiable_values)
                    {
                        card.printed_definition = Some(card.definition.clone());
                        card.definition = definition;
                        card.definition.is_token = false;
                        card.flags.insert("copiedEquipment".to_string(), true);
                    }
                }
                Some("conditional") => {
                    let branch = if self.condition_value(
                        &operation["condition"],
                        &card.controller,
                        decisions,
                    ) {
                        &operation["then"]
                    } else {
                        &operation["else"]
                    };
                    self.apply_replacement_operations(card, branch, decisions)?;
                }
                _ => {
                    return Err(EngineError::new(format!(
                        "unsupported replacement operation reached execution: {}",
                        value_kind(operation).unwrap_or("missingKind")
                    )));
                }
            }
        }
        Ok(())
    }

    fn apply_enter_replacements(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        self.apply_enter_replacements_with_decisions(card, provider, &BTreeMap::new())
    }

    fn apply_outer_enter_replacements_with_decisions(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        initial_decisions: &BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let prepared_initial_decisions = nominal_choices::prepare_entry_creature_type_bindings(
            &card.definition,
            initial_decisions,
        )?;
        let initial_decisions = prepared_initial_decisions.as_ref();
        let entering_counter_modifiers = self
            .battlefield_static_modifiers()
            .into_iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("addEnteringCounters")
                    && matches_card_filter(&card.definition, &modifier["objects"]["where"])
                    && self.event_player_reference_matches(
                        &modifier["objects"]["controller"],
                        source,
                        &card.controller,
                    )
                    && (!modifier["objects"]["excludeSource"]
                        .as_bool()
                        .unwrap_or(false)
                        || source.instance_id != card.instance_id)
            })
            .map(|(source, modifier)| (source.clone(), modifier.clone()))
            .collect::<Vec<_>>();
        for (source, modifier) in entering_counter_modifiers {
            let counter = modifier["counter"].as_str().unwrap_or_default();
            let count = self
                .numeric_expression_with_source_and_decisions(
                    &modifier["count"],
                    &source.controller,
                    Some(&source),
                    initial_decisions,
                )
                .unwrap_or(0)
                .max(0);
            let count = count;
            if !counter.is_empty() && count > 0 {
                *card.counters.entry(counter.to_string()).or_default() += count;
            }
        }
        let venser_counter_count = self
            .battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("venserAdditionalEnteringCounters")
                    && source.controller == card.controller
                    && is_creature(&card.definition)
                    && !card.definition.is_token
                    && !card.flags.get("wasCastFromHand").copied().unwrap_or(false)
            })
            .filter_map(|(_, modifier)| integer_value(&modifier["count"]))
            .sum::<i32>();
        let venser_counter_count = venser_counter_count;
        if venser_counter_count > 0 {
            *card.counters.entry("+1/+1".to_string()).or_default() += venser_counter_count;
        }
        if self
            .battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some("permanentsEnterTapped")
                    && matches_card_filter(&card.definition, &modifier["objects"]["where"])
                    && (modifier["objects"]["controller"].is_null()
                        || self.event_player_reference_matches(
                            &modifier["objects"]["controller"],
                            source,
                            &card.controller,
                        ))
            })
        {
            card.tapped = true;
        }
        if is_land(&card.definition)
            && !card.definition.type_line.starts_with("Basic ")
            && self
                .battlefield_static_modifiers()
                .iter()
                .any(|(_, modifier)| value_kind(modifier) == Some("nonbasicLandsEnterTapped"))
        {
            card.tapped = true;
        }
        let replacement_rules = card
            .definition
            .printed_rules()
            .iter()
            .filter(|rule| replacement_rule_supported(rule))
            .cloned()
            .collect::<Vec<_>>();
        for rule in replacement_rules {
            let mut decisions = initial_decisions.clone();
            for decision in rule["decisions"].as_array().into_iter().flatten() {
                let decision_id = decision["id"].as_str().unwrap_or("replacementChoice");
                if decisions.contains_key(decision_id) {
                    continue;
                }
                if value_kind(decision) == Some("chooseBehold") {
                    let player_index = self.player_index(&card.controller)?;
                    let candidates = self.state.players[player_index]
                        .battlefield
                        .iter()
                        .chain(self.state.players[player_index].hand.iter())
                        .filter(|candidate| {
                            matches_card_filter(&candidate.definition, &decision["where"])
                        })
                        .map(|candidate| candidate.instance_id.clone())
                        .collect::<Vec<_>>();
                    let options = std::iter::once(None)
                        .chain(candidates.into_iter().map(Some))
                        .enumerate()
                        .map(|(index, instance_id)| LegalAction {
                            id: format!("choose:{decision_id}:{index}"),
                            kind: if instance_id.is_some() {
                                ActionKind::ChooseResolution
                            } else {
                                ActionKind::DeclinePayment
                            },
                            player_id: card.controller.clone(),
                            label: instance_id
                                .as_ref()
                                .map(|id| format!("Behold {}", self.card_name_for_instance(id)))
                                .unwrap_or_else(|| "Decline to behold".to_string()),
                            card_instance_id: instance_id.clone(),
                            payment_sources: Vec::new(),
                            decisions: BTreeMap::from([(
                                decision_id.to_string(),
                                Value::Array(instance_id.into_iter().map(Value::String).collect()),
                            )]),
                            targets: BTreeMap::new(),
                            target_order: Vec::new(),
                            attacker_id: None,
                            blocker_id: None,
                        })
                        .collect::<Vec<_>>();
                    let choice = self.choose_action(
                        provider,
                        EngineDecisionRequest {
                            id: format!("replacement:{}:{decision_id}", card.instance_id),
                            kind: DecisionKind::ReplacementChoice,
                            player_id: card.controller.clone(),
                            source_card: Some(card.clone()),
                            source_card_instance_id: Some(card.instance_id.clone()),
                            choice: None,
                            options,
                        },
                    )?;
                    let selected = choice
                        .decisions
                        .get(decision_id)
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    decisions.insert(decision_id.to_string(), Value::Array(selected));
                    continue;
                }
                if matches!(
                    value_kind(decision),
                    Some("chooseCardForReplacement" | "chooseRevealCard")
                ) {
                    let reveal = value_kind(decision) == Some("chooseRevealCard");
                    let player_index = self.player_index(&card.controller)?;
                    let candidates = self.state.players[player_index]
                        .hand
                        .iter()
                        .filter(|candidate| {
                            matches_card_filter(&candidate.definition, &decision["where"])
                        })
                        .map(|candidate| candidate.instance_id.clone())
                        .collect::<Vec<_>>();
                    let mut selections = vec![Vec::new()];
                    selections.extend(candidates.into_iter().map(|instance_id| vec![instance_id]));
                    let options = selections
                        .into_iter()
                        .enumerate()
                        .map(|(index, selection)| LegalAction {
                            id: format!("choose:{decision_id}:{index}"),
                            kind: if selection.is_empty() {
                                ActionKind::DeclinePayment
                            } else {
                                ActionKind::ChooseResolution
                            },
                            player_id: card.controller.clone(),
                            label: selection
                                .first()
                                .map(|instance_id| {
                                    format!(
                                        "{} {}",
                                        if reveal { "Reveal" } else { "Discard" },
                                        self.card_name_for_instance(instance_id)
                                    )
                                })
                                .unwrap_or_else(|| {
                                    if reveal {
                                        "Do not reveal a card".to_string()
                                    } else {
                                        "Decline discard".to_string()
                                    }
                                }),
                            card_instance_id: selection.first().cloned(),
                            payment_sources: Vec::new(),
                            decisions: BTreeMap::from([(
                                decision_id.to_string(),
                                Value::Array(selection.into_iter().map(Value::String).collect()),
                            )]),
                            targets: BTreeMap::new(),
                            target_order: Vec::new(),
                            attacker_id: None,
                            blocker_id: None,
                        })
                        .collect::<Vec<_>>();
                    let choice = self.choose_action(
                        provider,
                        EngineDecisionRequest {
                            id: format!("replacement:{}:{decision_id}", card.instance_id),
                            kind: DecisionKind::ReplacementChoice,
                            player_id: card.controller.clone(),
                            source_card: Some(card.clone()),
                            source_card_instance_id: Some(card.instance_id.clone()),
                            choice: None,
                            options,
                        },
                    )?;
                    decisions.insert(
                        decision_id.to_string(),
                        choice
                            .decisions
                            .get(decision_id)
                            .cloned()
                            .unwrap_or_else(|| Value::Array(Vec::new())),
                    );
                    continue;
                }
                if value_kind(decision) == Some("chooseUntappedLands") {
                    let player_index = self.player_index(&card.controller)?;
                    let candidates = self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|permanent| is_land(&permanent.definition) && !permanent.tapped)
                        .map(|permanent| permanent.instance_id.clone())
                        .collect::<Vec<_>>();
                    let minimum = integer_value(&decision["minimum"]).unwrap_or(0).max(0) as usize;
                    let maximum = integer_value(&decision["maximum"]).unwrap_or(0).max(0) as usize;
                    let mut selections = Vec::new();
                    for count in (minimum..=maximum.min(candidates.len())).rev() {
                        selections.extend(Self::resolution_selections(
                            &candidates,
                            count,
                            MAX_DECLARATION_OPTIONS.saturating_sub(selections.len()),
                        ));
                    }
                    let options = selections
                        .into_iter()
                        .enumerate()
                        .map(|(index, selection)| LegalAction {
                            id: format!("choose:{decision_id}:{index}"),
                            kind: ActionKind::ChooseResolution,
                            player_id: card.controller.clone(),
                            label: if selection.is_empty() {
                                "Do not sacrifice lands".to_string()
                            } else {
                                format!("Sacrifice {} untapped lands", selection.len())
                            },
                            card_instance_id: Some(card.instance_id.clone()),
                            payment_sources: Vec::new(),
                            decisions: BTreeMap::from([(
                                decision_id.to_string(),
                                Value::Array(selection.into_iter().map(Value::String).collect()),
                            )]),
                            targets: BTreeMap::new(),
                            target_order: Vec::new(),
                            attacker_id: None,
                            blocker_id: None,
                        })
                        .collect::<Vec<_>>();
                    let choice = self.choose_action(
                        provider,
                        EngineDecisionRequest {
                            id: format!("replacement:{}:{decision_id}", card.instance_id),
                            kind: DecisionKind::ReplacementChoice,
                            player_id: card.controller.clone(),
                            source_card: Some(card.clone()),
                            source_card_instance_id: Some(card.instance_id.clone()),
                            choice: None,
                            options,
                        },
                    )?;
                    decisions.insert(
                        decision_id.to_string(),
                        choice
                            .decisions
                            .get(decision_id)
                            .cloned()
                            .unwrap_or_else(|| Value::Array(Vec::new())),
                    );
                    continue;
                }
                if matches!(
                    value_kind(decision),
                    Some("chooseBattlefieldCreature" | "chooseBattlefieldPermanent")
                ) {
                    let candidates = self
                        .state
                        .players
                        .iter()
                        .flat_map(|player| player.battlefield.iter())
                        .filter(|permanent| {
                            (!decision["controlledByEnteringController"]
                                .as_bool()
                                .unwrap_or(false)
                                || permanent.controller == card.controller)
                                && (value_kind(decision) == Some("chooseBattlefieldCreature")
                                    && self.permanent_is_creature(permanent)
                                    || value_kind(decision) == Some("chooseBattlefieldPermanent")
                                        && self
                                            .permanent_state_matches(permanent, &decision["where"]))
                        })
                        .map(|permanent| permanent.instance_id.clone())
                        .collect::<Vec<_>>();
                    let mut selections = candidates
                        .iter()
                        .cloned()
                        .map(|instance_id| vec![instance_id])
                        .collect::<Vec<_>>();
                    if decision["optional"].as_bool().unwrap_or(false) {
                        selections.insert(0, Vec::new());
                    }
                    let options = selections
                        .into_iter()
                        .enumerate()
                        .map(|(index, selection)| LegalAction {
                            id: format!("choose:{decision_id}:{index}"),
                            kind: ActionKind::ChooseResolution,
                            player_id: card.controller.clone(),
                            label: selection
                                .first()
                                .and_then(|instance_id| {
                                    self.permanent_position(instance_id).map(
                                        |(player_index, card_index)| {
                                            format!(
                                                "Copy {}",
                                                self.state.players[player_index].battlefield
                                                    [card_index]
                                                    .definition
                                                    .name
                                            )
                                        },
                                    )
                                })
                                .unwrap_or_else(|| "Do not copy a permanent".to_string()),
                            card_instance_id: Some(card.instance_id.clone()),
                            payment_sources: Vec::new(),
                            decisions: BTreeMap::from([(
                                decision_id.to_string(),
                                Value::Array(selection.into_iter().map(Value::String).collect()),
                            )]),
                            targets: BTreeMap::new(),
                            target_order: Vec::new(),
                            attacker_id: None,
                            blocker_id: None,
                        })
                        .collect::<Vec<_>>();
                    let choice = self.choose_action(
                        provider,
                        EngineDecisionRequest {
                            id: format!("replacement:{}:{decision_id}", card.instance_id),
                            kind: DecisionKind::ReplacementChoice,
                            player_id: card.controller.clone(),
                            source_card: Some(card.clone()),
                            source_card_instance_id: Some(card.instance_id.clone()),
                            choice: None,
                            options,
                        },
                    )?;
                    decisions.insert(
                        decision_id.to_string(),
                        choice
                            .decisions
                            .get(decision_id)
                            .cloned()
                            .unwrap_or_else(|| Value::Array(Vec::new())),
                    );
                    continue;
                }
                if value_kind(decision) == Some("chooseGraveyardCard") {
                    let candidates = self
                        .state
                        .players
                        .iter()
                        .flat_map(|player| player.graveyard.iter())
                        .filter(|candidate| {
                            matches_card_filter(&candidate.definition, &decision["where"])
                        })
                        .map(|candidate| candidate.instance_id.clone())
                        .collect::<Vec<_>>();
                    let mut selections = candidates
                        .iter()
                        .cloned()
                        .map(|instance_id| vec![instance_id])
                        .collect::<Vec<_>>();
                    if decision["optional"].as_bool().unwrap_or(false) {
                        selections.insert(0, Vec::new());
                    }
                    let options = selections
                        .into_iter()
                        .enumerate()
                        .map(|(index, selection)| LegalAction {
                            id: format!("choose:{decision_id}:{index}"),
                            kind: ActionKind::ChooseResolution,
                            player_id: card.controller.clone(),
                            label: selection
                                .first()
                                .and_then(|instance_id| self.card_outside_battlefield(instance_id))
                                .map(|candidate| format!("Copy {}", candidate.definition.name))
                                .unwrap_or_else(|| "Do not copy a graveyard card".to_string()),
                            card_instance_id: Some(card.instance_id.clone()),
                            payment_sources: Vec::new(),
                            decisions: BTreeMap::from([(
                                decision_id.to_string(),
                                Value::Array(selection.into_iter().map(Value::String).collect()),
                            )]),
                            targets: BTreeMap::new(),
                            target_order: Vec::new(),
                            attacker_id: None,
                            blocker_id: None,
                        })
                        .collect::<Vec<_>>();
                    let choice = self.choose_action(
                        provider,
                        EngineDecisionRequest {
                            id: format!("replacement:{}:{decision_id}", card.instance_id),
                            kind: DecisionKind::ReplacementChoice,
                            player_id: card.controller.clone(),
                            source_card: Some(card.clone()),
                            source_card_instance_id: Some(card.instance_id.clone()),
                            choice: None,
                            options,
                        },
                    )?;
                    decisions.insert(
                        decision_id.to_string(),
                        choice
                            .decisions
                            .get(decision_id)
                            .cloned()
                            .unwrap_or_else(|| Value::Array(Vec::new())),
                    );
                    continue;
                }
                // CR 614.1c `you may have`: whether the optional
                // replacement applies; the rule's condition reads it.
                if value_kind(decision) == Some("chooseWhether") {
                    let options = [true, false]
                        .into_iter()
                        .map(|applies| LegalAction {
                            id: format!("choose:{decision_id}:{applies}"),
                            kind: ActionKind::ChooseResolution,
                            player_id: card.controller.clone(),
                            label: if applies { "Apply" } else { "Decline" }.to_string(),
                            card_instance_id: Some(card.instance_id.clone()),
                            payment_sources: Vec::new(),
                            decisions: BTreeMap::from([(
                                decision_id.to_string(),
                                Value::Bool(applies),
                            )]),
                            targets: BTreeMap::new(),
                            target_order: Vec::new(),
                            attacker_id: None,
                            blocker_id: None,
                        })
                        .collect::<Vec<_>>();
                    let choice = self.choose_action(
                        provider,
                        EngineDecisionRequest {
                            id: format!("replacement:{}:{decision_id}", card.instance_id),
                            kind: DecisionKind::ReplacementChoice,
                            player_id: card.controller.clone(),
                            source_card: Some(card.clone()),
                            source_card_instance_id: Some(card.instance_id.clone()),
                            choice: None,
                            options,
                        },
                    )?;
                    let applies = choice
                        .decisions
                        .get(decision_id)
                        .and_then(Value::as_bool)
                        .ok_or_else(|| {
                            EngineError::new("optional replacement choice is missing")
                        })?;
                    decisions.insert(decision_id.to_string(), Value::Bool(applies));
                    continue;
                }
                if value_kind(decision) == Some("chooseOption") {
                    let options = decision["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(|option| LegalAction {
                            id: format!("choose:{decision_id}:{}", option.to_ascii_lowercase()),
                            kind: ActionKind::ChooseResolution,
                            player_id: card.controller.clone(),
                            label: format!("Choose {option}"),
                            card_instance_id: Some(card.instance_id.clone()),
                            payment_sources: Vec::new(),
                            decisions: BTreeMap::from([(
                                decision_id.to_string(),
                                Value::String(option.to_string()),
                            )]),
                            targets: BTreeMap::new(),
                            target_order: Vec::new(),
                            attacker_id: None,
                            blocker_id: None,
                        })
                        .collect::<Vec<_>>();
                    let choice = self.choose_action(
                        provider,
                        EngineDecisionRequest {
                            id: format!("replacement:{}:{decision_id}", card.instance_id),
                            kind: DecisionKind::ReplacementChoice,
                            player_id: card.controller.clone(),
                            source_card: Some(card.clone()),
                            source_card_instance_id: Some(card.instance_id.clone()),
                            choice: None,
                            options,
                        },
                    )?;
                    let selected =
                        choice.decisions.get(decision_id).cloned().ok_or_else(|| {
                            EngineError::new("replacement option choice is missing")
                        })?;
                    decisions.insert(decision_id.to_string(), selected);
                    continue;
                }
                if value_kind(decision) == Some("chooseColor") {
                    let options = decision["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(|color| LegalAction {
                            id: format!("choose:{decision_id}:{}", color.to_ascii_lowercase()),
                            kind: ActionKind::ChooseResolution,
                            player_id: card.controller.clone(),
                            label: format!("Choose {color}"),
                            card_instance_id: Some(card.instance_id.clone()),
                            payment_sources: Vec::new(),
                            decisions: BTreeMap::from([(
                                decision_id.to_string(),
                                Value::String(color.to_string()),
                            )]),
                            targets: BTreeMap::new(),
                            target_order: Vec::new(),
                            attacker_id: None,
                            blocker_id: None,
                        })
                        .collect::<Vec<_>>();
                    let choice = self.choose_action(
                        provider,
                        EngineDecisionRequest {
                            id: format!("replacement:{}:{decision_id}", card.instance_id),
                            kind: DecisionKind::ReplacementChoice,
                            player_id: card.controller.clone(),
                            source_card: Some(card.clone()),
                            source_card_instance_id: Some(card.instance_id.clone()),
                            choice: None,
                            options,
                        },
                    )?;
                    let chosen_color = choice
                        .decisions
                        .get(decision_id)
                        .cloned()
                        .ok_or_else(|| EngineError::new("color choice is missing"))?;
                    decisions.insert(decision_id.to_string(), chosen_color);
                    continue;
                }
                if value_kind(decision) == Some("chooseBasicLandType") {
                    let options = decision["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(|land_type| LegalAction {
                            id: format!("choose:{decision_id}:{}", land_type.to_ascii_lowercase()),
                            kind: ActionKind::ChooseResolution,
                            player_id: card.controller.clone(),
                            label: format!("Choose {land_type}"),
                            card_instance_id: Some(card.instance_id.clone()),
                            payment_sources: Vec::new(),
                            decisions: BTreeMap::from([(
                                decision_id.to_string(),
                                Value::String(land_type.to_string()),
                            )]),
                            targets: BTreeMap::new(),
                            target_order: Vec::new(),
                            attacker_id: None,
                            blocker_id: None,
                        })
                        .collect::<Vec<_>>();
                    let choice = self.choose_action(
                        provider,
                        EngineDecisionRequest {
                            id: format!("replacement:{}:{decision_id}", card.instance_id),
                            kind: DecisionKind::ReplacementChoice,
                            player_id: card.controller.clone(),
                            source_card: Some(card.clone()),
                            source_card_instance_id: Some(card.instance_id.clone()),
                            choice: None,
                            options,
                        },
                    )?;
                    let chosen_type = choice
                        .decisions
                        .get(decision_id)
                        .cloned()
                        .ok_or_else(|| EngineError::new("basic land type choice is missing"))?;
                    decisions.insert(decision_id.to_string(), chosen_type);
                    continue;
                }
                if value_kind(decision) == Some("chooseCardName") {
                    if decision["lookAtOpponentHand"].as_bool() == Some(true)
                        && let Some(opponent_id) = self
                            .state
                            .players
                            .iter()
                            .find(|player| player.id != card.controller && !player.has_lost)
                            .map(|player| player.id.clone())
                    {
                        self.remember_looked_at_hand(&opponent_id, &card.controller);
                    }
                    let suggestions = self.visible_card_name_suggestions(
                        &card.controller,
                        &decision["where"],
                        &card.definition.name,
                    );
                    let options = suggestions
                        .iter()
                        .enumerate()
                        .map(|(index, name)| LegalAction {
                            id: format!("choose:{decision_id}:name:{index}"),
                            kind: ActionKind::ChooseResolution,
                            player_id: card.controller.clone(),
                            label: format!("Choose {name}"),
                            card_instance_id: Some(card.instance_id.clone()),
                            payment_sources: Vec::new(),
                            decisions: BTreeMap::from([(
                                decision_id.to_string(),
                                Value::Array(vec![Value::String(name.clone())]),
                            )]),
                            targets: BTreeMap::new(),
                            target_order: Vec::new(),
                            attacker_id: None,
                            blocker_id: None,
                        })
                        .collect::<Vec<_>>();
                    let request = EngineDecisionRequest {
                        id: format!("replacement:{}:{decision_id}", card.instance_id),
                        kind: DecisionKind::ReplacementChoice,
                        player_id: card.controller.clone(),
                        source_card: Some(card.clone()),
                        source_card_instance_id: Some(card.instance_id.clone()),
                        choice: Some(DecisionChoice::CardNameSelection {
                            decision_id: decision_id.to_string(),
                            suggestions,
                            prompt: "Choose a card name.".to_string(),
                        }),
                        options,
                    };
                    self.check_quantity_failure()?;
                    let chosen_name = provider.choose_card_name(&self.state, &request)?;
                    let chosen_name = chosen_name.trim();
                    if chosen_name.is_empty()
                        || chosen_name.chars().count() > 256
                        || chosen_name.chars().any(char::is_control)
                    {
                        return Err(EngineError::new(
                            "card name must contain 1 to 256 printable characters",
                        ));
                    }
                    decisions.insert(
                        decision_id.to_string(),
                        Value::String(chosen_name.to_string()),
                    );
                    continue;
                }
                if value_kind(decision) == Some("chooseCardType") {
                    let options = decision["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(|card_type| LegalAction {
                            id: format!("choose:{decision_id}:{}", card_type.to_ascii_lowercase()),
                            kind: ActionKind::ChooseResolution,
                            player_id: card.controller.clone(),
                            label: format!("Choose {card_type}"),
                            card_instance_id: Some(card.instance_id.clone()),
                            payment_sources: Vec::new(),
                            decisions: BTreeMap::from([(
                                decision_id.to_string(),
                                Value::String(card_type.to_string()),
                            )]),
                            targets: BTreeMap::new(),
                            target_order: Vec::new(),
                            attacker_id: None,
                            blocker_id: None,
                        })
                        .collect::<Vec<_>>();
                    let choice = self.choose_action(
                        provider,
                        EngineDecisionRequest {
                            id: format!("replacement:{}:{decision_id}", card.instance_id),
                            kind: DecisionKind::ReplacementChoice,
                            player_id: card.controller.clone(),
                            source_card: Some(card.clone()),
                            source_card_instance_id: Some(card.instance_id.clone()),
                            choice: None,
                            options,
                        },
                    )?;
                    let chosen_type = choice
                        .decisions
                        .get(decision_id)
                        .cloned()
                        .ok_or_else(|| EngineError::new("card type choice is missing"))?;
                    decisions.insert(decision_id.to_string(), chosen_type);
                    continue;
                }
                if value_kind(decision) == Some("chooseOpponentHand") {
                    let opponents = self
                        .state
                        .players
                        .iter()
                        .filter(|player| player.id != card.controller && !player.has_lost)
                        .map(|player| player.id.clone())
                        .collect::<Vec<_>>();
                    let options = opponents
                        .iter()
                        .map(|opponent_id| LegalAction {
                            id: format!("choose:{decision_id}:{opponent_id}"),
                            kind: ActionKind::ChooseResolution,
                            player_id: card.controller.clone(),
                            label: format!("Look at {opponent_id}'s hand"),
                            card_instance_id: Some(card.instance_id.clone()),
                            payment_sources: Vec::new(),
                            decisions: BTreeMap::from([(
                                decision_id.to_string(),
                                Value::String(opponent_id.clone()),
                            )]),
                            targets: BTreeMap::new(),
                            target_order: Vec::new(),
                            attacker_id: None,
                            blocker_id: None,
                        })
                        .collect::<Vec<_>>();
                    let choice = self.choose_action(
                        provider,
                        EngineDecisionRequest {
                            id: format!("replacement:{}:{decision_id}", card.instance_id),
                            kind: DecisionKind::ReplacementChoice,
                            player_id: card.controller.clone(),
                            source_card: Some(card.clone()),
                            source_card_instance_id: Some(card.instance_id.clone()),
                            choice: None,
                            options,
                        },
                    )?;
                    if let Some(opponent_id) =
                        choice.decisions.get(decision_id).and_then(Value::as_str)
                    {
                        self.remember_looked_at_hand(opponent_id, &card.controller);
                        decisions.insert(
                            decision_id.to_string(),
                            Value::String(opponent_id.to_string()),
                        );
                    }
                    continue;
                }
                if value_kind(decision) == Some("chooseCreatureType") {
                    let creature_types =
                        nominal_choices::creature_type_options(decision.get("options"))?;
                    let options = creature_types
                        .into_iter()
                        .map(|creature_type| LegalAction {
                            id: format!(
                                "choose:{decision_id}:{}",
                                creature_type.to_ascii_lowercase()
                            ),
                            kind: ActionKind::ChooseResolution,
                            player_id: card.controller.clone(),
                            label: format!("Choose {creature_type}"),
                            card_instance_id: Some(card.instance_id.clone()),
                            payment_sources: Vec::new(),
                            decisions: BTreeMap::from([(
                                decision_id.to_string(),
                                Value::String(creature_type),
                            )]),
                            targets: BTreeMap::new(),
                            target_order: Vec::new(),
                            attacker_id: None,
                            blocker_id: None,
                        })
                        .collect::<Vec<_>>();
                    let choice = self.choose_action(
                        provider,
                        EngineDecisionRequest {
                            id: format!("replacement:{}:{decision_id}", card.instance_id),
                            kind: DecisionKind::ReplacementChoice,
                            player_id: card.controller.clone(),
                            source_card: Some(card.clone()),
                            source_card_instance_id: Some(card.instance_id.clone()),
                            choice: None,
                            options,
                        },
                    )?;
                    let chosen_type = choice
                        .decisions
                        .get(decision_id)
                        .cloned()
                        .ok_or_else(|| EngineError::new("creature type choice is missing"))?;
                    decisions.insert(decision_id.to_string(), chosen_type);
                    continue;
                }
                if value_kind(decision) != Some("chooseWhetherToPay") {
                    continue;
                }
                let amount = integer_value(&decision["cost"]["amount"]).unwrap_or(0);
                let controller_index = self.player_index(&card.controller)?;
                let can_pay = self.state.players[controller_index].life >= amount;
                let mut options = vec![LegalAction {
                    id: format!("decline:{decision_id}"),
                    kind: ActionKind::DeclinePayment,
                    player_id: card.controller.clone(),
                    label: "Decline payment".to_string(),
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::new(),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                }];
                if can_pay {
                    options.push(LegalAction {
                        id: format!("pay:{decision_id}"),
                        kind: ActionKind::PayLife,
                        player_id: card.controller.clone(),
                        label: format!("Pay {amount} life"),
                        card_instance_id: Some(card.instance_id.clone()),
                        payment_sources: Vec::new(),
                        decisions: BTreeMap::new(),
                        targets: BTreeMap::new(),
                        target_order: Vec::new(),
                        attacker_id: None,
                        blocker_id: None,
                    });
                }
                let choice = self.choose_action(
                    provider,
                    EngineDecisionRequest {
                        id: format!("replacement:{}:{decision_id}", card.instance_id),
                        kind: DecisionKind::ReplacementChoice,
                        player_id: card.controller.clone(),
                        source_card: Some(card.clone()),
                        source_card_instance_id: Some(card.instance_id.clone()),
                        choice: None,
                        options,
                    },
                )?;
                let paid = choice.kind == ActionKind::PayLife;
                if paid {
                    self.state.players[controller_index].life -= amount;
                    self.record_event(
                        "lifePaid",
                        Some(card.controller.clone()),
                        Some(card.instance_id.clone()),
                        json!({ "amount": amount }),
                    );
                }
                decisions.insert(decision_id.to_string(), Value::Bool(paid));
            }
            if rule.get("condition").is_some()
                && !self
                    .checked_entry_condition_with_source(
                        &rule["condition"],
                        &card.controller,
                        &decisions,
                        card,
                    )
                    .map_err(permanent_presence_query::PresenceQueryError::into_engine_error)?
            {
                continue;
            }
            self.apply_replacement_operations(card, &rule["replacement"], &decisions)?;
        }
        // Granted entry abilities are evaluated after intrinsic copy/type
        // replacements have established the object that would enter.
        self.apply_granted_riot_entry_choices(card, provider)?;
        // CR 702.44a-b: only resolution of a cast permanent supplies its
        // mana-payment decisions. Reanimation and other non-stack entries
        // supply none. X is deliberately not used: repeated colors count once,
        // C not at all. CR 702.44d: each instance works separately.
        let sunburst_instances = card
            .definition
            .printed_rules()
            .iter()
            .filter(|rule| {
                value_kind(rule) == Some("keywordAbility")
                    && value_kind(&rule["ability"]) == Some("sunburst")
            })
            .count();
        if sunburst_instances > 0 {
            let colors = mana_colors_spent_from_cast_decisions(initial_decisions);
            let counter = if has_card_type(&card.definition, "Creature") {
                "+1/+1"
            } else {
                "charge"
            };
            for _ in 0..sunburst_instances {
                if colors > 0 {
                    *card.counters.entry(counter.to_string()).or_default() += colors;
                }
            }
        }
        let graft_counters = card
            .definition
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("keywordAbility"))
            .filter(|rule| value_kind(&rule["ability"]) == Some("graft"))
            .filter_map(|rule| integer_value(&rule["ability"]["count"]))
            .sum::<i32>();
        if graft_counters > 0 {
            let count = graft_counters;
            *card.counters.entry("+1/+1".to_string()).or_default() += count;
        }
        let has_read_ahead = card.definition.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("keywordAbility")
                && value_kind(&rule["ability"]) == Some("readAhead")
        });
        let mut read_ahead_chapter = None;
        if has_read_ahead
            && !card.counters.contains_key("lore")
            && let Some(final_chapter) = saga_final_chapter(&card.definition)
        {
            let options = (1..=final_chapter)
                .map(|chapter| LegalAction {
                    id: format!("readAhead:{}:{chapter}", card.instance_id),
                    kind: ActionKind::ChooseResolution,
                    player_id: card.controller.clone(),
                    label: format!("Start on chapter {chapter}"),
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::from([(
                        "readAheadChapter".to_string(),
                        Value::from(chapter),
                    )]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                })
                .collect::<Vec<_>>();
            let choice = self.choose_action(
                provider,
                EngineDecisionRequest {
                    id: format!("readAhead:{}", card.instance_id),
                    kind: DecisionKind::ReplacementChoice,
                    player_id: card.controller.clone(),
                    source_card: Some(card.clone()),
                    source_card_instance_id: Some(card.instance_id.clone()),
                    choice: None,
                    options,
                },
            )?;
            let chapter = choice
                .decisions
                .get("readAheadChapter")
                .and_then(Value::as_i64)
                .and_then(|value| i32::try_from(value).ok())
                .filter(|value| (1..=final_chapter).contains(value))
                .ok_or_else(|| EngineError::new("invalid Read ahead chapter choice"))?;
            read_ahead_chapter = Some(chapter);
        }
        if type_line_contains(&card.definition.type_line, "Saga")
            && !card.counters.contains_key("lore")
        {
            self.mark_saga_entry_lore_pending(card, read_ahead_chapter);
        }
        if has_card_type(&card.definition, "Planeswalker")
            && !card.counters.contains_key("loyalty")
            && let Some(starting_loyalty) = card
                .definition
                .printed_rules()
                .iter()
                .filter_map(|rule| integer_value(&rule["startingLoyalty"]))
                .max()
        {
            card.counters
                .insert("loyalty".to_string(), starting_loyalty);
        }
        if card.definition.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("triggeredAbility")
                && value_kind(&rule["condition"]) == Some("sourceNeedsEcho")
        }) {
            card.flags.insert(ECHO_DUE_FLAG.to_string(), true);
        }
        if self
            .battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some("controlledPermanentsEnterUntapped")
                    && matches_card_filter(&card.definition, &modifier["where"])
                    && self.event_player_reference_matches(
                        &modifier["player"],
                        source,
                        &card.controller,
                    )
            })
        {
            card.tapped = false;
        }
        Ok(())
    }

    fn resolve_top_stack_quantity_inner(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        self.commit_pending_triggered_targets(provider)?;
        if self.state.stack.is_empty() {
            return Ok(());
        }
        if let Some(top) = self.state.stack.last() {
            self.validate_resolution_target_authentication(top)?;
        }
        let stack_object = self
            .pop_stack_object_with_lki()
            .ok_or_else(|| EngineError::new("resolving stack object disappeared"))?;
        let context = self.target_numeric_context(&stack_object);
        // A keyword ability that names its action publishes it once it has
        // resolved (CR 702.110b), from the actions recorded meanwhile.
        let first_event = self.state.events.len();
        let resolved = stack_object
            .ability_rule
            .as_ref()
            .is_some_and(keyword_actions::rule_names_keyword_action)
            .then(|| stack_object.clone());
        self.with_target_numeric_context(context, |engine| {
            engine.resolve_prepared_stack_object_body(stack_object, provider)
        })?;
        if let Some(resolved) = resolved {
            self.publish_keyword_named_actions(&resolved, first_event);
        }
        Ok(())
    }

    fn resolve_prepared_stack_object_body(
        &mut self,
        stack_object: StackObject,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let movement_source = if card_zone_transition::stack_requires_checkpoint(&stack_object) {
            Some(self.detached_spell_movement_source(&stack_object)?)
        } else {
            None
        };
        let stack_id = stack_object.id.clone();
        self.record_event(
            "stackObjectStartedResolving",
            Some(stack_object.controller.clone()),
            Some(stack_object.card.instance_id.clone()),
            json!({
                "objectKind": stack_object.ability_kind.as_deref().unwrap_or("spell"),
                "stackId": stack_id,
                "abilityDigest": resolution_records::stack_ability_digest(&stack_object),
            }),
        );
        let has_targets = !stack_object.targets.is_empty();
        let has_legal_target = stack_object.targets.iter().any(|(target_id, target)| {
            self.target_is_legal_for_stack_object(target_id, target, &stack_object)
        });
        if has_targets && !has_legal_target {
            if !stack_object_is_spell(&stack_object) {
                self.record_event(
                    "abilityFizzled",
                    Some(stack_object.controller),
                    Some(stack_object.card.instance_id),
                    json!({ "stackId": stack_object.id }),
                );
                self.check_state_based_actions_with_provider(Some(provider))?;
                return Ok(());
            }
            let controller = stack_object.controller.clone();
            let exile_on_leave_stack = stack_object.exile_on_leave_stack;
            let owner_index = self.player_index(&stack_object.card.owner)?;
            let mut card = stack_object.card;
            let card_id = card.instance_id.clone();
            let spell_copy = is_spell_copy(&card);
            // CR 608.2b: this spell doesn't resolve, so Rebound's resolution
            // replacement (CR 702.88a) never applies.
            card.flags.remove("reboundEligible");
            if let Some(source) = &movement_source {
                card_zone_transition::reset_movement_card(&mut card, source)?;
            } else {
                reset_after_leaving_battlefield(&mut card);
            }
            let destination = if spell_copy {
                "ceasesToExist"
            } else if exile_on_leave_stack {
                let destination_zone = card_zone_transition::ObjectZone::Exile;
                if let Some(source) = &movement_source {
                    self.commit_card_zone_transition(
                        &mut card,
                        source,
                        &destination_zone,
                        card_zone_transition::ObjectTransitionReason::Move,
                    )?;
                }
                self.state.players[owner_index].exile.push(card);
                "exile"
            } else if self.put_known_source_card_into_graveyard(
                owner_index,
                card,
                movement_source.as_ref().ok_or_else(|| {
                    EngineError::new("physical spell destination requires source identity")
                })?,
            )? {
                "graveyard"
            } else {
                "exile"
            };
            self.record_event(
                "spellFizzled",
                Some(controller.clone()),
                Some(card_id.clone()),
                json!({ "destination": destination, "stackId": stack_id }),
            );
            if spell_copy {
                self.record_event(
                    "spellCopyCeasedToExist",
                    Some(controller),
                    Some(card_id),
                    json!({ "zone": "stack" }),
                );
            }
            return Ok(());
        }

        if let Some(rule) = stack_object.ability_rule.clone() {
            let resolved_final_saga_chapter = stack_object.ability_kind.as_deref()
                == Some("triggeredAbility")
                && saga_chapter_rule_is_final(&stack_object.card.definition, &rule);
            let mut bindings = self.captured_reference_bindings(&stack_object);
            let mut decisions = stack_object.decisions.clone();
            // CR 603.4: the intervening `if` is rechecked on resolution by
            // the same stack-context evaluator as on publication.
            let condition_met = rule.get("condition").is_none_or(|condition| {
                self.runtime_condition_value(condition, &stack_object, &bindings, &decisions)
            });
            if condition_met && !self.resolve_training_clock(&stack_object, &rule)? {
                self.execute_effects(
                    &rule["effects"],
                    &stack_object,
                    &mut bindings,
                    &mut decisions,
                    provider,
                )?;
            }
            let ability_kind = stack_object.ability_kind.as_deref().unwrap_or("ability");
            self.record_event(
                &format!("{ability_kind}Resolved"),
                Some(stack_object.controller.clone()),
                Some(stack_object.card.instance_id.clone()),
                json!({ "conditionMet": condition_met, "stackId": stack_object.id }),
            );
            if condition_met && resolved_final_saga_chapter {
                self.record_event(
                    "sagaFinalChapterAbilityResolved",
                    Some(stack_object.controller.clone()),
                    Some(stack_object.card.instance_id.clone()),
                    json!({ "stackId": stack_object.id }),
                );
                self.enqueue_saga_final_chapter_resolved_triggers(&stack_object.card);
            }
            self.check_state_based_actions_with_provider(Some(provider))?;
            return Ok(());
        }

        if is_land(&stack_object.card.definition) {
            return Err(EngineError::new("a land was illegally placed on the stack"));
        }
        if is_permanent(&stack_object.card.definition) || is_creature(&stack_object.card.definition)
        {
            let controller_index = self.player_index(&stack_object.controller)?;
            let room_door = stack_object
                .decisions
                .get("roomDoor")
                .and_then(Value::as_u64)
                .and_then(|index| usize::try_from(index).ok());
            let mut card = stack_object.card;
            let permanent_spell_copy = is_spell_copy(&card);
            card.controller = stack_object.controller.clone();
            card.summoning_sick = true;
            if let Some(from_zone) = stack_object
                .decisions
                .get("castSourceZone")
                .and_then(Value::as_str)
            {
                card.flags.insert(format!("enteredFrom:{from_zone}"), true);
            }
            if permanent_spell_copy {
                card.owner = stack_object.controller.clone();
                card.definition.is_token = true;
                if card.definition.printed_rules().iter().any(|rule| {
                    rule["modifiers"].as_array().is_some_and(|modifiers| {
                        modifiers.iter().any(|modifier| {
                            value_kind(modifier) == Some("removeLegendaryFromTokenCopy")
                        })
                    })
                }) {
                    card.definition.type_line = card
                        .definition
                        .type_line
                        .strip_prefix("Legendary ")
                        .unwrap_or(&card.definition.type_line)
                        .to_string();
                }
                card.flags.remove("isSpellCopy");
                card.flags.insert("isTokenCopy".to_string(), true);
            }
            for (decision_id, paid) in &stack_object.decisions {
                if decision_id.starts_with("offspringPaid:") && paid.as_bool() == Some(true) {
                    card.flags.insert(decision_id.clone(), true);
                }
            }
            // The casting mode's follow-ups mark how the spell was cast.
            for flag in casting_cost::CastingMode::of(&stack_object.decisions).follow_up_flags() {
                card.flags.insert(flag, true);
            }
            mana_payment::record_mana_spent_flags(&mut card.flags, &stack_object.decisions);
            card.flags.extend(
                self.cast_choice_flags(&card.definition, &stack_object.decisions)
                    .into_iter()
                    .map(|flag| (flag, true)),
            );
            let was_warped = stack_object
                .decisions
                .get("useWarp")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if was_warped {
                card.flags.insert("warped".to_string(), true);
            }
            let was_blitzed = stack_object
                .decisions
                .get("useBlitz")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if was_blitzed {
                card.flags.insert("blitzed".to_string(), true);
            }
            let was_dashed = stack_object
                .decisions
                .get("useDash")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if was_dashed {
                card.flags.insert("dashed".to_string(), true);
            }
            let impending_time_counters = stack_object
                .decisions
                .get("useImpending")
                .and_then(Value::as_bool)
                .filter(|paid| *paid)
                .and_then(|_| impending_ability(&card.definition))
                .and_then(|ability| integer_value(&ability["timeCounters"]));
            if impending_time_counters.is_some() {
                card.flags.insert("impendingCostPaid".to_string(), true);
            }
            if has_card_type(&card.definition, "battle") && card.battle_protector.is_none() {
                let live_opponents = self
                    .state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost && player.id != stack_object.controller)
                    .map(|player| player.id.clone())
                    .collect::<Vec<_>>();
                if live_opponents.len() == 1 {
                    card.battle_protector = live_opponents.into_iter().next();
                }
            }
            if is_room_definition(&card.definition)
                && let Some(door_index) = room_door
            {
                card.flags
                    .insert(format!("roomDoor{door_index}Unlocked"), true);
            }
            if card.definition.printed_rules().iter().any(|rule| {
                value_kind(rule) == Some("keywordAbility")
                    && value_kind(&rule["ability"]) == Some("enchant")
            }) || stack_object
                .decisions
                .get("useBestow")
                .and_then(Value::as_bool)
                == Some(true)
            {
                card.attached_to = stack_object
                    .targets
                    .get("enchantTarget")
                    .and_then(|target| match target {
                        TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id } => {
                            Some(instance_id.clone())
                        }
                        _ => None,
                    });
            }
            if stack_object
                .decisions
                .get("useBestow")
                .and_then(Value::as_bool)
                == Some(true)
            {
                let original_type_line = card.definition.type_line.clone();
                card.flags.insert("bestowedAura".to_string(), true);
                card.definition.type_line = "Enchantment - Aura".to_string();
                card.definition.printed_rules_mut().push(json!({
                    "kind": "bestowOriginalTypeLine",
                    "value": original_type_line,
                }));
            }
            if let Some(time_counters) = impending_time_counters {
                *card.counters.entry("time".to_string()).or_default() += time_counters;
            }
            self.apply_enter_replacements_with_decisions(
                &mut card,
                provider,
                &stack_object.decisions,
            )?;
            if card.flags.remove("enterGraveyardInstead").unwrap_or(false) {
                let card_id = card.instance_id.clone();
                let owner_id = card.owner.clone();
                let owner_index = self.player_index(&owner_id)?;
                if let Some(source) = &movement_source {
                    card_zone_transition::reset_movement_card(&mut card, source)?;
                } else {
                    reset_after_leaving_battlefield(&mut card);
                }
                let entered_graveyard = self.put_known_source_card_into_graveyard(
                    owner_index,
                    card.clone(),
                    movement_source.as_ref().ok_or_else(|| {
                        EngineError::new("physical spell destination requires source identity")
                    })?,
                )?;
                let destination = if entered_graveyard {
                    "graveyard"
                } else {
                    "exile"
                };
                self.record_event(
                    "permanentEntryReplaced",
                    Some(stack_object.controller.clone()),
                    Some(card_id.clone()),
                    json!({ "destination": destination, "stackId": stack_id }),
                );
                self.record_event(
                    "spellResolved",
                    Some(stack_object.controller),
                    Some(card_id),
                    json!({ "destination": destination, "stackId": stack_id }),
                );
                if entered_graveyard {
                    self.enqueue_cards_entered_graveyard_triggers_from(&owner_id, &[card], "stack");
                }
                self.check_state_based_actions_with_provider(Some(provider))?;
                return Ok(());
            }
            let card_id = card.instance_id.clone();
            if let Some(source) = &movement_source {
                self.commit_card_zone_transition(
                    &mut card,
                    source,
                    &card_zone_transition::ObjectZone::Battlefield,
                    card_zone_transition::ObjectTransitionReason::Move,
                )?;
            } else {
                self.prepare_battlefield_entry_identity(&mut card);
            }
            let trigger_source = card.clone();
            self.state.players[controller_index].battlefield.push(card);
            self.apply_stored_copy_aura(&card_id);
            if let Some(x_value) = stack_object.decisions.get("xValue").and_then(Value::as_i64) {
                self.state.rule_modifiers.push(json!({
                    "kind": "permanentCastXValue",
                    "cardInstanceId": card_id,
                    "value": x_value,
                }));
            }
            if was_warped {
                self.state.rule_modifiers.push(json!({
                    "kind": "warpExileAtEndStep",
                    "cardInstanceId": card_id,
                    "notBeforeTurn": self.state.turn_number,
                }));
            }
            if was_blitzed {
                self.state.rule_modifiers.push(json!({
                    "kind": "sacrificeAtEndStep",
                    "cardInstanceId": card_id,
                    "notBeforeTurn": self.state.turn_number,
                }));
            }
            if was_dashed {
                self.state.rule_modifiers.push(json!({
                    "kind": "returnToHandAtEndStep",
                    "cardInstanceId": card_id,
                    "notBeforeTurn": self.state.turn_number,
                }));
            }
            self.record_event(
                "permanentResolved",
                Some(stack_object.controller.clone()),
                Some(card_id.clone()),
                json!({ "stackId": stack_id }),
            );
            if permanent_spell_copy {
                self.record_event(
                    "permanentSpellCopyBecameToken",
                    Some(stack_object.controller.clone()),
                    Some(card_id.clone()),
                    json!({ "stackId": stack_id }),
                );
            }
            self.ensure_prepared_spell_copy(&card_id)?;
            self.enqueue_enter_battlefield_triggers(&trigger_source);
            if let Some(door_index) = room_door {
                self.record_event(
                    "doorUnlocked",
                    Some(trigger_source.controller.clone()),
                    Some(card_id),
                    json!({ "doorIndex": door_index, "onEntry": true }),
                );
                self.enqueue_door_unlocked_triggers(&trigger_source, door_index);
            }
        } else {
            let mut bindings = BTreeMap::new();
            let mut resolution_decisions = stack_object.decisions.clone();
            let promised_gift = stack_object
                .card
                .definition
                .printed_rules()
                .iter()
                .find(|rule| {
                    value_kind(rule) == Some("keywordAbility")
                        && gift_ability_supported(&rule["ability"])
                })
                .map(|rule| rule["ability"].clone());
            if let Some(gift) = promised_gift
                && let Some(recipient_id) = stack_object
                    .decisions
                    .get("giftRecipient")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
            {
                bindings.insert(
                    "giftRecipient".to_string(),
                    RuntimeBinding::Player(recipient_id.clone()),
                );
                if value_kind(&gift) == Some("giftCard") {
                    self.draw_cards_without_state_check(&recipient_id, 1)?;
                } else {
                    self.execute_effects(
                        &gift["effects"],
                        &stack_object,
                        &mut bindings,
                        &mut resolution_decisions,
                        provider,
                    )?;
                }
                self.record_event(
                    "giftPromised",
                    Some(stack_object.controller.clone()),
                    Some(stack_object.card.instance_id.clone()),
                    json!({ "recipientId": recipient_id }),
                );
            }
            for rule in stack_object
                .card
                .definition
                .printed_rules()
                .iter()
                .filter(|rule| value_kind(rule) == Some("spellAbility"))
                .cloned()
                .collect::<Vec<_>>()
            {
                self.execute_effects(
                    &rule["effects"],
                    &stack_object,
                    &mut bindings,
                    &mut resolution_decisions,
                    provider,
                )?;
                if self.state.outcome.is_some() {
                    break;
                }
            }
            if stack_object
                .decisions
                .get("awakened")
                .and_then(Value::as_bool)
                == Some(true)
                && let Some(TargetRef::Permanent { instance_id }) =
                    stack_object.targets.get("awakenLand")
                && let Some((player_index, card_index)) = self.permanent_position(instance_id)
            {
                let counter_count = stack_object
                    .card
                    .definition
                    .printed_rules()
                    .iter()
                    .find(|rule| {
                        value_kind(rule) == Some("keywordAbility")
                            && awaken_ability_supported(&rule["ability"])
                    })
                    .and_then(|rule| integer_value(&rule["ability"]["count"]))
                    .unwrap_or(0);
                let permanent = &mut self.state.players[player_index].battlefield[card_index];
                if !has_card_type(&permanent.definition, "Creature") {
                    permanent.definition.type_line = if let Some((types, subtypes)) =
                        split_type_line(&permanent.definition.type_line)
                    {
                        format!("{types} Creature - {subtypes}")
                    } else {
                        format!("{} Creature", permanent.definition.type_line)
                    };
                }
                if !type_line_contains(&permanent.definition.type_line, "Elemental") {
                    if permanent.definition.type_line.contains(" - ") {
                        permanent.definition.type_line =
                            format!("{} Elemental", permanent.definition.type_line);
                    } else {
                        permanent.definition.type_line =
                            format!("{} - Elemental", permanent.definition.type_line);
                    }
                }
                permanent.definition.power = Some("0".to_string());
                permanent.definition.toughness = Some("0".to_string());
                if !permanent_printed_has_keyword(permanent, "haste") {
                    permanent.definition.printed_rules_mut().push(json!({
                        "kind": "keywordAbility",
                        "source": { "kind": "self" },
                        "ability": { "kind": "haste" },
                    }));
                }
                self.place_counters(
                    instance_id,
                    "+1/+1",
                    counter_count,
                    QuantityOrigin::Effect,
                    None,
                    provider,
                )?;
            }
            let controller = stack_object.controller.clone();
            let paradigm_name = paradigm_spell_name(&stack_object.card.definition);
            if let Some(spell_name) = paradigm_name.as_deref() {
                self.establish_paradigm(&stack_object, spell_name);
            }
            let effect_exiles_resolving_spell = self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("exileResolvingSpell")
                    && modifier["cardInstanceId"].as_str()
                        == Some(stack_object.card.instance_id.as_str())
            });
            let resolving_spell_exile_counter = self
                .state
                .rule_modifiers
                .iter()
                .find(|modifier| {
                    value_kind(modifier) == Some("exileResolvingSpell")
                        && modifier["cardInstanceId"].as_str()
                            == Some(stack_object.card.instance_id.as_str())
                })
                .map(card_movement::resolving_spell_exile_counters)
                .unwrap_or_default();
            self.state.rule_modifiers.retain(|modifier| {
                value_kind(modifier) != Some("exileResolvingSpell")
                    || modifier["cardInstanceId"].as_str()
                        != Some(stack_object.card.instance_id.as_str())
            });
            // CR 702.88a: a hand-cast spell with rebound is exiled instead of
            // being put into its owner's graveyard as it resolves.
            let rebound = stack_object
                .card
                .flags
                .get("reboundEligible")
                .copied()
                .unwrap_or(false)
                && !is_spell_copy(&stack_object.card);
            let exile_on_leave_stack = stack_object.exile_on_leave_stack
                || rebound
                || effect_exiles_resolving_spell
                || paradigm_name.is_some()
                || spell_exiles_after_resolution(&stack_object.card.definition)
                || spell_suspend_after_resolution(&stack_object.card.definition).is_some();
            let adventure_after_resolution = spell_is_adventure(&stack_object.card.definition);
            let suspend_after_resolution =
                spell_suspend_after_resolution(&stack_object.card.definition);
            let shuffle_into_library =
                spell_shuffles_into_library_after_resolution(&stack_object.card.definition)
                    | self.take_resolving_spell_library_move(&stack_object.card.instance_id);
            let library_position_from_top = resolution_decisions
                .get("resolutionLibraryPositionFromTop")
                .and_then(Value::as_u64)
                .and_then(|value| usize::try_from(value).ok())
                .filter(|position| *position > 0);
            let owner_index = self.player_index(&stack_object.card.owner)?;
            let mut card = stack_object.card;
            let card_id = card.instance_id.clone();
            let spell_copy = is_spell_copy(&card);
            let buyback_paid = stack_object
                .decisions
                .get("buybackMode")
                .and_then(Value::as_array)
                .is_some_and(|modes| modes.iter().any(|mode| mode.as_str() == Some("buyback")))
                || stack_object
                    .decisions
                    .get("buybackMode")
                    .and_then(Value::as_str)
                    == Some("buyback");
            if let Some(source) = &movement_source {
                card_zone_transition::reset_movement_card(&mut card, source)?;
            } else {
                reset_after_leaving_battlefield(&mut card);
            }
            if let Some(time_counters) = suspend_after_resolution {
                card.flags.insert("suspended".to_string(), true);
                card.counters.insert("time".to_string(), time_counters);
            }
            card.flags.remove("reboundEligible");
            let destination = if spell_copy {
                "ceasesToExist"
            } else if exile_on_leave_stack {
                for (counter, count) in resolving_spell_exile_counter {
                    *card.counters.entry(counter).or_default() += count;
                }
                let destination_zone = card_zone_transition::ObjectZone::Exile;
                if let Some(source) = &movement_source {
                    self.commit_card_zone_transition(
                        &mut card,
                        source,
                        &destination_zone,
                        card_zone_transition::ObjectTransitionReason::Move,
                    )?;
                }
                if rebound {
                    self.install_rebound_upkeep_trigger(&card, &controller);
                }
                // CR 716.3d: bound to this exile incarnation (CR 400.7).
                let adventure_permission = adventure_after_resolution
                    .then(|| adventure::adventure_cast_permission(&card, &controller));
                self.state.players[owner_index].exile.push(card);
                self.state.permissions.extend(adventure_permission);
                "exile"
            } else if shuffle_into_library {
                let destination_zone =
                    card_zone_transition::ObjectZone::Library(card.owner.clone());
                if let Some(source) = &movement_source {
                    self.commit_card_zone_transition(
                        &mut card,
                        source,
                        &destination_zone,
                        card_zone_transition::ObjectTransitionReason::Move,
                    )?;
                }
                self.state.players[owner_index].library.push(card);
                self.state.players[owner_index]
                    .library
                    .shuffle(&mut self.rng);
                "library"
            } else if let Some(position) = library_position_from_top {
                let library_len = self.state.players[owner_index].library.len();
                let insert_index = library_len.saturating_sub(position.saturating_sub(1));
                let destination_zone =
                    card_zone_transition::ObjectZone::Library(card.owner.clone());
                if let Some(source) = &movement_source {
                    self.commit_card_zone_transition(
                        &mut card,
                        source,
                        &destination_zone,
                        card_zone_transition::ObjectTransitionReason::Move,
                    )?;
                }
                self.state.players[owner_index]
                    .library
                    .insert(insert_index, card);
                "library"
            } else if buyback_paid {
                let destination_zone = card_zone_transition::ObjectZone::Hand(card.owner.clone());
                if let Some(source) = &movement_source {
                    self.commit_card_zone_transition(
                        &mut card,
                        source,
                        &destination_zone,
                        card_zone_transition::ObjectTransitionReason::Move,
                    )?;
                }
                self.state.players[owner_index].hand.push(card);
                "hand"
            } else if self.put_known_source_card_into_graveyard(
                owner_index,
                card,
                movement_source.as_ref().ok_or_else(|| {
                    EngineError::new("physical spell destination requires source identity")
                })?,
            )? {
                "graveyard"
            } else {
                "exile"
            };
            self.record_event(
                "spellResolved",
                Some(controller.clone()),
                Some(card_id.clone()),
                json!({ "destination": destination, "stackId": stack_id }),
            );
            if spell_copy {
                self.record_event(
                    "spellCopyCeasedToExist",
                    Some(controller),
                    Some(card_id),
                    json!({ "zone": "stack" }),
                );
            }
        }
        self.check_state_based_actions_with_provider(Some(provider))?;
        Ok(())
    }

    fn resolve_target(
        &self,
        reference: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Option<TargetRef> {
        match value_kind(reference) {
            Some("attackedRecipientOf") => {
                self.resolve_attacked_recipient(reference, stack_object, bindings)
            }
            Some("boundObject" | "singleBoundObject") => reference["binding"]
                .as_str()
                .and_then(|id| match bindings.get(id) {
                    Some(RuntimeBinding::Objects(objects)) => objects.first().cloned(),
                    Some(_) => None,
                    // A delayed trigger finds the object it captured when it
                    // was created, only while it is that object (CR 603.7c,
                    // 400.7); no other resolution reads its decisions.
                    None => self.captured_bound_object(stack_object, id),
                })
                .map(|instance_id| {
                    if self.permanent_position(&instance_id).is_some() {
                        TargetRef::Permanent {
                            instance_id: instance_id.clone(),
                        }
                    } else {
                        TargetRef::Card {
                            instance_id: instance_id.clone(),
                        }
                    }
                }),
            Some("chosenTarget" | "chosenObject") => reference["id"]
                .as_str()
                .and_then(|id| stack_object.targets.get(id))
                .cloned(),
            Some("boundValue") => reference["id"]
                .as_str()
                .and_then(|id| bindings.get(id))
                .and_then(|binding| match binding {
                    RuntimeBinding::Target(target) => Some(target.clone()),
                    RuntimeBinding::Player(player_id) => Some(TargetRef::Player {
                        player_id: player_id.clone(),
                    }),
                    RuntimeBinding::Integer(_) | RuntimeBinding::Objects(_) => None,
                }),
            // The record's permanent, while it is the incarnation the event
            // saw (CR 400.7).
            Some("triggeringPermanent") => self.event_object_target(stack_object),
            Some("blockingPermanent") => stack_object
                .decisions
                .get("blockingPermanentId")
                .and_then(Value::as_str)
                .map(|instance_id| TargetRef::Permanent {
                    instance_id: instance_id.to_string(),
                }),
            // The other combatant of the triggering block record, while it is
            // still the same object (CR 400.7).
            Some("combatCounterpart") => self.combat_counterpart_target(stack_object),
            // The entering permanent, while it is the incarnation the entry
            // event observed (CR 400.7).
            Some("observedEventObject") => self
                .resolve_observed_event_permanent(reference, stack_object)
                .ok()
                .flatten()
                .map(|instance_id| TargetRef::Permanent { instance_id }),
            Some("triggeringStackObject") => stack_object
                .decisions
                .get("triggeringStackId")
                .and_then(Value::as_str)
                .map(|stack_id| TargetRef::StackObject {
                    stack_id: stack_id.to_string(),
                }),
            Some("attachedPermanent") if value_kind(&reference["attachment"]) == Some("self") => {
                stack_object
                    .card
                    .attached_to
                    .as_ref()
                    .map(|instance_id| TargetRef::Permanent {
                        instance_id: instance_id.clone(),
                    })
            }
            Some("cardExiledWithSource") => self
                .state
                .rule_modifiers
                .iter()
                .find(|modifier| {
                    value_kind(modifier) == Some("exiledWithSource")
                        && modifier["sourceCardInstanceId"].as_str()
                            == Some(stack_object.card.instance_id.as_str())
                })
                .and_then(|modifier| modifier["cardInstanceId"].as_str())
                .map(|instance_id| TargetRef::Card {
                    instance_id: instance_id.to_string(),
                }),
            _ => None,
        }
    }

    fn event_player_reference_matches(
        &self,
        reference: &Value,
        source: &CardInstance,
        player_id: &str,
    ) -> bool {
        match value_kind(reference) {
            Some("abilityController") => source.controller == player_id,
            Some("controllerOf")
                if matches!(
                    value_kind(&reference["object"]),
                    Some("self" | "abilitySource")
                ) =>
            {
                source.controller == player_id
            }
            Some("opponentsOf") => {
                !self.event_player_reference_matches(&reference["player"], source, player_id)
            }
            Some("eachPlayer") => true,
            Some("controllerOfAttachedPermanent") => source
                .attached_to
                .as_deref()
                .and_then(|instance_id| self.permanent_position(instance_id))
                .is_some_and(|(player_index, card_index)| {
                    self.state.players[player_index].battlefield[card_index].controller == player_id
                }),
            _ => false,
        }
    }

    fn resolve_player(
        &self,
        reference: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Option<String> {
        match value_kind(reference) {
            Some("controllerOfObject") => {
                self.resolved_object_controller(&reference["object"], stack_object, bindings)
            }
            Some("abilityController") => Some(stack_object.controller.clone()),
            Some("controllerOf") => {
                if matches!(
                    value_kind(&reference["object"]),
                    Some("self" | "abilitySource")
                ) {
                    return Some(stack_object.controller.clone());
                }
                if matches!(
                    value_kind(&reference["object"]),
                    Some("triggeringPermanent" | "observedEventObject")
                ) {
                    return self.event_object_player(
                        object_relation_lki::ObjectPlayerRelation::Controller,
                        &reference["object"],
                        stack_object,
                    );
                }
                // The spell the cast record binds: its controller while it is
                // on the stack, else its caster (CR 110.2).
                if value_kind(&reference["object"]) == Some("triggeringStackObject")
                    && self
                        .resolve_target(&reference["object"], stack_object, bindings)
                        .is_some_and(|target| match target {
                            TargetRef::StackObject { stack_id } => {
                                !self.state.stack.iter().any(|object| object.id == stack_id)
                            }
                            _ => false,
                        })
                {
                    return stack_object
                        .decisions
                        .get("triggeringPlayerId")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
                let departed = || {
                    self.departed_target_player(
                        object_relation_lki::ObjectPlayerRelation::Controller,
                        &reference["object"],
                        stack_object,
                    )
                };
                match self.resolve_target(&reference["object"], stack_object, bindings)? {
                    TargetRef::Player { player_id } => Some(player_id),
                    TargetRef::Permanent { instance_id } => departed()
                        .or_else(|| {
                            let (player_index, card_index) =
                                self.permanent_position(&instance_id)?;
                            Some(
                                self.state.players[player_index].battlefield[card_index]
                                    .controller
                                    .clone(),
                            )
                        })
                        .or_else(|| {
                            self.departed_permanent_player(
                                object_relation_lki::ObjectPlayerRelation::Controller,
                                &instance_id,
                            )
                        }),
                    TargetRef::Card { instance_id } => self
                        .card_outside_battlefield(&instance_id)
                        .map(|card| card.owner.clone()),
                    TargetRef::StackObject { stack_id } => self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| object.controller.clone())
                        .or_else(departed),
                }
            }
            Some("ownerOf") => {
                if matches!(
                    value_kind(&reference["object"]),
                    Some("self" | "abilitySource")
                ) {
                    return Some(stack_object.card.owner.clone());
                }
                if matches!(
                    value_kind(&reference["object"]),
                    Some("triggeringPermanent" | "observedEventObject")
                ) {
                    return self.event_object_player(
                        object_relation_lki::ObjectPlayerRelation::Owner,
                        &reference["object"],
                        stack_object,
                    );
                }
                let departed = || {
                    self.departed_target_player(
                        object_relation_lki::ObjectPlayerRelation::Owner,
                        &reference["object"],
                        stack_object,
                    )
                };
                match self.resolve_target(&reference["object"], stack_object, bindings)? {
                    TargetRef::Player { player_id } => Some(player_id),
                    TargetRef::Permanent { instance_id } => departed()
                        .or_else(|| {
                            let (player_index, card_index) =
                                self.permanent_position(&instance_id)?;
                            Some(
                                self.state.players[player_index].battlefield[card_index]
                                    .owner
                                    .clone(),
                            )
                        })
                        .or_else(|| {
                            self.departed_permanent_player(
                                object_relation_lki::ObjectPlayerRelation::Owner,
                                &instance_id,
                            )
                        }),
                    TargetRef::Card { instance_id } => self
                        .card_outside_battlefield(&instance_id)
                        .map(|card| card.owner.clone()),
                    TargetRef::StackObject { stack_id } => self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| object.card.owner.clone())
                        .or_else(departed),
                }
            }
            Some("chosenTarget" | "chosenObject") => {
                match self.resolve_target(reference, stack_object, bindings)? {
                    TargetRef::Player { player_id } => Some(player_id),
                    TargetRef::Permanent { instance_id } => {
                        let (player_index, card_index) = self.permanent_position(&instance_id)?;
                        Some(
                            self.state.players[player_index].battlefield[card_index]
                                .controller
                                .clone(),
                        )
                    }
                    TargetRef::Card { instance_id } => self
                        .card_outside_battlefield(&instance_id)
                        .map(|card| card.owner.clone()),
                    TargetRef::StackObject { stack_id } => self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| object.controller.clone()),
                }
            }
            Some("boundValue") => reference["id"].as_str().and_then(|id| {
                bindings
                    .get(id)
                    .and_then(|binding| match binding {
                        RuntimeBinding::Player(player_id) => Some(player_id.clone()),
                        RuntimeBinding::Target(TargetRef::Player { player_id }) => {
                            Some(player_id.clone())
                        }
                        RuntimeBinding::Target(TargetRef::Permanent { instance_id }) => {
                            let (player_index, card_index) =
                                self.permanent_position(instance_id)?;
                            Some(
                                self.state.players[player_index].battlefield[card_index]
                                    .controller
                                    .clone(),
                            )
                        }
                        RuntimeBinding::Target(TargetRef::Card { instance_id }) => self
                            .card_outside_battlefield(instance_id)
                            .map(|card| card.owner.clone()),
                        RuntimeBinding::Target(TargetRef::StackObject { stack_id }) => self
                            .state
                            .stack
                            .iter()
                            .find(|object| object.id == *stack_id)
                            .map(|object| object.controller.clone()),
                        RuntimeBinding::Integer(_) | RuntimeBinding::Objects(_) => None,
                    })
                    .or_else(|| {
                        stack_object
                            .decisions
                            .get(id)
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned)
                    })
            }),
            Some("triggeringPlayer") => stack_object
                .decisions
                .get("triggeringPlayerId")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
            Some("seatNeighbor") => self.seat_neighbor(reference, stack_object, bindings),
            Some("controllerOfAttachedPermanent") => stack_object
                .card
                .attached_to
                .as_deref()
                .and_then(|instance_id| self.permanent_position(instance_id))
                .map(|(player_index, card_index)| {
                    self.state.players[player_index].battlefield[card_index]
                        .controller
                        .clone()
                }),
            _ => None,
        }
    }

    fn materialize_attack_defender_predicate(
        &self,
        predicate: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Option<Value> {
        match value_kind(predicate) {
            Some("player") => Some(json!({
                "kind": "player",
                "playerId": self.resolve_player(&predicate["player"], stack_object, bindings)?,
            })),
            Some("permanent") => Some(json!({
                "kind": "permanent",
                "controllerId": self.resolve_player(
                    &predicate["controller"],
                    stack_object,
                    bindings,
                )?,
                "where": predicate["where"].clone(),
            })),
            Some("union") => Some(json!({
                "kind": "union",
                "operands": predicate["operands"]
                    .as_array()?
                    .iter()
                    .map(|operand| {
                        self.materialize_attack_defender_predicate(
                            operand,
                            stack_object,
                            bindings,
                        )
                    })
                    .collect::<Option<Vec<_>>>()?,
            })),
            _ => None,
        }
    }

    fn resolve_players(
        &self,
        reference: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Vec<String> {
        match value_kind(reference) {
            Some("eachPlayer" | "randomPlayer") => self
                .state
                .players
                .iter()
                .filter(|player| !player.has_lost)
                .map(|player| player.id.clone())
                .collect(),
            // `players except X` is the same complement as `opponents of X`
            // in the shared population grammar (player_query).
            Some("opponentsOf" | "playersExcept" | "randomOpponentOf") => {
                let Some(reference_player) =
                    self.resolve_player(&reference["player"], stack_object, bindings)
                else {
                    return Vec::new();
                };
                self.state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost && player.id != reference_player)
                    .map(|player| player.id.clone())
                    .collect()
            }
            Some("filterPlayers") => self.filtered_players(reference, stack_object, bindings),
            _ => self
                .resolve_player(reference, stack_object, bindings)
                .into_iter()
                .collect(),
        }
    }

    fn source_cast_x_value(
        &self,
        source_instance_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<i32> {
        decisions
            .get("xValue")
            .and_then(Value::as_i64)
            .and_then(|value| i32::try_from(value).ok())
            .or_else(|| {
                self.state
                    .rule_modifiers
                    .iter()
                    .find(|modifier| {
                        value_kind(modifier) == Some("permanentCastXValue")
                            && modifier["cardInstanceId"].as_str() == Some(source_instance_id)
                    })
                    .and_then(|modifier| modifier["value"].as_i64())
                    .and_then(|value| i32::try_from(value).ok())
            })
            .map(|value| value.max(0))
    }

    fn runtime_numeric_expression(
        &self,
        expression: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<i32> {
        if let Some(value) = integer_value(expression) {
            return Some(value);
        }
        if let Some(value) =
            self.runtime_numeric_aggregate(expression, stack_object, bindings, decisions)
        {
            return value;
        }
        if let Some(value) =
            self.resolution_record_numeric(expression, stack_object, bindings, decisions)
        {
            return value;
        }
        if let Some(value) = self.runtime_numeric_quantity(expression, stack_object, bindings) {
            return value;
        }
        if let Some(value) = random_outcome::random_outcome_value(expression, bindings) {
            return Some(value);
        }
        if let Some(value) = self.bound_object_numeric_read(expression, bindings, decisions) {
            return value;
        }
        if let Some(count) =
            self.runtime_related_permanent_count(expression, stack_object, bindings, decisions)
        {
            return count;
        }
        // An event object: live while it is the same incarnation, else its
        // last known characteristics (CR 400.7, 608.2h).
        if matches!(
            value_kind(&expression["object"]),
            Some("triggeringPermanent" | "observedEventObject")
        ) && let Some(value) = self.event_object_numeric(expression, stack_object)
        {
            return value;
        }
        if value_kind(&expression["object"]) == Some("chosenTarget")
            && let Some(target_id) = expression["object"]["id"].as_str()
            && matches!(
                stack_object.targets.get(target_id),
                Some(TargetRef::Permanent { .. })
            )
        {
            let property = match value_kind(expression) {
                Some("manaValueOf") => Some(object_lki::TargetNumericProperty::ManaValue),
                Some("powerOf") => Some(object_lki::TargetNumericProperty::Power),
                Some("toughnessOf") => Some(object_lki::TargetNumericProperty::Toughness),
                _ => None,
            };
            if let Some(property) = property {
                return self
                    .read_chosen_target_numeric(property, stack_object, target_id)
                    .ok();
            }
        }
        match value_kind(expression) {
            Some("countTurnsTaken") => {
                let player_id =
                    self.resolve_player(&expression["player"], stack_object, bindings)?;
                Some(count_turns_taken(&self.state.events, &player_id))
            }
            Some("countManaSymbolsInTriggeringSpell") => {
                let required_symbol = expression["symbol"].as_str()?;
                let mana_cost = decisions["triggeringSpellManaCost"].as_str()?;
                Some(
                    parse_mana_symbols(mana_cost)
                        .iter()
                        .filter(|symbol| symbol.split('/').any(|part| part == required_symbol))
                        .count() as i32,
                )
            }
            Some("countAttackingCreatures") => {
                let player_id =
                    self.resolve_player(&expression["player"], stack_object, bindings)?;
                Some(
                    self.state
                        .combat
                        .attackers
                        .iter()
                        .filter(|assignment| {
                            self.permanent_position(&assignment.attacker_id)
                                .is_some_and(|(player_index, card_index)| {
                                    let permanent =
                                        &self.state.players[player_index].battlefield[card_index];
                                    permanent.controller == player_id
                                        && self.permanent_is_creature(permanent)
                                })
                        })
                        .count() as i32,
                )
            }
            Some("negate") => self
                .runtime_numeric_expression(
                    &expression["operand"],
                    stack_object,
                    bindings,
                    decisions,
                )
                .map(|value| value.saturating_neg()),
            Some("countDistinctPowers" | "countDistinctColors") => {
                let player_id =
                    self.resolve_player(&expression["player"], stack_object, bindings)?;
                let player_index = self.player_index(&player_id).ok()?;
                if value_kind(expression) == Some("countDistinctPowers") {
                    Some(
                        self.state.players[player_index]
                            .battlefield
                            .iter()
                            .filter(|permanent| {
                                self.permanent_state_matches(permanent, &expression["where"])
                            })
                            .filter(|permanent| {
                                !expression["excludeSource"].as_bool().unwrap_or(false)
                                    || permanent.instance_id != stack_object.card.instance_id
                            })
                            .map(|permanent| self.current_power(permanent))
                            .collect::<BTreeSet<_>>()
                            .len() as i32,
                    )
                } else {
                    Some(
                        self.state.players[player_index]
                            .battlefield
                            .iter()
                            .filter(|permanent| {
                                self.permanent_state_matches(permanent, &expression["where"])
                            })
                            .filter(|permanent| {
                                !expression["excludeSource"].as_bool().unwrap_or(false)
                                    || permanent.instance_id != stack_object.card.instance_id
                            })
                            .flat_map(|permanent| card_color_symbols(&permanent.definition))
                            .collect::<BTreeSet<_>>()
                            .len() as i32,
                    )
                }
            }
            Some("countEvents" | "countEventsThisTurn" | "countEventsPreviousTurn") => {
                self.runtime_event_history_count(expression, stack_object, bindings)
            }
            Some("sumEventValuesThisTurn") => {
                let player_id =
                    self.resolve_player(&expression["player"], stack_object, bindings)?;
                let event_kind = expression["eventKind"].as_str()?;
                let detail_field = expression["detailField"].as_str()?;
                Some(
                    self.state
                        .events
                        .iter()
                        .filter(|event| event.turn_number == self.state.turn_number)
                        .filter(|event| event.kind == event_kind)
                        .filter(|event| event.player_id.as_deref() == Some(player_id.as_str()))
                        .filter(|event| {
                            expression["excludeSource"].as_bool() != Some(true)
                                || event.card_instance_id.as_deref()
                                    != Some(stack_object.card.instance_id.as_str())
                        })
                        .filter_map(|event| event.detail[detail_field].as_i64())
                        .filter_map(|value| i32::try_from(value).ok())
                        .fold(0_i32, i32::saturating_add),
                )
            }
            Some("add" | "subtract") => self
                .runtime_numeric_expression(&expression["left"], stack_object, bindings, decisions)
                .zip(self.runtime_numeric_expression(
                    &expression["right"],
                    stack_object,
                    bindings,
                    decisions,
                ))
                .map(|(left, right)| {
                    if value_kind(expression) == Some("add") {
                        left.saturating_add(right)
                    } else {
                        left.saturating_sub(right)
                    }
                }),
            Some("absoluteDifference") => self
                .runtime_numeric_expression(&expression["left"], stack_object, bindings, decisions)
                .zip(self.runtime_numeric_expression(
                    &expression["right"],
                    stack_object,
                    bindings,
                    decisions,
                ))
                .map(|(left, right)| left.abs_diff(right).min(i32::MAX as u32) as i32),
            Some("powerDifferenceOfChosenObjects") => {
                let decision_id = expression["decisionId"].as_str()?;
                let mut powers = stack_object
                    .targets
                    .iter()
                    .filter(|(target_id, _)| {
                        target_id.as_str() == decision_id
                            || target_id.starts_with(&format!("{decision_id}:"))
                    })
                    .filter_map(|(_, target)| match target {
                        TargetRef::Permanent { instance_id } => self
                            .permanent_position(instance_id)
                            .map(|(player_index, card_index)| {
                                self.current_power(
                                    &self.state.players[player_index].battlefield[card_index],
                                )
                            }),
                        _ => None,
                    });
                let first = powers.next()?;
                let second = powers.next()?;
                Some(first.abs_diff(second).min(i32::MAX as u32) as i32)
            }
            Some("countBoundObjects") => {
                bindings
                    .get(expression["binding"].as_str()?)
                    .and_then(|binding| match binding {
                        RuntimeBinding::Objects(objects) => i32::try_from(objects.len()).ok(),
                        RuntimeBinding::Target(_) => Some(1),
                        _ => None,
                    })
            }
            Some("multiply") => self
                .runtime_numeric_expression(
                    expression.get("left").unwrap_or(&expression["value"]),
                    stack_object,
                    bindings,
                    decisions,
                )
                .zip(self.runtime_numeric_expression(
                    expression.get("right").unwrap_or(&expression["factor"]),
                    stack_object,
                    bindings,
                    decisions,
                ))
                .map(|(value, factor)| value.saturating_mul(factor)),
            Some("divide") => self
                .runtime_numeric_expression(&expression["left"], stack_object, bindings, decisions)
                .zip(self.runtime_numeric_expression(
                    &expression["right"],
                    stack_object,
                    bindings,
                    decisions,
                ))
                .and_then(|(left, right)| divide_integer(left, right, &expression["round"])),
            Some("countPermanents")
                if rule_contains_kind(&expression["where"], "chosenCreatureType") =>
            {
                let player_id = expression
                    .get("player")
                    .and_then(|player| self.resolve_player(player, stack_object, bindings))
                    .unwrap_or_else(|| stack_object.controller.clone());
                let player_index = self.player_index(&player_id).ok()?;
                let count = i32::try_from(
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|card| {
                            matches_card_filter_with_decisions(
                                &card.definition,
                                &expression["where"],
                                decisions,
                            )
                        })
                        .count(),
                )
                .ok()?;
                if expression["excludeSource"].as_bool() == Some(true) {
                    self.exclude_current_source_from_count(
                        count,
                        Some(&stack_object.card),
                        source_lki::source_has_departed(stack_object),
                        |current, current_player| {
                            current_player == player_id
                                && matches_card_filter_with_decisions(
                                    &current.definition,
                                    &expression["where"],
                                    decisions,
                                )
                        },
                    )
                } else {
                    Some(count)
                }
            }
            Some(
                "countPermanents"
                | "countPermanentsControlledByOpponents"
                | "greatestSharedCreatureTypeCount"
                | "countCards"
                | "countDistinctCardTypes"
                | "countDistinctPermanentNames"
                | "domainCount"
                | "countPlayerCounters"
                | "greatestPower"
                | "greatestToughness"
                | "greatestManaValue"
                | "greatestOpponentPermanentCount"
                | "sumManaValues"
                | "manaPoolSize"
                | "manaPoolSymbolCount",
            ) => {
                let player_id = expression
                    .get("player")
                    .or_else(|| expression.get("zone").and_then(|zone| zone.get("player")))
                    .and_then(|player| self.resolve_player(player, stack_object, bindings))
                    .unwrap_or_else(|| stack_object.controller.clone());
                if value_kind(expression) == Some("countPermanentsControlledByOpponents") {
                    return Some(
                        self.state
                            .players
                            .iter()
                            .filter(|player| !player.has_lost && player.id != player_id)
                            .flat_map(|player| player.battlefield.iter())
                            .filter(|card| self.permanent_state_matches(card, &expression["where"]))
                            .count() as i32,
                    );
                }
                let value = self.numeric_expression(expression, &player_id)?;
                if value_kind(expression) == Some("countPermanents")
                    && expression["excludeSource"].as_bool() == Some(true)
                {
                    self.exclude_current_source_from_count(
                        value,
                        Some(&stack_object.card),
                        source_lki::source_has_departed(stack_object),
                        |current, current_player| {
                            let player_in_scope =
                                if expression["allPlayers"].as_bool() == Some(true) {
                                    self.player_index(current_player)
                                        .ok()
                                        .is_some_and(|index| !self.state.players[index].has_lost)
                                } else {
                                    current_player == player_id
                                };
                            let ownership_matches = match expression["ownership"].as_str() {
                                Some("owned") => current.owner == player_id,
                                Some("notOwned") => current.owner != player_id,
                                _ => true,
                            };
                            player_in_scope
                                && ownership_matches
                                && self.permanent_state_matches(current, &expression["where"])
                        },
                    )
                } else {
                    Some(value)
                }
            }
            Some("countPlaneswalkerTypes") => {
                let player_id = self
                    .resolve_player(&expression["player"], stack_object, bindings)
                    .unwrap_or_else(|| stack_object.controller.clone());
                let player_index = self.player_index(&player_id).ok()?;
                let types = self.state.players[player_index]
                    .battlefield
                    .iter()
                    .filter(|card| has_card_type(&card.definition, "Planeswalker"))
                    .flat_map(|card| {
                        card.definition
                            .type_line
                            .split_once(" - ")
                            .map(|(_, subtypes)| {
                                subtypes
                                    .split_whitespace()
                                    .map(str::to_string)
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default()
                    })
                    .collect::<BTreeSet<_>>();
                i32::try_from(types.len()).ok()
            }
            Some("triggeringPermanentCounterCount") => {
                stack_object.decisions["triggeringPermanentCounterCount"]
                    .as_i64()
                    .and_then(|value| i32::try_from(value).ok())
            }
            Some("deadPermanentPower") => stack_object.decisions["deadPermanentPower"]
                .as_i64()
                .and_then(|value| i32::try_from(value).ok()),
            Some("countOpponents" | "countOpponentsAttackedThisCombat") => {
                self.numeric_expression(expression, &stack_object.controller)
            }
            // CR 700.5: the devotion of the player the expression names; the
            // total power of the creatures that player controls (`creatures
            // you control have total power N or greater`).
            Some("devotion" | "sumPowers") => {
                let player = self.resolve_player(&expression["player"], stack_object, bindings)?;
                self.numeric_expression(expression, &player)
            }
            Some("sourceCastXValue") => {
                self.source_cast_x_value(&stack_object.card.instance_id, decisions)
            }
            Some("countOpponentsWithPermanent") => {
                let controller = expression
                    .get("player")
                    .and_then(|player| self.resolve_player(player, stack_object, bindings))
                    .unwrap_or_else(|| stack_object.controller.clone());
                Some(
                    self.state
                        .players
                        .iter()
                        .filter(|player| !player.has_lost && player.id != controller)
                        .filter(|player| {
                            player.battlefield.iter().any(|permanent| {
                                self.permanent_matches_effective_filter(
                                    permanent,
                                    &expression["where"],
                                )
                            })
                        })
                        .count() as i32,
                )
            }
            Some("countPlayers") => i32::try_from(
                self.state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost)
                    .count(),
            )
            .ok(),
            Some("minimumHandSize" | "greatestHandSize" | "greatestOpponentHandSize") => {
                self.numeric_expression(expression, &stack_object.controller)
            }
            Some("lifeGainedThisTurn" | "lifeLostThisTurn" | "countPlayerZonesByCardCount") => {
                self.numeric_expression(expression, &stack_object.controller)
            }
            Some("lifeTotal") => {
                let player_id = expression
                    .get("player")
                    .and_then(|player| self.resolve_player(player, stack_object, bindings))
                    .unwrap_or_else(|| stack_object.controller.clone());
                self.numeric_expression(
                    &json!({
                        "kind": "lifeTotal",
                        "player": { "kind": "controller" },
                    }),
                    &player_id,
                )
            }
            Some("countCounters") => {
                let instance_id = match value_kind(&expression["object"]) {
                    Some("self" | "abilitySource") => stack_object.card.instance_id.clone(),
                    _ => self
                        .resolve_target(&expression["object"], stack_object, bindings)
                        .and_then(|target| match target {
                            TargetRef::Permanent { instance_id } => Some(instance_id),
                            _ => None,
                        })?,
                };
                self.permanent_position(&instance_id)
                    .map(|(player_index, card_index)| {
                        let counters =
                            &self.state.players[player_index].battlefield[card_index].counters;
                        expression["counter"].as_str().map_or_else(
                            || counters.values().copied().sum(),
                            |counter| counters.get(counter).copied().unwrap_or(0),
                        )
                    })
                    .or_else(|| {
                        let counters = &stack_object.card.counters;
                        Some(expression["counter"].as_str().map_or_else(
                            || counters.values().copied().sum(),
                            |counter| counters.get(counter).copied().unwrap_or(0),
                        ))
                    })
            }
            Some("countAttachments") => self.numeric_expression_with_source_and_decisions(
                expression,
                &stack_object.controller,
                Some(&stack_object.card),
                decisions,
            ),
            Some("abilitySourceLastKnownPower") => {
                let triggering_source_matches = stack_object.decisions["triggeringPermanentId"]
                    .as_str()
                    == Some(stack_object.card.instance_id.as_str());
                if triggering_source_matches {
                    stack_object.decisions["triggeringPermanentPower"]
                        .as_i64()
                        .and_then(|value| i32::try_from(value).ok())
                } else {
                    self.permanent_position(&stack_object.card.instance_id).map(
                        |(player_index, card_index)| {
                            self.current_power(
                                &self.state.players[player_index].battlefield[card_index],
                            )
                        },
                    )
                }
            }
            Some("powerOf" | "toughnessOf") => match value_kind(&expression["object"]) {
                Some("self" | "abilitySource") => {
                    let live_source = self.permanent_position(&stack_object.card.instance_id).map(
                        |(player_index, card_index)| {
                            &self.state.players[player_index].battlefield[card_index]
                        },
                    );
                    numeric_evaluation::evaluate_source_property(
                        value_kind(expression)?,
                        live_source,
                        stack_object,
                        |source| self.current_power(source),
                        |source| self.current_toughness(source),
                    )
                }
                _ => {
                    let TargetRef::Permanent { instance_id } =
                        self.resolve_target(&expression["object"], stack_object, bindings)?
                    else {
                        return None;
                    };
                    self.permanent_position(&instance_id)
                        .map(|(player_index, card_index)| {
                            let permanent =
                                &self.state.players[player_index].battlefield[card_index];
                            if value_kind(expression) == Some("powerOf") {
                                self.current_power(permanent)
                            } else {
                                self.current_toughness(permanent)
                            }
                        })
                }
            },
            Some("counterCountOf") => {
                let counter = expression["counter"].as_str()?;
                let permanent = match value_kind(&expression["object"]) {
                    Some("self" | "abilitySource") => self
                        .permanent_position(&stack_object.card.instance_id)
                        .map(|(player_index, card_index)| {
                            &self.state.players[player_index].battlefield[card_index]
                        })
                        .or(Some(&stack_object.card)),
                    _ => {
                        let TargetRef::Permanent { instance_id } =
                            self.resolve_target(&expression["object"], stack_object, bindings)?
                        else {
                            return None;
                        };
                        self.permanent_position(&instance_id)
                            .map(|(player_index, card_index)| {
                                &self.state.players[player_index].battlefield[card_index]
                            })
                    }
                }?;
                permanent.counters.get(counter).copied().or(Some(0))
            }
            Some("manaValueOf") => {
                let target = self.resolve_target(&expression["object"], stack_object, bindings)?;
                match target {
                    TargetRef::Permanent { instance_id } => self
                        .permanent_position(&instance_id)
                        .map(|(player_index, card_index)| {
                            mana_value(
                                &self.state.players[player_index].battlefield[card_index]
                                    .definition,
                            )
                        }),
                    TargetRef::Card { instance_id } => self
                        .card_outside_battlefield(&instance_id)
                        .map(|card| mana_value(&card.definition)),
                    TargetRef::StackObject { stack_id } => self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| mana_value(&object.card.definition)),
                    TargetRef::Player { .. } => None,
                }
            }
            Some("boundValue") => expression["id"]
                .as_str()
                .and_then(|id| bindings.get(id))
                .and_then(|binding| match binding {
                    RuntimeBinding::Integer(value) => Some(*value),
                    RuntimeBinding::Objects(objects) => i32::try_from(objects.len()).ok(),
                    _ => None,
                }),
            Some("decisionResult") => expression["decisionId"]
                .as_str()
                .and_then(|id| decisions.get(id))
                .and_then(|value| {
                    value
                        .as_i64()
                        .and_then(|value| i32::try_from(value).ok())
                        .or_else(|| self.deferred_card_characteristic(value))
                }),
            Some("triggeringSpellManaValue") => decisions
                .get("triggeringSpellManaValue")
                .and_then(Value::as_i64)
                .and_then(|value| i32::try_from(value).ok()),
            Some("triggeringSpellManaSpent") => decisions
                .get("triggeringSpellManaSpent")
                .and_then(Value::as_i64)
                .and_then(|value| i32::try_from(value).ok()),
            Some("manaSpentToCastSource") => Some(mana_spent_from_cast_decisions(decisions)),
            Some("manaSpentToCast") => self.runtime_mana_spent_to_cast(expression, stack_object),
            Some("kickCount") => Some(casting_cost::kick_count(
                expression,
                Some(&stack_object.card),
                stack_object_is_spell(stack_object).then_some(&stack_object.decisions),
            )),
            Some("additionalCostPaymentCount") => {
                Some(casting_cost::additional_cost_payment_count(
                    Some(&stack_object.card),
                    stack_object_is_spell(stack_object).then_some(&stack_object.decisions),
                ))
            }
            Some("opponentExtremum") => {
                self.opponent_extremum(expression, &stack_object.controller)
            }
            Some("colorsOfManaSpentToCastSource") => {
                Some(mana_colors_spent_from_cast_decisions(decisions))
            }
            Some("countDecisionCardsMatching") => {
                let decision_id = expression["decisionId"].as_str()?;
                let count = decisions
                    .get(decision_id)?
                    .as_array()?
                    .iter()
                    .filter_map(Value::as_str)
                    .filter_map(|instance_id| self.card_outside_battlefield(instance_id))
                    .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                    .count();
                i32::try_from(count).ok()
            }
            Some("countObjects") => self
                .resolve_runtime_object_ids(
                    &expression["objects"],
                    stack_object,
                    bindings,
                    decisions,
                )
                .and_then(|objects| i32::try_from(objects.len()).ok()),
            Some("maximumManaValue") => self
                .resolve_object_ids(&expression["collection"], bindings, decisions)
                .and_then(|objects| {
                    objects
                        .iter()
                        .filter_map(|instance_id| {
                            self.permanent_position(instance_id)
                                .map(|(player_index, card_index)| {
                                    &self.state.players[player_index].battlefield[card_index]
                                })
                                .or_else(|| self.card_outside_battlefield(instance_id))
                                .or_else(|| {
                                    self.state
                                        .stack
                                        .iter()
                                        .find(|object| object.card.instance_id == *instance_id)
                                        .map(|object| &object.card)
                                })
                                .map(|card| mana_value(&card.definition))
                        })
                        .max()
                }),
            Some("minimum" | "maximum") => {
                let values = expression["operands"]
                    .as_array()?
                    .iter()
                    .map(|operand| {
                        self.runtime_numeric_expression(operand, stack_object, bindings, decisions)
                    })
                    .collect::<Option<Vec<_>>>()?;
                if value_kind(expression) == Some("minimum") {
                    values.into_iter().min()
                } else {
                    values.into_iter().max()
                }
            }
            Some("conditionalValue") => {
                let branch = if self.condition_value(
                    &expression["condition"],
                    &stack_object.controller,
                    decisions,
                ) {
                    &expression["ifTrue"]
                } else {
                    &expression["ifFalse"]
                };
                self.runtime_numeric_expression(branch, stack_object, bindings, decisions)
            }
            _ => None,
        }
    }

    fn materialize_runtime_numeric_expressions(
        &self,
        value: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Value {
        if value_kind(value).is_some()
            && numeric_expression_supported(value)
            && let Some(result) =
                self.runtime_numeric_expression(value, stack_object, bindings, decisions)
        {
            return json!({ "kind": "integer", "value": result });
        }
        match value {
            Value::Array(values) => Value::Array(
                values
                    .iter()
                    .map(|nested| {
                        self.materialize_runtime_numeric_expressions(
                            nested,
                            stack_object,
                            bindings,
                            decisions,
                        )
                    })
                    .collect(),
            ),
            Value::Object(object) => Value::Object(
                object
                    .iter()
                    .map(|(key, nested)| {
                        (
                            key.clone(),
                            self.materialize_runtime_numeric_expressions(
                                nested,
                                stack_object,
                                bindings,
                                decisions,
                            ),
                        )
                    })
                    .collect(),
            ),
            _ => value.clone(),
        }
    }

    fn value_references_transient_runtime_binding(value: &Value) -> bool {
        if matches!(
            value_kind(value),
            Some(
                "boundObjects"
                    | "singleBoundObject"
                    | "boundValue"
                    | "randomOutcomeValue"
                    | "countBoundObjects"
                    | "decisionResult"
                    | "countDecisionCardsMatching"
                    | "triggeringPermanentCounterCount"
                    | "deadPermanentPower"
                    | "countManaSymbolsInTriggeringSpell"
                    | "abilitySourceLastKnownPower"
                    | "triggeringSpellManaValue"
                    | "triggeringSpellManaSpent"
                    | "manaSpentToCastSource"
                    | "colorsOfManaSpentToCastSource"
                    | "sourceCastXValue"
                    | "powerDifferenceOfChosenObjects"
            )
        ) {
            return true;
        }
        match value {
            Value::Array(values) => values
                .iter()
                .any(Self::value_references_transient_runtime_binding),
            Value::Object(values) => values
                .values()
                .any(Self::value_references_transient_runtime_binding),
            _ => false,
        }
    }

    /// Freezes only numeric values backed by transient effect bindings before
    /// a reflexive ability leaves the resolving effect's binding scope. Live
    /// game-state expressions remain in the nested rule and are evaluated by
    /// the intervening-if check both when the trigger is created and resolves.
    fn materialize_reflexive_numeric_expressions(
        &self,
        value: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Value {
        if value_kind(value).is_some()
            && numeric_expression_supported(value)
            && Self::value_references_transient_runtime_binding(value)
            && let Some(result) =
                self.runtime_numeric_expression(value, stack_object, bindings, decisions)
        {
            return json!({ "kind": "integer", "value": result });
        }
        match value {
            Value::Array(values) => Value::Array(
                values
                    .iter()
                    .map(|nested| {
                        self.materialize_reflexive_numeric_expressions(
                            nested,
                            stack_object,
                            bindings,
                            decisions,
                        )
                    })
                    .collect(),
            ),
            Value::Object(object) => Value::Object(
                object
                    .iter()
                    .map(|(key, nested)| {
                        (
                            key.clone(),
                            self.materialize_reflexive_numeric_expressions(
                                nested,
                                stack_object,
                                bindings,
                                decisions,
                            ),
                        )
                    })
                    .collect(),
            ),
            _ => value.clone(),
        }
    }

    fn materialize_runtime_object_bindings(
        &self,
        value: &Value,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Value {
        if value_kind(value) == Some("boundObjects")
            && let Some(binding_id) = value["binding"].as_str()
            && matches!(bindings.get(binding_id), Some(RuntimeBinding::Objects(_)))
        {
            return json!({ "kind": "decisionResult", "decisionId": binding_id });
        }
        match value {
            Value::Array(values) => Value::Array(
                values
                    .iter()
                    .map(|nested| self.materialize_runtime_object_bindings(nested, bindings))
                    .collect(),
            ),
            Value::Object(object) => Value::Object(
                object
                    .iter()
                    .map(|(key, nested)| {
                        (
                            key.clone(),
                            self.materialize_runtime_object_bindings(nested, bindings),
                        )
                    })
                    .collect(),
            ),
            _ => value.clone(),
        }
    }

    fn materialize_runtime_target_bindings(
        &self,
        value: &Value,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Value {
        if value_kind(value) == Some("boundValue")
            && let Some(binding_id) = value["id"].as_str()
            && matches!(bindings.get(binding_id), Some(RuntimeBinding::Target(_)))
        {
            return json!({ "kind": "chosenTarget", "id": binding_id });
        }
        match value {
            Value::Array(values) => Value::Array(
                values
                    .iter()
                    .map(|nested| self.materialize_runtime_target_bindings(nested, bindings))
                    .collect(),
            ),
            Value::Object(object) => Value::Object(
                object
                    .iter()
                    .map(|(key, nested)| {
                        (
                            key.clone(),
                            self.materialize_runtime_target_bindings(nested, bindings),
                        )
                    })
                    .collect(),
            ),
            _ => value.clone(),
        }
    }

    fn resolve_object_ids(
        &self,
        expression: &Value,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<Vec<String>> {
        match value_kind(expression) {
            Some("boundObjects") => expression["binding"]
                .as_str()
                .and_then(|id| bindings.get(id))
                .and_then(|binding| match binding {
                    RuntimeBinding::Objects(objects) => Some(objects.clone()),
                    _ => None,
                }),
            Some("decisionResult") => expression["decisionId"]
                .as_str()
                .and_then(|id| decisions.get(id))
                .and_then(Value::as_array)
                .map(|values| {
                    values
                        .iter()
                        .filter_map(Value::as_str)
                        .map(ToOwned::to_owned)
                        .collect()
                }),
            Some("setDifference") => {
                let left = self.resolve_object_ids(&expression["left"], bindings, decisions)?;
                let right = self
                    .resolve_object_ids(&expression["right"], bindings, decisions)?
                    .into_iter()
                    .collect::<BTreeSet<_>>();
                Some(
                    left.into_iter()
                        .filter(|object| !right.contains(object))
                        .collect(),
                )
            }
            Some("filterObjects") => {
                let mut objects =
                    self.resolve_object_ids(&expression["objects"], bindings, decisions)?;
                objects.retain(|instance_id| {
                    self.card_outside_battlefield(instance_id)
                        .or_else(|| {
                            self.permanent_position(instance_id).map(
                                |(player_index, card_index)| {
                                    &self.state.players[player_index].battlefield[card_index]
                                },
                            )
                        })
                        .is_some_and(|card| {
                            matches_card_filter(&card.definition, &expression["where"])
                        })
                });
                Some(objects)
            }
            _ => None,
        }
    }

    fn runtime_card_filter_matches(
        &self,
        card: &CardDefinition,
        filter: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        self.runtime_object_filter_matches(
            runtime_object_filter::ObjectFilterView::Definition(
                object_predicate::DefinitionView::new(card),
            ),
            filter,
            stack_object,
            bindings,
            decisions,
        )
    }

    /// Historical Option adapter. Checked consumers preserve query errors.
    fn resolve_runtime_object_ids(
        &self,
        expression: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<Vec<String>> {
        self.resolve_runtime_object_ids_checked(expression, stack_object, bindings, decisions)
            .ok()
    }

    pub(super) fn resolve_runtime_object_ids_atom(
        &self,
        expression: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<Vec<String>> {
        match value_kind(expression) {
            Some("opponentsOf") => {
                let player_id =
                    self.resolve_player(&expression["player"], stack_object, bindings)?;
                Some(
                    self.state
                        .players
                        .iter()
                        .filter(|player| !player.has_lost && player.id != player_id)
                        .map(|player| player.id.clone())
                        .collect(),
                )
            }
            Some("self" | "abilitySource") => Some(vec![stack_object.card.instance_id.clone()]),
            // The top N cards of a library or of each library of a player
            // population, top first (CR 401.2): `card_selection`.
            Some("libraryTopCards") => {
                self.library_top_card_ids(expression, stack_object, bindings, decisions)
            }
            Some("graveyardEndCards") => {
                self.graveyard_end_card_ids(expression, stack_object, bindings, decisions)
            }
            Some("attachedObject") if value_kind(&expression["attachment"]) == Some("self") => {
                stack_object
                    .card
                    .attached_to
                    .as_ref()
                    .map(|instance_id| vec![instance_id.clone()])
            }
            Some("chosenTargets" | "chosenObjects") => {
                let decision_id = expression["id"].as_str()?;
                Some(
                    stack_object
                        .targets
                        .iter()
                        .filter(|(target_id, _)| {
                            target_id.as_str() == decision_id
                                || target_id.starts_with(&format!("{decision_id}:"))
                        })
                        .filter_map(|(_, target)| match target {
                            TargetRef::Permanent { instance_id }
                            | TargetRef::Card { instance_id } => Some(instance_id.clone()),
                            TargetRef::StackObject { stack_id } => Some(stack_id.clone()),
                            TargetRef::Player { .. } => None,
                        })
                        .collect(),
                )
            }
            Some("cardsDrawnThisTurn") => {
                let player_id =
                    self.resolve_player(&expression["player"], stack_object, bindings)?;
                let zone_player_id =
                    self.resolve_player(&expression["zone"]["player"], stack_object, bindings)?;
                if player_id != zone_player_id || value_kind(&expression["zone"]) != Some("hand") {
                    return None;
                }
                let player_index = self.player_index(&player_id).ok()?;
                let cards_in_hand = self.state.players[player_index]
                    .hand
                    .iter()
                    .map(|card| card.instance_id.as_str())
                    .collect::<BTreeSet<_>>();
                let mut drawn = Vec::new();
                for instance_id in self
                    .state
                    .events
                    .iter()
                    .filter(|event| {
                        event.turn_number == self.state.turn_number
                            && event.kind == "cardDrawn"
                            && event.player_id.as_deref() == Some(player_id.as_str())
                    })
                    .filter_map(|event| event.card_instance_id.as_ref())
                {
                    if cards_in_hand.contains(instance_id.as_str()) && !drawn.contains(instance_id)
                    {
                        drawn.push(instance_id.clone());
                    }
                }
                Some(drawn)
            }
            Some("triggeringCard") => Some(self.event_card_ids(stack_object)),
            Some("referencedObject") => {
                self.referenced_object_ids(expression, stack_object, bindings, decisions)
            }
            Some("cardsExiledWithSource") => Some(
                self.state
                    .rule_modifiers
                    .iter()
                    .filter(|modifier| {
                        value_kind(modifier) == Some("exiledWithSource")
                            && modifier["sourceCardInstanceId"].as_str()
                                == Some(stack_object.card.instance_id.as_str())
                    })
                    .filter_map(|modifier| modifier["cardInstanceId"].as_str())
                    .filter(|instance_id| self.card_zone_owner_id(instance_id, "exile").is_some())
                    .map(ToOwned::to_owned)
                    .collect(),
            ),
            _ => None,
        }
    }

    fn resolution_selections(objects: &[String], count: usize, maximum: usize) -> Vec<Vec<String>> {
        fn choose(
            objects: &[String],
            start: usize,
            remaining: usize,
            selected: &mut Vec<String>,
            selections: &mut Vec<Vec<String>>,
            maximum: usize,
        ) {
            if remaining == 0 {
                selections.push(selected.clone());
                return;
            }
            if objects.len().saturating_sub(start) < remaining || selections.len() >= maximum {
                return;
            }
            let last_start = objects.len() - remaining;
            for index in start..=last_start {
                selected.push(objects[index].clone());
                choose(
                    objects,
                    index + 1,
                    remaining - 1,
                    selected,
                    selections,
                    maximum,
                );
                selected.pop();
                if selections.len() >= maximum {
                    return;
                }
            }
        }

        if count > objects.len() {
            return Vec::new();
        }
        let mut selections = Vec::new();
        choose(objects, 0, count, &mut Vec::new(), &mut selections, maximum);
        selections
    }

    fn target_selections(
        targets: &[TargetRef],
        count: usize,
        maximum: usize,
    ) -> Vec<Vec<TargetRef>> {
        fn choose(
            targets: &[TargetRef],
            start: usize,
            remaining: usize,
            selected: &mut Vec<TargetRef>,
            selections: &mut Vec<Vec<TargetRef>>,
            maximum: usize,
        ) {
            if remaining == 0 {
                selections.push(selected.clone());
                return;
            }
            if targets.len().saturating_sub(start) < remaining || selections.len() >= maximum {
                return;
            }
            let last_start = targets.len() - remaining;
            for index in start..=last_start {
                selected.push(targets[index].clone());
                choose(
                    targets,
                    index + 1,
                    remaining - 1,
                    selected,
                    selections,
                    maximum,
                );
                selected.pop();
                if selections.len() >= maximum {
                    return;
                }
            }
        }

        if count > targets.len() || maximum == 0 {
            return Vec::new();
        }
        let mut selections = Vec::new();
        choose(targets, 0, count, &mut Vec::new(), &mut selections, maximum);
        selections
    }

    fn resolution_orders(objects: &[String], maximum: usize) -> Vec<Vec<String>> {
        fn permute(
            remaining: &mut Vec<String>,
            selected: &mut Vec<String>,
            orders: &mut Vec<Vec<String>>,
            maximum: usize,
        ) {
            if remaining.is_empty() {
                orders.push(selected.clone());
                return;
            }
            for index in 0..remaining.len() {
                let object = remaining.remove(index);
                selected.push(object.clone());
                permute(remaining, selected, orders, maximum);
                selected.pop();
                remaining.insert(index, object);
                if orders.len() >= maximum {
                    return;
                }
            }
        }

        let mut orders = Vec::new();
        permute(&mut objects.to_vec(), &mut Vec::new(), &mut orders, maximum);
        orders
    }

    fn make_resolution_decision(
        &mut self,
        decision_id: &str,
        player_id: &str,
        source: &StackObject,
        choice: DecisionChoice,
        values: Vec<Vec<String>>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        self.check_quantity_failure()?;
        let Some(first) = values.first() else {
            return Err(EngineError::new(format!(
                "resolution decision {decision_id} has no legal values"
            )));
        };
        let observes_another_players_hand = match &choice {
            DecisionChoice::CardSelection {
                candidate_card_instance_ids,
                ..
            } => self.state.players.iter().any(|player| {
                player.id != player_id
                    && player
                        .hand
                        .iter()
                        .any(|card| candidate_card_instance_ids.contains(&card.instance_id))
            }),
            _ => false,
        };
        let selected = if values.len() == 1 && !observes_another_players_hand {
            first.clone()
        } else {
            let is_card_order = matches!(&choice, DecisionChoice::CardOrder { .. });
            let options = values
                .iter()
                .enumerate()
                .map(|(index, value)| {
                    let card_names = if matches!(&choice, DecisionChoice::OptionSelection { .. }) {
                        value.clone()
                    } else {
                        value
                            .iter()
                            .map(|instance_id| self.card_name_for_instance(instance_id))
                            .collect::<Vec<_>>()
                    };
                    let mut option_decisions = BTreeMap::new();
                    option_decisions.insert(
                        decision_id.to_string(),
                        Value::Array(value.iter().cloned().map(Value::String).collect()),
                    );
                    LegalAction {
                        id: format!("resolve:{}:{decision_id}:{index}", source.id),
                        kind: ActionKind::ChooseResolution,
                        player_id: player_id.to_string(),
                        label: if is_card_order {
                            format!("Order cards: {}", card_names.join(" -> "))
                        } else if card_names.is_empty() {
                            "Choose no cards".to_string()
                        } else {
                            format!("Choose {}", card_names.join(", "))
                        },
                        card_instance_id: Some(source.card.instance_id.clone()),
                        payment_sources: Vec::new(),
                        decisions: option_decisions,
                        targets: BTreeMap::new(),
                        target_order: Vec::new(),
                        attacker_id: None,
                        blocker_id: None,
                    }
                })
                .collect();
            let is_card_choice = matches!(
                &choice,
                DecisionChoice::CardSelection { .. } | DecisionChoice::CardOrder { .. }
            );
            let request = EngineDecisionRequest {
                id: format!("resolution:{}:{decision_id}", source.id),
                kind: DecisionKind::ResolutionChoice,
                player_id: player_id.to_string(),
                source_card: Some(source.card.clone()),
                source_card_instance_id: Some(source.card.instance_id.clone()),
                choice: Some(choice),
                options,
            };
            if is_card_choice {
                if request.options.len() > 1 {
                    self.branching_decision_sequence
                        .set(self.branching_decision_sequence.get().saturating_add(1));
                }
                self.check_quantity_failure()?;
                let selected = provider.choose_card_instance_ids(&self.state, &request)?;
                validate_decision_card_instance_ids(&request, &selected)?;
                selected
            } else {
                let choice = self.choose_action(provider, request)?;
                choice
                    .decisions
                    .get(decision_id)
                    .and_then(Value::as_array)
                    .map(|values| {
                        values
                            .iter()
                            .filter_map(Value::as_str)
                            .map(ToOwned::to_owned)
                            .collect()
                    })
                    .ok_or_else(|| {
                        EngineError::new(format!(
                            "resolution decision {decision_id} returned no value"
                        ))
                    })?
            }
        };

        decisions.insert(
            decision_id.to_string(),
            Value::Array(selected.iter().cloned().map(Value::String).collect()),
        );
        self.record_event(
            "resolutionChoiceMade",
            Some(player_id.to_string()),
            Some(source.card.instance_id.clone()),
            json!({
                "decisionId": decision_id,
                "selected": selected,
                "stackId": source.id,
            }),
        );
        Ok(())
    }

    fn visible_card_name_suggestions(
        &self,
        player_id: &str,
        card_filter: &Value,
        fallback_name: &str,
    ) -> Vec<String> {
        let known_hand_card_ids = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("knownHandCards")
                    && modifier["viewerId"]
                        .as_str()
                        .is_none_or(|viewer_id| viewer_id == player_id)
            })
            .flat_map(|modifier| modifier["cardInstanceIds"].as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .collect::<BTreeSet<_>>();
        let mut names = self
            .state
            .players
            .iter()
            .flat_map(|player| {
                player
                    .battlefield
                    .iter()
                    // CR 708.5: a face-down permanent's front face only for
                    // its controller or a player who looked at it.
                    .filter(|card| {
                        self.face_down_permanent_visible_to(player_id, &card.instance_id)
                    })
                    .chain(&player.graveyard)
                    // CR 406.3: a face-down exiled card only for a viewer
                    // an effect lets look at it.
                    .chain(
                        player
                            .exile
                            .iter()
                            .filter(|card| self.exiled_card_visible_to(player_id, card)),
                    )
                    .chain(&player.command_zone)
                    .chain(player.hand.iter().filter(|card| {
                        player.id == player_id
                            || known_hand_card_ids.contains(card.instance_id.as_str())
                    }))
            })
            .chain(self.state.stack.iter().map(|object| &object.card))
            .filter(|card| matches_card_filter(&card.definition, card_filter))
            .map(|card| card.definition.name.clone())
            .collect::<BTreeSet<_>>();
        if !fallback_name.trim().is_empty() {
            names.insert(fallback_name.to_string());
        }
        names.into_iter().collect()
    }

    fn make_card_name_decision(
        &mut self,
        decision_id: &str,
        player_id: &str,
        source: &StackObject,
        card_filter: &Value,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<String, EngineError> {
        let suggestions = self.visible_card_name_suggestions(
            player_id,
            card_filter,
            &source.card.definition.name,
        );
        let options = suggestions
            .iter()
            .enumerate()
            .map(|(index, name)| LegalAction {
                id: format!("resolve:{}:{decision_id}:name:{index}", source.id),
                kind: ActionKind::ChooseResolution,
                player_id: player_id.to_string(),
                label: format!("Choose {name}"),
                card_instance_id: Some(source.card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    decision_id.to_string(),
                    Value::Array(vec![Value::String(name.clone())]),
                )]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let request = EngineDecisionRequest {
            id: format!("resolution:{}:{decision_id}", source.id),
            kind: DecisionKind::ResolutionChoice,
            player_id: player_id.to_string(),
            source_card: Some(source.card.clone()),
            source_card_instance_id: Some(source.card.instance_id.clone()),
            choice: Some(DecisionChoice::CardNameSelection {
                decision_id: decision_id.to_string(),
                suggestions,
                prompt: "Choose a card name.".to_string(),
            }),
            options,
        };
        self.check_quantity_failure()?;
        let selected = provider.choose_card_name(&self.state, &request)?;
        let selected = selected.trim();
        if selected.is_empty()
            || selected.chars().count() > 256
            || selected.chars().any(char::is_control)
        {
            return Err(EngineError::new(
                "card name must contain 1 to 256 printable characters",
            ));
        }
        let selected = selected.to_string();
        decisions.insert(
            decision_id.to_string(),
            Value::Array(vec![Value::String(selected.clone())]),
        );
        self.record_event(
            "resolutionChoiceMade",
            Some(player_id.to_string()),
            Some(source.card.instance_id.clone()),
            json!({
                "decisionId": decision_id,
                "selected": [selected.clone()],
                "stackId": source.id,
            }),
        );
        Ok(selected)
    }

    fn choose_resolution_target(
        &mut self,
        decision_id: &str,
        candidates: &Value,
        source: &StackObject,
        optional: bool,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Option<TargetRef>, EngineError> {
        let mut targets = self
            .target_candidates(&source.controller, candidates)
            .unwrap_or_default();
        if candidates["excludeSource"].as_bool().unwrap_or(false) {
            targets.retain(|target| {
                !matches!(
                    target,
                    TargetRef::Permanent { instance_id }
                        if instance_id == &source.card.instance_id
                )
            });
        }
        let mut options = Vec::new();
        if optional {
            options.push(LegalAction {
                id: format!("resolve:{}:{decision_id}:decline", source.id),
                kind: ActionKind::ChooseResolution,
                player_id: source.controller.clone(),
                label: "Choose no target".to_string(),
                card_instance_id: Some(source.card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::new(),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            });
        }
        options.extend(targets.into_iter().enumerate().map(|(index, target)| {
            let label = match &target {
                TargetRef::Player { player_id } => player_id.clone(),
                TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id } => {
                    self.card_name_for_instance(instance_id)
                }
                TargetRef::StackObject { stack_id } => self
                    .state
                    .stack
                    .iter()
                    .find(|object| object.id == *stack_id)
                    .map(|object| object.card.definition.name.clone())
                    .unwrap_or_else(|| stack_id.clone()),
            };
            LegalAction {
                id: format!("resolve:{}:{decision_id}:{index}", source.id),
                kind: ActionKind::ChooseResolution,
                player_id: source.controller.clone(),
                label: format!("Choose {label}"),
                card_instance_id: Some(source.card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::new(),
                targets: BTreeMap::from([(decision_id.to_string(), target)]),
                target_order: vec![decision_id.to_string()],
                attacker_id: None,
                blocker_id: None,
            }
        }));
        if options.is_empty() {
            return Ok(None);
        }
        if options.len() == 1 {
            return Ok(options[0].targets.get(decision_id).cloned());
        }
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                id: format!("resolution:{}:{decision_id}", source.id),
                kind: DecisionKind::ResolutionChoice,
                player_id: source.controller.clone(),
                source_card: Some(source.card.clone()),
                source_card_instance_id: Some(source.card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        Ok(choice.targets.get(decision_id).cloned())
    }

    fn take_card_from_player_zones(
        player: &mut EnginePlayer,
        instance_id: &str,
    ) -> Option<CardInstance> {
        for zone in [
            &mut player.library,
            &mut player.hand,
            &mut player.graveyard,
            &mut player.exile,
            &mut player.sideboard,
            &mut player.command_zone,
        ] {
            if let Some(index) = zone.iter().position(|card| card.instance_id == instance_id) {
                let mut card = zone.remove(index);
                Self::clear_tracked_zone_identity(&mut card);
                return Some(card);
            }
        }
        None
    }

    fn take_card_from_player_named_zone(
        player: &mut EnginePlayer,
        zone_name: &str,
        instance_id: &str,
    ) -> Option<CardInstance> {
        let zone = match zone_name {
            "library" => &mut player.library,
            "hand" => &mut player.hand,
            "graveyard" => &mut player.graveyard,
            "exile" => &mut player.exile,
            _ => return None,
        };
        let index = zone
            .iter()
            .position(|card| card.instance_id == instance_id)?;
        let mut card = zone.remove(index);
        Self::clear_tracked_zone_identity(&mut card);
        Some(card)
    }

    fn move_card_to_exile(
        &mut self,
        instance_id: &str,
        from_zone: &str,
        from_player_id: &str,
        reason: &str,
    ) -> Result<bool, EngineError> {
        let from_player_index = self.player_index(from_player_id)?;
        let source_zone = match from_zone {
            "graveyard" => &mut self.state.players[from_player_index].graveyard,
            "hand" => &mut self.state.players[from_player_index].hand,
            _ => return Ok(false),
        };
        let Some(card_index) = source_zone
            .iter()
            .position(|card| card.instance_id == instance_id)
        else {
            return Ok(false);
        };
        let mut card =
            self.take_zone_card_for_movement(from_player_index, from_zone, card_index)?;
        let owner_id = card.owner.clone();
        let owner_index = self.player_index(&owner_id)?;
        card_zone_transition::reset_owned_movement_card(&mut card)?;
        card.controller = owner_id.clone();
        card.flags.insert("faceDown".to_string(), false);
        self.put_owned_card_into_exile(owner_index, card)?;
        self.record_event(
            "cardExiled",
            Some(from_player_id.to_string()),
            Some(instance_id.to_string()),
            json!({ "from": from_zone, "reason": reason }),
        );
        if from_zone == "graveyard" {
            self.enqueue_cards_left_graveyard_triggers(from_player_id, &[instance_id.to_string()]);
        }
        Ok(true)
    }

    fn execute_effects(
        &mut self,
        effects: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        self.check_quantity_failure()?;
        let Some(effects) = effects.as_array() else {
            return Ok(());
        };
        self.drain_linked_exile_returns(provider)?;
        for (index, effect) in effects.iter().enumerate() {
            self.check_quantity_failure()?;
            let event_count_before = self.state.events.len();
            let libraries_before = self
                .state
                .players
                .iter()
                .map(|player| {
                    (
                        player.id.clone(),
                        player
                            .library
                            .iter()
                            .map(|card| card.instance_id.clone())
                            .collect::<Vec<_>>(),
                    )
                })
                .collect::<Vec<_>>();
            let graveyards_before = if effect_domains::movement_is_owned_by_child_frames(effect) {
                Vec::new()
            } else {
                self.state
                    .players
                    .iter()
                    .map(|player| {
                        (
                            player.id.clone(),
                            player
                                .graveyard
                                .iter()
                                .map(|card| card.instance_id.clone())
                                .collect::<BTreeSet<_>>(),
                        )
                    })
                    .collect::<Vec<_>>()
            };
            self.execute_effect(
                effect,
                effects.get(index + 1),
                stack_object,
                bindings,
                decisions,
                provider,
            )?;
            self.check_quantity_failure()?;
            self.drain_linked_exile_returns(provider)?;
            for (player_id, before) in libraries_before {
                let changed = self
                    .player_index(&player_id)
                    .ok()
                    .is_none_or(|player_index| {
                        self.state.players[player_index]
                            .library
                            .iter()
                            .map(|card| card.instance_id.as_str())
                            .ne(before.iter().map(String::as_str))
                    });
                if changed {
                    self.forget_known_library_cards(&player_id);
                }
            }
            for (player_id, before) in graveyards_before {
                let after = self
                    .player_index(&player_id)
                    .ok()
                    .map(|player_index| {
                        self.state.players[player_index]
                            .graveyard
                            .iter()
                            .map(|card| card.instance_id.clone())
                            .collect::<BTreeSet<_>>()
                    })
                    .unwrap_or_default();
                let left = before.difference(&after).cloned().collect::<Vec<_>>();
                self.enqueue_cards_left_graveyard_triggers(&player_id, &left);
                let already_reported = self.state.events[event_count_before..]
                    .iter()
                    .filter(|event| {
                        event.kind == "cardsEnteredGraveyard"
                            && event.player_id.as_deref() == Some(player_id.as_str())
                    })
                    .flat_map(|event| event.detail["cardIds"].as_array().into_iter().flatten())
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect::<BTreeSet<_>>();
                let entered_ids = after
                    .difference(&before)
                    .filter(|instance_id| !already_reported.contains(*instance_id))
                    .cloned()
                    .collect::<BTreeSet<_>>();
                let entered = self
                    .player_index(&player_id)
                    .ok()
                    .map(|player_index| {
                        self.state.players[player_index]
                            .graveyard
                            .iter()
                            .filter(|card| entered_ids.contains(&card.instance_id))
                            .cloned()
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                self.enqueue_cards_entered_graveyard_triggers(&player_id, &entered);
            }
            if self.state.outcome.is_some() {
                break;
            }
        }
        Ok(())
    }

    fn resolution_choice_prompt(
        decision_id: &str,
        next_effect: Option<&Value>,
        is_card_order: bool,
    ) -> String {
        let Some(next_effect) =
            next_effect.filter(|effect| value_kind(effect) == Some("moveCards"))
        else {
            return if is_card_order {
                "Order the remaining cards for this effect.".to_string()
            } else {
                "Choose cards for this effect.".to_string()
            };
        };
        let uses_decision = next_effect["cards"]["decisionId"].as_str() == Some(decision_id)
            || next_effect["order"]["decisionId"].as_str() == Some(decision_id);
        if !uses_decision {
            return if is_card_order {
                "Order the remaining cards for this effect.".to_string()
            } else {
                "Choose cards for this effect.".to_string()
            };
        }

        match (
            value_kind(&next_effect["to"]),
            next_effect["to"]["position"].as_str(),
        ) {
            (Some("library"), Some("bottom")) if is_card_order => {
                "Order the remaining cards for the bottom of the library, bottommost first."
                    .to_string()
            }
            (Some("library"), Some("top")) if is_card_order => {
                "Order the cards for the top of the library, topmost first.".to_string()
            }
            (Some("hand"), _) => "Choose cards to put into hand.".to_string(),
            (Some("battlefield"), _) => "Choose cards to put onto the battlefield.".to_string(),
            (Some("graveyard"), _) => "Choose cards to put into the graveyard.".to_string(),
            (Some("exile"), _) => "Choose cards to exile.".to_string(),
            _ if is_card_order => "Order the remaining cards for this effect.".to_string(),
            _ => "Choose cards for this effect.".to_string(),
        }
    }

    fn exile_from_top_until(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
    ) -> Result<(), EngineError> {
        let player_ids = if value_kind(&effect["zone"]["player"]) == Some("opponentsOf") {
            self.state
                .players
                .iter()
                .filter(|player| !player.has_lost && player.id != stack_object.controller)
                .map(|player| player.id.clone())
                .collect::<Vec<_>>()
        } else {
            let Some(player_id) =
                self.resolve_player(&effect["zone"]["player"], stack_object, bindings)
            else {
                return Ok(());
            };
            vec![player_id]
        };
        let threshold = integer_value(&effect["stopWhen"]["right"]).map(|value| value.max(0));
        let stop_where = effect.get("stopWhere");
        let mut exiled_ids = Vec::new();
        let mut stopping_card_id = None;
        for player_id in player_ids {
            let player_index = self.player_index(&player_id)?;
            let mut total_mana_value = 0;
            let mut player_exiled_ids = Vec::new();
            loop {
                if threshold.is_some_and(|threshold| total_mana_value >= threshold) {
                    break;
                }
                let Some(card_index) = self.state.players[player_index]
                    .library
                    .len()
                    .checked_sub(1)
                else {
                    break;
                };
                let card = self.take_zone_card_for_movement(player_index, "library", card_index)?;
                total_mana_value += mana_value(&card.definition);
                let stops = stop_where.is_some_and(|where_filter| {
                    matches_card_filter(&card.definition, where_filter)
                });
                if stops {
                    stopping_card_id = Some(card.instance_id.clone());
                }
                player_exiled_ids.push(card.instance_id.clone());
                exiled_ids.push(card.instance_id.clone());
                self.put_owned_card_into_exile(player_index, card)?;
                if stops {
                    break;
                }
            }
            self.record_event(
                "cardsExiledFromTop",
                Some(player_id),
                Some(stack_object.card.instance_id.clone()),
                json!({
                    "cardIds": player_exiled_ids,
                    "count": player_exiled_ids.len(),
                    "totalManaValue": total_mana_value,
                }),
            );
        }
        if let Some(binding_id) = effect["bind"].as_str() {
            bindings.insert(
                binding_id.to_string(),
                RuntimeBinding::Objects(exiled_ids.clone()),
            );
        }
        if let Some(binding_id) = effect["stopCardBind"].as_str() {
            bindings.insert(
                binding_id.to_string(),
                RuntimeBinding::Objects(stopping_card_id.into_iter().collect()),
            );
        }
        Ok(())
    }

    fn remove_ephemeral_copy_from_exile(
        &mut self,
        player_index: usize,
        copy_id: &str,
        source_id: &str,
    ) {
        let Some(card_index) = self.state.players[player_index]
            .exile
            .iter()
            .position(|card| card.instance_id == copy_id)
        else {
            return;
        };
        self.state.players[player_index].exile.remove(card_index);
        self.record_event(
            "spellCopyCeasedToExist",
            Some(self.state.players[player_index].id.clone()),
            Some(copy_id.to_string()),
            json!({ "sourceCardInstanceId": source_id, "zone": "exile" }),
        );
    }

    fn cast_paradigm_copy(
        &mut self,
        stack_object: &StackObject,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let player_index = self.player_index(&stack_object.controller)?;
        self.copy_sequence += 1;
        let copy_id = format!(
            "copy:paradigm:{}:{}",
            stack_object.controller, self.copy_sequence
        );
        let mut flags = BTreeMap::new();
        flags.insert("isSpellCopy".to_string(), true);
        let mut copy = CardInstance {
            instance_id: copy_id.clone(),
            definition: stack_object.card.definition.clone(),
            printed_definition: None,
            owner: stack_object.controller.clone(),
            controller: stack_object.controller.clone(),
            tapped: false,
            summoning_sick: false,
            damage_marked: 0,
            power_modifier: 0,
            toughness_modifier: 0,
            counters: BTreeMap::new(),
            flags,
            battle_protector: None,
            attached_to: None,
        };
        self.admit_new_card_carrier(&mut copy)?;
        self.state.players[player_index].exile.push(copy.clone());
        self.record_event(
            "paradigmCopyCreated",
            Some(stack_object.controller.clone()),
            Some(copy_id.clone()),
            json!({
                "sourceCardInstanceId": stack_object.card.instance_id,
                "zone": "exile",
            }),
        );

        let mut options = self.cast_without_paying_actions(
            player_index,
            std::slice::from_ref(&copy),
            "paradigm",
        )?;
        if options.is_empty() {
            self.remove_ephemeral_copy_from_exile(
                player_index,
                &copy_id,
                &stack_object.card.instance_id,
            );
            return Ok(());
        }
        options.push(LegalAction {
            id: format!("declineParadigm:{copy_id}"),
            kind: ActionKind::ChooseResolution,
            player_id: stack_object.controller.clone(),
            label: "Do not cast the paradigm copy".to_string(),
            card_instance_id: None,
            payment_sources: Vec::new(),
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
            target_order: Vec::new(),
            attacker_id: None,
            blocker_id: None,
        });
        let action = self.choose_action(
            provider,
            EngineDecisionRequest {
                id: format!("paradigmCast:{}", stack_object.id),
                kind: DecisionKind::ResolutionChoice,
                player_id: stack_object.controller.clone(),
                source_card: Some(stack_object.card.clone()),
                source_card_instance_id: Some(stack_object.card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        if action.kind == ActionKind::CastSpell {
            self.apply_priority_action(&action, provider)?;
        } else if action.kind == ActionKind::ChooseResolution {
            self.remove_ephemeral_copy_from_exile(
                player_index,
                &copy_id,
                &stack_object.card.instance_id,
            );
        } else {
            return Err(EngineError::new(
                "paradigm decision returned an invalid action",
            ));
        }
        Ok(())
    }

    fn optional_action_is_available(
        &self,
        action: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> bool {
        match value_kind(action) {
            Some("exileAbilitySourceFromGraveyard") => self
                .state
                .players
                .iter()
                .flat_map(|player| player.graveyard.iter())
                .any(|card| card.instance_id == stack_object.card.instance_id),
            Some("exileCards") => {
                let Some(count) =
                    integer_value(&action["count"]).and_then(|count| usize::try_from(count).ok())
                else {
                    return false;
                };
                let Some(player_id) =
                    self.resolve_player(&action["from"]["player"], stack_object, bindings)
                else {
                    return false;
                };
                self.player_index(&player_id)
                    .ok()
                    .is_some_and(|player_index| {
                        self.state.players[player_index].graveyard.len() >= count
                    })
            }
            Some("discardCards") => {
                let Some(count) = self
                    .runtime_numeric_expression(
                        &action["count"],
                        stack_object,
                        bindings,
                        &BTreeMap::new(),
                    )
                    .and_then(|count| usize::try_from(count.max(0)).ok())
                else {
                    return false;
                };
                let Some(player_id) =
                    self.resolve_player(&action["player"], stack_object, bindings)
                else {
                    return false;
                };
                self.player_index(&player_id)
                    .ok()
                    .is_some_and(|player_index| {
                        self.state.players[player_index].hand.len() >= count
                    })
            }
            Some("sacrificePermanents") => {
                let Some(count) = card_selection::literal_selection_minimum(action) else {
                    return false;
                };
                let Some(player_id) =
                    self.resolve_player(&action["player"], stack_object, bindings)
                else {
                    return false;
                };
                self.player_index(&player_id)
                    .ok()
                    .is_some_and(|player_index| {
                        self.state.players[player_index]
                            .battlefield
                            .iter()
                            .filter(|card| {
                                !action["excludeSource"].as_bool().unwrap_or(false)
                                    || card.instance_id != stack_object.card.instance_id
                            })
                            .filter(|card| self.permanent_state_matches(card, &action["where"]))
                            .count()
                            >= count
                    })
            }
            _ => true,
        }
    }

    fn execute_optional_action(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        // CR 608.2d: an impossible option can't be chosen, so the instruction
        // is not performed and only an `If you don't` outcome follows.
        // A once-each-turn instruction already performed this turn is spent.
        if !self.optional_action_is_available(&effect["action"], stack_object, bindings)
            || self.once_per_turn_spent(effect, stack_object)
        {
            self.record_event(
                "optionalActionUnavailable",
                Some(stack_object.controller.clone()),
                Some(stack_object.card.instance_id.clone()),
                json!({ "action": effect["action"], "stackId": stack_object.id }),
            );
            if let Some(declined) = effect.get("onDeclined") {
                self.execute_effects(declined, stack_object, bindings, decisions, provider)?;
            }
            return Ok(());
        }
        let Some(player_id) = self.resolve_player(&effect["player"], stack_object, bindings) else {
            return Ok(());
        };
        let decision_id = format!(
            "optionalAction:{}:{}",
            stack_object.id,
            self.state.events.len()
        );
        let choice_key = "performOptionalAction".to_string();
        let options = [
            (false, "Decline the optional action".to_string()),
            (
                true,
                match value_kind(&effect["action"]) {
                    Some("exileCards") => format!(
                        "Exile {} cards from your graveyard",
                        integer_value(&effect["action"]["count"]).unwrap_or(0)
                    ),
                    _ => "Perform the optional action".to_string(),
                },
            ),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, (perform, label))| LegalAction {
            id: format!("{decision_id}:{index}"),
            kind: ActionKind::ChooseResolution,
            player_id: player_id.clone(),
            label,
            card_instance_id: Some(stack_object.card.instance_id.clone()),
            payment_sources: Vec::new(),
            decisions: BTreeMap::from([(choice_key.clone(), Value::Bool(perform))]),
            targets: BTreeMap::new(),
            target_order: Vec::new(),
            attacker_id: None,
            blocker_id: None,
        })
        .collect();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                id: decision_id,
                kind: DecisionKind::ResolutionChoice,
                player_id: player_id.clone(),
                source_card: Some(stack_object.card.clone()),
                source_card_instance_id: Some(stack_object.card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        let chosen = choice
            .decisions
            .get(&choice_key)
            .and_then(Value::as_bool)
            .unwrap_or(false);
        decisions.insert(choice_key, Value::Bool(chosen));
        // CR 608.2c, 603.12: the outcome follows whether the instruction was
        // actually performed, measured by its prepared witness.
        let performed = chosen
            && self.run_measured_instruction(
                effect,
                stack_object,
                bindings,
                decisions,
                provider,
            )?;
        if performed {
            self.record_once_per_turn(effect, stack_object);
            self.execute_effects(
                &effect["onPerformed"],
                stack_object,
                bindings,
                decisions,
                provider,
            )?;
        } else if let Some(declined) = effect.get("onDeclined") {
            self.execute_effects(declined, stack_object, bindings, decisions, provider)?;
        }
        self.record_event(
            "optionalActionChosen",
            Some(player_id),
            Some(stack_object.card.instance_id.clone()),
            json!({ "chosen": chosen, "performed": performed, "stackId": stack_object.id }),
        );
        Ok(())
    }

    fn exile_cards_from_graveyard(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let count = integer_value(&effect["count"])
            .and_then(|count| usize::try_from(count).ok())
            .ok_or_else(|| EngineError::new("exile-cards effect has an invalid count"))?;
        let player_id = self
            .resolve_player(&effect["from"]["player"], stack_object, bindings)
            .ok_or_else(|| EngineError::new("exile-cards effect has no player"))?;
        let player_index = self.player_index(&player_id)?;
        let candidates = self.state.players[player_index]
            .graveyard
            .iter()
            .map(|card| card.instance_id.clone())
            .collect::<Vec<_>>();
        let decision_id = format!("exileCards:{}:{}", stack_object.id, self.state.events.len());
        let values = Self::resolution_selections(&candidates, count, 128);
        self.make_resolution_decision(
            &decision_id,
            &player_id,
            stack_object,
            DecisionChoice::CardSelection {
                decision_id: decision_id.clone(),
                candidate_card_instance_ids: candidates,
                minimum: count,
                maximum: count,
                prompt: format!("Choose exactly {count} cards to exile."),
            },
            values,
            decisions,
            provider,
        )?;
        let selected = decisions
            .get(&decision_id)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect::<Vec<_>>();
        let mut exiled = Vec::new();
        for instance_id in &selected {
            let Some(card_index) = self.state.players[player_index]
                .graveyard
                .iter()
                .position(|card| card.instance_id == *instance_id)
            else {
                return Err(EngineError::new(
                    "chosen exile card is no longer in the graveyard",
                ));
            };
            exiled.push(self.take_zone_card_for_movement(player_index, "graveyard", card_index)?);
        }
        for card in exiled {
            self.put_owned_card_into_exile(player_index, card)?;
        }
        self.record_event(
            "cardsExiled",
            Some(player_id),
            Some(stack_object.card.instance_id.clone()),
            json!({
                "cardIds": selected,
                "count": selected.len(),
                "from": "graveyard",
                "stackId": stack_object.id,
            }),
        );
        Ok(())
    }

    fn execute_effect(
        &mut self,
        effect: &Value,
        next_effect: Option<&Value>,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let materialized = self.materialize_resolution_choices(effect, decisions);
        let effect = materialized.as_ref();
        let bound_lki = self.bound_object_lki_snapshot(effect);
        // One instruction is one simultaneous event (CR 603.2c).
        let scope = self.begin_event_batch();
        let result = self.execute_effect_in_batch(
            effect,
            next_effect,
            stack_object,
            bindings,
            decisions,
            provider,
        );
        self.end_event_batch(scope);
        self.record_bound_object_lki(effect, bound_lki, bindings, decisions);
        result
    }

    fn execute_effect_in_batch(
        &mut self,
        effect: &Value,
        next_effect: Option<&Value>,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        if self.execute_performed_effect(
            effect,
            next_effect,
            stack_object,
            bindings,
            decisions,
            provider,
        )? {
            return Ok(());
        }
        if self.execute_player_iteration(effect, stack_object, bindings, decisions, provider)? {
            return Ok(());
        }
        if self.execute_program_iteration(effect, stack_object, bindings, decisions, provider)? {
            return Ok(());
        }
        if self.execute_offered_action(effect, stack_object, bindings, decisions, provider)? {
            return Ok(());
        }
        if self.execute_myriad_effect(effect, stack_object, decisions, provider)? {
            return Ok(());
        }
        if self.execute_random_outcome_effect(
            effect,
            stack_object,
            bindings,
            decisions,
            provider,
        )? {
            return Ok(());
        }
        if self.execute_ascend_effect(effect, stack_object, bindings)? {
            return Ok(());
        }
        if self.execute_ability_signal_effect(effect, stack_object, bindings)? {
            return Ok(());
        }
        if self.execute_direct_life_effect(effect, stack_object, bindings, decisions)? {
            return Ok(());
        }
        if self.execute_explicit_object_sacrifice(effect, stack_object, bindings, decisions)? {
            return Ok(());
        }
        if self.execute_created_rule_effect(effect, stack_object, bindings)? {
            return Ok(());
        }
        if self.execute_zone_change_effect(effect, stack_object, bindings, decisions, provider)? {
            return Ok(());
        }

        if self.execute_effect_domain(
            effect,
            next_effect,
            stack_object,
            bindings,
            decisions,
            provider,
        )? {
            return Ok(());
        }
        Err(EngineError::new(format!(
            "unsupported effect reached execution: {}",
            value_kind(effect).unwrap_or("missingKind")
        )))
    }

    fn deal_damage(
        &mut self,
        target: TargetRef,
        amount: i32,
        source: &str,
    ) -> Result<(), EngineError> {
        self.deal_damage_amount(target, amount, source).map(|_| ())
    }

    fn deal_damage_amount(
        &mut self,
        target: TargetRef,
        amount: i32,
        source: &str,
    ) -> Result<i32, EngineError> {
        self.deal_damage_amount_with_kind(target, amount, source, false)
    }

    fn replace_leaving_battlefield_with_exile(
        &mut self,
        instance_id: &str,
        intended_destination: &str,
    ) -> Result<bool, EngineError> {
        let replaces = self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("exileIfLeavesBattlefield")
                && modifier["cardInstanceId"].as_str() == Some(instance_id)
        });
        if !replaces {
            return Ok(false);
        }
        self.exile_permanent(instance_id)?;
        self.record_event(
            "zoneChangeReplacedByExile",
            None,
            Some(instance_id.to_string()),
            json!({ "intendedDestination": intended_destination }),
        );
        Ok(true)
    }

    fn move_permanent_to_graveyard_internal(
        &mut self,
        instance_id: &str,
        reason: &str,
    ) -> Result<(), EngineError> {
        if self.permanent_position(instance_id).is_none() {
            return Ok(());
        }
        let trigger_sources = self.capture_death_trigger_source_snapshot();
        self.move_permanent_to_graveyard_internal_with_death_sources(
            instance_id,
            reason,
            &trigger_sources,
        )
    }

    fn move_permanent_to_graveyard_internal_with_death_sources(
        &mut self,
        instance_id: &str,
        reason: &str,
        trigger_sources: &death_trigger_batch::DeathTriggerSourceSnapshot,
    ) -> Result<(), EngineError> {
        if self.permanent_position(instance_id).is_none() {
            return Ok(());
        }
        if reason == "destroyed" {
            let umbra_armor = self
                .state
                .players
                .iter()
                .flat_map(|player| player.battlefield.iter())
                .find(|attachment| {
                    attachment.attached_to.as_deref() == Some(instance_id)
                        && self.permanent_has_keyword(attachment, "umbraArmor")
                })
                .map(|attachment| attachment.instance_id.clone());
            if let Some(umbra_armor) = umbra_armor {
                if let Some((player_index, card_index)) = self.permanent_position(instance_id) {
                    self.state.players[player_index].battlefield[card_index].damage_marked = 0;
                }
                self.move_permanent_to_graveyard(&umbra_armor, "destroyed")?;
                self.record_event(
                    "destructionReplacedByUmbraArmor",
                    None,
                    Some(instance_id.to_string()),
                    json!({ "auraInstanceId": umbra_armor }),
                );
                return Ok(());
            }
        }
        let opponent_death_replacement = self
            .permanent_position(instance_id)
            .map(|(player_index, card_index)| {
                self.state.players[player_index].battlefield[card_index].clone()
            })
            .and_then(|permanent| {
                self.battlefield_static_modifiers()
                    .into_iter()
                    .find(|(source, modifier)| {
                        value_kind(modifier) == Some("exileOpponentCreatureInsteadOfDying")
                            && source.controller != permanent.controller
                            && modifier.get("where").map_or_else(
                                || self.permanent_is_creature(&permanent),
                                |where_filter| {
                                    self.permanent_matches_effective_filter(
                                        &permanent,
                                        where_filter,
                                    )
                                },
                            )
                    })
            });
        if let Some((replacement_source, replacement)) = opponent_death_replacement {
            self.record_event(
                "deathReplacedWithExile",
                None,
                Some(instance_id.to_string()),
                json!({ "reason": reason }),
            );
            self.exile_permanent(instance_id)?;
            if replacement.get("onReplaced").is_some() {
                self.put_triggered_ability_on_stack_with_origin(
                    &replacement_source,
                    replacement["onReplaced"].clone(),
                    BTreeMap::new(),
                    trigger_multiplicity::TriggerOrigin::Unproven,
                );
                self.check_quantity_failure()?;
            }
            return Ok(());
        }
        if matches!(reason, "destroyed" | "lethalDamage") {
            if self.regeneration_shield_available(instance_id) {
                self.consume_regeneration_shield(instance_id, reason);
                return Ok(());
            }
        }
        if reason == "destroyed"
            && self
                .permanent_position(instance_id)
                .is_some_and(|(player_index, card_index)| {
                    self.permanent_has_keyword(
                        &self.state.players[player_index].battlefield[card_index],
                        "indestructible",
                    )
                })
        {
            return Ok(());
        }
        if reason == "destroyed"
            && self.remove_counters_from_permanent(instance_id, "shield", 1, "wouldBeDestroyed")
                == 1
        {
            self.record_event(
                "destructionPrevented",
                None,
                Some(instance_id.to_string()),
                json!({ "reason": "shieldCounter" }),
            );
            return Ok(());
        }
        if self.replace_leaving_battlefield_with_exile(instance_id, "graveyard")? {
            return Ok(());
        }
        if let Some(modifier_index) = self.state.rule_modifiers.iter().position(|modifier| {
            (value_kind(modifier) == Some("exileIfWouldDie")
                && modifier["cardInstanceId"].as_str() == Some(instance_id))
                || (value_kind(modifier) == Some("exileIfDiesThisTurn")
                    && modifier["instanceId"].as_str() == Some(instance_id)
                    && modifier["expiresAfterTurn"].as_u64()
                        == Some(u64::from(self.state.turn_number)))
        }) {
            self.state.rule_modifiers.remove(modifier_index);
            self.exile_permanent(instance_id)?;
            self.record_event(
                "deathReplacedByExile",
                None,
                Some(instance_id.to_string()),
                json!({ "reason": reason }),
            );
            return Ok(());
        }
        let died = self.commit_permanent_graveyard_move_with_sources(
            instance_id,
            reason,
            destruction_batch::FrozenGraveyardDestination::EvaluateLive,
            Some(trigger_sources.sources()),
        )?;
        if let Some(died) = died.as_ref() {
            self.publish_committed_death_triggers(died, reason, trigger_sources);
        }
        Ok(())
    }

    fn destroy_permanent_from_stack(
        &mut self,
        instance_id: &str,
        stack_object: &StackObject,
    ) -> Result<(), EngineError> {
        let destroyed = self
            .permanent_position(instance_id)
            .map(|(player_index, card_index)| {
                self.state.players[player_index].battlefield[card_index].clone()
            });
        self.move_permanent_to_graveyard(instance_id, "destroyed")?;
        let Some(destroyed) = destroyed else {
            return Ok(());
        };
        if self.permanent_position(instance_id).is_some() {
            return Ok(());
        }
        self.record_event(
            "permanentDestroyed",
            Some(stack_object.controller.clone()),
            Some(instance_id.to_string()),
            json!({ "destroyedControllerId": destroyed.controller }),
        );
        if destroyed.controller == stack_object.controller {
            return Ok(());
        }
        let sources = self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|source| source.controller == destroyed.controller)
            .flat_map(|source| {
                source
                    .definition
                    .printed_rules()
                    .iter()
                    .filter(|rule| {
                        triggered_rule_supported(rule)
                            && value_kind(&rule["event"])
                                == Some("opponentDestroyedControlledPermanent")
                            && matches_card_filter(&destroyed.definition, &rule["event"]["where"])
                    })
                    .cloned()
                    .map(|rule| (source.clone(), rule))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        for (source, rule) in sources {
            self.put_triggered_ability_on_stack_with_decisions(
                &source,
                rule,
                BTreeMap::from([(
                    "triggeringPlayerId".to_string(),
                    Value::String(stack_object.controller.clone()),
                )]),
            );
            self.check_quantity_failure()?;
        }
        Ok(())
    }

    fn return_earthbent_card(
        &mut self,
        instance_id: &str,
        source_zone: &str,
    ) -> Result<(), EngineError> {
        let found = self
            .prepare_card_movement_source(instance_id, None)?
            .filter(|source| source.zone.name() == source_zone)
            .map(|source| self.take_prepared_movement_card(source))
            .transpose()?;
        let Some(mut card) = found else {
            return Ok(());
        };
        card_zone_transition::reset_owned_movement_card(&mut card)?;
        let owner_index = self.player_index(&card.owner)?;
        card.controller = card.owner.clone();
        card.tapped = true;
        card.summoning_sick = true;
        self.commit_movement_identity(
            &mut card,
            &card_zone_transition::ObjectZone::Battlefield,
            card_zone_transition::ObjectTransitionReason::Move,
        )?;
        let trigger_source = card.clone();
        self.state.players[owner_index].battlefield.push(card.card);
        self.record_event(
            "earthbentLandReturned",
            Some(trigger_source.controller.clone()),
            Some(instance_id.to_string()),
            json!({ "from": source_zone, "tapped": true }),
        );
        self.enqueue_enter_battlefield_triggers(&trigger_source);
        Ok(())
    }

    fn restore_stored_copy_aura(&mut self, source_id: &str) {
        let restorations = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("storedCopyAura")
                    && modifier["sourceCardInstanceId"].as_str() == Some(source_id)
            })
            .cloned()
            .collect::<Vec<_>>();
        for restoration in &restorations {
            let Some(target_id) = restoration["targetCardInstanceId"].as_str() else {
                continue;
            };
            let Ok(original_definition) =
                serde_json::from_value::<CardDefinition>(restoration["originalDefinition"].clone())
            else {
                continue;
            };
            if let Some((player_index, card_index)) = self.permanent_position(target_id) {
                self.state.players[player_index].battlefield[card_index].definition =
                    original_definition;
            }
        }
        self.state.rule_modifiers.retain(|modifier| {
            !restorations
                .iter()
                .any(|restoration| restoration == modifier)
        });
    }

    fn apply_stored_copy_aura(&mut self, source_id: &str) {
        self.restore_stored_copy_aura(source_id);
        let Some((source_player, source_index)) = self.permanent_position(source_id) else {
            return;
        };
        let source = self.state.players[source_player].battlefield[source_index].clone();
        let Some(modifier) = source.definition.printed_rules().iter().find_map(|rule| {
            (value_kind(rule) == Some("staticAbility"))
                .then(|| rule["modifiers"].as_array())
                .flatten()
                .and_then(|modifiers| {
                    modifiers.iter().find(|modifier| {
                        value_kind(modifier) == Some("copyAttachedFromStoredCreature")
                    })
                })
        }) else {
            return;
        };
        let decision_id = modifier["decisionId"].as_str().unwrap_or("chosenCreature");
        let Some(chosen_id) = stored_decision_value(&source.definition, decision_id) else {
            return;
        };
        let Some(target_id) = source.attached_to.as_deref() else {
            return;
        };
        let Some((chosen_player, chosen_index)) = self.permanent_position(chosen_id) else {
            return;
        };
        let Some((target_player, target_index)) = self.permanent_position(target_id) else {
            return;
        };
        let chosen_definition = self.state.players[chosen_player].battlefield[chosen_index]
            .definition
            .clone();
        let original_definition = self.state.players[target_player].battlefield[target_index]
            .definition
            .clone();
        let mut copied_definition = chosen_definition;
        copied_definition.is_commander = original_definition.is_commander;
        copied_definition.is_token = original_definition.is_token;
        copied_definition.is_game_piece = original_definition.is_game_piece;
        copied_definition.is_sideboard = original_definition.is_sideboard;
        self.state.players[target_player].battlefield[target_index].definition = copied_definition;
        self.state.rule_modifiers.push(json!({
            "kind": "storedCopyAura",
            "sourceCardInstanceId": source_id,
            "targetCardInstanceId": target_id,
            "originalDefinition": original_definition,
        }));
    }

    /// CR 704.5m / 303.4d: Auras whose enchant restriction (or protection of
    /// the enchanted permanent) no longer permits their attachment. Auras with
    /// a zone-linked enchant ability keep their dedicated entry handling.
    fn illegally_attached_auras(&self) -> Vec<String> {
        self.state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|aura| !aura.flags.get("phasedOut").copied().unwrap_or(false))
            .filter_map(|aura| {
                let enchant_ability = enchant_ability_of(&aura.definition)?;
                if enchant_ability.get("where").is_none() || enchant_ability.get("zone").is_some() {
                    return None;
                }
                let legal = aura.attached_to.as_deref().is_some_and(|attached_id| {
                    let Some((player_index, card_index)) = self.permanent_position(attached_id)
                    else {
                        return false;
                    };
                    let host = &self.state.players[player_index].battlefield[card_index];
                    host.flags.get("phasedOut").copied().unwrap_or(false)
                        || ((!self.permanent_is_protected_from_card(host, &aura.definition)
                            || self.protection_spares_aura(host, aura))
                            && self
                                .selection_candidates_with_decisions(
                                    &aura.controller,
                                    &enchant_candidates_shape(enchant_ability),
                                    &BTreeMap::new(),
                                    false,
                                )
                                .is_some_and(|candidates| {
                                    candidates.contains(&TargetRef::Permanent {
                                        instance_id: attached_id.to_string(),
                                    })
                                }))
                });
                (!legal).then(|| aura.instance_id.clone())
            })
            .collect()
    }

    fn handle_attachment_target_left(&mut self, instance_id: &str) {
        self.restore_stored_copy_aura(instance_id);
        let mut auras = Vec::new();
        for player in &mut self.state.players {
            for attachment in &mut player.battlefield {
                if attachment.attached_to.as_deref() != Some(instance_id) {
                    continue;
                }
                if attachment.flags.remove("bestowedAura").unwrap_or(false) {
                    attachment.attached_to = None;
                    if let Some(original_type_line) = attachment
                        .definition
                        .printed_rules()
                        .iter()
                        .find(|rule| value_kind(rule) == Some("bestowOriginalTypeLine"))
                        .and_then(|rule| rule["value"].as_str())
                        .map(ToOwned::to_owned)
                    {
                        attachment.definition.type_line = original_type_line;
                    }
                    attachment
                        .definition
                        .printed_rules_mut()
                        .retain(|rule| value_kind(rule) != Some("bestowOriginalTypeLine"));
                    continue;
                }
                let is_aura = attachment.definition.printed_rules().iter().any(|rule| {
                    value_kind(rule) == Some("keywordAbility")
                        && value_kind(&rule["ability"]) == Some("enchant")
                });
                if is_aura {
                    auras.push(attachment.instance_id.clone());
                } else {
                    attachment.attached_to = None;
                }
            }
        }
        for aura_id in auras {
            if let Err(error) = self.move_permanent_to_graveyard(&aura_id, "unattachedAura") {
                self.defer_quantity_failure(error);
                return;
            }
        }
    }

    fn exile_permanent(&mut self, instance_id: &str) -> Result<(), EngineError> {
        let Some(movement) = self.install_permanent_exile_move(instance_id)? else {
            return Ok(());
        };
        self.publish_installed_battlefield_departure(&movement, "exiled")
    }

    fn return_permanent_to_hand(&mut self, instance_id: &str) -> Result<(), EngineError> {
        if self.permanent_position(instance_id).is_none() {
            return Ok(());
        }
        if self.replace_leaving_battlefield_with_exile(instance_id, "hand")? {
            return Ok(());
        }
        let observers = self.capture_battlefield_departure_trigger_sources();
        self.remove_prepared_spell_copy(instance_id);
        let Some((controller_index, card_index)) = self.permanent_position(instance_id) else {
            return Ok(());
        };
        let movement_source = self
            .prepare_card_movement_source(instance_id, None)?
            .ok_or_else(|| EngineError::new("battlefield return source identity is missing"))?;
        let target_numeric_departure = self.prepare_target_numeric_departure(instance_id);
        self.capture_pending_source_lki(instance_id);
        let mut card = self.state.players[controller_index]
            .battlefield
            .remove(card_index);
        self.confirm_target_numeric_departure(target_numeric_departure);
        let last_known = card.clone();
        // CR 608.2h: the last-known creature status, read while the
        // permanent's continuous effects still describe it.
        let last_known_was_creature = self.permanent_is_creature(&last_known);
        card_zone_transition::reset_movement_card(&mut card, &movement_source)?;
        let owner_index = self.player_index(&card.owner)?;
        let destination = card_zone_transition::ObjectZone::Hand(card.owner.clone());
        self.commit_card_zone_transition(
            &mut card,
            &movement_source,
            &destination,
            card_zone_transition::ObjectTransitionReason::Move,
        )?;
        self.state.players[owner_index].hand.push(card);
        self.record_event(
            "permanentReturned",
            None,
            Some(instance_id.to_string()),
            json!({}),
        );
        self.record_permanent_left_battlefield(&last_known, "hand", last_known_was_creature);
        self.enqueue_permanent_left_triggers_with_sources(&last_known, "hand", &observers, None);
        self.handle_attachment_target_left(instance_id);
        self.refresh_control_effects();
        Ok(())
    }

    fn put_permanent_on_owner_library(
        &mut self,
        instance_id: &str,
        position: &str,
    ) -> Result<(), EngineError> {
        if self.replace_leaving_battlefield_with_exile(instance_id, "library")? {
            return Ok(());
        }
        let observers = self.capture_battlefield_departure_trigger_sources();
        self.remove_prepared_spell_copy(instance_id);
        let Some((controller_index, card_index)) = self.permanent_position(instance_id) else {
            return Ok(());
        };
        let movement_source = self
            .prepare_card_movement_source(instance_id, None)?
            .ok_or_else(|| EngineError::new("battlefield return source identity is missing"))?;
        let target_numeric_departure = self.prepare_target_numeric_departure(instance_id);
        self.capture_pending_source_lki(instance_id);
        let mut card = self.state.players[controller_index]
            .battlefield
            .remove(card_index);
        self.confirm_target_numeric_departure(target_numeric_departure);
        let last_known = card.clone();
        // CR 608.2h: the last-known creature status, read while the
        // permanent's continuous effects still describe it.
        let last_known_was_creature = self.permanent_is_creature(&last_known);
        card_zone_transition::reset_movement_card(&mut card, &movement_source)?;
        let owner_index = self.player_index(&card.owner)?;
        let destination = card_zone_transition::ObjectZone::Library(card.owner.clone());
        self.commit_card_zone_transition(
            &mut card,
            &movement_source,
            &destination,
            card_zone_transition::ObjectTransitionReason::Move,
        )?;
        if position == "bottom" {
            self.state.players[owner_index].library.insert(0, card);
        } else if position == "secondFromTop" {
            let insert_at = self.state.players[owner_index]
                .library
                .len()
                .saturating_sub(1);
            self.state.players[owner_index]
                .library
                .insert(insert_at, card);
        } else {
            self.state.players[owner_index].library.push(card);
        }
        self.record_event(
            if position == "bottom" {
                "permanentPutOnLibraryBottom"
            } else {
                "permanentPutOnLibraryTop"
            },
            Some(last_known.controller.clone()),
            Some(instance_id.to_string()),
            json!({ "owner": last_known.owner, "position": position }),
        );
        self.record_permanent_left_battlefield(&last_known, "library", last_known_was_creature);
        self.enqueue_permanent_left_triggers_with_sources(&last_known, "library", &observers, None);
        self.handle_attachment_target_left(instance_id);
        self.refresh_control_effects();
        Ok(())
    }

    fn return_stack_object_to_hand(&mut self, stack_id: &str) -> Result<(), EngineError> {
        let Some(index) = self
            .state
            .stack
            .iter()
            .position(|object| object.id == stack_id)
        else {
            return Ok(());
        };
        if !stack_object_is_spell(&self.state.stack[index]) {
            return Err(EngineError::new(
                "returning a stack ability as a physical card is unsupported",
            ));
        }
        let movement_source =
            if card_zone_transition::stack_requires_checkpoint(&self.state.stack[index]) {
                Some(self.prepare_stack_card_movement_source(index)?)
            } else {
                None
            };
        let stack_object = self.take_stack_object_with_lki(index);
        let card_id = stack_object.card.instance_id.clone();
        let owner_index = self.player_index(&stack_object.card.owner)?;
        let controller = stack_object.controller;
        let mut card = stack_object.card;
        let spell_copy = is_spell_copy(&card);
        if let Some(source) = &movement_source {
            card_zone_transition::reset_movement_card(&mut card, source)?;
        } else {
            reset_after_leaving_battlefield(&mut card);
        }
        let destination = if spell_copy {
            "ceasesToExist"
        } else if stack_object.exile_on_leave_stack {
            let destination = card_zone_transition::ObjectZone::Exile;
            let source = movement_source.as_ref().ok_or_else(|| {
                EngineError::new("physical stack departure lacks source identity")
            })?;
            self.commit_card_zone_transition(
                &mut card,
                source,
                &destination,
                card_zone_transition::ObjectTransitionReason::Move,
            )?;
            self.state.players[owner_index].exile.push(card);
            "exile"
        } else {
            let destination = card_zone_transition::ObjectZone::Hand(card.owner.clone());
            let source = movement_source.as_ref().ok_or_else(|| {
                EngineError::new("physical stack departure lacks source identity")
            })?;
            self.commit_card_zone_transition(
                &mut card,
                source,
                &destination,
                card_zone_transition::ObjectTransitionReason::Move,
            )?;
            self.state.players[owner_index].hand.push(card);
            "hand"
        };
        self.record_event(
            "spellReturned",
            Some(controller.clone()),
            Some(card_id.clone()),
            json!({ "destination": destination, "stackId": stack_id }),
        );
        if spell_copy {
            self.record_event(
                "spellCopyCeasedToExist",
                Some(controller),
                Some(card_id),
                json!({ "zone": "stack" }),
            );
        }
        Ok(())
    }

    fn counter_stack_object(
        &mut self,
        stack_id: &str,
        source: &str,
        source_controller: &str,
        exile_instead: bool,
    ) -> Result<(), EngineError> {
        let Some(index) = self
            .state
            .stack
            .iter()
            .position(|object| object.id == stack_id)
        else {
            return Ok(());
        };
        if self.stack_object_cant_be_countered(&self.state.stack[index]) {
            self.record_event(
                "counterPrevented",
                Some(self.state.stack[index].controller.clone()),
                Some(self.state.stack[index].card.instance_id.clone()),
                json!({ "source": source, "stackId": stack_id }),
            );
            return Ok(());
        }
        let movement_source =
            if card_zone_transition::stack_requires_checkpoint(&self.state.stack[index]) {
                Some(self.prepare_stack_card_movement_source(index)?)
            } else {
                None
            };
        if exile_instead {
            self.state.stack[index].exile_on_leave_stack = true;
        }

        let stack_object = self.take_stack_object_with_lki(index);
        let is_spell = stack_object_is_spell(&stack_object);
        let object_kind = stack_object
            .ability_kind
            .clone()
            .unwrap_or_else(|| "spell".to_string());
        let card_id = stack_object.card.instance_id.clone();
        let controller = stack_object.controller;
        if !is_spell {
            self.record_event(
                "spellCountered",
                Some(controller),
                Some(card_id),
                json!({
                    "destination": "counteredAbility",
                    "objectKind": object_kind,
                    "source": source,
                    "counterSourceControllerId": source_controller,
                    "stackId": stack_id,
                }),
            );
            return Ok(());
        }

        let owner_index = self.player_index(&stack_object.card.owner)?;
        let countered_definition = stack_object.card.definition.clone();
        let mut card = stack_object.card;
        let graveyard_owner = card.owner.clone();
        let spell_copy = is_spell_copy(&card);
        if let Some(source) = &movement_source {
            card_zone_transition::reset_movement_card(&mut card, source)?;
        } else {
            reset_after_leaving_battlefield(&mut card);
        }
        let mut graveyard_card = None;
        let destination = if spell_copy {
            "ceasesToExist"
        } else if stack_object.exile_on_leave_stack {
            let destination = card_zone_transition::ObjectZone::Exile;
            let source = movement_source.as_ref().ok_or_else(|| {
                EngineError::new("physical stack departure lacks source identity")
            })?;
            self.commit_card_zone_transition(
                &mut card,
                source,
                &destination,
                card_zone_transition::ObjectTransitionReason::Move,
            )?;
            self.state.players[owner_index].exile.push(card);
            "exile"
        } else {
            if self.put_known_source_card_into_graveyard(
                owner_index,
                card,
                movement_source.as_ref().ok_or_else(|| {
                    EngineError::new("physical stack departure lacks source identity")
                })?,
            )? {
                graveyard_card = Some(
                    self.state.players[owner_index]
                        .graveyard
                        .last()
                        .filter(|card| card.instance_id == card_id)
                        .ok_or_else(|| {
                            EngineError::new("countered spell destination commitment disappeared")
                        })?
                        .clone(),
                );
                "graveyard"
            } else {
                "exile"
            }
        };
        self.record_event(
            "spellCountered",
            Some(controller.clone()),
            Some(card_id.clone()),
            json!({
                "destination": destination,
                "objectKind": object_kind,
                "source": source,
                "counterSourceControllerId": source_controller,
                "stackId": stack_id,
            }),
        );
        self.publish_spell_countered(source_controller, &countered_definition);
        if let Some(graveyard_card) = graveyard_card {
            self.enqueue_cards_entered_graveyard_triggers_from(
                &graveyard_owner,
                std::slice::from_ref(&graveyard_card),
                "stack",
            );
        }
        if spell_copy {
            self.record_event(
                "spellCopyCeasedToExist",
                Some(controller),
                Some(card_id),
                json!({ "zone": "stack" }),
            );
        }
        Ok(())
    }

    fn counter_spell(
        &mut self,
        stack_id: &str,
        source: &str,
        source_controller: &str,
        exile_instead: bool,
    ) -> Result<(), EngineError> {
        let is_spell = self
            .state
            .stack
            .iter()
            .find(|object| object.id == stack_id)
            .is_some_and(stack_object_is_spell);
        if !is_spell {
            return Ok(());
        }
        self.counter_stack_object(stack_id, source, source_controller, exile_instead)
    }

    fn choose_resolution_objects(
        &mut self,
        stack_object: &StackObject,
        provider: &mut dyn DecisionProvider,
        chooser_id: &str,
        decision_name: &str,
        candidates: Vec<String>,
        minimum: usize,
        maximum: usize,
        prompt: &str,
    ) -> Result<Vec<String>, EngineError> {
        let maximum = maximum.min(candidates.len());
        if minimum > maximum {
            return Ok(Vec::new());
        }
        let cardinalities = (minimum..=maximum).rev().collect::<Vec<_>>();
        let mut values = Vec::new();
        for (cardinality_index, count) in cardinalities.iter().enumerate() {
            let reserved_for_smaller_counts =
                cardinalities.len().saturating_sub(cardinality_index + 1);
            let selection_capacity = 128usize
                .saturating_sub(values.len())
                .saturating_sub(reserved_for_smaller_counts)
                .max(1);
            values.extend(Self::resolution_selections(
                &candidates,
                *count,
                selection_capacity,
            ));
            if values.len() >= 128 {
                break;
            }
        }
        values.sort_by_key(Vec::len);
        values.dedup();
        if values.is_empty() {
            return Ok(Vec::new());
        }
        let decision_id = format!(
            "{decision_name}:{}:{}",
            stack_object.id,
            self.state.events.len()
        );
        let mut decisions = BTreeMap::new();
        self.make_resolution_decision(
            &decision_id,
            chooser_id,
            stack_object,
            DecisionChoice::CardSelection {
                decision_id: decision_id.clone(),
                candidate_card_instance_ids: candidates,
                minimum,
                maximum,
                prompt: prompt.to_string(),
            },
            values,
            &mut decisions,
            provider,
        )?;
        Ok(decisions
            .get(&decision_id)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect())
    }

    fn choose_resolution_player(
        &mut self,
        stack_object: &StackObject,
        provider: &mut dyn DecisionProvider,
        chooser_id: &str,
        opponents_only: bool,
        optional: bool,
        prompt: &str,
    ) -> Result<Option<String>, EngineError> {
        let candidates = self
            .state
            .players
            .iter()
            .filter(|player| {
                !player.has_lost && (!opponents_only || player.id != stack_object.controller)
            })
            .map(|player| player.id.clone())
            .collect::<Vec<_>>();
        if candidates.is_empty() {
            return Ok(None);
        }
        let decision_id = format!(
            "choosePlayer:{}:{}",
            stack_object.id,
            self.state.events.len()
        );
        let mut values = candidates
            .iter()
            .cloned()
            .map(|candidate| vec![candidate])
            .collect::<Vec<_>>();
        if optional {
            values.insert(0, Vec::new());
        }
        let mut decisions = BTreeMap::new();
        self.make_resolution_decision(
            &decision_id,
            chooser_id,
            stack_object,
            DecisionChoice::OptionSelection {
                decision_id: decision_id.clone(),
                options: candidates,
                prompt: prompt.to_string(),
            },
            values,
            &mut decisions,
            provider,
        )?;
        Ok(decisions
            .get(&decision_id)
            .and_then(Value::as_array)
            .and_then(|values| values.first())
            .and_then(Value::as_str)
            .map(ToOwned::to_owned))
    }

    fn choose_resolution_option(
        &mut self,
        stack_object: &StackObject,
        provider: &mut dyn DecisionProvider,
        chooser_id: &str,
        options: Vec<String>,
        prompt: &str,
    ) -> Result<Option<String>, EngineError> {
        if options.is_empty() {
            return Ok(None);
        }
        let decision_id = format!(
            "chooseOption:{}:{}",
            stack_object.id,
            self.state.events.len()
        );
        let values = options
            .iter()
            .cloned()
            .map(|option| vec![option])
            .collect::<Vec<_>>();
        let mut decisions = BTreeMap::new();
        self.make_resolution_decision(
            &decision_id,
            chooser_id,
            stack_object,
            DecisionChoice::OptionSelection {
                decision_id: decision_id.clone(),
                options,
                prompt: prompt.to_string(),
            },
            values,
            &mut decisions,
            provider,
        )?;
        Ok(decisions
            .get(&decision_id)
            .and_then(Value::as_array)
            .and_then(|values| values.first())
            .and_then(Value::as_str)
            .map(ToOwned::to_owned))
    }

    fn choose_creature_type_for_resolution(
        &mut self,
        stack_object: &StackObject,
        provider: &mut dyn DecisionProvider,
        chooser_id: &str,
        prompt: &str,
        explicit_options: Option<&Value>,
    ) -> Result<Option<String>, EngineError> {
        let creature_types = nominal_choices::creature_type_options(explicit_options)?;
        self.choose_resolution_option(
            stack_object,
            provider,
            chooser_id,
            creature_types.into_iter().collect(),
            prompt,
        )
    }

    fn confirm_resolution_action(
        &mut self,
        stack_object: &StackObject,
        provider: &mut dyn DecisionProvider,
        chooser_id: &str,
        label: &str,
    ) -> Result<bool, EngineError> {
        Ok(self
            .choose_resolution_option(
                stack_object,
                provider,
                chooser_id,
                vec!["Decline".to_string(), label.to_string()],
                label,
            )?
            .as_deref()
            == Some(label))
    }

    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]

    fn transform_permanent(
        &mut self,
        instance_id: &str,
        requested_face_index: Option<usize>,
    ) -> Option<CardInstance> {
        let (player_index, card_index) = self.permanent_position(instance_id)?;
        let card = &mut self.state.players[player_index].battlefield[card_index];
        let current_face_index =
            usize::from(card.flags.get("transformed").copied().unwrap_or(false));
        let face_index = requested_face_index.unwrap_or(1usize.saturating_sub(current_face_index));
        if face_index == current_face_index {
            return None;
        }
        if !apply_card_face(card, face_index) {
            if face_index == 0 {
                card.flags.remove("transformed");
            } else {
                card.flags.insert("transformed".to_string(), true);
            }
        }
        Some(card.clone())
    }

    fn enqueue_permanent_transformed_triggers(&mut self, source: &CardInstance) {
        let rules = self
            .effective_rules(&source)
            .iter()
            .filter(|rule| {
                triggered_rule_supported(rule)
                    && triggered_event_variants(&rule["event"])
                        .iter()
                        .any(|event| value_kind(event) == Some("permanentTransformed"))
            })
            .cloned()
            .collect::<Vec<_>>();
        for rule in rules {
            self.put_triggered_ability_on_stack(source, rule);
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    fn enqueue_turned_face_up_triggers(&mut self, source: &CardInstance) {
        self.publish_turned_face_up_observers(source);
    }

    fn selected_mode(stack_object: &StackObject, decision_id: &str, mode: &str) -> bool {
        stack_object.decisions[decision_id]
            .as_array()
            .is_some_and(|values| values.iter().any(|value| value.as_str() == Some(mode)))
    }

    fn target_permanent_id(stack_object: &StackObject, target_id: &str) -> Option<String> {
        stack_object
            .targets
            .get(target_id)
            .and_then(|target| match target {
                TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                _ => None,
            })
    }

    fn change_permanent_controller(
        &mut self,
        instance_id: &str,
        new_controller: &str,
    ) -> Result<Option<String>, EngineError> {
        let Some((current_player_index, card_index)) = self.permanent_position(instance_id) else {
            return Ok(None);
        };
        let original_controller = self.state.players[current_player_index].battlefield[card_index]
            .controller
            .clone();
        if original_controller == new_controller {
            return Ok(Some(original_controller));
        }
        let mut permanent = self.state.players[current_player_index]
            .battlefield
            .remove(card_index);
        permanent.flags.remove("suspendedCastHaste");
        if permanent.definition.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("triggeredAbility")
                && value_kind(&rule["condition"]) == Some("sourceNeedsEcho")
        }) {
            permanent.flags.insert(ECHO_DUE_FLAG.to_string(), true);
        }
        permanent.controller = new_controller.to_string();
        permanent.summoning_sick = true;
        let new_controller_index = self.player_index(new_controller)?;
        self.state.players[new_controller_index]
            .battlefield
            .push(permanent);
        Ok(Some(original_controller))
    }

    fn stack_target_candidates(
        &self,
        stack_object: &StackObject,
        target_id: &str,
    ) -> Vec<TargetRef> {
        self.retarget_candidates_for_stack_target(stack_object, target_id)
    }

    fn choose_stack_target(
        &mut self,
        target_stack_id: &str,
        target_id: &str,
        chooser_id: &str,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let Some(stack_object) = self
            .state
            .stack
            .iter()
            .find(|object| object.id == target_stack_id)
            .cloned()
        else {
            return Ok(());
        };
        let candidates = self.stack_target_candidates(&stack_object, target_id);
        if candidates.is_empty() {
            return Ok(());
        }
        let labels = candidates
            .iter()
            .map(|target| match target {
                TargetRef::Player { player_id } => format!("player:{player_id}"),
                TargetRef::Permanent { instance_id } => format!("permanent:{instance_id}"),
                TargetRef::Card { instance_id } => format!("card:{instance_id}"),
                TargetRef::StackObject { stack_id } => format!("stack:{stack_id}"),
            })
            .collect::<Vec<_>>();
        let Some(selected) = self.choose_resolution_option(
            &stack_object,
            provider,
            chooser_id,
            labels.clone(),
            "Choose a legal target.",
        )?
        else {
            return Ok(());
        };
        let Some(selected_index) = labels.iter().position(|label| label == &selected) else {
            return Ok(());
        };
        let selected_target = candidates[selected_index].clone();
        let mut recaptured_decisions = stack_object.decisions.clone();
        self.capture_target_incarnation(&mut recaptured_decisions, target_id, &selected_target)?;
        let previous_targets = stack_object.targets.clone();
        let mut current_targets = previous_targets.clone();
        current_targets.insert(target_id.to_string(), selected_target.clone());
        self.validate_target_cost_programs(&stack_object.controller, &current_targets)?;
        if let Some(target_object) = self
            .state
            .stack
            .iter_mut()
            .find(|object| object.id == target_stack_id)
        {
            target_object.decisions = recaptured_decisions;
            target_object
                .targets
                .insert(target_id.to_string(), selected_target.clone());
        }
        let newly_targeted =
            targeting_triggers::newly_targeted_identities(&previous_targets, &current_targets);
        if !newly_targeted.is_empty() {
            self.enqueue_targeting_triggers(target_stack_id, &newly_targeted)?;
        }
        Ok(())
    }

    fn choose_new_targets_for_copy(
        &mut self,
        stack_id: &str,
        chooser_id: &str,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let target_ids = self
            .state
            .stack
            .iter()
            .find(|object| object.id == stack_id)
            .map(|object| object.targets.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        for target_id in target_ids {
            self.choose_stack_target(stack_id, &target_id, chooser_id, provider)?;
        }
        Ok(())
    }

    fn goad_permanent(&mut self, instance_id: &str, goading_player_id: &str) {
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("goaded")
                || modifier["objectId"].as_str() != Some(instance_id)
                || modifier["goadingPlayerId"].as_str() != Some(goading_player_id)
        });
        self.state.rule_modifiers.push(json!({
            "kind": "goaded",
            "objectId": instance_id,
            "goadingPlayerId": goading_player_id,
            "expiresAtTurnOfPlayer": goading_player_id,
            "installedTurn": self.state.turn_number,
        }));
    }

    fn venture_into_dungeon(
        &mut self,
        stack_object: &StackObject,
        provider: &mut dyn DecisionProvider,
        player_id: &str,
        entry_procedure: Option<&str>,
    ) -> Result<(), EngineError> {
        // Load outside-game definitions only when needed. Ordinary games must
        // not parse/serialize four unused dungeons in every observation/frame.
        for dungeon in crate::model::builtin_dungeon_definitions().map_err(EngineError::new)? {
            if !self
                .state
                .game_pieces
                .iter()
                .any(|piece| piece.name.eq_ignore_ascii_case(&dungeon.name))
            {
                self.state.game_pieces.push(dungeon.clone());
            }
        }
        let current_position = self.state.rule_modifiers.iter().find_map(|modifier| {
            (value_kind(modifier) == Some("dungeonPosition")
                && modifier["playerId"].as_str() == Some(player_id))
            .then(|| {
                Some((
                    modifier["dungeonId"].as_str()?.to_string(),
                    modifier["room"].as_str()?.to_string(),
                ))
            })
            .flatten()
        });

        let (dungeon, room_name) = if let Some((dungeon_id, current_room)) = current_position {
            let Some(dungeon) = self
                .state
                .game_pieces
                .iter()
                .find(|piece| piece.id == dungeon_id)
                .cloned()
            else {
                return Ok(());
            };
            let next_rooms = dungeon
                .printed_rules()
                .iter()
                .find(|rule| {
                    value_kind(rule) == Some("dungeonRoom")
                        && rule["room"].as_str() == Some(current_room.as_str())
                })
                .and_then(|rule| rule["nextRooms"].as_array())
                .map(|rooms| {
                    rooms
                        .iter()
                        .filter_map(Value::as_str)
                        .map(ToOwned::to_owned)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if next_rooms.is_empty() {
                return Ok(());
            }
            let room_name = if next_rooms.len() == 1 {
                next_rooms[0].clone()
            } else {
                self.choose_resolution_option(
                    stack_object,
                    provider,
                    player_id,
                    next_rooms.clone(),
                    "Choose the next Dungeon room.",
                )?
                .unwrap_or_else(|| next_rooms[0].clone())
            };
            (dungeon, room_name)
        } else {
            let dungeons = self
                .state
                .game_pieces
                .iter()
                .filter(|piece| {
                    if !has_card_type(piece, "Dungeon") {
                        return false;
                    }
                    let restriction = piece.printed_rules().iter().find_map(|rule| {
                        (value_kind(rule) == Some("staticAbility"))
                            .then(|| rule["modifiers"].as_array())
                            .flatten()?
                            .iter()
                            .find(|modifier| {
                                value_kind(modifier) == Some("dungeonEntryRestriction")
                            })
                            .and_then(|modifier| modifier["procedure"].as_str())
                    });
                    match entry_procedure {
                        None => restriction.is_none(),
                        Some(procedure) => restriction
                            .is_some_and(|required| required.eq_ignore_ascii_case(procedure)),
                    }
                })
                .cloned()
                .collect::<Vec<_>>();
            if dungeons.is_empty() {
                self.record_event(
                    "dungeonVentureUnavailable",
                    Some(player_id.to_string()),
                    Some(stack_object.card.instance_id.clone()),
                    json!({ "reason": "noDungeonGamePiece" }),
                );
                return Ok(());
            }
            let names = dungeons
                .iter()
                .map(|dungeon| dungeon.name.clone())
                .collect::<Vec<_>>();
            let selected_name = if names.len() == 1 {
                names[0].clone()
            } else {
                self.choose_resolution_option(
                    stack_object,
                    provider,
                    player_id,
                    names.clone(),
                    "Choose a Dungeon to enter.",
                )?
                .unwrap_or_else(|| names[0].clone())
            };
            let dungeon = dungeons
                .into_iter()
                .find(|dungeon| dungeon.name == selected_name)
                .unwrap_or_else(|| self.state.game_pieces[0].clone());
            let Some(room_name) = dungeon.printed_rules().iter().find_map(|rule| {
                (value_kind(rule) == Some("dungeonRoom"))
                    .then(|| rule["room"].as_str().map(ToOwned::to_owned))
                    .flatten()
            }) else {
                return Ok(());
            };
            (dungeon, room_name)
        };

        let Some(room_rule) = dungeon
            .printed_rules()
            .iter()
            .find(|rule| {
                value_kind(rule) == Some("dungeonRoom")
                    && rule["room"].as_str() == Some(room_name.as_str())
            })
            .cloned()
        else {
            return Ok(());
        };
        let completed = room_rule["nextRooms"].as_array().is_none_or(Vec::is_empty);
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("dungeonPosition")
                || modifier["playerId"].as_str() != Some(player_id)
        });
        if !completed {
            self.state.rule_modifiers.push(json!({
                "kind": "dungeonPosition",
                "playerId": player_id,
                "dungeonId": dungeon.id,
                "room": room_name,
            }));
        }

        if room_rule["effects"]
            .as_array()
            .is_some_and(|effects| effects.iter().all(effect_supported))
        {
            let mut trigger_rule = json!({
                "kind": "triggeredAbility",
                "source": { "kind": "self" },
                "event": { "kind": "dungeonRoomEntered", "player": { "kind": "abilityController" } },
                "effects": room_rule["effects"],
            });
            if let Some(declaration) = room_rule.get("declaration") {
                trigger_rule["declaration"] = declaration.clone();
            }
            let source = card_instance(player_id, &dungeon, usize::MAX);
            self.put_triggered_ability_on_stack_with_decisions(
                &source,
                trigger_rule,
                BTreeMap::new(),
            );
            self.check_quantity_failure()?;
        } else {
            self.record_event(
                "dungeonRoomEffectUnsupported",
                Some(player_id.to_string()),
                Some(dungeon.id.clone()),
                json!({ "dungeon": dungeon.name, "room": room_name }),
            );
        }
        self.record_event(
            "dungeonRoomEntered",
            Some(player_id.to_string()),
            Some(dungeon.id.clone()),
            json!({ "dungeon": dungeon.name, "room": room_name, "completed": completed }),
        );
        if completed {
            self.enqueue_dungeon_completed_triggers(player_id, &dungeon.id);
        }
        Ok(())
    }

    fn reveal_creatures_to_battlefield(
        &mut self,
        player_id: &str,
        count: usize,
        source_id: &str,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let player_index = self.player_index(player_id)?;
        // Find the reveal prefix without temporarily changing the logical
        // library used by active conditions. The reverse order matches pop().
        let mut reveal_count = 0;
        let mut creature_count = 0;
        for card in self.state.players[player_index].library.iter().rev() {
            if creature_count >= count {
                break;
            }
            reveal_count += 1;
            if has_card_type(&card.definition, "Creature") {
                creature_count += 1;
            }
        }
        let split = self.state.players[player_index].library.len() - reveal_count;
        // Preserve the historical event-ID order (noncreatures, creatures),
        // while revealing without temporarily changing the logical library.
        let selected = &self.state.players[player_index].library[split..];
        let card_ids = selected
            .iter()
            .rev()
            .filter(|card| !has_card_type(&card.definition, "Creature"))
            .chain(
                selected
                    .iter()
                    .rev()
                    .filter(|card| has_card_type(&card.definition, "Creature")),
            )
            .map(|card| card.instance_id.clone())
            .collect::<Vec<_>>();
        let mut movement_sources = card_ids
            .iter()
            .map(|id| {
                self.prepare_card_movement_source(id, None)?
                    .map(|source| (id.clone(), source))
                    .ok_or_else(|| EngineError::new("revealed card source identity is missing"))
            })
            .collect::<Result<BTreeMap<_, _>, EngineError>>()?;
        self.record_event(
            "cardsRevealed",
            Some(player_id.to_string()),
            Some(source_id.to_string()),
            json!({ "cardIds": card_ids }),
        );
        // Entry follows revealing, but precedes removal from the library.
        let entry_policy = self.capture_zone_entry_policy();
        let selected = self.state.players[player_index].library.split_off(split);
        let mut revealed = Vec::new();
        let mut creatures = Vec::new();
        for card in selected.into_iter().rev() {
            if has_card_type(&card.definition, "Creature") {
                creatures.push(card);
            } else {
                revealed.push(card);
            }
        }
        // The reveal still finds/counts these creatures. Prohibited cards
        // remain in the library and take part in the instruction's shuffle;
        // they never produce a departure or battlefield-entry notification.
        let (creatures, prohibited): (Vec<_>, Vec<_>) = creatures.into_iter().partition(|card| {
            !entry_policy
                .admission(&card.definition, "library")
                .is_prohibited()
        });
        revealed.extend(prohibited);
        self.state.players[player_index].library.extend(revealed);
        self.state.players[player_index]
            .library
            .shuffle(&mut self.rng);
        for mut card in creatures {
            card.controller = player_id.to_string();
            card.summoning_sick = true;
            self.apply_enter_replacements(&mut card, provider)?;
            let movement_source = movement_sources
                .remove(&card.instance_id)
                .ok_or_else(|| EngineError::new("revealed entrant source identity is missing"))?;
            self.commit_card_zone_transition(
                &mut card,
                &movement_source,
                &card_zone_transition::ObjectZone::Battlefield,
                card_zone_transition::ObjectTransitionReason::Move,
            )?;
            let trigger_source = card.clone();
            self.state.players[player_index].battlefield.push(card);
            self.enqueue_enter_battlefield_triggers(&trigger_source);
        }
        Ok(())
    }

    fn become_monarch(&mut self, player_id: &str) {
        self.state
            .rule_modifiers
            .retain(|modifier| value_kind(modifier) != Some("monarch"));
        self.state.rule_modifiers.push(json!({
            "kind": "monarch",
            "playerId": player_id,
        }));
        self.record_event(
            "becameMonarch",
            Some(player_id.to_string()),
            None,
            json!({}),
        );
        self.publish_became_monarch(player_id);
    }

    fn draw_monarch_card(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let monarch = self.state.rule_modifiers.iter().find_map(|modifier| {
            (value_kind(modifier) == Some("monarch"))
                .then(|| modifier["playerId"].as_str().map(ToOwned::to_owned))
                .flatten()
        });
        if let Some(player_id) = monarch {
            self.draw_cards_with_replacements(&player_id, 1, provider)?;
        }
        Ok(())
    }
}

pub fn simulate_random_games(
    request: RandomSimulationRequest,
) -> Result<RandomSimulationSummary, EngineError> {
    if request.games == 0 {
        return Err(EngineError::new("simulation game count must be positive"));
    }
    if request.max_turns == 0 {
        return Err(EngineError::new("simulation turn limit must be positive"));
    }
    let mut games = Vec::with_capacity(request.games);
    for game_index in 0..request.games {
        let game_seed = request
            .seed
            .wrapping_add((game_index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut engine = GameEngine::new(request.setup.clone(), game_seed)?;
        let mut clients = RandomClientPool::seeded(game_seed ^ 0xD1B5_4A32_D192_ED03);
        let status = engine.run(&mut clients, request.max_turns)?;
        let engine_findings = audit_game_state_and_events(&engine.state);
        let event_counts = engine
            .state
            .events
            .iter()
            .fold(BTreeMap::new(), |mut counts, event| {
                *counts.entry(event.kind.clone()).or_default() += 1;
                counts
            });
        games.push(GameRunSummary {
            seed: game_seed,
            turns: engine.state.turn_number,
            status,
            outcome: engine.state.outcome.clone(),
            event_count: engine.state.events.len(),
            event_counts,
            unsupported_rule_count: engine.state.unsupported_rules.len(),
            audit_finding_count: clients.findings.len() + engine_findings.len(),
        });
    }

    let completed_games = games
        .iter()
        .filter(|game| game.status == GameStatus::Completed)
        .count();
    let stalled_games = games
        .iter()
        .filter(|game| game.status == GameStatus::TurnLimitReached)
        .count();
    let life_total_games = games
        .iter()
        .filter(|game| {
            game.outcome
                .as_ref()
                .is_some_and(|outcome| outcome.reason == GameEndReason::LifeTotal)
        })
        .count();
    let empty_library_games = games
        .iter()
        .filter(|game| {
            game.outcome
                .as_ref()
                .is_some_and(|outcome| outcome.reason == GameEndReason::DrawFromEmptyLibrary)
        })
        .count();
    let simultaneous_games = games
        .iter()
        .filter(|game| {
            game.outcome
                .as_ref()
                .is_some_and(|outcome| outcome.reason == GameEndReason::Simultaneous)
        })
        .count();
    let audit_finding_count = games.iter().map(|game| game.audit_finding_count).sum();

    Ok(RandomSimulationSummary {
        requested_games: request.games,
        completed_games,
        stalled_games,
        life_total_games,
        empty_library_games,
        simultaneous_games,
        audit_finding_count,
        games,
    })
}

fn simulation_finding(
    code: &str,
    severity: &str,
    message: impl Into<String>,
) -> SimulationAuditFinding {
    SimulationAuditFinding {
        code: code.to_string(),
        severity: severity.to_string(),
        message: message.into(),
        decision_sequence: None,
    }
}

fn audit_game_state_and_events(state: &GameState) -> Vec<SimulationAuditFinding> {
    let mut findings = Vec::new();
    let mut pending_stack = Vec::<String>::new();
    let mut resolving_stack = BTreeSet::<String>::new();

    for (index, event) in state.events.iter().enumerate() {
        if event.sequence != index + 1 {
            findings.push(simulation_finding(
                "non_contiguous_event_sequence",
                "error",
                format!(
                    "event at index {index} has sequence {}, expected {}",
                    event.sequence,
                    index + 1
                ),
            ));
        }

        let stack_id = event.detail["stackId"].as_str().map(ToOwned::to_owned);
        match event.kind.as_str() {
            "spellCast"
            | "activatedAbilityPutOnStack"
            | "cardCycled"
            | "cardTypecycled"
            | "equipAbilityPutOnStack"
            | "reflexiveTriggeredAbilityPutOnStack"
            | "stackObjectCopied"
            | "triggeredAbilityCopied"
            | "triggeredAbilityPutOnStack" => {
                let Some(stack_id) = stack_id else {
                    findings.push(simulation_finding(
                        "stack_event_missing_id",
                        "error",
                        format!("{} event {} has no stackId", event.kind, event.sequence),
                    ));
                    continue;
                };
                if pending_stack.contains(&stack_id) || resolving_stack.contains(&stack_id) {
                    findings.push(simulation_finding(
                        "duplicate_stack_object_id",
                        "error",
                        format!("stack object {stack_id} was added more than once"),
                    ));
                }
                pending_stack.push(stack_id);
            }
            "stackObjectStartedResolving" => {
                let Some(stack_id) = stack_id else {
                    findings.push(simulation_finding(
                        "stack_event_missing_id",
                        "error",
                        format!("resolution event {} has no stackId", event.sequence),
                    ));
                    continue;
                };
                if pending_stack.last() != Some(&stack_id) {
                    findings.push(simulation_finding(
                        "non_lifo_stack_resolution",
                        "error",
                        format!(
                            "stack object {stack_id} started resolving while top was {:?}",
                            pending_stack.last()
                        ),
                    ));
                }
                if let Some(position) = pending_stack.iter().position(|id| id == &stack_id) {
                    pending_stack.remove(position);
                    resolving_stack.insert(stack_id);
                } else {
                    findings.push(simulation_finding(
                        "unknown_stack_resolution",
                        "error",
                        format!("stack object {stack_id} started resolving without a put event"),
                    ));
                }
            }
            "spellCountered" | "spellReturned" | "stackObjectCeasedOnPlayerExit" => {
                let Some(stack_id) = stack_id else {
                    findings.push(simulation_finding(
                        "stack_event_missing_id",
                        "error",
                        format!("{} event {} has no stackId", event.kind, event.sequence),
                    ));
                    continue;
                };
                if let Some(position) = pending_stack.iter().position(|id| id == &stack_id) {
                    pending_stack.remove(position);
                } else {
                    findings.push(simulation_finding(
                        "unknown_stack_removal",
                        "error",
                        format!("stack object {stack_id} left the stack without a put event"),
                    ));
                }
            }
            "spellResolved"
            | "permanentResolved"
            | "spellFizzled"
            | "abilityFizzled"
            | "activatedAbilityResolved"
            | "triggeredAbilityResolved" => {
                let Some(stack_id) = stack_id else {
                    findings.push(simulation_finding(
                        "stack_event_missing_id",
                        "error",
                        format!("{} event {} has no stackId", event.kind, event.sequence),
                    ));
                    continue;
                };
                if !resolving_stack.remove(&stack_id) {
                    findings.push(simulation_finding(
                        "stack_terminal_without_resolution",
                        "error",
                        format!("stack object {stack_id} terminated without starting resolution"),
                    ));
                }
            }
            _ => {}
        }
    }

    if !resolving_stack.is_empty() {
        findings.push(simulation_finding(
            "unfinished_stack_resolution",
            "error",
            format!(
                "stack objects still resolving after the run: {}",
                resolving_stack.into_iter().collect::<Vec<_>>().join(", ")
            ),
        ));
    }
    let final_stack = state
        .stack
        .iter()
        .map(|object| object.id.clone())
        .collect::<Vec<_>>();
    if pending_stack != final_stack {
        findings.push(simulation_finding(
            "stack_event_state_mismatch",
            "error",
            format!(
                "event-derived stack {:?} differs from final stack {:?}",
                pending_stack, final_stack
            ),
        ));
    }
    for instance_id in duplicate_zone_object_ids(state) {
        findings.push(simulation_finding(
            "duplicate_zone_object",
            "error",
            format!("card instance {instance_id} appears in more than one zone"),
        ));
    }
    for player in &state.players {
        for (zone_name, zone) in [
            ("library", &player.library),
            ("hand", &player.hand),
            ("graveyard", &player.graveyard),
            ("exile", &player.exile),
            ("sideboard", &player.sideboard),
            ("commandZone", &player.command_zone),
        ] {
            for token in zone.iter().filter(|card| card.definition.is_token) {
                findings.push(simulation_finding(
                    "token_outside_battlefield",
                    "error",
                    format!(
                        "token {} remains in {} for {}",
                        token.instance_id, zone_name, player.id
                    ),
                ));
            }
            for copy in zone.iter().filter(|card| is_spell_copy(card)) {
                findings.push(simulation_finding(
                    "spell_copy_outside_stack",
                    "error",
                    format!(
                        "spell copy {} remains in {} for {}",
                        copy.instance_id, zone_name, player.id
                    ),
                ));
            }
        }
    }

    match &state.outcome {
        None if state.status == GameStatus::Completed => findings.push(simulation_finding(
            "completed_game_without_outcome",
            "error",
            "completed game has no terminal outcome",
        )),
        Some(outcome) => {
            let marked_losers = state
                .players
                .iter()
                .filter(|player| player.has_lost)
                .map(|player| player.id.clone())
                .collect::<BTreeSet<_>>();
            let outcome_losers = outcome.losers.iter().cloned().collect::<BTreeSet<_>>();
            if marked_losers != outcome_losers {
                findings.push(simulation_finding(
                    "outcome_loser_mismatch",
                    "error",
                    format!(
                        "outcome losers {:?} differ from eliminated players {:?}",
                        outcome_losers, marked_losers
                    ),
                ));
            }
            if let Some(winner) = &outcome.winner
                && state
                    .players
                    .iter()
                    .find(|player| player.id == *winner)
                    .is_none_or(|player| player.has_lost)
            {
                findings.push(simulation_finding(
                    "invalid_outcome_winner",
                    "error",
                    format!("outcome winner {winner} is absent or eliminated"),
                ));
            }
        }
        None => {}
    }
    if state.outcome.is_some() && !state.stack.is_empty() {
        findings.push(simulation_finding(
            "terminal_game_with_stack",
            "warning",
            "terminal game retains unresolved stack objects",
        ));
    }

    findings
}

pub fn simulate_traced_random_game(
    setup: GameSetup,
    seed: u64,
    max_turns: u32,
) -> Result<TracedGameRun, EngineError> {
    if max_turns == 0 {
        return Err(EngineError::new("simulation turn limit must be positive"));
    }
    let mut engine = GameEngine::new(setup, seed)?;
    let mut clients = RandomClientPool::seeded(seed ^ 0xD1B5_4A32_D192_ED03);
    let status = engine.run(&mut clients, max_turns)?;
    let mut findings = clients.findings;
    findings.extend(audit_game_state_and_events(&engine.state));

    Ok(TracedGameRun {
        seed,
        status,
        outcome: engine.state.outcome.clone(),
        decisions: clients.decisions,
        events: engine.state.events.clone(),
        final_state: engine.state,
        findings,
    })
}

#[cfg(all(test, feature = "oracle-compilation"))]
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
